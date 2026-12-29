use hlam_app::{AppState, AssetId};
use hlam_assets::texture::rgba_to_indexed;
use hlam_assets::undo::{ModelCommand, SequenceProps};
use hlam_assets::validate;
use hlam_core::editable::{
    EditableStudioModel, StudioAttachment, StudioHitbox, StudioSequenceEvent, StudioTextureData,
};
use hlam_core::flags::{STUDIO_LOOPING, STUDIO_MAX_EVENT_OPTIONS_LENGTH};
use hlam_core::ids::{BoneControllerId, BoneId};
use hlam_render::RenderImage;
use hlam_render::glam::Vec3;
use serde_json::{Value, json};

use super::{Args, ToolContext, ToolDone, ToolError, done_json, ebranch, parse_vec3_value};

pub(super) fn handle(
    name: &str,
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    match name {
        "model_set_properties" => set_properties(app, arguments),
        "model_edit_bone" => edit_bone(app, arguments),
        "model_rename_submodel" => rename_submodel(app, arguments),
        "model_edit_sequence" => edit_sequence(app, arguments),
        "model_edit_event" => edit_event(app, arguments),
        "model_edit_attachment" => edit_attachment(app, arguments),
        "model_edit_hitbox" => edit_hitbox(app, arguments),
        "model_edit_controller" => edit_controller(app, arguments),
        "model_edit_pose" => edit_pose(app, arguments),
        "model_edit_texture" => edit_texture(app, arguments),
        "model_import_texture" => import_texture(app, ctx, arguments),
        "model_undo" => undo_redo(app, arguments, true),
        "model_redo" => undo_redo(app, arguments, false),
        "model_save" => save(app, ctx, arguments),
        other => Err(ToolError::InvalidParams(format!("unknown tool `{other}`"))),
    }
}

fn edits_done(
    app: &AppState,
    id: AssetId,
    labels: Vec<&'static str>,
) -> Result<ToolDone, ToolError> {
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    let last = labels.last().copied();
    Ok(done_json(json!({
        "asset_id": id.0,
        "modified": asset.modified,
        "edited": labels,
        "undo_label": last,
        "undo_depth": asset.undo.undo_depth(),
        "redo_depth": asset.undo.redo_depth(),
    })))
}

fn apply_cmd(
    app: &mut AppState,
    id: AssetId,
    command: ModelCommand,
    labels: &mut Vec<&'static str>,
) -> Result<(), ToolError> {
    let label = command.label();
    if app.apply_command(id, command) {
        labels.push(label);
        Ok(())
    } else {
        Err(ebranch("failed to apply edit: unknown asset"))
    }
}

