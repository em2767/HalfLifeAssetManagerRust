use hlam_app::{AppState, AssetDocument, CameraKind};
use hlam_render::camera::StudioCamera;
use hlam_render::glam::Vec3;
use serde_json::{Map, Value, json};

use super::export::{ensure_parent, resolve_image_output};
use super::{
    Args, ToolContent, ToolContext, ToolDone, ToolError, done_render, ebranch, format_mime,
    parse_render_mode, parse_vec3_value,
};

pub(crate) const VIEW_KEYS: &[&str] = &[
    "camera",
    "sequence",
    "frame",
    "pose_skeleton",
    "bodygroup",
    "skin",
    "render_mode",
    "display_flags",
    "ground",
    "shadow",
    "background",
    "transparent",
    "width",
    "height",
];

#[derive(Default)]
struct CameraPatch {
    kind: Option<CameraKind>,
    origin: Option<Vec3>,
    pitch: Option<f32>,
    yaw: Option<f32>,
    distance: Option<f32>,
    fov: Option<f32>,
    target: Option<Vec3>,
}

fn parse_camera_number(
    map: &Map<String, Value>,
    key: &str,
    min: f32,
    max: f32,
) -> Result<Option<f32>, ToolError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let number = value
        .as_f64()
        .ok_or_else(|| ToolError::InvalidParams(format!("camera.{key} must be a number")))?;
    if !number.is_finite() || number < min as f64 || number > max as f64 {
        return Err(ebranch(format!(
            "camera.{key} must be between {min} and {max}, got {number}"
        )));
    }
    Ok(Some(number as f32))
}

fn parse_camera(raw: Option<Value>) -> Result<Option<CameraPatch>, ToolError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(Some(CameraPatch::default()));
    }
    let map = raw.as_object().ok_or_else(|| {
        ToolError::InvalidParams("argument `camera` must be an object".to_string())
    })?;
    for key in map.keys() {
        if !matches!(
            key.as_str(),
            "kind" | "origin" | "pitch" | "yaw" | "distance" | "fov" | "target"
        ) {
            return Err(ToolError::InvalidParams(format!(
                "unknown argument `camera.{key}`"
            )));
        }
    }
    let kind = match map.get("kind") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(parse_camera_kind(text)?),
        Some(_) => {
            return Err(ToolError::InvalidParams(
                "camera.kind must be a string".to_string(),
            ));
        }
    };
    let parse_vec = |key: &str| -> Result<Option<Vec3>, ToolError> {
        match map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => {
                let vec = parse_vec3_value(value, &format!("camera.{key}"))?;
                if vec.abs().max_element() > 1_000_000.0 {
                    return Err(ebranch(format!(
                        "camera.{key} components must be within ±1000000"
                    )));
                }
                Ok(Some(vec))
            }
        }
    };
    Ok(Some(CameraPatch {
        kind,
        origin: parse_vec("origin")?,
        pitch: parse_camera_number(map, "pitch", -89.0, 89.0)?,
        yaw: parse_camera_number(map, "yaw", -100_000.0, 100_000.0)?,
        distance: parse_camera_number(map, "distance", 0.0, 100_000.0)?,
        fov: parse_camera_number(map, "fov", 1.0, 179.0)?,
        target: parse_vec("target")?,
    }))
}

fn parse_camera_kind(raw: &str) -> Result<CameraKind, ToolError> {
    let normalized: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "arcball" => Ok(CameraKind::ArcBall),
        "freelook" => Ok(CameraKind::FreeLook),
        "firstperson" => Ok(CameraKind::FirstPerson),
        other => Err(ToolError::Execution(format!(
            "unknown camera.kind '{other}'; expected arc_ball, free_look or first_person"
        ))),
    }
}

