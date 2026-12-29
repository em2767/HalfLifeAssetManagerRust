//! MCP JSON-RPC 2.0 server over stdio (newline-delimited messages).

use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

use hlam_app::AppState;
use serde_json::{Value, json};

use crate::args::McpArgs;
use crate::bridge::BridgeClient;
use crate::paths::RootPolicy;
use crate::tools::{
    ToolContent, ToolContext, ToolDone, ToolError, call_tool, done_to_mcp_result,
    error_to_mcp_result, tool_definitions,
};

pub const SERVER_NAME: &str = "hlam-cli";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2026-07-28", "2025-06-18", "2025-03-26", "2024-11-05"];
const PREFERRED_PROTOCOL_VERSION: &str = "2025-06-18";

#[derive(Clone, Debug, Default)]
pub struct Logger {
    path: Option<PathBuf>,
}

impl Logger {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path }
    }

    pub fn path(&self) -> Option<&std::path::Path> {
        self.path.as_deref()
    }

    pub fn log(&self, message: impl AsRef<str>) {
        if let Some(path) = &self.path {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(file, "{}", message.as_ref());
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(-32600, message)
    }

    pub fn method_not_found(message: impl Into<String>) -> Self {
        Self::new(-32601, message)
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, message)
    }

    pub fn parse_error(message: impl Into<String>) -> Self {
        Self::new(-32700, message)
    }
}

pub fn error_response(id: Value, error: &RpcError) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": error.code, "message": error.message }
    })
}