fn set_properties(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &[
            "asset_id",
            "eye",
            "bbox_min",
            "bbox_max",
            "cbox_min",
            "cbox_max",
            "flags",
            "origin_offset",
        ],
    )?;
    let id = args.asset_id(app)?;
    let eye = args.opt_vec3_range("eye", -16384.0, 16384.0)?;
    let bbox_min = args.opt_vec3_range("bbox_min", -16384.0, 16384.0)?;
    let bbox_max = args.opt_vec3_range("bbox_max", -16384.0, 16384.0)?;
    let cbox_min = args.opt_vec3_range("cbox_min", -16384.0, 16384.0)?;
    let cbox_max = args.opt_vec3_range("cbox_max", -16384.0, 16384.0)?;
    let flags = args.opt_i32("flags")?;
    let origin_offset = args.opt_vec3_range("origin_offset", -16384.0, 16384.0)?;
    if eye.is_none()
        && bbox_min.is_none()
        && bbox_max.is_none()
        && cbox_min.is_none()
        && cbox_max.is_none()
        && flags.is_none()
        && origin_offset.is_none()
    {
        return Err(ToolError::InvalidParams(
            "no properties provided; pass at least one of eye, bbox_min, bbox_max, cbox_min, cbox_max, flags or origin_offset".to_string(),
        ));
    }
    {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        if bbox_min.is_some() || bbox_max.is_some() {
            let min = bbox_min.unwrap_or(model.bounding_min);
            let max = bbox_max.unwrap_or(model.bounding_max);
            if min.x > max.x || min.y > max.y || min.z > max.z {
                return Err(ebranch("bounding box min must not exceed max"));
            }
        }
        if cbox_min.is_some() || cbox_max.is_some() {
            let min = cbox_min.unwrap_or(model.clipping_min);
            let max = cbox_max.unwrap_or(model.clipping_max);
            if min.x > max.x || min.y > max.y || min.z > max.z {
                return Err(ebranch("clipping box min must not exceed max"));
            }
        }
    }
    let mut labels = Vec::new();
    if let Some(eye) = eye {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::set_eye_position(model, eye)
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    if bbox_min.is_some() || bbox_max.is_some() {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::set_bounding_box(
                model,
                bbox_min.unwrap_or(model.bounding_min),
                bbox_max.unwrap_or(model.bounding_max),
            )
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    if cbox_min.is_some() || cbox_max.is_some() {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::set_clipping_box(
                model,
                cbox_min.unwrap_or(model.clipping_min),
                cbox_max.unwrap_or(model.clipping_max),
            )
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    if let Some(flags) = flags {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::set_flags(model, flags)
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    if let Some(offset) = origin_offset {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::move_origin(model, offset)
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    edits_done(app, id, labels)
}

struct AxisPatch {
    value: Option<f32>,
    scale: Option<f32>,
    controller: Option<Option<i64>>,
}

fn parse_axes(raw: Option<Value>) -> Result<Option<Vec<AxisPatch>>, ToolError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let array = raw
        .as_array()
        .ok_or_else(|| ToolError::InvalidParams("argument `axes` must be an array".to_string()))?;
    if array.len() > 6 {
        return Err(ToolError::InvalidParams(
            "argument `axes` may contain at most 6 entries".to_string(),
        ));
    }
    let mut patches = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let map = item
            .as_object()
            .ok_or_else(|| ToolError::InvalidParams(format!("axes[{index}] must be an object")))?;
        if let Some(key) = map
            .keys()
            .find(|key| !matches!(key.as_str(), "value" | "scale" | "controller"))
        {
            return Err(ToolError::InvalidParams(format!(
                "unknown argument `axes[{index}].{key}`"
            )));
        }
        let number = |key: &str| -> Result<Option<f32>, ToolError> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Number(number)) => {
                    let value = number.as_f64().ok_or_else(|| {
                        ToolError::InvalidParams(format!("axes[{index}].{key} must be a number"))
                    })?;
                    if !value.is_finite() || value < f32::MIN as f64 || value > f32::MAX as f64 {
                        return Err(ToolError::InvalidParams(format!(
                            "axes[{index}].{key} must be a finite number"
                        )));
                    }
                    Ok(Some(value as f32))
                }
                Some(_) => Err(ToolError::InvalidParams(format!(
                    "axes[{index}].{key} must be a number"
                ))),
            }
        };
        let controller = match map.get("controller") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::Number(number)) => {
                let value = number.as_i64().ok_or_else(|| {
                    ToolError::InvalidParams(format!(
                        "axes[{index}].controller must be an integer or null"
                    ))
                })?;
                if value < -1 {
                    return Err(ebranch(format!(
                        "axes[{index}].controller must be -1/null or a non-negative controller index"
                    )));
                }
                Some(if value < 0 { None } else { Some(value) })
            }
            Some(_) => {
                return Err(ToolError::InvalidParams(format!(
                    "axes[{index}].controller must be an integer or null"
                )));
            }
        };
        patches.push(AxisPatch {
            value: number("value")?,
            scale: number("scale")?,
            controller,
        });
    }
    Ok(Some(patches))
}

