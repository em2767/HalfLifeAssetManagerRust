//! GUI-side handler for `hlam --control` loopback tool requests (live bridge).

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use hlam_mcp::{
    RootPolicy, ToolContent, ToolContext, ToolDone, ToolError, call_tool, encode_base64,
};
use serde_json::{Map, Value, json};

use super::{CameraKind, ShellState};

fn json_done(value: Value) -> ToolDone {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
    ToolDone {
        content: vec![ToolContent::Text(text)],
        structured: value,
    }
}

fn args_map(arguments: Option<&Value>) -> Result<Map<String, Value>, ToolError> {
    match arguments {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(_) => Err(ToolError::InvalidParams(
            "arguments must be a JSON object".to_string(),
        )),
    }
}

fn check_keys(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), ToolError> {
    if let Some(key) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(ToolError::InvalidParams(format!(
            "unknown argument `{key}`"
        )));
    }
    Ok(())
}

fn optional_dimension(map: &Map<String, Value>, key: &str, default: u32) -> Result<u32, ToolError> {
    let Some(value) = map.get(key) else {
        return Ok(default);
    };
    if value.is_null() {
        return Ok(default);
    }
    let Some(number) = value.as_i64() else {
        return Err(ToolError::InvalidParams(format!(
            "argument `{key}` must be an integer"
        )));
    };
    Ok(number.clamp(16, 4096) as u32)
}

fn camera_kind_name(kind: CameraKind) -> &'static str {
    match kind {
        CameraKind::ArcBall => "arc_ball",
        CameraKind::FreeLook => "free_look",
        CameraKind::FirstPerson => "first_person",
    }
}

fn render_mode_name(mode: hlam_render::RenderMode) -> &'static str {
    match mode {
        hlam_render::RenderMode::Wireframe => "wireframe",
        hlam_render::RenderMode::FlatShaded => "flat_shaded",
        hlam_render::RenderMode::SmoothShaded => "smooth_shaded",
        hlam_render::RenderMode::TextureShaded => "texture_shaded",
    }
}

fn display_flags_json(scene: &hlam_render::scene::SceneState) -> Vec<&'static str> {
    let mut flags = Vec::new();
    if scene.show_ground {
        flags.push("ground");
    }
    if scene.show_bones {
        flags.push("bones");
    }
    if scene.show_hitboxes {
        flags.push("hitboxes");
    }
    if scene.show_attachments {
        flags.push("attachments");
    }
    if scene.show_bbox {
        flags.push("bbox");
    }
    if scene.show_cbox {
        flags.push("cbox");
    }
    if scene.show_normals {
        flags.push("normals");
    }
    if scene.show_axes {
        flags.push("axes");
    }
    if scene.show_origin {
        flags.push("origin");
    }
    if scene.show_crosshair {
        flags.push("crosshair");
    }
    if scene.show_wireframe_overlay {
        flags.push("wireframe_overlay");
    }
    if scene.show_eye_position {
        flags.push("eye_position");
    }
    if scene.show_shadow {
        flags.push("shadow");
    }
    flags
}

