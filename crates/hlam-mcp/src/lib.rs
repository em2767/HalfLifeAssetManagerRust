//! HLAM MCP (Model Context Protocol) server library, headless tool core, CLI-direct helpers and
//! local GUI control bridge. No Rune/UI dependency: `hlam-cli` and `hlam-ui` both link this crate.

#![forbid(unsafe_code)]

pub mod args;
pub mod bridge;
pub mod control;
pub mod paths;
pub mod server;
pub mod tools;

pub use args::{ControlArgs, MCP_HELP, McpArgs, parse_control_args, parse_mcp_args};
pub use bridge::{BridgeClient, parse_wire_response, tool_done_wire, tool_error_wire};
pub use control::{ControlServer, generate_token, load_or_create_token};
pub use paths::RootPolicy;
pub use server::{
    Logger, RpcError, SERVER_NAME, SERVER_VERSION, Server, error_response, run_stdio,
    success_response,
};
pub use tools::{
    ToolContent, ToolContext, ToolDone, ToolError, call_tool, done_to_mcp_result, encode_base64,
    error_to_mcp_result, tool_definitions,
};