fn apply_camera(asset: &mut AssetDocument, patch: CameraPatch) -> Result<(), ToolError> {
    let kind = patch.kind.unwrap_or(asset.camera_kind);
    if patch.kind.is_some() {
        asset.camera_kind = kind;
        asset.camera = match kind {
            CameraKind::ArcBall => asset.arcball_camera,
            CameraKind::FreeLook => asset.free_look_camera,
            CameraKind::FirstPerson => asset.first_person_camera,
        };
    }
    match kind {
        CameraKind::ArcBall => {
            if patch.target.is_some()
                || patch.pitch.is_some()
                || patch.yaw.is_some()
                || patch.distance.is_some()
            {
                let target = patch.target.unwrap_or(asset.camera_target);
                let pitch = patch.pitch.unwrap_or(asset.camera.pitch);
                let yaw = patch.yaw.unwrap_or(asset.camera.yaw);
                let distance = patch.distance.unwrap_or(asset.camera.distance);
                let fov = patch.fov.unwrap_or(asset.camera.fov);
                let mut camera = StudioCamera::arc_ball(target, pitch, yaw, distance);
                camera.fov = fov;
                asset.camera = camera;
                asset.camera_target = target;
                asset.arcball_camera = camera;
            } else if let Some(fov) = patch.fov {
                asset.camera.fov = fov;
            }
            if let Some(origin) = patch.origin {
                asset.camera.origin = origin;
                asset.arcball_camera = asset.camera;
            }
        }
        CameraKind::FreeLook | CameraKind::FirstPerson => {
            if patch.target.is_some() {
                return Err(ebranch(
                    "camera.target is only valid for the arc_ball camera",
                ));
            }
            if let Some(pitch) = patch.pitch {
                asset.camera.pitch = pitch;
            }
            if let Some(yaw) = patch.yaw {
                asset.camera.yaw = yaw;
            }
            if let Some(distance) = patch.distance {
                asset.camera.distance = distance;
            }
            if let Some(fov) = patch.fov {
                asset.camera.fov = fov;
            }
            if let Some(origin) = patch.origin {
                asset.camera.origin = origin;
            }
            if kind == CameraKind::FreeLook {
                asset.free_look_camera = asset.camera;
            } else {
                asset.first_person_camera = asset.camera;
            }
        }
    }
    Ok(())
}

fn parse_bodygroups(raw: Value) -> Result<Vec<(usize, i32)>, ToolError> {
    fn parse_one(value: &Value) -> Result<(usize, i32), ToolError> {
        let map = value.as_object().ok_or_else(|| {
            ToolError::InvalidParams("bodygroup entries must be objects {index, value}".to_string())
        })?;
        for key in map.keys() {
            if !matches!(key.as_str(), "index" | "value") {
                return Err(ToolError::InvalidParams(format!(
                    "unknown argument `bodygroup.{key}`"
                )));
            }
        }
        let index = map.get("index").and_then(Value::as_i64).ok_or_else(|| {
            ToolError::InvalidParams("bodygroup.index must be a non-negative integer".to_string())
        })?;
        let value = map.get("value").and_then(Value::as_i64).ok_or_else(|| {
            ToolError::InvalidParams("bodygroup.value must be a non-negative integer".to_string())
        })?;
        let index = usize::try_from(index).map_err(|_| {
            ToolError::InvalidParams("bodygroup.index must be a non-negative integer".to_string())
        })?;
        let value = i32::try_from(value)
            .map_err(|_| ToolError::InvalidParams("bodygroup.value is out of range".to_string()))?;
        Ok((index, value))
    }
    if raw.is_object() {
        Ok(vec![parse_one(&raw)?])
    } else if let Some(array) = raw.as_array() {
        let mut out = Vec::with_capacity(array.len());
        for item in array {
            out.push(parse_one(item)?);
        }
        Ok(out)
    } else {
        Err(ToolError::InvalidParams(
            "argument `bodygroup` must be an object {index, value} or an array of those objects"
                .to_string(),
        ))
    }
}