fn ui_inspect(
    s: &mut ShellState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let map = args_map(arguments)?;
    check_keys(&map, &[])?;
    let overview = if s.app.active_id().is_some() {
        call_tool(&mut s.app, ctx, "model_overview", None)
            .ok()
            .map(|done| done.structured)
    } else {
        None
    };
    let assets: Vec<Value> = s
        .app
        .assets()
        .iter()
        .map(|asset| {
            json!({
                "asset_id": asset.id.0,
                "name": asset.display_name(),
                "path": asset.path.display().to_string(),
                "modified": asset.modified,
                "active": s.app.active_id() == Some(asset.id),
            })
        })
        .collect();
    let active = s.app.active_asset().map(|asset| {
        json!({
            "asset_id": asset.id.0,
            "camera_kind": camera_kind_name(asset.camera_kind),
            "camera": {
                "origin": [asset.camera.origin.x, asset.camera.origin.y, asset.camera.origin.z],
                "target": [asset.camera_target.x, asset.camera_target.y, asset.camera_target.z],
                "pitch": asset.camera.pitch,
                "yaw": asset.camera.yaw,
                "distance": asset.camera.distance,
                "fov": asset.camera.fov,
            },
            "view_texture": asset.view_texture,
            "pose_skeleton": asset.pose_skeleton,
            "sequence": asset.entity.sequence,
            "frame": asset.entity.frame,
            "bodygroup": asset.entity.bodygroup,
            "skin": asset.entity.skin,
            "transparency": asset.entity.transparency,
            "render_mode": render_mode_name(asset.scene.render_mode),
            "display_flags": display_flags_json(&asset.scene),
            "transparent_background": asset.scene.transparent_background,
        })
    });
    let visible_panels: Vec<&'static str> = s
        .dock
        .visible_panels()
        .iter()
        .map(|panel| panel.name())
        .collect();
    let last_message = s
        .app
        .messages()
        .last()
        .map(|message| message.text.clone())
        .unwrap_or_default();
    Ok(json_done(json!({
        "mode": "bridge",
        "window_title": s.app.window_title(),
        "status": last_message,
        "active_asset_id": s.app.active_id().map(|id| id.0),
        "assets": assets,
        "active": active,
        "active_overview": overview,
        "selection": {
            "texture": s.selected_texture,
            "bones": s.selected_bone,
            "controller": s.selected_controller,
            "pose": s.selected_pose,
            "attachment": s.selected_attachment,
            "hitbox": s.selected_hitbox,
        },
        "dock": {
            "collapsed": s.dock_collapsed,
            "visible_panels": visible_panels,
        },
        "viewport": {
            "width": s.viewport_stats.width.load(Ordering::Relaxed),
            "height": s.viewport_stats.height.load(Ordering::Relaxed),
            "drawn_polygons": s.viewport_stats.drawn_polygons.load(Ordering::Relaxed),
            "fps": s.fps,
        },
        "flow_mode": s.flow_mode,
        "menus_ready": s.menus_ready,
    })))
}

fn recognized_format(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("png"),
        "bmp" => Some("bmp"),
        "jpg" | "jpeg" => Some("jpg"),
        "webp" => Some("webp"),
        _ => None,
    }
}

fn screenshot_path(roots: &RootPolicy, raw: &str) -> Result<(PathBuf, String), ToolError> {
    let mut path = PathBuf::from(raw);
    let (format, append) = match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
    {
        Some(ext) => match recognized_format(&ext) {
            Some(format) => (format, false),
            None => {
                return Err(ToolError::Execution(format!(
                    "unrecognized screenshot extension '.{ext}'; use png, bmp, jpg or webp"
                )));
            }
        },
        None => ("png", true),
    };
    if append {
        let mut name = path.as_os_str().to_os_string();
        name.push(".png");
        path = PathBuf::from(name);
    }
    let resolved = roots
        .write_path(&path.to_string_lossy())
        .map_err(ToolError::Execution)?;
    Ok((resolved, format.to_string()))
}

fn mime_for(format: &str) -> &'static str {
    match format {
        "bmp" => "image/bmp",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    }
}

