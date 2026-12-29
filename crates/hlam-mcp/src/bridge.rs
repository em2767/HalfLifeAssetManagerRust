//! Client side of the local GUI control bridge (`hlam --control` + `hlam-cli mcp --bridge`).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

use crate::tools::{ToolContent, ToolDone, ToolError};

#[derive(Clone, Debug)]
pub struct BridgeClient {
    addr: SocketAddr,
    token: String,
    lazy: bool,
}

impl BridgeClient {
    pub fn new(addr: SocketAddr, token: String, lazy: bool) -> Result<Self, String> {
        if token.is_empty() {
            return Err("control token must not be empty".to_string());
        }
        let client = Self { addr, token, lazy };
        if !lazy {
            client.ping().map_err(|err| {
                format!(
                    "cannot reach the HLAM GUI control server at {addr}: {err} \
                     (start `hlam --control <port> --control-token-file <path>` first, or pass --lazy)"
                )
            })?;
        }
        Ok(client)
    }

    pub fn is_lazy(&self) -> bool {
        self.lazy
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut stream = TcpStream::connect_timeout(&self.addr, Duration::from_millis(1500))
            .map_err(|err| {
                format!(
                    "cannot connect to the HLAM GUI control server at {}: {err} (launch `hlam --control <port> --control-token-file <path>`)",
                    self.addr
                )
            })?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let request = json!({
            "token": self.token,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&request).map_err(|err| err.to_string())?;
        line.push('\n');
        stream
            .write_all(line.as_bytes())
            .and_then(|()| stream.flush())
            .map_err(|err| format!("failed to send control request: {err}"))?;
        let mut reader = BufReader::new(&mut stream);
        let mut response_line = String::new();
        let read = reader
            .read_line(&mut response_line)
            .map_err(|err| format!("failed to read control response: {err}"))?;
        if read == 0 {
            return Err("control server closed the connection without a response".to_string());
        }
        serde_json::from_str(response_line.trim())
            .map_err(|err| format!("invalid control response JSON: {err}"))
    }

    fn ping(&self) -> Result<(), String> {
        let response = self.request("ping", json!({}))?;
        if response.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(response
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("control server rejected ping")
                .to_string())
        }
    }

    pub fn call_tool(&self, name: &str, arguments: Option<&Value>) -> Result<ToolDone, ToolError> {
        let params = json!({
            "name": name,
            "arguments": arguments.cloned().unwrap_or_else(|| json!({})),
        });
        let response = self
            .request("tools/call", params)
            .map_err(ToolError::Execution)?;
        parse_wire_response(&response)
    }
}

/// Converts a tool success into the local control wire shape.
pub fn tool_done_wire(done: &ToolDone) -> Value {
    let content: Vec<Value> = done.content.iter().map(ToolContent::to_json).collect();
    json!({
        "ok": true,
        "content": content,
        "structured": done.structured,
    })
}

/// Converts a tool error into the local control wire shape.
pub fn tool_error_wire(error: &ToolError) -> Value {
    json!({
        "ok": false,
        "kind": error.kind(),
        "error": error.message(),
    })
}

pub fn parse_wire_response(response: &Value) -> Result<ToolDone, ToolError> {
    if response.get("ok").and_then(Value::as_bool) == Some(true) {
        let mut content = Vec::new();
        if let Some(blocks) = response.get("content").and_then(Value::as_array) {
            for block in blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            content.push(ToolContent::Text(text.to_string()));
                        }
                    }
                    Some("image") => {
                        let data = block
                            .get("data")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let mime = block
                            .get("mimeType")
                            .and_then(Value::as_str)
                            .unwrap_or("image/png")
                            .to_string();
                        content.push(ToolContent::Image {
                            data,
                            mime_type: mime,
                        });
                    }
                    _ => {}
                }
            }
        }
        let structured = response.get("structured").cloned().unwrap_or(Value::Null);
        Ok(ToolDone {
            content,
            structured,
        })
    } else {
        let message = response
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("bridge tool call failed")
            .to_string();
        let kind = response
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("execution");
        if kind == "invalid_params" {
            Err(ToolError::InvalidParams(message))
        } else {
            Err(ToolError::Execution(message))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn wire_roundtrip_preserves_text_image_and_errors() {
        let done = ToolDone {
            content: vec![
                ToolContent::Text("hello".to_string()),
                ToolContent::Image {
                    data: "AAAA".to_string(),
                    mime_type: "image/png".to_string(),
                },
            ],
            structured: json!({"width": 4}),
        };
        let wire = tool_done_wire(&done);
        let parsed = parse_wire_response(&wire).unwrap();
        assert_eq!(parsed, done);
        let err = tool_error_wire(&ToolError::InvalidParams("bad key".to_string()));
        assert_eq!(
            parse_wire_response(&err).unwrap_err(),
            ToolError::InvalidParams("bad key".to_string())
        );
        let err = tool_error_wire(&ToolError::Execution("boom".to_string()));
        assert_eq!(
            parse_wire_response(&err).unwrap_err(),
            ToolError::Execution("boom".to_string())
        );
    }
}