pub fn success_response(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

pub struct HeadlessSession {
    pub app: AppState,
    pub ctx: ToolContext,
}

enum Backend {
    Headless(Box<HeadlessSession>),
    Bridge(BridgeClient),
}

pub struct Server {
    backend: Backend,
    bridge: bool,
    logger: Logger,
}

impl Server {
    pub fn new(args: &McpArgs, logger: Logger) -> Result<Self, String> {
        if let Some(addr) = args.bridge {
            let token_path = args
                .control_token_file
                .as_ref()
                .ok_or_else(|| "--bridge requires --control-token-file <path>".to_string())?;
            let token = std::fs::read_to_string(token_path)
                .map_err(|err| {
                    format!(
                        "failed to read control token file {}: {err}",
                        token_path.display()
                    )
                })?
                .trim()
                .to_string();
            if token.is_empty() {
                return Err(format!(
                    "control token file {} is empty",
                    token_path.display()
                ));
            }
            let client = BridgeClient::new(addr, token, args.lazy)?;
            logger.log(format!(
                "hlam-cli mcp bridge client ready for {addr} (lazy={})",
                args.lazy
            ));
            Ok(Self {
                backend: Backend::Bridge(client),
                bridge: true,
                logger,
            })
        } else {
            let roots =
                RootPolicy::from_read_roots(args.read_roots.clone(), args.write_root.clone())?;
            logger.log(format!(
                "hlam-cli mcp headless server ready (read_roots={:?}, write_root={:?})",
                roots.read_roots(),
                roots.write_root()
            ));
            Ok(Self {
                backend: Backend::Headless(Box::new(HeadlessSession {
                    app: AppState::new(),
                    ctx: ToolContext::new(roots),
                })),
                bridge: false,
                logger,
            })
        }
    }

    pub fn is_bridge(&self) -> bool {
        self.bridge
    }

    pub fn logger(&self) -> &Logger {
        &self.logger
    }

    fn backend_tool(
        &mut self,
        name: &str,
        arguments: Option<&Value>,
    ) -> Result<ToolDone, ToolError> {
        match &mut self.backend {
            Backend::Headless(session) => {
                call_tool(&mut session.app, &mut session.ctx, name, arguments)
            }
            Backend::Bridge(client) => client.call_tool(name, arguments),
        }
    }

    /// Handles one parsed JSON-RPC message. Returns `None` for notifications.
    pub fn handle_message(&mut self, message: Value) -> Option<Value> {
        let Some(object) = message.as_object() else {
            return Some(error_response(
                Value::Null,
                &RpcError::invalid_request("JSON-RPC message must be an object"),
            ));
        };
        let id = object.get("id").cloned();
        let response_id = id.clone().unwrap_or(Value::Null);
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(error_response(
                response_id,
                &RpcError::invalid_request("jsonrpc must be \"2.0\""),
            ));
        }
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            return Some(error_response(
                response_id,
                &RpcError::invalid_request("missing string `method`"),
            ));
        };
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        // Notifications never get a response, including errors.
        if id.is_none() {
            if method == "notifications/initialized" || method == "notifications/cancelled" {
                self.logger.log(format!("notification: {method}"));
            } else {
                self.logger.log(format!("ignored notification: {method}"));
            }
            return None;
        }
        let response_id = id.unwrap_or(Value::Null);
        match self.dispatch(method, params) {
            Ok(result) => Some(success_response(response_id, result)),
            Err(error) => {
                self.logger.log(format!(
                    "request {method} failed: {} {}",
                    error.code, error.message
                ));
                Some(error_response(response_id, &error))
            }
        }
    }

    fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        match method {
            "initialize" => self.initialize(params),
            "notifications/initialized" => Ok(json!({})),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tool_definitions(self.bridge) })),
            "tools/call" => self.tools_call(params),
            "resources/list" => self.resources_list(),
            "resources/templates/list" => Ok(json!({
                "resourceTemplates": [{
                    "uriTemplate": "hlam://model/{asset_id}/qc",
                    "name": "Model QC data",
                    "description": "Generated QC data text for an open model (asset_id from model_list).",
                    "mimeType": "text/plain"
                }]
            })),
            "resources/read" => self.resources_read(params),
            "prompts/list" => Ok(json!({ "prompts": prompt_definitions() })),
            "prompts/get" => prompts_get(params),
            other => Err(RpcError::method_not_found(format!(
                "unsupported MCP method `{other}`"
            ))),
        }
    }

    fn initialize(&self, params: Value) -> Result<Value, RpcError> {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(PREFERRED_PROTOCOL_VERSION);
        let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
            requested
        } else {
            PREFERRED_PROTOCOL_VERSION
        };
        Ok(json!({
            "protocolVersion": negotiated,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false },
                "prompts": { "listChanged": false }
            },
            "serverInfo": {
                "name": SERVER_NAME,
                "version": SERVER_VERSION
            },
            "instructions": "HLAM StudioModel tools. Call model_list or model_open first, then model_overview/model_section; edits are undoable and validated. render_view returns an image content block. Paths must be inside the configured read/write roots (relative paths resolve against the matching root)."
        }))
    }

    fn tools_call(&mut self, params: Value) -> Result<Value, RpcError> {
        let Some(params) = params.as_object() else {
            return Err(RpcError::invalid_params(
                "tools/call params must be an object",
            ));
        };
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return Err(RpcError::invalid_params("tools/call requires params.name"));
        };
        let arguments = params.get("arguments");
        if let Some(arguments) = arguments
            && !arguments.is_object()
            && !arguments.is_null()
        {
            return Err(RpcError::invalid_params(
                "tools/call params.arguments must be an object",
            ));
        }
        let definitions = tool_definitions(self.bridge);
        if !definitions
            .iter()
            .any(|tool| tool.get("name").and_then(Value::as_str) == Some(name))
        {
            return Err(RpcError::invalid_params(format!(
                "unknown tool `{name}`{}",
                if name.starts_with("ui_") && !self.bridge {
                    " (ui tools require --bridge to a GUI started with --control)"
                } else {
                    ""
                }
            )));
        }
        match self.backend_tool(name, arguments) {
            Ok(done) => Ok(done_to_mcp_result(&done)),
            Err(ToolError::InvalidParams(message)) => Err(RpcError::invalid_params(message)),
            Err(error @ ToolError::Execution(_)) => Ok(error_to_mcp_result(&error)),
        }
    }

    fn resources_list(&mut self) -> Result<Value, RpcError> {
        let mut resources = vec![
            json!({
                "uri": "hlam://document",
                "name": "Active model overview",
                "description": "Compact overview of the active model (same data as model_overview).",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "hlam://commands",
                "name": "Tool and editable-field catalogue",
                "description": "Tools exposed by this server and the model fields they edit.",
                "mimeType": "application/json"
            }),
        ];
        if let Ok(done) = self.backend_tool("model_list", None)
            && let Some(assets) = done.structured.get("assets").and_then(Value::as_array)
        {
            for asset in assets {
                if let Some(id) = asset.get("asset_id").and_then(Value::as_u64) {
                    let name = asset.get("name").and_then(Value::as_str).unwrap_or("model");
                    resources.push(json!({
                        "uri": format!("hlam://model/{id}/qc"),
                        "name": format!("{name} QC data"),
                        "description": "Generated QC data text for this open model.",
                        "mimeType": "text/plain"
                    }));
                }
            }
        }
        Ok(json!({ "resources": resources }))
    }

    fn resources_read(&mut self, params: Value) -> Result<Value, RpcError> {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return Err(RpcError::invalid_params(
                "resources/read requires params.uri",
            ));
        };
        let (mime, text) = match uri {
            "hlam://document" => {
                let done = self
                    .backend_tool("model_overview", None)
                    .map_err(resource_error)?;
                (
                    "application/json",
                    serde_json::to_string_pretty(&done.structured)
                        .unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "hlam://commands" => {
                let defs = tool_definitions(self.bridge);
                let tools: Vec<Value> = defs
                    .iter()
                    .map(|tool| {
                        json!({
                            "name": tool.get("name").cloned().unwrap_or(Value::Null),
                            "description": tool.get("description").cloned().unwrap_or(Value::Null),
                            "readOnly": tool.pointer("/annotations/readOnlyHint").cloned().unwrap_or(json!(false)),
                        })
                    })
                    .collect();
                let body = json!({
                    "server": { "name": SERVER_NAME, "version": SERVER_VERSION },
                    "tools": tools,
                    "editable_fields": {
                        "model_set_properties": ["eye", "bbox_min", "bbox_max", "cbox_min", "cbox_max", "flags", "origin_offset"],
                        "model_edit_bone": ["name", "flags", "parent", "axes", "controllers"],
                        "model_rename_submodel": ["bodypart", "model", "name"],
                        "model_edit_sequence": ["label", "fps", "flags", "looping", "activity", "activity_weight"],
                        "model_edit_event": ["sequence", "action", "index", "frame", "event_id", "type", "options"],
                        "model_edit_attachment": ["action", "index", "name", "bone", "origin", "vectors"],
                        "model_edit_hitbox": ["action", "index", "bone", "group", "min", "max"],
                        "model_edit_controller": ["index", "type", "start", "end", "rest", "index_value", "bone", "axis"],
                        "model_edit_pose": ["index", "value"],
                        "model_edit_texture": ["index", "name", "flags", "flip_normals"],
                        "model_import_texture": ["index", "path"],
                    },
                    "notes": "Edits are undoable with model_undo/model_redo; model_validate checks structural rules and a roundtrip without writing."
                });
                (
                    "application/json",
                    serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            other => {
                if let Some(rest) = other.strip_prefix("hlam://model/")
                    && let Some(id_text) = rest.strip_suffix("/qc")
                {
                    let id: usize = id_text.parse().map_err(|_| {
                        RpcError::invalid_params(format!(
                            "invalid asset id in resource URI '{other}'"
                        ))
                    })?;
                    let done = self
                        .backend_tool("export_qc", Some(&json!({ "asset_id": id })))
                        .map_err(resource_error)?;
                    let qc = done
                        .structured
                        .get("qc")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    ("text/plain", qc)
                } else {
                    return Err(RpcError::invalid_params(format!(
                        "unknown resource URI '{other}' (try resources/list)"
                    )));
                }
            }
        };
        Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": mime,
                "text": text
            }]
        }))
    }
}

