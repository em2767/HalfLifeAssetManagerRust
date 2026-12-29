//! MCP tool catalogue, argument validation and dispatch shared by the CLI and GUI bridge.

mod edit;
mod export;
mod read;
mod render;
mod schema;

use std::collections::HashMap;

use hlam_app::render_views::RenderEngine;
use hlam_app::{AppState, AssetDocument, AssetId};
use hlam_core::editable::EditableStudioModel;
use hlam_render::RenderImage;
use hlam_render::glam::Vec3;
use serde_json::{Map, Value, json};

use crate::paths::RootPolicy;

pub use schema::tool_definitions;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    InvalidParams(String),
    Execution(String),
}

impl ToolError {
    pub fn message(&self) -> &str {
        match self {
            Self::InvalidParams(message) | Self::Execution(message) => message,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::InvalidParams(_) => "invalid_params",
            Self::Execution(_) => "execution",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolContent {
    Text(String),
    Image { data: String, mime_type: String },
}

impl ToolContent {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Text(text) => json!({ "type": "text", "text": text }),
            Self::Image { data, mime_type } => {
                json!({ "type": "image", "data": data, "mimeType": mime_type })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolDone {
    pub content: Vec<ToolContent>,
    pub structured: Value,
}

#[derive(Default)]
pub struct ToolContext {
    pub roots: RootPolicy,
    /// Preview overrides set with `view_set`, keyed by asset index.
    views: HashMap<usize, Map<String, Value>>,
    /// Cached headless GPU renderer reused across render calls in one session.
    renderer: RenderEngine,
}

impl ToolContext {
    pub fn new(roots: RootPolicy) -> Self {
        Self {
            roots,
            views: HashMap::new(),
            renderer: RenderEngine::new(),
        }
    }

    pub fn render_asset_view(
        &mut self,
        asset: &AssetDocument,
        texture_index: usize,
        transparent: Option<bool>,
        width: u32,
        height: u32,
    ) -> Result<RenderImage, String> {
        self.renderer
            .render_asset_view_with_polygons(asset, texture_index, transparent, width, height)
            .map(|(image, _)| image)
    }

    pub(crate) fn render_asset_view_with_polygons(
        &mut self,
        asset: &AssetDocument,
        texture_index: usize,
        transparent: Option<bool>,
        width: u32,
        height: u32,
    ) -> Result<(RenderImage, u32), String> {
        self.renderer.render_asset_view_with_polygons(
            asset,
            texture_index,
            transparent,
            width,
            height,
        )
    }

    pub(crate) fn view_for(&self, id: AssetId) -> Option<&Map<String, Value>> {
        self.views.get(&id.0)
    }

    pub(crate) fn set_view(&mut self, id: AssetId, view: Map<String, Value>) {
        if view.is_empty() {
            self.views.remove(&id.0);
        } else {
            self.views.insert(id.0, view);
        }
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
}

pub(crate) fn done_json(value: Value) -> ToolDone {
    ToolDone {
        content: vec![ToolContent::Text(pretty(&value))],
        structured: value,
    }
}

pub fn encode_base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub(crate) fn done_render(data: String, mime_type: String, metadata: Value) -> ToolDone {
    ToolDone {
        content: vec![
            ToolContent::Image { data, mime_type },
            ToolContent::Text(pretty(&metadata)),
        ],
        structured: metadata,
    }
}

pub fn done_to_mcp_result(done: &ToolDone) -> Value {
    let content: Vec<Value> = done.content.iter().map(ToolContent::to_json).collect();
    json!({
        "content": content,
        "structuredContent": done.structured,
        "isError": false
    })
}

pub fn error_to_mcp_result(error: &ToolError) -> Value {
    json!({
        "content": [{ "type": "text", "text": error.message() }],
        "isError": true
    })
}

/// Executes one MCP tool against an `AppState`. Returns `InvalidParams` for unknown tools,
/// unknown argument keys, missing arguments and wrong types; domain failures are `Execution`
/// errors. No partial state is left behind by validation failures.
pub fn call_tool(
    app: &mut AppState,
    ctx: &mut ToolContext,
    name: &str,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    if let Some(rest) = name.strip_prefix("model_") {
        match rest {
            "open" | "list" | "close" | "overview" | "section" | "validate" => {
                return read::handle(name, app, ctx, arguments);
            }
            _ => return edit::handle(name, app, ctx, arguments),
        }
    }
    match name {
        "render_view" | "render_views" | "view_get" | "view_set" | "export_texture"
        | "export_uv_map" | "export_qc" => export::handle(name, app, ctx, arguments),
        "ui_inspect" | "ui_screenshot" => Err(ToolError::Execution(
            "ui tools require bridge mode: launch the GUI with `hlam --control <port>` and connect with `hlam-cli mcp --bridge <host:port> --control-token-file <path>`"
                .to_string(),
        )),
        other => Err(ToolError::InvalidParams(format!(
            "unknown tool `{other}`"
        ))),
    }
}

pub(crate) struct Args {
    map: Map<String, Value>,
}

impl Args {
    pub(crate) fn new(value: Option<&Value>, allowed: &[&str]) -> Result<Self, ToolError> {
        let map = match value {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return Err(ToolError::InvalidParams(
                    "arguments must be a JSON object".to_string(),
                ));
            }
        };
        if let Some(key) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(ToolError::InvalidParams(format!(
                "unknown argument `{key}`"
            )));
        }
        Ok(Self { map })
    }

    fn take(&mut self, key: &str) -> Option<Value> {
        self.map.remove(key)
    }

    pub(crate) fn opt_string(&mut self, key: &str) -> Result<Option<String>, ToolError> {
        match self.take(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(ToolError::InvalidParams(format!(
                "argument `{key}` must be a string"
            ))),
        }
    }

    pub(crate) fn req_string(&mut self, key: &str) -> Result<String, ToolError> {
        self.opt_string(key)?
            .ok_or_else(|| ToolError::InvalidParams(format!("missing required argument `{key}`")))
    }

    pub(crate) fn opt_bool(&mut self, key: &str) -> Result<Option<bool>, ToolError> {
        match self.take(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(value)),
            Some(_) => Err(ToolError::InvalidParams(format!(
                "argument `{key}` must be a boolean"
            ))),
        }
    }

    pub(crate) fn opt_f64(&mut self, key: &str) -> Result<Option<f64>, ToolError> {
        match self.take(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => number.as_f64().map(Some).ok_or_else(|| {
                ToolError::InvalidParams(format!("argument `{key}` must be a finite number"))
            }),
            Some(_) => Err(ToolError::InvalidParams(format!(
                "argument `{key}` must be a number"
            ))),
        }
    }

    pub(crate) fn opt_f32(&mut self, key: &str) -> Result<Option<f32>, ToolError> {
        match self.opt_f64(key)? {
            None => Ok(None),
            Some(value)
                if value.is_finite() && value >= f32::MIN as f64 && value <= f32::MAX as f64 =>
            {
                Ok(Some(value as f32))
            }
            Some(_) => Err(ToolError::InvalidParams(format!(
                "argument `{key}` must be a finite 32-bit number"
            ))),
        }
    }

    pub(crate) fn opt_i64(&mut self, key: &str) -> Result<Option<i64>, ToolError> {
        match self.take(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => {
                if let Some(value) = number.as_i64() {
                    Ok(Some(value))
                } else if let Some(value) = number.as_u64() {
                    i64::try_from(value).map(Some).map_err(|_| {
                        ToolError::InvalidParams(format!(
                            "argument `{key}` is out of the signed 64-bit range"
                        ))
                    })
                } else {
                    Err(ToolError::InvalidParams(format!(
                        "argument `{key}` must be an integer"
                    )))
                }
            }
            Some(_) => Err(ToolError::InvalidParams(format!(
                "argument `{key}` must be an integer"
            ))),
        }
    }

    pub(crate) fn opt_i32(&mut self, key: &str) -> Result<Option<i32>, ToolError> {
        match self.opt_i64(key)? {
            None => Ok(None),
            Some(value) => i32::try_from(value).map(Some).map_err(|_| {
                ToolError::InvalidParams(format!("argument `{key}` is out of the 32-bit range"))
            }),
        }
    }

    pub(crate) fn opt_usize(&mut self, key: &str) -> Result<Option<usize>, ToolError> {
        match self.opt_i64(key)? {
            None => Ok(None),
            Some(value) => usize::try_from(value).map(Some).map_err(|_| {
                ToolError::InvalidParams(format!("argument `{key}` must be a non-negative integer"))
            }),
        }
    }

    pub(crate) fn req_usize(&mut self, key: &str) -> Result<usize, ToolError> {
        self.opt_usize(key)?
            .ok_or_else(|| ToolError::InvalidParams(format!("missing required argument `{key}`")))
    }

    pub(crate) fn opt_i32_range(
        &mut self,
        key: &str,
        min: i32,
        max: i32,
    ) -> Result<Option<i32>, ToolError> {
        match self.opt_i32(key)? {
            None => Ok(None),
            Some(value) if value >= min && value <= max => Ok(Some(value)),
            Some(value) => Err(ToolError::Execution(format!(
                "`{key}` must be between {min} and {max}, got {value}"
            ))),
        }
    }

    pub(crate) fn opt_f32_range(
        &mut self,
        key: &str,
        min: f32,
        max: f32,
    ) -> Result<Option<f32>, ToolError> {
        match self.opt_f32(key)? {
            None => Ok(None),
            Some(value) if value >= min && value <= max => Ok(Some(value)),
            Some(value) => Err(ToolError::Execution(format!(
                "`{key}` must be between {min} and {max}, got {value}"
            ))),
        }
    }

    pub(crate) fn opt_vec3_range(
        &mut self,
        key: &str,
        min: f32,
        max: f32,
    ) -> Result<Option<Vec3>, ToolError> {
        match self.take(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => {
                let vec = parse_vec3_value(&value, key)?;
                for (axis, component) in ["x", "y", "z"].iter().zip([vec.x, vec.y, vec.z]) {
                    if !component.is_finite() || component < min || component > max {
                        return Err(ToolError::Execution(format!(
                            "`{key}.{axis}` must be between {min} and {max}, got {component}"
                        )));
                    }
                }
                Ok(Some(vec))
            }
        }
    }

    pub(crate) fn opt_value(&mut self, key: &str) -> Option<Value> {
        self.take(key)
    }

    pub(crate) fn take_raw(&mut self, keys: &[&str]) -> Map<String, Value> {
        let mut out = Map::new();
        for key in keys {
            if let Some(value) = self.take(key) {
                out.insert((*key).to_string(), value);
            }
        }
        out
    }

    pub(crate) fn asset_id(&mut self, app: &AppState) -> Result<AssetId, ToolError> {
        if let Some(id) = self.opt_usize("asset_id")? {
            let asset_id = AssetId(id);
            if app.asset(asset_id).is_none() {
                return Err(ToolError::Execution(format!(
                    "unknown asset_id {id} (use model_list to list open assets)"
                )));
            }
            Ok(asset_id)
        } else {
            app.active_id().ok_or_else(|| {
                ToolError::Execution(
                    "no active asset; open one with model_open or pass asset_id".to_string(),
                )
            })
        }
    }
}

pub(crate) fn parse_vec3_value(value: &Value, key: &str) -> Result<Vec3, ToolError> {
    let array = value.as_array().ok_or_else(|| {
        ToolError::InvalidParams(format!(
            "argument `{key}` must be an array of three numbers"
        ))
    })?;
    if array.len() != 3 {
        return Err(ToolError::InvalidParams(format!(
            "argument `{key}` must be an array of three numbers"
        )));
    }
    let mut out = [0f32; 3];
    for (index, item) in array.iter().enumerate() {
        let number = item.as_f64().ok_or_else(|| {
            ToolError::InvalidParams(format!("argument `{key}[{index}]` must be a number"))
        })?;
        if !number.is_finite() || number < f32::MIN as f64 || number > f32::MAX as f64 {
            return Err(ToolError::InvalidParams(format!(
                "argument `{key}[{index}]` must be a finite number"
            )));
        }
        out[index] = number as f32;
    }
    Ok(Vec3::new(out[0], out[1], out[2]))
}

pub(crate) fn vec3_json(value: Vec3) -> Value {
    json!([value.x, value.y, value.z])
}

pub(crate) fn counts_json(model: &EditableStudioModel) -> Value {
    let events: usize = model.sequences.iter().map(|seq| seq.events.len()).sum();
    let submodels: usize = model.bodyparts.iter().map(|part| part.models.len()).sum();
    json!({
        "bones": model.bones.len(),
        "sequences": model.sequences.len(),
        "events": events,
        "bodyparts": model.bodyparts.len(),
        "submodels": submodels,
        "textures": model.textures.len(),
        "attachments": model.attachments.len(),
        "hitboxes": model.hitboxes.len(),
        "controllers": model.bone_controllers.len(),
        "pose_parameters": model.pose_parameters.len(),
        "skins": model.skin_families.len(),
    })
}

pub(crate) fn type_name(model: &EditableStudioModel) -> &'static str {
    model.model_type.display_name().unwrap_or("Half-Life")
}

pub(crate) fn overview_value(asset: &AssetDocument) -> Value {
    let model = &asset.editable;
    let sequences: Vec<Value> = model
        .sequences
        .iter()
        .enumerate()
        .map(|(index, seq)| {
            json!({
                "index": index,
                "label": seq.label,
                "fps": seq.fps,
                "num_frames": seq.num_frames,
                "events": seq.events.len(),
                "activity": seq.activity,
                "looping": (seq.flags & hlam_core::flags::STUDIO_LOOPING) != 0,
            })
        })
        .collect();
    let bodyparts: Vec<Value> = model
        .bodyparts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            json!({
                "index": index,
                "name": part.name,
                "base": part.base,
                "models": part.models.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let textures: Vec<Value> = model
        .textures
        .iter()
        .enumerate()
        .map(|(index, texture)| {
            json!({
                "index": index,
                "name": texture.name,
                "width": texture.data.width,
                "height": texture.data.height,
                "flags": texture.flags,
            })
        })
        .collect();
    let attachments: Vec<Value> = model
        .attachments
        .iter()
        .enumerate()
        .map(|(index, attachment)| {
            json!({
                "index": index,
                "name": attachment.name,
                "bone": attachment.bone.index(),
                "origin": vec3_json(attachment.origin),
            })
        })
        .collect();
    let hitboxes: Vec<Value> = model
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
        .collect();
    json!({
        "asset_id": asset.id.0,
        "path": asset.path.display().to_string(),
        "name": asset.display_name(),
        "type": asset.type_display_name(),
        "model_type": type_name(model),
        "flags": model.flags,
        "eye_position": vec3_json(model.eye_position),
        "bounding_min": vec3_json(model.bounding_min),
        "bounding_max": vec3_json(model.bounding_max),
        "clipping_min": vec3_json(model.clipping_min),
        "clipping_max": vec3_json(model.clipping_max),
        "counts": counts_json(model),
        "sequences": sequences,
        "bodyparts": bodyparts,
        "textures": textures,
        "attachments": attachments,
        "hitboxes": hitboxes,
        "controllers": model.bone_controllers.len(),
        "pose_parameters": model.pose_parameters.len(),
        "undo": {
            "can_undo": asset.undo.can_undo(),
            "can_redo": asset.undo.can_redo(),
            "undo_label": asset.undo.undo_label(),
            "redo_label": asset.undo.redo_label(),
            "undo_depth": asset.undo.undo_depth(),
            "redo_depth": asset.undo.redo_depth(),
        },
        "modified": asset.modified,
    })
}

pub(crate) fn paginate(section: &str, items: Vec<Value>, offset: usize, limit: usize) -> Value {
    let total = items.len();
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    let page: Vec<Value> = items.into_iter().skip(start).take(end - start).collect();
    json!({
        "section": section,
        "offset": start,
        "limit": limit,
        "total": total,
        "returned": page.len(),
        "truncated": end < total,
        "items": page,
    })
}

pub(crate) fn page_args(args: &mut Args) -> Result<(usize, usize), ToolError> {
    let offset = args.opt_usize("offset")?.unwrap_or(0);
    let limit = args.opt_usize("limit")?.unwrap_or(25);
    if limit == 0 {
        return Err(ToolError::InvalidParams(
            "argument `limit` must be at least 1".to_string(),
        ));
    }
    if limit > 200 {
        return Err(ToolError::InvalidParams(
            "argument `limit` must be at most 200".to_string(),
        ));
    }
    Ok((offset, limit))
}

pub(crate) fn ebranch(message: impl Into<String>) -> ToolError {
    ToolError::Execution(message.into())
}

pub(crate) fn parse_render_mode(raw: &str) -> Result<hlam_render::RenderMode, ToolError> {
    let normalized: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "wireframe" => Ok(hlam_render::RenderMode::Wireframe),
        "flatshaded" => Ok(hlam_render::RenderMode::FlatShaded),
        "smoothshaded" => Ok(hlam_render::RenderMode::SmoothShaded),
        "textureshaded" | "textured" | "texture" => Ok(hlam_render::RenderMode::TextureShaded),
        other => Err(ToolError::Execution(format!(
            "unknown render_mode '{other}'; expected wireframe, flat_shaded, smooth_shaded or texture_shaded"
        ))),
    }
}

pub(crate) fn parse_image_format(raw: &str) -> Result<&'static str, ToolError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "png" => Ok("png"),
        "bmp" => Ok("bmp"),
        "jpg" | "jpeg" => Ok("jpg"),
        "webp" => Ok("webp"),
        other => Err(ToolError::Execution(format!(
            "unsupported image format '{other}'; expected png, bmp, jpg or webp"
        ))),
    }
}

pub(crate) fn format_mime(format: &str) -> &'static str {
    match format {
        "bmp" => "image/bmp",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    }
}