fn parse_display_flag(raw: &str) -> Result<&'static str, ToolError> {
    let normalized: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "ground" => Ok("ground"),
        "bones" => Ok("bones"),
        "hitboxes" => Ok("hitboxes"),
        "attachments" => Ok("attachments"),
        "bbox" => Ok("bbox"),
        "cbox" => Ok("cbox"),
        "normals" => Ok("normals"),
        "axes" => Ok("axes"),
        "origin" => Ok("origin"),
        "crosshair" => Ok("crosshair"),
        "wireframeoverlay" => Ok("wireframe_overlay"),
        "eyeposition" => Ok("eye_position"),
        "shadow" => Ok("shadow"),
        other => Err(ToolError::Execution(format!(
            "unknown display flag '{other}'"
        ))),
    }
}

fn parse_background(raw: Value) -> Result<[f32; 4], ToolError> {
    if let Some(text) = raw.as_str() {
        let stripped = text.trim().trim_start_matches('#');
        if stripped.len() != 6 && stripped.len() != 8 {
            return Err(ToolError::InvalidParams(
                "background hex color must be #rrggbb or #rrggbbaa".to_string(),
            ));
        }
        let channels = stripped.len() / 2;
        let mut out = [0f32; 4];
        for index in 0..channels {
            let byte =
                u8::from_str_radix(&stripped[index * 2..index * 2 + 2], 16).map_err(|_| {
                    ToolError::InvalidParams(
                        "background hex color must contain hex digits".to_string(),
                    )
                })?;
            out[index] = f32::from(byte) / 255.0;
        }
        out[3] = if channels == 4 { out[3] } else { 1.0 };
        return Ok(out);
    }
    let array = raw.as_array().ok_or_else(|| {
        ToolError::InvalidParams(
            "argument `background` must be [r,g,b], [r,g,b,a] or a #rrggbb hex string".to_string(),
        )
    })?;
    if array.len() != 3 && array.len() != 4 {
        return Err(ToolError::InvalidParams(
            "argument `background` must have 3 or 4 components".to_string(),
        ));
    }
    let mut out = [0f32, 0f32, 0f32, 1f32];
    for (index, item) in array.iter().enumerate() {
        let number = item.as_f64().ok_or_else(|| {
            ToolError::InvalidParams(format!("background[{index}] must be a number"))
        })?;
        if !number.is_finite() || !(0.0..=1.0).contains(&number) {
            return Err(ebranch(format!(
                "background[{index}] must be between 0 and 1, got {number}"
            )));
        }
        out[index] = number as f32;
    }
    Ok(out)
}

fn parse_dimension_value(value: &Value, key: &str) -> Result<i64, ToolError> {
    if let Some(number) = value.as_i64() {
        return Ok(number);
    }
    if let Some(number) = value.as_u64() {
        return i64::try_from(number)
            .map_err(|_| ToolError::InvalidParams(format!("argument `{key}` is too large")));
    }
    Err(ToolError::InvalidParams(format!(
        "argument `{key}` must be an integer"
    )))
}

fn parse_dimension(value: Option<&Value>, key: &str, default: u32) -> Result<u32, ToolError> {
    let Some(value) = value else {
        return Ok(default);
    };
    if value.is_null() {
        return Ok(default);
    }
    let number = parse_dimension_value(value, key)?;
    Ok(number.clamp(16, 4096) as u32)
}

fn reset_display_flags(scene: &mut hlam_render::scene::SceneState) {
    scene.show_ground = false;
    scene.show_origin = false;
    scene.show_axes = false;
    scene.show_bones = false;
    scene.show_hitboxes = false;
    scene.show_attachments = false;
    scene.show_eye_position = false;
    scene.show_bbox = false;
    scene.show_cbox = false;
    scene.show_normals = false;
    scene.show_wireframe_overlay = false;
    scene.show_crosshair = false;
    scene.show_shadow = false;
}