fn resource_error(error: ToolError) -> RpcError {
    match error {
        ToolError::InvalidParams(message) | ToolError::Execution(message) => {
            RpcError::invalid_params(message)
        }
    }
}

fn prompt_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "review_model",
            "description": "Review the active StudioModel for structural issues and suggest edits.",
            "arguments": [
                { "name": "focus", "description": "Optional area to focus on (bones, hitboxes, sequences, textures).", "required": false }
            ]
        }),
        json!({
            "name": "fix_hitboxes",
            "description": "Inspect hitboxes and propose safe, validated fixes.",
            "arguments": []
        }),
        json!({
            "name": "inspect_texture",
            "description": "Inspect a texture and suggest export or replacement steps.",
            "arguments": [
                { "name": "index", "description": "Texture index (0-based).", "required": false }
            ]
        }),
    ]
}

fn prompts_get(params: Value) -> Result<Value, RpcError> {
    let Some(params) = params.as_object() else {
        return Err(RpcError::invalid_params(
            "prompts/get params must be an object",
        ));
    };
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err(RpcError::invalid_params("prompts/get requires params.name"));
    };
    let args = params.get("arguments").and_then(Value::as_object);
    let arg = |key: &str| -> String {
        args.and_then(|map| map.get(key))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let (description, text) = match name {
        "review_model" => {
            let focus = arg("focus");
            let focus_note = if focus.is_empty() {
                String::new()
            } else {
                format!(" Focus area: {focus}.")
            };
            (
                "Review the active StudioModel for structural issues and suggest edits.",
                format!(
                    "Use model_overview, model_section and model_validate on the active HLAM model. Summarize type, counts, warnings and likely problems, then propose minimal validated edits (model_edit_*). Do not save without asking for a write root path.{focus_note}"
                ),
            )
        }
        "fix_hitboxes" => (
            "Inspect hitboxes and propose safe, validated fixes.",
            "List the model's hitboxes with model_section(section=\"hitboxes\") and the bone layout with model_section(section=\"bones\"). Point out out-of-range bones, min>max boxes or unusual groups, then apply only clear fixes with model_edit_hitbox and confirm with model_validate.".to_string(),
        ),
        "inspect_texture" => {
            let index = arg("index");
            let which = if index.is_empty() {
                "the active texture".to_string()
            } else {
                format!("texture index {index}")
            };
            (
                "Inspect a texture and suggest export or replacement steps.",
                format!(
                    "Inspect {which} with model_section(section=\"textures\"), render a preview with render_view, and if useful export it with export_texture into the write root. Report dimensions, flags and any palette/name issues; suggest model_import_texture for replacement."
                ),
            )
        }
        other => {
            return Err(RpcError::invalid_params(format!(
                "unknown prompt '{other}' (try prompts/list)"
            )));
        }
    };
    Ok(json!({
        "description": description,
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": text }
        }]
    }))
}

