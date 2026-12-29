#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use hlam_app::AppState;
use hlam_mcp::{ControlServer, RootPolicy, ToolContent, ToolDone, ToolError, call_tool};
use serde_json::{Value, json};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hlam-cli"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn fixture(rel: &str) -> PathBuf {
    repo_root().join("fixtures").join(rel)
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hlam-cli-test-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Debug)]
struct Output {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(args: &[&str], stdin: Option<&str>) -> Output {
    let mut command = cli();
    command
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn hlam-cli");
    if let Some(input) = stdin {
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    Output {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn rpc_lines(messages: &[Value]) -> String {
    let mut out = String::new();
    for message in messages {
        out.push_str(&serde_json::to_string(message).unwrap());
        out.push('\n');
    }
    out
}

fn responses(stdout: &str) -> Vec<Value> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|err| panic!("non-JSON stdout line '{line}': {err}"))
        })
        .collect()
}

fn by_id(responses: &[Value], id: i64) -> &Value {
    responses
        .iter()
        .find(|response| response["id"].as_i64() == Some(id))
        .unwrap_or_else(|| panic!("missing response id {id} in {responses:?}"))
}

fn request(id: i64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn tool_call(id: i64, name: &str, arguments: Value) -> Value {
    request(
        id,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
}

#[test]
fn help_version_and_usage_errors() {
    let help = run(&["--help"], None);
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("hlam-cli mcp"));
    assert!(help.stdout.contains("hlam-cli info"));
    assert!(help.stdout.contains("hlam-cli render"));
    assert!(help.stderr.is_empty());

    let version = run(&["--version"], None);
    assert_eq!(version.code, 0);
    assert_eq!(
        version.stdout.trim(),
        format!("hlam-cli {}", env!("CARGO_PKG_VERSION"))
    );

    for args in [
        vec!["bogus"],
        vec!["mcp", "--bogus"],
        vec!["mcp", "--automation-read-root"],
        vec!["mcp", "positional"],
        vec!["mcp", "--bridge", "127.0.0.1:9"],
        vec!["mcp", "--lazy"],
        vec!["info"],
        vec!["validate"],
        vec!["qc"],
        vec!["render"],
        vec!["render", "model.mdl"],
    ] {
        let output = run(&args, None);
        assert_eq!(output.code, 2, "args {args:?}: stderr={}", output.stderr);
        assert!(
            output.stdout.is_empty(),
            "args {args:?}: stdout={}",
            output.stdout
        );
        assert!(!output.stderr.is_empty(), "args {args:?}: empty stderr");
    }

    let mcp_help = run(&["mcp", "--help"], None);
    assert_eq!(mcp_help.code, 0);
    assert!(mcp_help.stdout.contains("Usage: hlam-cli mcp"));
    assert!(mcp_help.stdout.contains("--automation-read-root"));

    let render_help = run(&["render", "--help"], None);
    assert_eq!(render_help.code, 0);
    assert!(render_help.stdout.contains("--pose-skeleton"));

    let roots_with_bridge = run(
        &[
            "mcp",
            "--bridge",
            "127.0.0.1:9",
            "--control-token-file",
            "token.txt",
            "--automation-read-root",
            "x",
        ],
        None,
    );
    assert_eq!(roots_with_bridge.code, 2);
    assert!(roots_with_bridge.stdout.is_empty());

    let missing_model = run(&["info", "definitely-not-a-model.mdl"], None);
    assert_eq!(missing_model.code, 1);
    assert!(missing_model.stderr.contains("not found"));

    let unknown_option = run(&["info", "x.mdl", "--bogus"], None);
    assert_eq!(unknown_option.code, 2);

    let render_unknown = run(&["render", "x.mdl", "-o", "x.png", "--bogus"], None);
    assert_eq!(render_unknown.code, 2);
}

#[test]
fn mcp_stdio_session_covers_protocol_tools_resources_and_errors() {
    let out = temp_dir("stdio");
    let mut input = String::new();
    input.push_str(&rpc_lines(&[
        request(
            1,
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "cli-test", "version": "1" }
            }),
        ),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    ]));
    // Malformed JSON must return -32700 with id:null and keep serving the next line.
    input.push_str("{this is not json\n");
    input.push_str(&rpc_lines(&[
        request(2, "ping", json!({})),
        request(3, "tools/list", json!({})),
        tool_call(4, "model_open", json!({ "path": "models/basic/basic.mdl" })),
        tool_call(5, "model_overview", json!({})),
        tool_call(6, "model_set_properties", json!({ "flags": 32 })),
        tool_call(7, "model_undo", json!({})),
        tool_call(8, "model_section", json!({ "section": "metadata" })),
        tool_call(
            9,
            "model_section",
            json!({ "section": "bones", "bogus": true }),
        ),
        tool_call(10, "unknown_tool", json!({})),
        request(11, "no/such/method", json!({})),
        tool_call(
            12,
            "render_view",
            json!({ "width": 32, "height": 32, "format": "png" }),
        ),
        tool_call(13, "export_qc", json!({})),
        request(14, "resources/list", json!({})),
        request(15, "resources/read", json!({ "uri": "hlam://document" })),
        request(16, "prompts/list", json!({})),
        request(
            17,
            "prompts/get",
            json!({ "name": "inspect_texture", "arguments": { "index": "0" } }),
        ),
        tool_call(18, "model_save", json!({ "path": "saved-basic.mdl" })),
        tool_call(19, "model_close", json!({ "discard": true })),
    ]));
    let out_text = out.to_string_lossy().to_string();
    let fixtures = fixture("").to_string_lossy().to_string();
    let output = run(
        &[
            "mcp",
            "--automation-read-root",
            &fixtures,
            "--automation-write-root",
            &out_text,
        ],
        Some(&input),
    );
    assert_eq!(output.code, 0, "stderr: {}", output.stderr);
    let responses = responses(&output.stdout);
    // 19 requests (ids 1..=19) + one parse error; notifications have no reply.
    assert_eq!(responses.len(), 20, "stdout: {}", output.stdout);
    let parse_error = responses
        .iter()
        .find(|response| response["error"]["code"] == -32700)
        .expect("parse error response");
    assert_eq!(parse_error["id"], Value::Null);

    let init = &by_id(&responses, 1)["result"];
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert_eq!(init["serverInfo"]["name"], "hlam-cli");
    assert_eq!(init["capabilities"]["tools"]["listChanged"], false);
    assert_eq!(by_id(&responses, 2)["result"], json!({}));

    let tools: Vec<&str> = by_id(&responses, 3)["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(tools.contains(&"model_open"));
    assert!(tools.contains(&"render_view"));
    assert!(tools.contains(&"view_set"));
    assert!(!tools.contains(&"ui_inspect"));

    assert_eq!(by_id(&responses, 4)["result"]["isError"], false);
    assert_eq!(
        by_id(&responses, 4)["result"]["structuredContent"]["name"],
        "basic.mdl"
    );
    assert_eq!(
        by_id(&responses, 5)["result"]["structuredContent"]["name"],
        "basic.mdl"
    );
    assert_eq!(
        by_id(&responses, 6)["result"]["structuredContent"]["modified"],
        true
    );
    assert_eq!(
        by_id(&responses, 7)["result"]["structuredContent"]["label"],
        "Change model flags"
    );
    assert_eq!(
        by_id(&responses, 8)["result"]["structuredContent"]["items"][0]["flags"],
        0
    );
    assert_eq!(by_id(&responses, 9)["error"]["code"], -32602);
    assert_eq!(by_id(&responses, 10)["error"]["code"], -32602);
    assert_eq!(by_id(&responses, 11)["error"]["code"], -32601);

    let rendered = &by_id(&responses, 12)["result"];
    assert_eq!(rendered["isError"], false);
    assert_eq!(rendered["content"][0]["type"], "image");
    assert_eq!(rendered["content"][0]["mimeType"], "image/png");
    let image_bytes = base64::engine::general_purpose::STANDARD
        .decode(rendered["content"][0]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&image_bytes[0..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(rendered["structuredContent"]["width"], 32);
    assert_eq!(rendered["structuredContent"]["height"], 32);

    let qc_text = by_id(&responses, 13)["result"]["structuredContent"]["qc"]
        .as_str()
        .unwrap();
    assert!(qc_text.contains("nodes"));

    let resource_uris: Vec<&str> = by_id(&responses, 14)["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|res| res["uri"].as_str().unwrap())
        .collect();
    assert!(resource_uris.contains(&"hlam://document"));
    assert!(resource_uris.contains(&"hlam://commands"));
    assert!(resource_uris.contains(&"hlam://model/0/qc"));
    let doc: Value = serde_json::from_str(
        by_id(&responses, 15)["result"]["contents"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(doc["name"], "basic.mdl");
    assert_eq!(
        by_id(&responses, 16)["result"]["prompts"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(
        by_id(&responses, 17)["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("texture index 0")
    );

    assert_eq!(by_id(&responses, 18)["result"]["isError"], false);
    assert_eq!(
        by_id(&responses, 18)["result"]["structuredContent"]["saved"],
        true
    );
    assert!(out.join("saved-basic.mdl").is_file());
    assert_eq!(by_id(&responses, 19)["result"]["isError"], false);
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn mcp_stdio_bridge_mode_forwards_to_control_server() {
    let out = temp_dir("bridge");
    let token_file = out.join("control-token.txt");
    std::fs::write(&token_file, "cli-bridge-token\n").unwrap();
    let control =
        ControlServer::bind(0, "cli-bridge-token".to_string(), RootPolicy::default()).unwrap();
    let addr = control.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut control = control;
        let mut app = AppState::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < deadline {
            control.poll(|ctx, name, arguments| match name {
                "ui_inspect" => Ok(ToolDone {
                    content: vec![ToolContent::Text("live".to_string())],
                    structured: json!({ "mode": "bridge", "status": "ready" }),
                }),
                "ui_screenshot" => Err(ToolError::Execution(
                    "no active asset in the GUI to capture".to_string(),
                )),
                other => call_tool(&mut app, ctx, other, arguments),
            });
            std::thread::sleep(Duration::from_millis(5));
        }
    });

    let input = rpc_lines(&[
        request(1, "initialize", json!({ "protocolVersion": "2025-06-18" })),
        request(2, "tools/list", json!({})),
        tool_call(3, "ui_inspect", json!({})),
        tool_call(4, "model_list", json!({})),
        tool_call(5, "ui_screenshot", json!({})),
        request(6, "resources/list", json!({})),
    ]);
    let addr_text = addr.to_string();
    let token_text = token_file.to_string_lossy().to_string();
    let output = run(
        &[
            "mcp",
            "--bridge",
            &addr_text,
            "--control-token-file",
            &token_text,
        ],
        Some(&input),
    );
    assert_eq!(output.code, 0, "stderr: {}", output.stderr);
    let responses = responses(&output.stdout);
    assert_eq!(responses.len(), 6);
    let tools: Vec<&str> = by_id(&responses, 2)["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(tools.contains(&"ui_inspect"));
    assert!(tools.contains(&"ui_screenshot"));
    assert_eq!(
        by_id(&responses, 3)["result"]["structuredContent"]["status"],
        "ready"
    );
    assert_eq!(
        by_id(&responses, 4)["result"]["structuredContent"]["assets"],
        json!([])
    );
    assert_eq!(by_id(&responses, 5)["result"]["isError"], true);
    assert_eq!(
        by_id(&responses, 6)["result"]["resources"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Non-lazy bridge start against an unreachable GUI exits with a clear operation error.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let unused = probe.local_addr().unwrap();
    drop(probe);
    let unreachable = run(
        &[
            "mcp",
            "--bridge",
            &unused.to_string(),
            "--control-token-file",
            &token_text,
        ],
        Some(""),
    );
    assert_eq!(unreachable.code, 1);
    assert!(
        unreachable.stderr.contains("cannot reach"),
        "stderr: {}",
        unreachable.stderr
    );
    assert!(unreachable.stdout.is_empty());
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn direct_cli_commands_work_headlessly() {
    let out = temp_dir("direct");
    let basic = fixture("models/basic/basic.mdl");
    let basic_text = basic.to_string_lossy().to_string();

    let info = run(&["info", &basic_text], None);
    assert_eq!(info.code, 0, "stderr: {}", info.stderr);
    assert!(info.stdout.contains("model: basic.mdl"));
    assert!(info.stdout.contains("counts: bones=1"));
    assert!(info.stdout.contains("sequences: 0:idle"));

    let info_json = run(&["info", &basic_text, "--json"], None);
    assert_eq!(info_json.code, 0, "stderr: {}", info_json.stderr);
    let value: Value = serde_json::from_str(&info_json.stdout).unwrap();
    assert_eq!(value["name"], "basic.mdl");
    assert_eq!(value["counts"]["textures"], 1);

    let validate = run(&["validate", &basic_text], None);
    assert_eq!(validate.code, 0, "stderr: {}", validate.stderr);
    assert!(validate.stdout.contains("valid: basic.mdl"));

    let invalid_file = out.join("corrupt.mdl");
    std::fs::write(&invalid_file, b"IDST\xff\xff\xff\xffnot-a-model").unwrap();
    let invalid = run(&["validate", &invalid_file.to_string_lossy()], None);
    assert_eq!(invalid.code, 1);
    assert!(invalid.stderr.contains("failed to open") || invalid.stderr.contains("error"));

    let qc_out = out.join("model.qc");
    let qc = run(&["qc", &basic_text, "-o", &qc_out.to_string_lossy()], None);
    assert_eq!(qc.code, 0, "stderr: {}", qc.stderr);
    let qc_text = std::fs::read_to_string(&qc_out).unwrap();
    assert!(qc_text.contains("nodes"));
    assert!(qc.stdout.contains("wrote"));

    let qc_stdout = run(&["qc", &basic_text], None);
    assert_eq!(qc_stdout.code, 0);
    assert!(qc_stdout.stdout.contains("== Bones =="));

    let render_out = out.join("render.png");
    let render = run(
        &[
            "render",
            &basic_text,
            "-o",
            &render_out.to_string_lossy(),
            "--width",
            "32",
            "--height",
            "24",
            "--format",
            "png",
        ],
        None,
    );
    assert_eq!(render.code, 0, "stderr: {}", render.stderr);
    let png = std::fs::read(&render_out).unwrap();
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    assert_eq!((width, height), (32, 24));
    assert!(render.stdout.contains("rendered 32x24"));

    let webp_out = out.join("render.webp");
    let webp = run(
        &[
            "render",
            &basic_text,
            "-o",
            &webp_out.to_string_lossy(),
            "--width",
            "16",
            "--height",
            "16",
            "--transparent",
            "--skin",
            "0",
        ],
        None,
    );
    assert_eq!(webp.code, 0, "stderr: {}", webp.stderr);
    let webp_bytes = std::fs::read(&webp_out).unwrap();
    assert_eq!(&webp_bytes[0..4], b"RIFF");
    assert_eq!(&webp_bytes[8..12], b"WEBP");

    let missing_out = run(&["qc", &basic_text, "-o"], None);
    assert_eq!(missing_out.code, 2);
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn render_cli_accepts_camera_mode_flags_and_batch_jobs() {
    let out = temp_dir("render-flags");
    let visual = fixture("visual/models/visual/visual.mdl");
    let visual_text = visual.to_string_lossy().to_string();

    let png_a = out.join("a.png");
    let base = run(
        &[
            "render",
            &visual_text,
            "-o",
            &png_a.to_string_lossy(),
            "--width",
            "64",
            "--height",
            "64",
            "--camera",
            "200,10,90,0,0,5",
            "--mode",
            "texture_shaded",
            "--display-flags",
            "bones,axes",
            "--background",
            "#112233",
            "--ground",
            "--shadow",
            "--fov",
            "40",
        ],
        None,
    );
    assert_eq!(base.code, 0, "stderr: {}", base.stderr);
    let png_b = out.join("b.png");
    let wire = run(
        &[
            "render",
            &visual_text,
            "-o",
            &png_b.to_string_lossy(),
            "--width",
            "64",
            "--height",
            "64",
            "--camera",
            "200,10,90,0,0,5",
            "--mode",
            "wireframe",
            "--yaw",
            "220",
            "--pitch",
            "15",
            "--distance",
            "100",
            "--target",
            "0,0,5",
            "--no-ground",
            "--no-shadow",
            "--background",
            "0.1,0.2,0.3,1",
        ],
        None,
    );
    assert_eq!(wire.code, 0, "stderr: {}", wire.stderr);
    let bytes_a = std::fs::read(&png_a).unwrap();
    let bytes_b = std::fs::read(&png_b).unwrap();
    assert_eq!(&bytes_a[0..8], b"\x89PNG\r\n\x1a\n");
    assert_ne!(bytes_a, bytes_b);

    for args in [
        vec!["--mode", "bogus"],
        vec!["--display-flags", "bogus"],
        vec!["--camera", "1,2,3"],
        vec!["--camera-kind", "bogus"],
    ] {
        let mut full = vec!["render", visual_text.as_str(), "-o", "unused.png"];
        full.extend(args.iter().copied());
        let output = run(&full, None);
        assert_eq!(output.code, 2, "args {full:?}: stderr={}", output.stderr);
    }

    let jobs_file = out.join("jobs.json");
    let out1 = out.join("batch1.png");
    let out2 = out.join("batch2.webp");
    let jobs = json!({
        "jobs": [
            {
                "model": visual_text,
                "out": out1.to_string_lossy(),
                "width": 32,
                "height": 32,
                "camera": { "kind": "arc_ball", "yaw": 200, "pitch": 10, "distance": 90, "target": [0, 0, 5] },
                "render_mode": "texture_shaded"
            },
            {
                "model": visual_text,
                "out": out2.to_string_lossy(),
                "width": 24,
                "height": 24,
                "mode": "wireframe",
                "display_flags": ["bones"]
            }
        ]
    });
    std::fs::write(&jobs_file, serde_json::to_string(&jobs).unwrap()).unwrap();
    let batch = run(&["render", "--batch", &jobs_file.to_string_lossy()], None);
    assert_eq!(
        batch.code, 0,
        "stderr: {} stdout: {}",
        batch.stderr, batch.stdout
    );
    let lines: Vec<Value> = batch
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["ok"], true, "{batch:?}");
    assert_eq!(lines[1]["ok"], true, "{batch:?}");
    assert_eq!(lines[0]["width"], 32);
    assert_eq!(lines[1]["format"], "webp");
    assert_eq!(&std::fs::read(&out1).unwrap()[0..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&std::fs::read(&out2).unwrap()[0..4], b"RIFF");

    // A failing job is reported as JSON and does not stop later jobs; exit code is 1.
    let bad_out = out.join("bad.png");
    let good_out = out.join("good.png");
    let partial = out.join("partial.json");
    let jobs = json!({
        "jobs": [
            { "model": "does-not-exist.mdl", "out": bad_out.to_string_lossy(), "width": 16, "height": 16 },
            { "model": visual_text, "out": good_out.to_string_lossy(), "width": 16, "height": 16 }
        ]
    });
    std::fs::write(&partial, serde_json::to_string(&jobs).unwrap()).unwrap();
    let batch = run(&["render", "--batch", &partial.to_string_lossy()], None);
    assert_eq!(batch.code, 1);
    let lines: Vec<Value> = batch
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["ok"], false);
    assert!(
        lines[0]["error"]
            .as_str()
            .unwrap()
            .contains("failed to open")
    );
    assert_eq!(lines[1]["ok"], true);
    assert!(good_out.is_file());
    assert!(!bad_out.exists());

    // `-` reads the job list from stdin.
    let stdin_out = out.join("stdin.png");
    let stdin_jobs = json!({
        "jobs": [
            { "model": visual_text, "out": stdin_out.to_string_lossy(), "width": 16, "height": 16 }
        ]
    });
    let batch = run(
        &["render", "--batch", "-"],
        Some(&serde_json::to_string(&stdin_jobs).unwrap()),
    );
    assert_eq!(
        batch.code, 0,
        "stderr: {} stdout: {}",
        batch.stderr, batch.stdout
    );
    let lines: Vec<Value> = batch
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["ok"], true);
    assert!(stdin_out.is_file());

    let usage = run(&["render", "--batch"], None);
    assert_eq!(usage.code, 2);
    let usage = run(&["render", "--batch", "a", "b"], None);
    assert_eq!(usage.code, 2);
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn mcp_stdio_accepts_repeatable_read_roots() {
    let out = temp_dir("multi-read");
    let extra = out.join("extra");
    std::fs::create_dir_all(extra.join("nested")).unwrap();
    std::fs::copy(
        fixture("models/basic/basic.mdl"),
        extra.join("nested").join("basic.mdl"),
    )
    .unwrap();
    let fixtures = fixture("").to_string_lossy().to_string();
    let extra_text = extra.to_string_lossy().to_string();
    let out_text = out.to_string_lossy().to_string();
    let input = rpc_lines(&[
        tool_call(1, "model_open", json!({ "path": "models/multi/multi.mdl" })),
        tool_call(2, "model_open", json!({ "path": "nested/basic.mdl" })),
        tool_call(3, "model_list", json!({})),
    ]);
    let output = run(
        &[
            "mcp",
            "--automation-read-root",
            &fixtures,
            "--automation-read-root",
            &extra_text,
            "--automation-write-root",
            &out_text,
        ],
        Some(&input),
    );
    assert_eq!(output.code, 0, "stderr: {}", output.stderr);
    let responses = responses(&output.stdout);
    assert_eq!(responses.len(), 3);
    assert_eq!(
        by_id(&responses, 1)["result"]["structuredContent"]["name"],
        "multi.mdl"
    );
    assert_eq!(
        by_id(&responses, 2)["result"]["structuredContent"]["name"],
        "basic.mdl"
    );
    assert_eq!(
        by_id(&responses, 3)["result"]["structuredContent"]["assets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let _ = std::fs::remove_dir_all(&out);
}