fn set_display_flag(scene: &mut hlam_render::scene::SceneState, flag: &str) {
    match flag {
        "ground" => scene.show_ground = true,
        "bones" => scene.show_bones = true,
        "hitboxes" => scene.show_hitboxes = true,
        "attachments" => scene.show_attachments = true,
        "bbox" => scene.show_bbox = true,
        "cbox" => scene.show_cbox = true,
        "normals" => scene.show_normals = true,
        "axes" => scene.show_axes = true,
        "origin" => scene.show_origin = true,
        "crosshair" => scene.show_crosshair = true,
        "wireframe_overlay" => scene.show_wireframe_overlay = true,
        "eye_position" => scene.show_eye_position = true,
        "shadow" => scene.show_shadow = true,
        _ => {}
    }
}

/// Validates and applies the view override map to `asset`.
pub(crate) fn apply_view_map(
    asset: &mut AssetDocument,
    map: &Map<String, Value>,
) -> Result<(), ToolError> {
    let mut args = Args::new(Some(&Value::Object(map.clone())), VIEW_KEYS)?;
    let camera = parse_camera(args.opt_value("camera"))?;
    let sequence = args.opt_i32("sequence")?;
    let frame = args.opt_f32("frame")?;
    let pose_skeleton = args.opt_bool("pose_skeleton")?;
    let bodygroup_raw = args.opt_value("bodygroup");
    let bodygroup = match bodygroup_raw {
        None | Some(Value::Null) => None,
        Some(raw) => Some(parse_bodygroups(raw)?),
    };
    let skin = args.opt_i32("skin")?;
    let render_mode = match args.opt_string("render_mode")? {
        None => None,
        Some(raw) => Some(parse_render_mode(&raw)?),
    };
    let display_flags = match args.opt_value("display_flags") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let array = raw.as_array().ok_or_else(|| {
                ToolError::InvalidParams("argument `display_flags` must be an array".to_string())
            })?;
            let mut flags = Vec::with_capacity(array.len());
            for item in array {
                let text = item.as_str().ok_or_else(|| {
                    ToolError::InvalidParams("display_flags entries must be strings".to_string())
                })?;
                flags.push(parse_display_flag(text)?);
            }
            Some(flags)
        }
    };
    let ground = args.opt_bool("ground")?;
    let shadow = args.opt_bool("shadow")?;
    let background = match args.opt_value("background") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(parse_background(raw)?),
    };
    let transparent = args.opt_bool("transparent")?;
    if let Some(value) = map.get("width")
        && !value.is_null()
    {
        let _ = parse_dimension_value(value, "width")?;
    }
    if let Some(value) = map.get("height")
        && !value.is_null()
    {
        let _ = parse_dimension_value(value, "height")?;
    }

    // Model-dependent validation before mutating the document.
    if let Some(sequence) = sequence {
        let len = asset.editable.sequences.len() as i32;
        if sequence < -1 || sequence >= len {
            return Err(ebranch(format!(
                "sequence must be between -1 and {}, got {sequence}",
                len - 1
            )));
        }
    }
    if let Some(frame) = frame
        && (!frame.is_finite() || frame < 0.0)
    {
        return Err(ebranch(format!(
            "frame must be a non-negative finite number, got {frame}"
        )));
    }
    if let Some(groups) = &bodygroup {
        for (index, value) in groups {
            let part = asset.editable.bodyparts.get(*index).ok_or_else(|| {
                ebranch(format!(
                    "bodygroup index {index} is out of range (model has {} bodyparts)",
                    asset.editable.bodyparts.len()
                ))
            })?;
            if *value < 0 || *value as usize >= part.models.len() {
                return Err(ebranch(format!(
                    "bodygroup value {value} for bodypart {index} is out of range (0..{})",
                    part.models.len().saturating_sub(1)
                )));
            }
        }
    }
    if let Some(skin) = skin
        && (skin < 0 || skin as usize >= asset.editable.skin_families.len())
    {
        return Err(ebranch(format!(
            "skin must be between 0 and {}, got {skin}",
            asset.editable.skin_families.len().saturating_sub(1)
        )));
    }

    if let Some(camera) = camera {
        apply_camera(asset, camera)?;
    }
    if let Some(sequence) = sequence {
        asset.set_sequence(sequence);
    }
    if let Some(frame) = frame {
        asset.set_frame(frame);
    }
    if let Some(pose_skeleton) = pose_skeleton {
        asset.pose_skeleton = pose_skeleton;
    }
    if let Some(groups) = bodygroup {
        for (index, value) in groups {
            asset.set_bodygroup(index, value);
        }
    }
    if let Some(skin) = skin {
        asset.set_skin(skin);
    }
    if let Some(mode) = render_mode {
        asset.scene.render_mode = mode;
    }
    if let Some(flags) = display_flags {
        reset_display_flags(&mut asset.scene);
        for flag in flags {
            set_display_flag(&mut asset.scene, flag);
        }
    }
    if let Some(ground) = ground {
        asset.scene.show_ground = ground;
    }
    if let Some(shadow) = shadow {
        asset.scene.show_shadow = shadow;
    }
    if let Some(background) = background {
        asset.scene.background_color = background;
    }
    if let Some(transparent) = transparent {
        asset.scene.transparent_background = transparent;
    }
    Ok(())
}

