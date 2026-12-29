use hlam_app::{AppState, AssetDocument, AssetId};
use hlam_assets::validate;
use hlam_core::editable::EditableStudioModel;
use hlam_core::flags::{
    MAX_BONE_NAME_BYTES, MAX_MODEL_NAME_BYTES, STUDIO_MAX_EVENT_OPTIONS_LENGTH,
};
use hlam_core::ids::BoneControllerId;
use serde_json::{Map, Value, json};

use super::{
    Args, ToolContext, ToolDone, ToolError, counts_json, done_json, ebranch, overview_value,
    page_args, paginate, type_name, vec3_json,
};

pub(super) fn handle(
    name: &str,
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    match name {
        "model_open" => model_open(app, ctx, arguments),
        "model_list" => model_list(app, arguments),
        "model_close" => model_close(app, arguments),
        "model_overview" => model_overview(app, arguments),
        "model_section" => model_section(app, arguments),
        "model_validate" => model_validate(app, arguments),
        other => Err(ToolError::InvalidParams(format!("unknown tool `{other}`"))),
    }
}

fn compact_summary(asset: &AssetDocument) -> Value {
    let mut value = overview_value(asset);
    if let Some(map) = value.as_object_mut() {
        for key in [
            "sequences",
            "bodyparts",
            "textures",
            "attachments",
            "hitboxes",
        ] {
            map.remove(key);
        }
    }
    value
}

fn model_open(
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["path"])?;
    let raw = args.req_string("path")?;
    let path = ctx.roots.read_path(&raw).map_err(ebranch)?;
    if !path.is_file() {
        return Err(ebranch(format!("not a file: {}", path.display())));
    }
    let id = app
        .open_file(&path)
        .map_err(|err| ebranch(format!("failed to open {}: {err}", path.display())))?;
    let asset = app
        .asset(id)
        .ok_or_else(|| ebranch("opened asset disappeared"))?;
    Ok(done_json(json!({
        "asset_id": id.0,
        "name": asset.display_name(),
        "type": asset.type_display_name(),
        "path": asset.path.display().to_string(),
        "counts": counts_json(&asset.editable),
        "summary": compact_summary(asset),
    })))
}

fn model_list(app: &AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let _ = Args::new(arguments, &[])?;
    let active = app.active_id();
    let assets: Vec<Value> = app
        .assets()
        .iter()
        .map(|asset| {
            json!({
                "asset_id": asset.id.0,
                "path": asset.path.display().to_string(),
                "name": asset.display_name(),
                "modified": asset.modified,
                "active": active == Some(asset.id),
            })
        })
        .collect();
    Ok(done_json(json!({ "assets": assets })))
}

fn model_close(app: &mut AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "discard"])?;
    let id = args.asset_id(app)?;
    let discard = args.opt_bool("discard")?.unwrap_or(false);
    let modified = app.asset(id).is_some_and(|asset| asset.modified);
    if modified && !discard {
        return Err(ebranch(
            "asset has unsaved changes; save it with model_save or pass discard:true",
        ));
    }
    app.close_asset(id, discard)
        .map_err(|err| ebranch(err.to_string()))?;
    Ok(done_json(json!({
        "closed": true,
        "asset_id": id.0,
        "discarded": discard,
        "was_modified": modified,
    })))
}