fn parse_controller_array(raw: Option<Value>) -> Result<Option<Vec<Option<i64>>>, ToolError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let array = raw.as_array().ok_or_else(|| {
        ToolError::InvalidParams("argument `controllers` must be an array".to_string())
    })?;
    if array.len() > 6 {
        return Err(ToolError::InvalidParams(
            "argument `controllers` may contain at most 6 entries".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        match item {
            Value::Null => out.push(None),
            Value::Number(number) => {
                let value = number.as_i64().ok_or_else(|| {
                    ToolError::InvalidParams(format!(
                        "controllers[{index}] must be an integer or null"
                    ))
                })?;
                if value < -1 {
                    return Err(ebranch(format!(
                        "controllers[{index}] must be -1/null or a non-negative controller index"
                    )));
                }
                out.push((value >= 0).then_some(value));
            }
            _ => {
                return Err(ToolError::InvalidParams(format!(
                    "controllers[{index}] must be an integer or null"
                )));
            }
        }
    }
    Ok(Some(out))
}

fn edit_bone(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &[
            "asset_id",
            "index",
            "name",
            "flags",
            "parent",
            "axes",
            "controllers",
        ],
    )?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let name = args.opt_string("name")?;
    let flags = args.opt_i32("flags")?;
    let parent_raw = args.opt_value("parent");
    let axes = parse_axes(args.opt_value("axes"))?;
    let controllers = parse_controller_array(args.opt_value("controllers"))?;
    if name.is_none()
        && flags.is_none()
        && parent_raw.is_none()
        && axes.is_none()
        && controllers.is_none()
    {
        return Err(ToolError::InvalidParams(
            "no bone fields provided; pass at least one of name, flags, parent, axes or controllers"
                .to_string(),
        ));
    }
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let old = model.bones.get(index).cloned().ok_or_else(|| {
            ebranch(format!(
                "bone index {index} is out of range (model has {} bones)",
                model.bones.len()
            ))
        })?;
        let mut new_bone = old.clone();
        if let Some(name) = name {
            let trimmed = name.trim().to_string();
            validate::validate_bone_name(model, index, &trimmed).map_err(ebranch)?;
            new_bone.name = trimmed;
        }
        if let Some(flags) = flags {
            new_bone.flags = flags;
        }
        if let Some(parent_raw) = parent_raw {
            let parent_value = match parent_raw {
                Value::Null => -1,
                Value::Number(number) => number.as_i64().ok_or_else(|| {
                    ToolError::InvalidParams(
                        "argument `parent` must be an integer or null".to_string(),
                    )
                })?,
                _ => {
                    return Err(ToolError::InvalidParams(
                        "argument `parent` must be an integer or null".to_string(),
                    ));
                }
            };
            let parent = if parent_value < 0 {
                None
            } else {
                let parent_index = usize::try_from(parent_value)
                    .map_err(|_| ebranch("parent index is out of range".to_string()))?;
                if parent_index >= model.bones.len() {
                    return Err(ebranch(format!(
                        "parent index {parent_index} is out of range (model has {} bones)",
                        model.bones.len()
                    )));
                }
                if parent_index == index {
                    return Err(ebranch("bone cannot be its own parent"));
                }
                let mut cursor = Some(parent_index);
                let mut steps = 0usize;
                while let Some(current) = cursor {
                    if current == index {
                        return Err(ebranch("parent change would create a bone hierarchy cycle"));
                    }
                    steps += 1;
                    if steps > model.bones.len() {
                        return Err(ebranch("existing bone hierarchy contains a cycle"));
                    }
                    cursor = model
                        .bones
                        .get(current)
                        .and_then(|bone| bone.parent.map(|id| id.0));
                }
                Some(BoneId(parent_index))
            };
            new_bone.parent = parent;
        }
        if let Some(patches) = axes {
            for (axis_index, axis) in new_bone.axes.iter_mut().enumerate().take(6) {
                if let Some(patch) = patches.get(axis_index) {
                    if let Some(value) = patch.value {
                        axis.value = value;
                    }
                    if let Some(scale) = patch.scale {
                        axis.scale = scale;
                    }
                    if let Some(controller) = patch.controller {
                        let cid = match controller {
                            None => None,
                            Some(value) => {
                                Some(BoneControllerId(usize::try_from(value).map_err(|_| {
                                    ebranch("controller index is out of range".to_string())
                                })?))
                            }
                        };
                        axis.controller = cid;
                    }
                }
            }
        }
        if let Some(controllers) = controllers {
            for (axis_index, entry) in controllers.into_iter().enumerate().take(6) {
                new_bone.axes[axis_index].controller = match entry {
                    None => None,
                    Some(value) => {
                        Some(BoneControllerId(usize::try_from(value).map_err(|_| {
                            ebranch("controller index is out of range".to_string())
                        })?))
                    }
                };
            }
        }
        ModelCommand::change_bone(model, index, new_bone)
            .ok_or_else(|| ebranch("failed to build bone command"))?
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn rename_submodel(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "bodypart", "model", "name"])?;
    let id = args.asset_id(app)?;
    let bodypart = args.req_usize("bodypart")?;
    let model_index = args.req_usize("model")?;
    let raw_name = args.req_string("name")?;
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let name = raw_name.trim().to_string();
        validate::validate_model_name(model, bodypart, model_index, &name).map_err(ebranch)?;
        ModelCommand::change_submodel_name(model, bodypart, model_index, name).ok_or_else(|| {
            ebranch(format!(
                "bodypart {bodypart} model {model_index} is out of range"
            ))
        })?
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn edit_sequence(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &[
            "asset_id",
            "index",
            "label",
            "fps",
            "flags",
            "looping",
            "activity",
            "activity_weight",
        ],
    )?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let label = args.opt_string("label")?;
    let fps = args.opt_f32_range("fps", 0.01, 1000.0)?;
    let flags = args.opt_i32("flags")?;
    let looping = args.opt_bool("looping")?;
    let activity = args.opt_i32_range("activity", 0, 1_000_000)?;
    let activity_weight = args.opt_i32_range("activity_weight", 0, 1_000_000)?;
    if label.is_none()
        && fps.is_none()
        && flags.is_none()
        && looping.is_none()
        && activity.is_none()
        && activity_weight.is_none()
    {
        return Err(ToolError::InvalidParams(
            "no sequence fields provided".to_string(),
        ));
    }
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let sequence = model.sequences.get(index).ok_or_else(|| {
            ebranch(format!(
                "sequence index {index} is out of range (model has {} sequences)",
                model.sequences.len()
            ))
        })?;
        let mut props = SequenceProps::from_sequence(sequence);
        if let Some(label) = label {
            let trimmed = label.trim().to_string();
            if trimmed.is_empty() {
                return Err(ebranch("sequence label must not be empty"));
            }
            if trimmed.len() > 32 {
                return Err(ebranch("sequence label must be at most 32 bytes"));
            }
            props.label = trimmed;
        }
        if let Some(fps) = fps {
            props.fps = fps;
        }
        if let Some(flags) = flags {
            props.flags = flags;
        }
        if let Some(looping) = looping {
            props.looping = looping;
        } else if flags.is_some() {
            props.looping = (props.flags & STUDIO_LOOPING) != 0;
        }
        if let Some(activity) = activity {
            props.activity = activity;
        }
        if let Some(weight) = activity_weight {
            props.activity_weight = weight;
        }
        ModelCommand::change_sequence_props(model, index, props)
            .ok_or_else(|| ebranch("failed to build sequence command"))?
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn validate_event_fields(
    frame: Option<i32>,
    event_id: Option<i32>,
    options: Option<&str>,
    num_frames: i32,
) -> Result<(), ToolError> {
    if let Some(frame) = frame
        && (frame < 0 || frame > num_frames.max(0))
    {
        return Err(ebranch(format!(
            "event frame must be between 0 and {num_frames}, got {frame}"
        )));
    }
    if let Some(event_id) = event_id
        && !(-1_000_000..=1_000_000).contains(&event_id)
    {
        return Err(ebranch(format!(
            "event_id must be between -1000000 and 1000000, got {event_id}"
        )));
    }
    if let Some(options) = options
        && options.len() > STUDIO_MAX_EVENT_OPTIONS_LENGTH
    {
        return Err(ebranch(format!(
            "options must be at most {STUDIO_MAX_EVENT_OPTIONS_LENGTH} bytes"
        )));
    }
    Ok(())
}