fn write_response<W: Write>(writer: &mut W, response: &Value) -> Result<(), String> {
    let text = serde_json::to_string(response)
        .map_err(|err| format!("failed to serialize JSON-RPC response: {err}"))?;
    writer
        .write_all(text.as_bytes())
        .and_then(|()| writer.write_all(b"\n"))
        .and_then(|()| writer.flush())
        .map_err(|err| format!("failed to write MCP stdout: {err}"))
}

/// Runs the stdio server loop until stdin closes. stdout is reserved for JSON-RPC lines.
pub fn run_stdio(args: &McpArgs, logger: Logger) -> Result<(), String> {
    let mut server = Server::new(args, logger)?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::new();
    loop {
        line.clear();
        let mut limited = (&mut reader).take((MAX_LINE_BYTES + 1) as u64);
        let read = limited
            .read_line(&mut line)
            .map_err(|err| format!("failed to read MCP stdin: {err}"))?;
        if read == 0 {
            break;
        }
        if line.len() > MAX_LINE_BYTES {
            // Drain the rest of the oversized line so the next line is processed normally.
            let mut rest = line.clone();
            while !rest.ends_with('\n') {
                rest.clear();
                let mut drain = (&mut reader).take(64 * 1024);
                let n = drain
                    .read_line(&mut rest)
                    .map_err(|err| format!("failed to drain oversized MCP line: {err}"))?;
                if n == 0 {
                    break;
                }
            }
            let response = error_response(
                Value::Null,
                &RpcError::parse_error("MCP request line exceeds 8 MiB"),
            );
            write_response(&mut writer, &response)?;
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(value) => server.handle_message(value),
            Err(err) => Some(error_response(
                Value::Null,
                &RpcError::parse_error(format!("invalid JSON: {err}")),
            )),
        };
        if let Some(response) = response {
            write_response(&mut writer, &response)?;
        }
    }
    server.logger().log("hlam-cli mcp stdin closed; exiting");
    Ok(())
}

#[allow(dead_code)]
fn _unused(_: ToolContent) {}