pub(super) fn render_view(
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut allowed: Vec<&str> = vec!["asset_id", "format", "path"];
    allowed.extend_from_slice(VIEW_KEYS);
    let mut args = Args::new(arguments, &allowed)?;
    let id = args.asset_id(app)?;
    let format_arg = args.opt_string("format")?;
    let path_arg = args.opt_string("path")?;
    let call_view = args.take_raw(VIEW_KEYS);

    let mut merged = ctx.view_for(id).cloned().unwrap_or_default();
    for (key, value) in call_view {
        merged.insert(key, value);
    }
    let stored_or = |key: &str| merged.get(key);
    let width = parse_dimension(stored_or("width"), "width", 1280)?;
    let height = parse_dimension(stored_or("height"), "height", 720)?;

    let (output_path, format) =
        resolve_image_output(&ctx.roots, path_arg.as_deref(), format_arg.as_deref())?;

    let mut view_asset = app
        .asset(id)
        .cloned()
        .ok_or_else(|| ebranch("unknown asset"))?;
    view_asset.view_texture = false;
    apply_view_map(&mut view_asset, &merged)?;
    let (image, polygons) = ctx
        .render_asset_view_with_polygons(&view_asset, 0, None, width, height)
        .map_err(ebranch)?;
    let bytes = image.encode(&format).map_err(ebranch)?;
    let mut metadata = json!({
        "asset_id": id.0,
        "width": image.width,
        "height": image.height,
        "format": format,
        "drawn_polygons": polygons,
        "bytes": bytes.len(),
    });
    if let Some(path) = output_path {
        ensure_parent(&path)?;
        std::fs::write(&path, &bytes)
            .map_err(|err| ebranch(format!("failed to write {}: {err}", path.display())))?;
        if let Some(map) = metadata.as_object_mut() {
            map.insert("path".to_string(), json!(path.display().to_string()));
        }
    }
    let data = super::encode_base64(&bytes);
    let mime = format_mime(&format).to_string();
    Ok(done_render(data, mime, metadata))
}

const MAX_BATCH_RENDER_JOBS: usize = 32;