fn edit_event(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &[
            "asset_id", "sequence", "action", "index", "frame", "event_id", "type", "options",
        ],
    )?;
    let id = args.asset_id(app)?;
    let sequence_index = args.req_usize("sequence")?;
    let action = args.req_string("action")?.to_ascii_lowercase();
    let index = args.opt_usize("index")?;
    let frame = args.opt_i32_range("frame", i32::MIN, i32::MAX)?;
    let event_id = args.opt_i32("event_id")?;
    let event_type = args.opt_i32("type")?;
    let options = args.opt_string("options")?;
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let sequence = model.sequences.get(sequence_index).ok_or_else(|| {
            ebranch(format!(
                "sequence index {sequence_index} is out of range (model has {} sequences)",
                model.sequences.len()
            ))
        })?;
        validate_event_fields(frame, event_id, options.as_deref(), sequence.num_frames)?;
        match action.as_str() {
            "add" => {
                let insert_at = index.unwrap_or(sequence.events.len());
                if insert_at > sequence.events.len() {
                    return Err(ebranch(format!(
                        "event index {insert_at} is out of range (sequence has {} events)",
                        sequence.events.len()
                    )));
                }
                let value = StudioSequenceEvent {
                    frame: frame.unwrap_or(0),
                    event_id: event_id.unwrap_or(0),
                    type_: event_type.unwrap_or(0),
                    options: options.unwrap_or_default(),
                };
                ModelCommand::add_event(model, sequence_index, insert_at, value)
                    .ok_or_else(|| ebranch("failed to build add_event command"))?
            }
            "update" => {
                let event_index = index.ok_or_else(|| {
                    ToolError::InvalidParams("`index` is required for action update".to_string())
                })?;
                let mut event = sequence.events.get(event_index).cloned().ok_or_else(|| {
                    ebranch(format!(
                        "event index {event_index} is out of range (sequence has {} events)",
                        sequence.events.len()
                    ))
                })?;
                if let Some(frame) = frame {
                    event.frame = frame;
                }
                if let Some(event_id) = event_id {
                    event.event_id = event_id;
                }
                if let Some(event_type) = event_type {
                    event.type_ = event_type;
                }
                if let Some(options) = options {
                    event.options = options;
                }
                ModelCommand::change_event(model, sequence_index, event_index, event)
                    .ok_or_else(|| ebranch("failed to build change_event command"))?
            }
            "remove" => {
                let event_index = index.ok_or_else(|| {
                    ToolError::InvalidParams("`index` is required for action remove".to_string())
                })?;
                ModelCommand::remove_event(model, sequence_index, event_index).ok_or_else(|| {
                    ebranch(format!(
                        "event index {event_index} is out of range (sequence has {} events)",
                        sequence.events.len()
                    ))
                })?
            }
            other => {
                return Err(ToolError::InvalidParams(format!(
                    "unknown action '{other}'; expected add, update or remove"
                )));
            }
        }
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn parse_vectors(raw: Option<Value>) -> Result<Option<[Vec3; 3]>, ToolError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let array = raw.as_array().ok_or_else(|| {
        ToolError::InvalidParams("argument `vectors` must be an array of 3 vectors".to_string())
    })?;
    if array.len() != 3 {
        return Err(ToolError::InvalidParams(
            "argument `vectors` must be an array of 3 vectors".to_string(),
        ));
    }
    let mut out = [Vec3::ZERO; 3];
    for (index, item) in array.iter().enumerate() {
        let vec = parse_vec3_value(item, &format!("vectors[{index}]"))?;
        if vec.x.abs() > 16384.0 || vec.y.abs() > 16384.0 || vec.z.abs() > 16384.0 {
            return Err(ebranch(format!(
                "vectors[{index}] components must be between -16384 and 16384"
            )));
        }
        out[index] = vec;
    }
    Ok(Some(out))
}

