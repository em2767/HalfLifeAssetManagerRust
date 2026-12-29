//! Local loopback control server hosted by the GUI (`hlam --control <port>`).
//!
//! One JSON request line and one JSON response line per TCP connection. Every request carries
//! the shared control token; the server is polled from the UI thread (no extra threads, no
//! `unsafe`).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::bridge::{tool_done_wire, tool_error_wire};
use crate::paths::RootPolicy;
use crate::tools::{ToolContext, ToolDone, ToolError};

pub struct ControlServer {
    listener: TcpListener,
    token: String,
    ctx: ToolContext,
}

impl ControlServer {
    pub fn bind(port: u16, token: String, roots: RootPolicy) -> Result<Self, String> {
        if token.is_empty() {
            return Err("control token must not be empty".to_string());
        }
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|err| format!("failed to bind control port 127.0.0.1:{port}: {err}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|err| format!("failed to configure control listener: {err}"))?;
        Ok(Self {
            listener,
            token,
            ctx: ToolContext::new(roots),
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, String> {
        self.listener
            .local_addr()
            .map_err(|err| format!("failed to read control address: {err}"))
    }

    pub fn ctx(&self) -> &ToolContext {
        &self.ctx
    }

    pub fn ctx_mut(&mut self) -> &mut ToolContext {
        &mut self.ctx
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Accepts pending loopback requests (non-blocking) and returns true when at least one was
    /// processed. `handler` runs a `tools/call` on the UI thread with the shared tool context.
    pub fn poll<F>(&mut self, mut handler: F) -> bool
    where
        F: FnMut(&mut ToolContext, &str, Option<&Value>) -> Result<ToolDone, ToolError>,
    {
        let mut processed = false;
        for _ in 0..16 {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let response =
                        Self::serve_one(&mut stream, &self.token, &mut self.ctx, &mut handler);
                    let mut line = serde_json::to_string(&response)
                        .unwrap_or_else(|_| "{\"ok\":false,\"kind\":\"protocol\",\"error\":\"serialization failed\"}".to_string());
                    line.push('\n');
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
                    let _ = stream.write_all(line.as_bytes());
                    let _ = stream.flush();
                    processed = true;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        processed
    }

    fn serve_one<F>(
        stream: &mut TcpStream,
        token: &str,
        ctx: &mut ToolContext,
        handler: &mut F,
    ) -> Value
    where
        F: FnMut(&mut ToolContext, &str, Option<&Value>) -> Result<ToolDone, ToolError>,
    {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(750)));
        let mut reader = BufReader::new(&mut *stream);
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => return wire_error("protocol", "empty control request"),
            Ok(_) => {}
            Err(err) => {
                return wire_error(
                    "protocol",
                    &format!("failed to read control request: {err}"),
                );
            }
        }
        let value: Value = match serde_json::from_str(line.trim()) {
            Ok(value) => value,
            Err(err) => {
                return wire_error("protocol", &format!("invalid control request JSON: {err}"));
            }
        };
        let Some(request) = value.as_object() else {
            return wire_error("protocol", "control request must be a JSON object");
        };
        let supplied_token = request.get("token").and_then(Value::as_str).unwrap_or("");
        if supplied_token != token {
            return wire_error("auth", "invalid control token");
        }
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        match method {
            "ping" => json!({"ok": true, "structured": {"pong": true}}),
            "tools/call" => {
                let params = request.get("params").cloned().unwrap_or(Value::Null);
                let Some(params) = params.as_object() else {
                    return wire_error("protocol", "tools/call params must be an object");
                };
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return wire_error("invalid_params", "tools/call requires params.name");
                };
                let arguments = params.get("arguments");
                if let Some(arguments) = arguments
                    && !arguments.is_object()
                    && !arguments.is_null()
                {
                    return wire_error(
                        "invalid_params",
                        "tools/call params.arguments must be an object",
                    );
                }
                match handler(ctx, name, arguments) {
                    Ok(done) => tool_done_wire(&done),
                    Err(error) => tool_error_wire(&error),
                }
            }
            other => wire_error("protocol", &format!("unsupported control method '{other}'")),
        }
    }
}

fn wire_error(kind: &str, message: &str) -> Value {
    json!({
        "ok": false,
        "kind": kind,
        "error": message,
    })
}

/// Generates a 32-hex-character token from time, process and a counter (no `unsafe`, no extra
/// dependency). Suitable for a loopback control channel token.
pub fn generate_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut state = nanos ^ pid.rotate_left(17) ^ count.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut out = String::with_capacity(32);
    for _ in 0..2 {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let word = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        out.push_str(&format!("{word:016x}"));
    }
    out
}

/// Reads an existing token file (trimmed) or creates a new token file and returns its value.
pub fn load_or_create_token(path: &Path) -> Result<String, String> {
    if path.is_file() {
        let text = std::fs::read_to_string(path).map_err(|err| {
            format!(
                "failed to read control token file {}: {err}",
                path.display()
            )
        })?;
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create control token directory {}: {err}",
                parent.display()
            )
        })?;
    }
    let token = generate_token();
    std::fs::write(path, format!("{token}\n")).map_err(|err| {
        format!(
            "failed to write control token file {}: {err}",
            path.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(token)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::bridge::BridgeClient;
    use crate::paths::RootPolicy;
    use crate::tools::call_tool;
    use hlam_app::AppState;

    #[test]
    fn token_generation_is_unique_and_token_file_roundtrips() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        let dir = std::env::temp_dir().join(format!(
            "hlam-control-token-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("token.txt");
        let first = load_or_create_token(&file).unwrap();
        let second = load_or_create_token(&file).unwrap();
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn control_server_and_bridge_client_roundtrip_tools_calls() {
        let token = "test-token".to_string();
        let roots = RootPolicy::default();
        let server = ControlServer::bind(0, token.clone(), roots).unwrap();
        let addr = server.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut server = server;
            let mut app = AppState::new();
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                server.poll(|ctx, name, args| match name {
                    "ui_inspect" => Ok(ToolDone {
                        content: vec![crate::tools::ToolContent::Text("ok".to_string())],
                        structured: json!({"status": "live"}),
                    }),
                    "ui_screenshot" => Err(ToolError::Execution("no active asset".to_string())),
                    other => call_tool(&mut app, ctx, other, args),
                });
                std::thread::sleep(Duration::from_millis(5));
            }
        });

        let client = BridgeClient::new(addr, token.clone(), false).unwrap();
        let done = client.call_tool("ui_inspect", None).unwrap();
        assert_eq!(done.structured["status"], "live");
        let err = client.call_tool("ui_screenshot", None).unwrap_err();
        assert_eq!(err, ToolError::Execution("no active asset".to_string()));
        let err = client
            .call_tool("model_section", Some(&json!({"bogus": 1})))
            .unwrap_err();
        assert!(matches!(err, ToolError::InvalidParams(_)));
        // Wrong token is rejected by the control server.
        let bad = BridgeClient::new(addr, "wrong".to_string(), false);
        assert!(bad.is_err());
    }
}