fn model_overview(app: &AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id"])?;
    let id = args.asset_id(app)?;
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    Ok(done_json(overview_value(asset)))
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

fn section_items(
    asset: &AssetDocument,
    section: &str,
    sequence: Option<usize>,
) -> Result<Vec<Value>, ToolError> {
    let model = &asset.editable;
    let items = match section {
        "metadata" => {
            let mut meta = overview_value(asset);
            if let Some(map) = meta.as_object_mut() {
                for key in [
                    "sequences",
                    "bodyparts",
                    "textures",
                    "attachments",
                    "hitboxes",
                ] {
                    map.remove(key);
                }
            }
            vec![meta]
        }
        "bones" => model
            .bones
            .iter()
            .enumerate()
            .map(|(index, bone)| {
                let axes: Vec<Value> = bone
                    .axes
                    .iter()
                    .enumerate()
                    .map(|(axis_index, axis)| {
                        json!({
                            "axis": axis_index,
                            "value": axis.value,
                            "scale": axis.scale,
                            "controller": axis.controller.map(|id| id.0),
                        })
                    })
                    .collect();
                json!({
                    "index": index,
                    "name": bone.name,
                    "parent": bone.parent.map(|id| id.0),
                    "flags": bone.flags,
                    "axes": axes,
                })
            })
            .collect(),
        "sequences" => model
            .sequences
            .iter()
            .enumerate()
            .map(|(index, seq)| {
                json!({
                    "index": index,
                    "label": seq.label,
                    "fps": seq.fps,
                    "flags": seq.flags,
                    "looping": (seq.flags & hlam_core::flags::STUDIO_LOOPING) != 0,
                    "activity": seq.activity,
                    "activity_weight": seq.activity_weight,
                    "num_frames": seq.num_frames,
                    "events": seq.events.len(),
                    "linear_movement": vec3_json(seq.linear_movement),
                    "bb_min": vec3_json(seq.bb_min),
                    "bb_max": vec3_json(seq.bb_max),
                })
            })
            .collect(),
        "events" => {
            let sequence_index = match sequence {
                Some(index) => index,
                None => usize::try_from(asset.entity.sequence).map_err(|_| {
                    ebranch("no sequence selected; pass `sequence` (0-based index)")
                })?,
            };
            let seq = model.sequences.get(sequence_index).ok_or_else(|| {
                ebranch(format!(
                    "sequence index {sequence_index} is out of range (model has {} sequences)",
                    model.sequences.len()
                ))
            })?;
            seq.events
                .iter()
                .enumerate()
                .map(|(index, event)| {
                    json!({
                        "index": index,
                        "frame": event.frame,
                        "event_id": event.event_id,
                        "type": event.type_,
                        "options": event.options,
                    })
                })
                .collect()
        }
        "bodyparts" => model
            .bodyparts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let models: Vec<Value> = part
                    .models
                    .iter()
                    .enumerate()
                    .map(|(model_index, submodel)| {
                        let triangles: usize = submodel
                            .meshes
                            .iter()
                            .map(|mesh| mesh.num_triangles.max(0) as usize)
                            .sum();
                        json!({
                            "index": model_index,
                            "name": submodel.name,
                            "type": submodel.type_,
                            "vertices": submodel.vertices.len(),
                            "meshes": submodel.meshes.len(),
                            "triangles": triangles,
                        })
                    })
                    .collect();
                json!({
                    "index": index,
                    "name": part.name,
                    "base": part.base,
                    "models": models,
                })
            })
            .collect(),
        "textures" => model
            .textures
            .iter()
            .enumerate()
            .map(|(index, texture)| {
                json!({
                    "index": index,
                    "name": texture.name,
                    "width": texture.data.width,
                    "height": texture.data.height,
                    "pixels": texture.data.pixels.len(),
                    "flags": texture.flags,
                })
            })
            .collect(),
        "attachments" => model
            .attachments
            .iter()
            .enumerate()
            .map(|(index, attachment)| {
                json!({
                    "index": index,
                    "name": attachment.name,
                    "type": attachment.type_,
                    "bone": attachment.bone.index(),
                    "origin": vec3_json(attachment.origin),
                    "vectors": attachment.vectors.iter().map(|v| vec3_json(*v)).collect::<Vec<_>>(),
                })
            })
            .collect(),
        "hitboxes" => model
            .hitboxes
            .iter()
            .enumerate()
            .map(|(index, hitbox)| {
                json!({
                    "index": index,
                    "bone": hitbox.bone.index(),
                    "group": hitbox.group,
                    "min": vec3_json(hitbox.min),
                    "max": vec3_json(hitbox.max),
                })
            })
            .collect(),
        "controllers" => model
            .bone_controllers
            .iter()
            .enumerate()
            .map(|(index, controller)| {
                let bone_axis = controller_bone_axis(model, index);
                json!({
                    "index": index,
                    "type": controller.type_,
                    "start": controller.start,
                    "end": controller.end,
                    "rest": controller.rest,
                    "index_value": controller.index,
                    "bone": bone_axis.map(|(bone, _)| bone),
                    "axis": bone_axis.map(|(_, axis)| axis),
                })
            })
            .collect(),
        "pose_parameters" => model
            .pose_parameters
            .iter()
            .enumerate()
            .map(|(index, pose)| {
                json!({
                    "index": index,
                    "name": pose.name,
                    "flags": pose.flags,
                    "start": pose.start,
                    "end": pose.end,
                    "loop": pose.loop_,
                    "value": pose.value,
                })
            })
            .collect(),
        other => {
            return Err(ToolError::InvalidParams(format!(
                "unknown section '{other}'; expected metadata, bones, sequences, events, bodyparts, textures, attachments, hitboxes, controllers or pose_parameters"
            )));
        }
    };
    Ok(items)
}