pub(super) fn render_views(
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["jobs", "inline"])?;
    let inline = args.opt_bool("inline")?.unwrap_or(false);
    let jobs_value = args
        .opt_value("jobs")
        .ok_or_else(|| ToolError::InvalidParams("missing required argument `jobs`".to_string()))?;
    let jobs = jobs_value
        .as_array()
        .ok_or_else(|| ToolError::InvalidParams("argument `jobs` must be an array".to_string()))?;
    if jobs.is_empty() {
        return Err(ToolError::InvalidParams(
            "argument `jobs` must contain at least one render job".to_string(),
        ));
    }
    if jobs.len() > MAX_BATCH_RENDER_JOBS {
        return Err(ToolError::InvalidParams(format!(
            "argument `jobs` may contain at most {MAX_BATCH_RENDER_JOBS} entries, got {}",
            jobs.len()
        )));
    }
    // Pre-validate every job shape/key/path requirement before rendering anything.
    let allowed_keys: Vec<&str> = {
        let mut keys = vec!["asset_id", "format", "path"];
        keys.extend_from_slice(VIEW_KEYS);
        keys
    };
    for (index, job) in jobs.iter().enumerate() {
        let object = job
            .as_object()
            .ok_or_else(|| ToolError::InvalidParams(format!("jobs[{index}] must be an object")))?;
        if let Some(key) = object
            .keys()
            .find(|key| !allowed_keys.contains(&key.as_str()))
        {
            return Err(ToolError::InvalidParams(format!(
                "jobs[{index}]: unknown argument `{key}`"
            )));
        }
        let has_path = matches!(object.get("path"), Some(Value::String(path)) if !path.is_empty());
        if !inline && !has_path {
            return Err(ToolError::InvalidParams(format!(
                "jobs[{index}] needs a non-empty `path` when `inline` is false (or pass inline:true)"
            )));
        }
        if let Some(path) = object.get("path")
            && !path.is_null()
            && !matches!(path, Value::String(text) if !text.is_empty())
        {
            return Err(ToolError::InvalidParams(format!(
                "jobs[{index}].path must be a non-empty string"
            )));
        }
    }
    let mut results = Vec::with_capacity(jobs.len());
    let mut images: Vec<ToolContent> = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        let done = render_view(app, ctx, Some(job)).map_err(|error| match error {
            ToolError::InvalidParams(message) => {
                ToolError::InvalidParams(format!("jobs[{index}]: {message}"))
            }
            ToolError::Execution(message) => {
                ToolError::Execution(format!("jobs[{index}]: {message}"))
            }
        })?;
        if inline {
            for block in done.content {
                if matches!(block, ToolContent::Image { .. }) {
                    images.push(block);
                }
            }
        }
        results.push(done.structured);
    }
    let structured = json!({
        "count": results.len(),
        "inline": inline,
        "results": results,
    });
    let mut content = images;
    content.push(ToolContent::Text(pretty(&structured)));
    Ok(ToolDone {
        content,
        structured,
    })
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
}

pub(super) fn view_get(
    app: &AppState,
    ctx: &ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id"])?;
    let id = args.asset_id(app)?;
    let view = ctx
        .view_for(id)
        .cloned()
        .map(Value::Object)
        .unwrap_or_else(|| json!({}));
    Ok(super::done_json(json!({
        "asset_id": id.0,
        "view": view,
    })))
}

pub(super) fn view_set(
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut allowed: Vec<&str> = vec!["asset_id"];
    allowed.extend_from_slice(VIEW_KEYS);
    let mut args = Args::new(arguments, &allowed)?;
    let id = args.asset_id(app)?;
    let raw = args.take_raw(VIEW_KEYS);
    let mut merged = ctx.view_for(id).cloned().unwrap_or_default();
    if raw.is_empty() {
        merged.clear();
    } else {
        for (key, value) in &raw {
            if value.is_null() {
                merged.remove(key);
            } else {
                merged.insert(key.clone(), value.clone());
            }
        }
    }
    // Validate the resulting overrides against the current model before storing them.
    let mut probe = app
        .asset(id)
        .cloned()
        .ok_or_else(|| ebranch("unknown asset"))?;
    apply_view_map(&mut probe, &merged)?;
    ctx.set_view(id, merged.clone());
    Ok(super::done_json(json!({
        "asset_id": id.0,
        "view": Value::Object(merged),
    })))
}