fn ui_screenshot(
    s: &mut ShellState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let map = args_map(arguments)?;
    check_keys(&map, &["path", "width", "height"])?;
    let raw_path = match map.get("path") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => {
            return Err(ToolError::InvalidParams(
                "argument `path` must be a string".to_string(),
            ));
        }
    };
    let default_width = match s.viewport_stats.width.load(Ordering::Relaxed) {
        0 => 1280,
        value => value,
    };
    let default_height = match s.viewport_stats.height.load(Ordering::Relaxed) {
        0 => 720,
        value => value,
    };
    let width = optional_dimension(&map, "width", default_width)?;
    let height = optional_dimension(&map, "height", default_height)?;
    let Some(asset) = s.app.active_asset() else {
        return Err(ToolError::Execution(
            "no active asset in the GUI to capture".to_string(),
        ));
    };
    let image = ctx
        .render_asset_view(
            asset,
            s.selected_texture,
            Some(s.app.settings.transparent_screenshots),
            width,
            height,
        )
        .map_err(|err| ToolError::Execution(format!("screenshot failed: {err}")))?;
    let (path, format) = match raw_path {
        Some(raw) => {
            let (path, format) = screenshot_path(&ctx.roots, &raw)?;
            (Some(path), format)
        }
        None => (None, "png".to_string()),
    };
    let bytes = image.encode(&format).map_err(ToolError::Execution)?;
    let mut metadata = json!({
        "width": image.width,
        "height": image.height,
        "format": format,
        "bytes": bytes.len(),
        "drawn_polygons": s.viewport_stats.drawn_polygons.load(Ordering::Relaxed),
    });
    if let Some(path) = path {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| {
                ToolError::Execution(format!(
                    "failed to create screenshot folder {}: {err}",
                    parent.display()
                ))
            })?;
        }
        std::fs::write(&path, &bytes).map_err(|err| {
            ToolError::Execution(format!("failed to write {}: {err}", path.display()))
        })?;
        if let Some(obj) = metadata.as_object_mut() {
            obj.insert("path".to_string(), json!(path.display().to_string()));
        }
    }
    let text = serde_json::to_string_pretty(&metadata).unwrap_or_else(|_| "{}".to_string());
    Ok(ToolDone {
        content: vec![
            ToolContent::Image {
                data: encode_base64(&bytes),
                mime_type: mime_for(&format).to_string(),
            },
            ToolContent::Text(text),
        ],
        structured: metadata,
    })
}