fn edit_attachment(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &[
            "asset_id", "action", "index", "name", "bone", "origin", "vectors",
        ],
    )?;
    let id = args.asset_id(app)?;
    let action = args.req_string("action")?.to_ascii_lowercase();
    let index = args.opt_usize("index")?;
    let name = args.opt_string("name")?;
    let bone = args.opt_i32_range("bone", 0, i32::MAX)?;
    let origin = args.opt_vec3_range("origin", -16384.0, 16384.0)?;
    let vectors = parse_vectors(args.opt_value("vectors"))?;
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let check_bone = |value: i32| -> Result<BoneId, ToolError> {
            let index = usize::try_from(value)
                .map_err(|_| ebranch("bone index is out of range".to_string()))?;
            if index >= model.bones.len() {
                return Err(ebranch(format!(
                    "bone index {index} is out of range (model has {} bones)",
                    model.bones.len()
                )));
            }
            Ok(BoneId(index))
        };
        match action.as_str() {
            "add" => {
                let insert_at = index.unwrap_or(model.attachments.len());
                if insert_at > model.attachments.len() {
                    return Err(ebranch(format!(
                        "attachment index {insert_at} is out of range (model has {} attachments)",
                        model.attachments.len()
                    )));
                }
                let name = match name {
                    Some(name) => name.trim().to_string(),
                    None => format!("attachment{insert_at}"),
                };
                validate::validate_attachment_name(model, insert_at, &name).map_err(ebranch)?;
                let bone = if let Some(bone) = bone {
                    check_bone(bone)?
                } else if model.bones.is_empty() {
                    return Err(ebranch("cannot add attachment to a model without bones"));
                } else {
                    BoneId(0)
                };
                let value = StudioAttachment {
                    name,
                    type_: 0,
                    bone,
                    origin: origin.unwrap_or(Vec3::ZERO),
                    vectors: vectors.unwrap_or([Vec3::X, Vec3::Y, Vec3::Z]),
                };
                ModelCommand::add_attachment(model, insert_at, value)
                    .ok_or_else(|| ebranch("failed to build add_attachment command"))?
            }
            "update" => {
                let attachment_index = index.ok_or_else(|| {
                    ToolError::InvalidParams("`index` is required for action update".to_string())
                })?;
                let mut attachment =
                    model.attachments.get(attachment_index).cloned().ok_or_else(|| {
                        ebranch(format!(
                            "attachment index {attachment_index} is out of range (model has {} attachments)",
                            model.attachments.len()
                        ))
                    })?;
                if let Some(name) = name {
                    let trimmed = name.trim().to_string();
                    validate::validate_attachment_name(model, attachment_index, &trimmed)
                        .map_err(ebranch)?;
                    attachment.name = trimmed;
                }
                if let Some(bone) = bone {
                    attachment.bone = check_bone(bone)?;
                }
                if let Some(origin) = origin {
                    attachment.origin = origin;
                }
                if let Some(vectors) = vectors {
                    attachment.vectors = vectors;
                }
                ModelCommand::change_attachment(model, attachment_index, attachment)
                    .ok_or_else(|| ebranch("failed to build change_attachment command"))?
            }
            "remove" => {
                let attachment_index = index.ok_or_else(|| {
                    ToolError::InvalidParams("`index` is required for action remove".to_string())
                })?;
                ModelCommand::remove_attachment(model, attachment_index).ok_or_else(|| {
                    ebranch(format!(
                        "attachment index {attachment_index} is out of range (model has {} attachments)",
                        model.attachments.len()
                    ))
                })?
            }
            other => {
                return Err(ToolError::InvalidParams(format!(
                    "unknown action '{other}'; expected add, update or remove"
                )));
            }
        }
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn edit_hitbox(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &["asset_id", "action", "index", "bone", "group", "min", "max"],
    )?;
    let id = args.asset_id(app)?;
    let action = args.req_string("action")?.to_ascii_lowercase();
    let index = args.opt_usize("index")?;
    let bone = args.opt_i32_range("bone", 0, i32::MAX)?;
    let group = args.opt_i32_range("group", 0, 1024)?;
    let min = args.opt_vec3_range("min", -16384.0, 16384.0)?;
    let max = args.opt_vec3_range("max", -16384.0, 16384.0)?;
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let check_bone = |value: i32| -> Result<BoneId, ToolError> {
            let index = usize::try_from(value)
                .map_err(|_| ebranch("bone index is out of range".to_string()))?;
            if index >= model.bones.len() {
                return Err(ebranch(format!(
                    "bone index {index} is out of range (model has {} bones)",
                    model.bones.len()
                )));
            }
            Ok(BoneId(index))
        };
        match action.as_str() {
            "add" => {
                let insert_at = index.unwrap_or(model.hitboxes.len());
                if insert_at > model.hitboxes.len() {
                    return Err(ebranch(format!(
                        "hitbox index {insert_at} is out of range (model has {} hitboxes)",
                        model.hitboxes.len()
                    )));
                }
                let bone = if let Some(bone) = bone {
                    check_bone(bone)?
                } else if model.bones.is_empty() {
                    return Err(ebranch("cannot add hitbox to a model without bones"));
                } else {
                    BoneId(0)
                };
                let min = min.unwrap_or(Vec3::splat(-1.0));
                let max = max.unwrap_or(Vec3::splat(1.0));
                if min.x > max.x || min.y > max.y || min.z > max.z {
                    return Err(ebranch("hitbox min must not exceed max"));
                }
                let value = StudioHitbox {
                    bone,
                    group: group.unwrap_or(0),
                    min,
                    max,
                };
                ModelCommand::add_hitbox(model, insert_at, value)
            }
            "update" => {
                let hitbox_index = index.ok_or_else(|| {
                    ToolError::InvalidParams("`index` is required for action update".to_string())
                })?;
                let mut hitbox = model.hitboxes.get(hitbox_index).cloned().ok_or_else(|| {
                    ebranch(format!(
                        "hitbox index {hitbox_index} is out of range (model has {} hitboxes)",
                        model.hitboxes.len()
                    ))
                })?;
                if let Some(bone) = bone {
                    hitbox.bone = check_bone(bone)?;
                }
                if let Some(group) = group {
                    hitbox.group = group;
                }
                let new_min = min.unwrap_or(hitbox.min);
                let new_max = max.unwrap_or(hitbox.max);
                if new_min.x > new_max.x || new_min.y > new_max.y || new_min.z > new_max.z {
                    return Err(ebranch("hitbox min must not exceed max"));
                }
                hitbox.min = new_min;
                hitbox.max = new_max;
                ModelCommand::change_hitbox(model, hitbox_index, hitbox)
                    .ok_or_else(|| ebranch("failed to build change_hitbox command"))?
            }
            "remove" => {
                let hitbox_index = index.ok_or_else(|| {
                    ToolError::InvalidParams("`index` is required for action remove".to_string())
                })?;
                ModelCommand::remove_hitbox(model, hitbox_index).ok_or_else(|| {
                    ebranch(format!(
                        "hitbox index {hitbox_index} is out of range (model has {} hitboxes)",
                        model.hitboxes.len()
                    ))
                })?
            }
            other => {
                return Err(ToolError::InvalidParams(format!(
                    "unknown action '{other}'; expected add, update or remove"
                )));
            }
        }
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn controller_bone_axis(model: &EditableStudioModel, index: usize) -> Option<(usize, usize)> {
    let id = BoneControllerId(index);
    model
        .bones
        .iter()
        .enumerate()
        .find_map(|(bone_index, bone)| {
            bone.axes.iter().enumerate().find_map(|(axis_index, axis)| {
                (axis.controller == Some(id)).then_some((bone_index, axis_index))
            })
        })
}

