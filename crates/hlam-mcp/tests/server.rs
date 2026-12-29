#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hlam_app::AppState;
use hlam_mcp::{
    ControlServer, Logger, McpArgs, RootPolicy, Server, ToolContent, ToolDone, ToolError, call_tool,
};
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hlam-mcp-server-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn request(id: i64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn headless(tag: &str) -> (Server, PathBuf) {
    let out = temp_dir(tag);
    let fixtures = repo_root().join("fixtures");
    let args = McpArgs {
        read_roots: vec![fixtures],
        write_root: Some(out.clone()),
        log: Some(out.join("server.log")),
        ..Default::default()
    };
    let server = Server::new(&args, Logger::new(args.log.clone())).unwrap();
    (server, out)
}

fn result(response: Option<Value>) -> Value {
    let response = response.expect("response");
    assert!(
        response.get("error").is_none(),
        "unexpected error: {response}"
    );
    response["result"].clone()
}

fn tool_structured(server: &mut Server, id: i64, name: &str, args: Value) -> Value {
    let response = server
        .handle_message(request(
            id,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .unwrap();
    assert!(
        response.get("error").is_none(),
        "unexpected JSON-RPC error for {name}: {response}"
    );
    assert_eq!(response["result"]["isError"], false, "{response}");
    response["result"]["structuredContent"].clone()
}

#[test]
fn mcp_protocol_tools_resources_and_prompts() {
    let (mut server, out) = headless("protocol");
    let init = result(server.handle_message(request(
        1,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" }
        }),
    )));
    assert_eq!(init["protocolVersion"], "2024-11-05");
    assert_eq!(init["serverInfo"]["name"], "hlam-cli");
    assert_eq!(init["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(init["capabilities"]["tools"]["listChanged"], false);
    assert!(init["capabilities"]["resources"].is_object());
    assert!(init["capabilities"]["prompts"].is_object());

    let init_new = result(server.handle_message(request(2, "initialize", json!({}))));
    assert_eq!(init_new["protocolVersion"], "2025-06-18");
    let init_old = result(server.handle_message(request(
        3,
        "initialize",
        json!({ "protocolVersion": "1999-01-01" }),
    )));
    assert_eq!(init_old["protocolVersion"], "2025-06-18");

    // Notifications never produce a response.
    assert!(
        server
            .handle_message(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .is_none()
    );
    assert!(
        server
            .handle_message(json!({ "jsonrpc": "2.0", "method": "notifications/unknown" }))
            .is_none()
    );
    assert_eq!(
        result(server.handle_message(request(4, "ping", json!({})))),
        json!({})
    );

    let tools = result(server.handle_message(request(5, "tools/list", json!({}))));
    let names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    for expected in [
        "model_open",
        "model_list",
        "model_overview",
        "model_section",
        "model_validate",
        "model_edit_bone",
        "model_save",
        "render_view",
        "export_texture",
        "view_set",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
    assert!(!names.contains(&"ui_inspect"));
    for tool in tools["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["annotations"]["title"].is_string());
        assert!(tool["annotations"]["readOnlyHint"].is_boolean());
    }

    // No active asset yet: execution failures are tool errors (`isError: true`), not RPC errors.
    let no_asset = server
        .handle_message(request(
            6,
            "tools/call",
            json!({ "name": "model_overview", "arguments": {} }),
        ))
        .unwrap();
    assert_eq!(no_asset["result"]["isError"], true);
    assert!(
        no_asset["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no active asset")
    );

    let opened = tool_structured(
        &mut server,
        7,
        "model_open",
        json!({ "path": "models/basic/basic.mdl" }),
    );
    assert_eq!(opened["asset_id"], 0);
    assert_eq!(opened["name"], "basic.mdl");
    let list = tool_structured(&mut server, 8, "model_list", json!({}));
    assert_eq!(list["assets"].as_array().unwrap().len(), 1);
    let section = tool_structured(
        &mut server,
        9,
        "model_section",
        json!({ "section": "bones", "limit": 1 }),
    );
    assert_eq!(section["returned"], 1);
    let validate = tool_structured(&mut server, 10, "model_validate", json!({}));
    assert_eq!(validate["valid"], true);

    // Resources.
    let resources = result(server.handle_message(request(11, "resources/list", json!({}))));
    let uris: Vec<&str> = resources["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|res| res["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&"hlam://document"));
    assert!(uris.contains(&"hlam://commands"));
    assert!(uris.contains(&"hlam://model/0/qc"));
    let templates =
        result(server.handle_message(request(12, "resources/templates/list", json!({}))));
    assert_eq!(
        templates["resourceTemplates"][0]["uriTemplate"],
        "hlam://model/{asset_id}/qc"
    );
    let document = result(server.handle_message(request(
        13,
        "resources/read",
        json!({ "uri": "hlam://document" }),
    )));
    let doc_text = document["contents"][0]["text"].as_str().unwrap();
    let doc_json: Value = serde_json::from_str(doc_text).unwrap();
    assert_eq!(doc_json["name"], "basic.mdl");
    assert_eq!(document["contents"][0]["mimeType"], "application/json");
    let commands = result(server.handle_message(request(
        14,
        "resources/read",
        json!({ "uri": "hlam://commands" }),
    )));
    let commands_json: Value =
        serde_json::from_str(commands["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert!(commands_json["tools"].as_array().unwrap().len() >= 20);
    assert!(commands_json["editable_fields"]["model_edit_bone"].is_array());
    let qc = result(server.handle_message(request(
        15,
        "resources/read",
        json!({ "uri": "hlam://model/0/qc" }),
    )));
    assert_eq!(qc["contents"][0]["mimeType"], "text/plain");
    assert!(
        qc["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("nodes")
    );
    let unknown_uri = server
        .handle_message(request(
            16,
            "resources/read",
            json!({ "uri": "hlam://nope" }),
        ))
        .unwrap();
    assert_eq!(unknown_uri["error"]["code"], -32602);

    // Prompts.
    let prompts = result(server.handle_message(request(17, "prompts/list", json!({}))));
    let prompt_names: Vec<&str> = prompts["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|prompt| prompt["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        prompt_names,
        vec!["review_model", "fix_hitboxes", "inspect_texture"]
    );
    let prompt = result(server.handle_message(request(
        18,
        "prompts/get",
        json!({ "name": "review_model", "arguments": { "focus": "hitboxes" } }),
    )));
    assert!(
        prompt["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("hitboxes")
    );
    let unknown_prompt = server
        .handle_message(request(19, "prompts/get", json!({ "name": "nope" })))
        .unwrap();
    assert_eq!(unknown_prompt["error"]["code"], -32602);

    // JSON-RPC validation and error codes.
    assert_eq!(
        server
            .handle_message(request(20, "no/such/method", json!({})))
            .unwrap()["error"]["code"],
        -32601
    );
    assert_eq!(
        server
            .handle_message(request(
                21,
                "tools/call",
                json!({ "name": "nope", "arguments": {} }),
            ))
            .unwrap()["error"]["code"],
        -32602
    );
    assert_eq!(
        server
            .handle_message(request(
                22,
                "tools/call",
                json!({ "name": "model_overview", "arguments": { "bogus": 1 } }),
            ))
            .unwrap()["error"]["code"],
        -32602
    );
    assert_eq!(
        server
            .handle_message(request(
                23,
                "tools/call",
                json!({ "name": "model_section", "arguments": { "section": 5 } }),
            ))
            .unwrap()["error"]["code"],
        -32602
    );
    assert_eq!(
        server
            .handle_message(request(
                24,
                "tools/call",
                json!({ "name": "ui_inspect", "arguments": {} }),
            ))
            .unwrap()["error"]["code"],
        -32602
    );
    let bad_version = server
        .handle_message(json!({ "jsonrpc": "1.0", "id": 25, "method": "ping" }))
        .unwrap();
    assert_eq!(bad_version["error"]["code"], -32600);
    let not_object = server.handle_message(json!([1, 2, 3])).unwrap();
    assert_eq!(not_object["error"]["code"], -32600);
    assert_eq!(not_object["id"], Value::Null);
    let no_method = server
        .handle_message(json!({ "jsonrpc": "2.0", "id": 26 }))
        .unwrap();
    assert_eq!(no_method["error"]["code"], -32600);

    // Save/export through MCP writes inside the configured write root and logs to the file.
    let exported = tool_structured(
        &mut server,
        27,
        "export_texture",
        json!({ "index": 0, "path": "basic_tex.png" }),
    );
    assert_eq!(exported["asset_id"], 0);
    assert!(out.join("basic_tex.png").is_file());
    assert!(out.join("server.log").is_file());
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn server_rejects_invalid_roots_and_usage() {
    let args = McpArgs {
        read_roots: vec![PathBuf::from("definitely-not-a-real-folder-xyz")],
        ..Default::default()
    };
    assert!(Server::new(&args, Logger::default()).is_err());
    let missing_token = McpArgs {
        bridge: Some("127.0.0.1:9".parse().unwrap()),
        ..Default::default()
    };
    assert!(Server::new(&missing_token, Logger::default()).is_err());
}

#[test]
fn bridge_mode_forwards_tools_and_handles_lazy_failures() {
    let out = temp_dir("bridge");
    let token_file = out.join("token.txt");
    std::fs::write(&token_file, "bridge-token\n").unwrap();
    let control =
        ControlServer::bind(0, "bridge-token".to_string(), RootPolicy::default()).unwrap();
    let addr = control.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut control = control;
        let mut app = AppState::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < deadline {
            control.poll(|ctx, name, arguments| match name {
                "ui_inspect" => Ok(ToolDone {
                    content: vec![ToolContent::Text("live".to_string())],
                    structured: json!({ "mode": "bridge", "status": "live" }),
                }),
                "ui_screenshot" => Err(ToolError::Execution(
                    "no active asset in the GUI to capture".to_string(),
                )),
                other => call_tool(&mut app, ctx, other, arguments),
            });
            std::thread::sleep(Duration::from_millis(5));
        }
    });

    let args = McpArgs {
        bridge: Some(addr),
        control_token_file: Some(token_file.clone()),
        ..Default::default()
    };
    let mut server = Server::new(&args, Logger::default()).unwrap();
    assert!(server.is_bridge());
    let tools = result(server.handle_message(request(1, "tools/list", json!({}))));
    let names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"ui_inspect"));
    assert!(names.contains(&"ui_screenshot"));
    assert!(names.contains(&"model_overview"));

    let inspected = tool_structured(&mut server, 2, "ui_inspect", json!({}));
    assert_eq!(inspected["status"], "live");
    let list = tool_structured(&mut server, 3, "model_list", json!({}));
    assert_eq!(list["assets"], json!([]));
    let screenshot = server
        .handle_message(request(
            4,
            "tools/call",
            json!({ "name": "ui_screenshot", "arguments": {} }),
        ))
        .unwrap();
    assert_eq!(screenshot["result"]["isError"], true);
    let overview = server
        .handle_message(request(
            5,
            "tools/call",
            json!({ "name": "model_overview", "arguments": {} }),
        ))
        .unwrap();
    assert_eq!(overview["result"]["isError"], true);

    // Bridge with an unreachable GUI fails at startup unless --lazy is passed.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let unused = probe.local_addr().unwrap();
    drop(probe);
    let strict = McpArgs {
        bridge: Some(unused),
        control_token_file: Some(token_file.clone()),
        ..Default::default()
    };
    let err = Server::new(&strict, Logger::default()).err().unwrap();
    assert!(err.contains("cannot reach"), "unexpected error: {err}");
    let lazy = McpArgs {
        bridge: Some(unused),
        control_token_file: Some(token_file.clone()),
        lazy: true,
        ..Default::default()
    };
    let mut lazy_server = Server::new(&lazy, Logger::default()).unwrap();
    let failed = lazy_server
        .handle_message(request(
            6,
            "tools/call",
            json!({ "name": "model_list", "arguments": {} }),
        ))
        .unwrap();
    assert_eq!(failed["result"]["isError"], true);
    let message = failed["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        message.contains("cannot connect") || message.contains("launch"),
        "unexpected lazy message: {message}"
    );

    // Wrong token is rejected at startup.
    let wrong_file = out.join("wrong.txt");
    std::fs::write(&wrong_file, "wrong-token\n").unwrap();
    let wrong = McpArgs {
        bridge: Some(addr),
        control_token_file: Some(wrong_file),
        ..Default::default()
    };
    assert!(Server::new(&wrong, Logger::default()).is_err());
    let _ = std::fs::remove_dir_all(&out);
}