fn model_section(app: &AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &["asset_id", "section", "sequence", "offset", "limit"],
    )?;
    let id = args.asset_id(app)?;
    let section = args.req_string("section")?;
    let sequence = args.opt_usize("sequence")?;
    let (offset, limit) = page_args(&mut args)?;
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    let items = section_items(asset, &section, sequence)?;
    let mut value = paginate(&section, items, offset, limit);
    if let Some(map) = value.as_object_mut() {
        map.insert("asset_id".to_string(), json!(id.0));
    }
    Ok(done_json(value))
}

pub(crate) fn validation_report(asset: &AssetDocument) -> Value {
    let model = &asset.editable;
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    for (index, bone) in model.bones.iter().enumerate() {
        if let Err(reason) = validate::validate_bone_name(model, index, &bone.name) {
            errors.push(format!("bone {index}: {reason}"));
        }
        if bone.name.len() > MAX_BONE_NAME_BYTES {
            errors.push(format!(
                "bone {index}: name exceeds {MAX_BONE_NAME_BYTES} bytes"
            ));
        }
        if let Some(parent) = bone.parent {
            if parent.index() >= model.bones.len() {
                errors.push(format!(
                    "bone {index}: parent {} is out of range",
                    parent.index()
                ));
            } else if parent.index() == index {
                errors.push(format!("bone {index}: cannot be its own parent"));
            } else {
                let mut cursor = Some(parent);
                let mut steps = 0usize;
                while let Some(current) = cursor {
                    if current.index() == index {
                        errors.push(format!("bone {index}: parent chain forms a cycle"));
                        break;
                    }
                    steps += 1;
                    if steps > model.bones.len() {
                        errors.push(format!("bone {index}: parent chain is too long"));
                        break;
                    }
                    cursor = model
                        .bones
                        .get(current.index())
                        .and_then(|bone| bone.parent);
                }
            }
        }
    }
    for (index, attachment) in model.attachments.iter().enumerate() {
        if let Err(reason) = validate::validate_attachment_name(model, index, &attachment.name) {
            errors.push(format!("attachment {index}: {reason}"));
        }
        if attachment.bone.index() >= model.bones.len() {
            errors.push(format!(
                "attachment {index}: bone {} is out of range",
                attachment.bone.index()
            ));
        }
    }
    for (index, texture) in model.textures.iter().enumerate() {
        if let Err(reason) = validate::validate_texture_name(model, index, &texture.name) {
            errors.push(format!("texture {index}: {reason}"));
        }
        if texture.data.width <= 0 || texture.data.height <= 0 {
            errors.push(format!(
                "texture {index}: invalid dimensions {}x{}",
                texture.data.width, texture.data.height
            ));
        } else {
            let expected = texture.data.width as usize * texture.data.height as usize;
            if texture.data.pixels.len() != expected {
                errors.push(format!(
                    "texture {index}: pixel count {} does not match {}x{}",
                    texture.data.pixels.len(),
                    texture.data.width,
                    texture.data.height
                ));
            }
        }
    }
    for (part_index, part) in model.bodyparts.iter().enumerate() {
        for (model_index, submodel) in part.models.iter().enumerate() {
            if let Err(reason) =
                validate::validate_model_name(model, part_index, model_index, &submodel.name)
            {
                errors.push(format!(
                    "bodypart {part_index} model {model_index}: {reason}"
                ));
            }
            if submodel.name.len() > MAX_MODEL_NAME_BYTES {
                errors.push(format!(
                    "bodypart {part_index} model {model_index}: name exceeds {MAX_MODEL_NAME_BYTES} bytes"
                ));
            }
        }
    }
    for (index, hitbox) in model.hitboxes.iter().enumerate() {
        if hitbox.bone.index() >= model.bones.len() {
            errors.push(format!(
                "hitbox {index}: bone {} is out of range",
                hitbox.bone.index()
            ));
        }
        if hitbox.min.x > hitbox.max.x || hitbox.min.y > hitbox.max.y || hitbox.min.z > hitbox.max.z
        {
            warnings.push(format!("hitbox {index}: min exceeds max"));
        }
    }
    for index in 0..model.bone_controllers.len() {
        if let Some((bone, axis)) = controller_bone_axis(model, index)
            && (bone >= model.bones.len() || axis >= 6)
        {
            errors.push(format!("controller {index}: invalid bone/axis attachment"));
        }
    }
    for (index, sequence) in model.sequences.iter().enumerate() {
        if sequence.label.is_empty() {
            errors.push(format!("sequence {index}: label is empty"));
        }
        if sequence.label.len() > 32 {
            errors.push(format!("sequence {index}: label exceeds 32 bytes"));
        }
        if !sequence.fps.is_finite() || sequence.fps <= 0.0 {
            errors.push(format!("sequence {index}: fps must be positive and finite"));
        }
        if sequence.num_frames < 0 {
            errors.push(format!("sequence {index}: negative frame count"));
        }
        for (event_index, event) in sequence.events.iter().enumerate() {
            if event.frame < 0 || event.frame > sequence.num_frames.max(0) {
                errors.push(format!(
                    "sequence {index} event {event_index}: frame {} is outside 0..={}",
                    event.frame, sequence.num_frames
                ));
            }
            if event.options.len() > STUDIO_MAX_EVENT_OPTIONS_LENGTH {
                errors.push(format!(
                    "sequence {index} event {event_index}: options exceed {STUDIO_MAX_EVENT_OPTIONS_LENGTH} bytes"
                ));
            }
        }
    }
    if model.bounding_min.x > model.bounding_max.x
        || model.bounding_min.y > model.bounding_max.y
        || model.bounding_min.z > model.bounding_max.z
    {
        warnings.push("bounding box min exceeds max".to_string());
    }
    if model.clipping_min.x > model.clipping_max.x
        || model.clipping_min.y > model.clipping_max.y
        || model.clipping_min.z > model.clipping_max.z
    {
        warnings.push("clipping box min exceeds max".to_string());
    }

    let mut roundtrip = Map::new();
    match hlam_core::convert_from_editable(&asset.path, &asset.editable) {
        Ok(bytes) => {
            let byte_len = bytes.len();
            match hlam_core::parse_model_bytes(bytes) {
                Ok(parsed) => match hlam_core::convert_to_editable(&parsed) {
                    Ok(roundtripped) => {
                        roundtrip.insert("ok".to_string(), json!(true));
                        roundtrip.insert("bytes".to_string(), json!(byte_len));
                        if roundtripped.bones.len() != model.bones.len()
                            || roundtripped.sequences.len() != model.sequences.len()
                            || roundtripped.textures.len() != model.textures.len()
                        {
                            errors.push(
                                "roundtrip changed bone, sequence or texture counts".to_string(),
                            );
                        }
                    }
                    Err(err) => {
                        roundtrip.insert("ok".to_string(), json!(false));
                        errors.push(format!("roundtrip editable conversion failed: {err}"));
                    }
                },
                Err(err) => {
                    roundtrip.insert("ok".to_string(), json!(false));
                    errors.push(format!("roundtrip parse failed: {err}"));
                }
            }
        }
        Err(err) => {
            roundtrip.insert("ok".to_string(), json!(false));
            errors.push(format!("roundtrip serialization failed: {err}"));
        }
    }

    json!({
        "asset_id": asset.id.0,
        "name": asset.display_name(),
        "type": type_name(model),
        "valid": errors.is_empty(),
        "errors": errors,
        "warnings": warnings,
        "roundtrip": roundtrip,
        "counts": counts_json(model),
    })
}

fn model_validate(app: &AppState, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id"])?;
    let id = args.asset_id(app)?;
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    let report = validation_report(asset);
    Ok(done_json(report))
}

#[allow(dead_code)]
fn _unused(_: AssetId) {}