fn edit_controller(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &[
            "asset_id",
            "index",
            "type",
            "start",
            "end",
            "rest",
            "index_value",
            "bone",
            "axis",
        ],
    )?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let controller_type = args.opt_i32("type")?;
    let start = args.opt_f32_range("start", -10000.0, 10000.0)?;
    let end = args.opt_f32_range("end", -10000.0, 10000.0)?;
    let rest = args.opt_i32_range("rest", -100_000, 100_000)?;
    let index_value = args.opt_i32_range("index_value", -100_000, 100_000)?;
    let bone_raw = args.opt_value("bone");
    let axis = args.opt_i32_range("axis", 0, 5)?;
    if controller_type.is_none()
        && start.is_none()
        && end.is_none()
        && rest.is_none()
        && index_value.is_none()
        && bone_raw.is_none()
        && axis.is_none()
    {
        return Err(ToolError::InvalidParams(
            "no controller fields provided".to_string(),
        ));
    }
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let current = *model.bone_controllers.get(index).ok_or_else(|| {
            ebranch(format!(
                "controller index {index} is out of range (model has {} controllers)",
                model.bone_controllers.len()
            ))
        })?;
        let mut controller = current;
        if let Some(value) = controller_type {
            controller.type_ = value;
        }
        if let Some(value) = start {
            controller.start = value;
        }
        if let Some(value) = end {
            controller.end = value;
        }
        if let Some(value) = rest {
            controller.rest = value;
        }
        if let Some(value) = index_value {
            controller.index = value;
        }
        let bone_patch = match bone_raw {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::Number(number)) => {
                let value = number.as_i64().ok_or_else(|| {
                    ToolError::InvalidParams(
                        "argument `bone` must be an integer or null".to_string(),
                    )
                })?;
                if value < 0 {
                    Some(None)
                } else {
                    let bone_index = usize::try_from(value)
                        .map_err(|_| ebranch("bone index is out of range".to_string()))?;
                    if bone_index >= model.bones.len() {
                        return Err(ebranch(format!(
                            "bone index {bone_index} is out of range (model has {} bones)",
                            model.bones.len()
                        )));
                    }
                    Some(Some(bone_index))
                }
            }
            Some(_) => {
                return Err(ToolError::InvalidParams(
                    "argument `bone` must be an integer or null".to_string(),
                ));
            }
        };
        let current_axis = controller_bone_axis(model, index);
        let new_axis = match (bone_patch, axis) {
            (Some(None), Some(_)) => {
                return Err(ebranch(
                    "cannot set an axis while detaching the controller from its bone",
                ));
            }
            (Some(None), None) => None,
            (Some(Some(bone)), axis) => {
                let axis = axis
                    .map(|value| value as usize)
                    .unwrap_or_else(|| current_axis.map(|(_, axis)| axis).unwrap_or(0));
                Some((bone, axis))
            }
            (None, Some(axis)) => {
                let bone = current_axis.map(|(bone, _)| bone).unwrap_or(0);
                if model.bones.is_empty() {
                    return Err(ebranch("cannot attach controller to a model without bones"));
                }
                Some((bone, axis as usize))
            }
            (None, None) => current_axis,
        };
        ModelCommand::change_bone_controller(model, index, controller, new_axis)
            .ok_or_else(|| ebranch("failed to build change_bone_controller command"))?
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn edit_pose(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "index", "value"])?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let value = args
        .opt_f32("value")?
        .ok_or_else(|| ToolError::InvalidParams("missing required argument `value`".to_string()))?;
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        let pose = model.pose_parameters.get(index).ok_or_else(|| {
            ebranch(format!(
                "pose parameter index {index} is out of range (model has {} pose parameters)",
                model.pose_parameters.len()
            ))
        })?;
        let min = pose.start.min(pose.end);
        let max = pose.start.max(pose.end);
        if !value.is_finite() || value < min || value > max {
            return Err(ebranch(format!(
                "pose value must be between {min} and {max}, got {value}"
            )));
        }
        ModelCommand::set_pose_value(model, index, value)
            .ok_or_else(|| ebranch("failed to build pose command"))?
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn edit_texture(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &["asset_id", "index", "name", "flags", "flip_normals"],
    )?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let name = args.opt_string("name")?;
    let flags = args.opt_i32("flags")?;
    let flip_normals = args.opt_bool("flip_normals")?.unwrap_or(false);
    if name.is_none() && flags.is_none() && !flip_normals {
        return Err(ToolError::InvalidParams(
            "no texture fields provided; pass name, flags or flip_normals:true".to_string(),
        ));
    }
    {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        if index >= model.textures.len() {
            return Err(ebranch(format!(
                "texture index {index} is out of range (model has {} textures)",
                model.textures.len()
            )));
        }
        if let Some(name) = &name {
            let trimmed = name.trim().to_string();
            validate::validate_texture_name(model, index, &trimmed).map_err(ebranch)?;
        }
    }
    let mut labels = Vec::new();
    if let Some(name) = name {
        let trimmed = name.trim().to_string();
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::change_texture_name(model, index, trimmed)
                .ok_or_else(|| ebranch("failed to build texture name command"))?
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    if let Some(flags) = flags {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::change_texture_flags(model, index, flags)
                .ok_or_else(|| ebranch("failed to build texture flags command"))?
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    if flip_normals {
        let command = {
            let model = &app
                .asset(id)
                .ok_or_else(|| ebranch("unknown asset"))?
                .editable;
            ModelCommand::flip_normals(model)
        };
        apply_cmd(app, id, command, &mut labels)?;
    }
    edits_done(app, id, labels)
}

fn import_texture(
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "index", "path"])?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let raw_path = args.req_string("path")?;
    let path = ctx.roots.read_path(&raw_path).map_err(ebranch)?;
    if !path.is_file() {
        return Err(ebranch(format!("not a file: {}", path.display())));
    }
    let bytes = std::fs::read(&path)
        .map_err(|err| ebranch(format!("failed to read {}: {err}", path.display())))?;
    let image = RenderImage::from_bytes(&bytes).ok_or_else(|| {
        ebranch(format!(
            "unsupported or corrupt image (expected PNG, BMP, JPEG or WebP): {}",
            path.display()
        ))
    })?;
    let data: StudioTextureData = rgba_to_indexed(image.width, image.height, &image.pixels);
    let command = {
        let model = &app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .editable;
        if index >= model.textures.len() {
            return Err(ebranch(format!(
                "texture index {index} is out of range (model has {} textures)",
                model.textures.len()
            )));
        }
        ModelCommand::import_texture(model, index, data)
            .ok_or_else(|| ebranch("failed to build import_texture command"))?
    };
    let mut labels = Vec::new();
    apply_cmd(app, id, command, &mut labels)?;
    edits_done(app, id, labels)
}