/// Executes one tool request on the UI thread. UI tools (`ui_inspect`, `ui_screenshot`) are
/// handled against the live shell; every model/render/export tool shares `hlam_mcp::call_tool`
/// with the headless CLI (roots configured on the GUI's `--control` flags).
pub(super) fn handle_tool(
    s: &mut ShellState,
    ctx: &mut ToolContext,
    name: &str,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    match name {
        "ui_inspect" => ui_inspect(s, ctx, arguments),
        "ui_screenshot" => ui_screenshot(s, ctx, arguments),
        _ => call_tool(&mut s.app, ctx, name, arguments),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::Value;

    fn fixture_path(rel: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(rel)
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hlam-ui-control-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn send_raw(state: &mut ShellState, line: &str) -> Value {
        let addr = state.control.as_ref().unwrap().local_addr().unwrap();
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(line.as_bytes()).unwrap();
        stream.write_all(b"\n").unwrap();
        stream.flush().unwrap();
        assert!(
            super::super::poll_control(state),
            "control request was not processed"
        );
        let mut reader = BufReader::new(stream);
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        serde_json::from_str(response.trim()).unwrap()
    }

    fn send(state: &mut ShellState, value: Value) -> Value {
        send_raw(state, &serde_json::to_string(&value).unwrap())
    }

    fn tool(state: &mut ShellState, name: &str, arguments: Value) -> Value {
        send(
            state,
            json!({
                "token": "test-token",
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            }),
        )
    }

    fn state_with_control(tag: &str) -> (ShellState, std::path::PathBuf) {
        let out = temp_dir(tag);
        let fixtures = fixture_path("");
        let roots = RootPolicy::from_roots(Some(fixtures), Some(out.clone())).unwrap();
        let server = hlam_mcp::ControlServer::bind(0, "test-token".to_string(), roots).unwrap();
        let mut state = ShellState {
            control: Some(server),
            ..ShellState::default()
        };
        assert!(state.open_path(fixture_path("models/basic/basic.mdl")));
        (state, out)
    }

    #[test]
    fn live_control_bridge_handles_ui_and_model_tools() {
        let (mut state, out) = state_with_control("live");
        let ping = send(
            &mut state,
            json!({ "token": "test-token", "method": "ping", "params": {} }),
        );
        assert_eq!(ping["ok"], true);
        let auth = send(
            &mut state,
            json!({ "token": "wrong", "method": "ping", "params": {} }),
        );
        assert_eq!(auth["ok"], false);
        assert_eq!(auth["kind"], "auth");
        let protocol = send_raw(&mut state, "{not json");
        assert_eq!(protocol["ok"], false);
        assert_eq!(protocol["kind"], "protocol");

        let inspect = tool(&mut state, "ui_inspect", json!({}));
        assert_eq!(inspect["ok"], true, "inspect: {inspect}");
        assert_eq!(inspect["structured"]["mode"], "bridge");
        assert_eq!(
            inspect["structured"]["active_overview"]["name"],
            "basic.mdl"
        );
        assert_eq!(inspect["structured"]["assets"].as_array().unwrap().len(), 1);
        assert_eq!(inspect["structured"]["active"]["camera_kind"], "arc_ball");
        assert!(inspect["structured"]["dock"]["visible_panels"].is_array());
        let bad = tool(&mut state, "ui_inspect", json!({ "bogus": 1 }));
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["kind"], "invalid_params");

        let overview = tool(&mut state, "model_overview", json!({}));
        assert_eq!(overview["ok"], true);
        assert_eq!(overview["structured"]["name"], "basic.mdl");

        let edited = tool(
            &mut state,
            "model_edit_sequence",
            json!({ "index": 0, "label": "renamed_by_agent" }),
        );
        assert_eq!(edited["ok"], true, "edit: {edited}");
        assert_eq!(
            edited["structured"]["undo_label"],
            "Change sequence properties"
        );
        assert_eq!(
            state.app.active_asset().unwrap().editable.sequences[0].label,
            "renamed_by_agent"
        );
        assert_eq!(state.app.active_asset().unwrap().undo.undo_depth(), 1);

        let undone = tool(&mut state, "model_undo", json!({}));
        assert_eq!(undone["ok"], true);
        assert_eq!(
            state.app.active_asset().unwrap().editable.sequences[0].label,
            "idle"
        );

        // A tool error comes back as a structured wire error without poisoning the session.
        let invalid = tool(
            &mut state,
            "model_edit_sequence",
            json!({ "index": 99, "label": "x" }),
        );
        assert_eq!(invalid["ok"], false);
        assert_eq!(invalid["kind"], "execution");

        // Screenshot works when the GPU renderer is available; otherwise it reports a clean error.
        let shot = tool(
            &mut state,
            "ui_screenshot",
            json!({ "width": 32, "height": 32 }),
        );
        if shot["ok"].as_bool() == Some(true) {
            assert_eq!(shot["content"][0]["type"], "image");
            assert_eq!(shot["content"][0]["mimeType"], "image/png");
            assert_eq!(shot["structured"]["width"], 32);
            assert_eq!(shot["structured"]["height"], 32);
            let saved = tool(
                &mut state,
                "ui_screenshot",
                json!({ "width": 32, "height": 32, "path": "shot.webp" }),
            );
            assert_eq!(saved["ok"], true, "saved: {saved}");
            assert_eq!(saved["structured"]["format"], "webp");
            assert!(out.join("shot.webp").is_file());
            let escape = tool(
                &mut state,
                "ui_screenshot",
                json!({ "path": "../escape.png" }),
            );
            assert_eq!(escape["ok"], false);
            assert_eq!(escape["kind"], "execution");
            let escape_message = escape["error"].as_str().unwrap();
            assert!(
                escape_message.contains("write root") || escape_message.contains("path traversal"),
                "unexpected escape error: {escape_message}"
            );
        } else {
            assert_eq!(shot["kind"], "execution");
            assert!(
                shot["error"]
                    .as_str()
                    .unwrap()
                    .contains("screenshot failed"),
                "unexpected screenshot error: {shot}"
            );
        }

        // Forwarded file tools still enforce the GUI's configured roots.
        let refused = tool(&mut state, "model_open", json!({ "path": "../Cargo.toml" }));
        assert_eq!(refused["ok"], false);
        let _ = std::fs::remove_dir_all(&out);
    }
}