fn undo_redo(
    app: &mut AppState,
    arguments: Option<&Value>,
    is_undo: bool,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id"])?;
    let id = args.asset_id(app)?;
    let label = if is_undo { app.undo(id) } else { app.redo(id) };
    let label = label.ok_or_else(|| {
        ebranch(if is_undo {
            "nothing to undo"
        } else {
            "nothing to redo"
        })
    })?;
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    Ok(done_json(json!({
        "asset_id": id.0,
        "label": label,
        "undo_depth": asset.undo.undo_depth(),
        "redo_depth": asset.undo.redo_depth(),
        "modified": asset.modified,
        "undo_label": asset.undo.undo_label(),
        "redo_label": asset.undo.redo_label(),
    })))
}

fn save(
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "path"])?;
    let id = args.asset_id(app)?;
    let path_arg = args.opt_string("path")?;
    let path = if let Some(raw) = path_arg {
        let path = ctx.roots.write_path(&raw).map_err(ebranch)?;
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "mdl" && ext != "dol" {
            return Err(ebranch(format!(
                "model save path must end with .mdl or .dol: {}",
                path.display()
            )));
        }
        app.save_asset_as(id, &path)
            .map_err(|err| ebranch(format!("save failed: {err}")))?;
        path
    } else {
        let current = app
            .asset(id)
            .ok_or_else(|| ebranch("unknown asset"))?
            .path
            .clone();
        let checked = ctx.roots.check_write_existing(&current).map_err(ebranch)?;
        app.save_asset(id)
            .map_err(|err| ebranch(format!("save failed: {err}")))?;
        checked
    };
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    Ok(done_json(json!({
        "asset_id": id.0,
        "path": path.display().to_string(),
        "saved": true,
        "modified": asset.modified,
    })))
}
