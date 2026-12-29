//! `hlam-cli` - full-headless console CLI for Half-Life Asset Manager.
//!
//! `hlam-cli mcp` serves MCP over stdio; `info`, `validate`, `qc` and `render` are direct
//! headless commands sharing the same core as the MCP tools. No Rune/UI dependency.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hlam_app::AppState;
use hlam_mcp::{
    Logger, MCP_HELP, McpArgs, ToolContext, ToolDone, ToolError, call_tool, parse_mcp_args,
    run_stdio,
};
use serde_json::{Value, json};

const CLI_HELP: &str = "\
Half-Life Asset Manager CLI - headless model tools and MCP server.

Usage:
  hlam-cli mcp [options]                 Run the MCP server on stdio (see `hlam-cli mcp --help`)
  hlam-cli info <model> [--json]         Compact model summary (--json for structured overview)
  hlam-cli validate <model>              Validate structure and roundtrip; exit 1 on errors
  hlam-cli qc <model> [-o <out.qc>]      Print or write generated QC data
  hlam-cli render <model> -o <out.png> [options]
                                         Headless render (see `hlam-cli render --help`)
  hlam-cli --version                     Show version
  hlam-cli --help                        Show this help

Direct commands operate only on the paths you pass them. The MCP server uses
--automation-read-root / --automation-write-root to confine file access.
Exit codes: 0 success, 1 operation failed, 2 usage error.";

const RENDER_HELP: &str = "\
Usage:
  hlam-cli render <model.mdl|.dol> -o <out.png|bmp|jpg|webp> [options]
  hlam-cli render --batch <jobs.json|->

Single render options:
  -o, --output <path>     Output image path (format from extension unless --format is given)
  --format <fmt>          png, bmp, jpg/jpeg or webp (defaults to output extension)
  --width <n>             Image width, clamped 16..4096 (default 1280)
  --height <n>            Image height, clamped 16..4096 (default 720)
  --sequence <i>          Sequence index (0-based, -1 for bind pose)
  --frame <f>             Animation frame
  --pose-skeleton         Render the unanimated skeleton pose
  --bodygroup <value>     Bodygroup value for bodypart 0
  --skin <i>              Skin family index
  --transparent           Transparent background (alpha)
  --mode <mode>           wireframe, flat_shaded, smooth_shaded or texture_shaded
  --camera <yaw,pitch,dist,tx,ty,tz>
                          Arc-ball camera override (degrees, model units, target point)
  --camera-kind <kind>    arc_ball, free_look or first_person
  --yaw <deg> --pitch <deg> --distance <d> --fov <deg> --target <x,y,z>
                          Individual camera overrides (override --camera fields)
  --display-flags <list>  Comma-separated overlays to enable exclusively:
                          ground,bones,hitboxes,attachments,bbox,cbox,normals,axes,origin,
                          crosshair,wireframe_overlay,eye_position,shadow
  --ground / --no-ground  Show/hide the ground plane
  --shadow / --no-shadow  Show/hide the ground shadow
  --background <#rrggbb|r,g,b[,a]>
                          Background color (#rrggbb or 0..1 channel values)
  --batch <jobs.json|->   Render jobs from JSON in one process with one cached GPU renderer.
                          Input: {\"jobs\":[{\"model\":\"a.mdl\",\"out\":\"a.png\", ...}]} or a
                          bare job array. Every job requires string `model` and `out`; the
                          remaining fields match render_view args (camera object, render_mode
                          or mode, sequence, frame, pose_skeleton, bodygroup, skin, display_flags
                          array, ground, shadow, background, transparent, width, height, format).
                          Output: one compact JSON object per job to stdout (no image data);
                          exit 1 if any job failed. Use '-' to read jobs from stdin.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(CliError::Usage(message)) => {
            eprintln!("hlam-cli: {message}");
            ExitCode::from(2)
        }
        Err(CliError::Operation(message)) => {
            eprintln!("hlam-cli: {message}");
            ExitCode::from(1)
        }
    }
}

enum CliError {
    Usage(String),
    Operation(String),
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    fn operation(message: impl Into<String>) -> Self {
        Self::Operation(message.into())
    }
}

fn run(args: &[String]) -> Result<ExitCode, CliError> {
    let Some(first) = args.first().map(String::as_str) else {
        print_help();
        return Ok(ExitCode::SUCCESS);
    };
    match first {
        "-h" | "--help" => {
            print_help();
            Ok(ExitCode::SUCCESS)
        }
        "--version" | "-V" => {
            println!("hlam-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        "mcp" => run_mcp(&args[1..]),
        "info" => run_info(&args[1..]),
        "validate" => run_validate(&args[1..]),
        "qc" => run_qc(&args[1..]),
        "render" => run_render(&args[1..]),
        other => Err(CliError::usage(format!(
            "unknown command '{other}' (try `hlam-cli --help`)"
        ))),
    }
}

fn print_help() {
    println!("{CLI_HELP}");
}

fn run_mcp(args: &[String]) -> Result<ExitCode, CliError> {
    let parsed: McpArgs = parse_mcp_args(args).map_err(CliError::usage)?;
    if parsed.help {
        println!("{MCP_HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    if parsed.version {
        println!("hlam-cli {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    let logger = Logger::new(parsed.log.clone());
    run_stdio(&parsed, logger).map_err(CliError::operation)?;
    Ok(ExitCode::SUCCESS)
}

fn tool_error(error: ToolError) -> CliError {
    match error {
        ToolError::InvalidParams(message) | ToolError::Execution(message) => {
            CliError::operation(message)
        }
    }
}

fn open_model(path: &str) -> Result<(AppState, ToolContext), CliError> {
    let path = Path::new(path);
    if !path.is_file() {
        return Err(CliError::operation(format!(
            "model file not found: {}",
            path.display()
        )));
    }
    let mut app = AppState::new();
    app.open_file(path)
        .map_err(|err| CliError::operation(format!("failed to open {}: {err}", path.display())))?;
    Ok((app, ToolContext::default()))
}

fn call(
    app: &mut AppState,
    ctx: &mut ToolContext,
    name: &str,
    arguments: Value,
) -> Result<ToolDone, CliError> {
    call_tool(app, ctx, name, Some(&arguments)).map_err(tool_error)
}

fn run_info(args: &[String]) -> Result<ExitCode, CliError> {
    let mut json_out = false;
    let mut model: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "--json" => json_out = true,
            "-h" | "--help" => {
                println!("Usage: hlam-cli info <model> [--json]");
                return Ok(ExitCode::SUCCESS);
            }
            other if other.starts_with('-') => {
                return Err(CliError::usage(format!(
                    "unknown option '{other}' for `hlam-cli info` (try --help)"
                )));
            }
            other => {
                if model.is_some() {
                    return Err(CliError::usage(
                        "`hlam-cli info` expects exactly one model path",
                    ));
                }
                model = Some(other.to_string());
            }
        }
    }
    let model = model.ok_or_else(|| CliError::usage("usage: hlam-cli info <model> [--json]"))?;
    let (mut app, mut ctx) = open_model(&model)?;
    let done = call(&mut app, &mut ctx, "model_overview", json!({}))?;
    if json_out {
        let text = serde_json::to_string_pretty(&done.structured)
            .map_err(|err| CliError::operation(err.to_string()))?;
        println!("{text}");
        return Ok(ExitCode::SUCCESS);
    }
    let value = &done.structured;
    let name = value["name"].as_str().unwrap_or("");
    let model_type = value["type"].as_str().unwrap_or("");
    let counts = &value["counts"];
    println!("model: {name}");
    println!("type: {model_type}");
    println!("flags: {}", value["flags"]);
    println!(
        "counts: bones={} sequences={} events={} bodyparts={} submodels={} textures={} attachments={} hitboxes={} controllers={} pose_parameters={}",
        counts["bones"],
        counts["sequences"],
        counts["events"],
        counts["bodyparts"],
        counts["submodels"],
        counts["textures"],
        counts["attachments"],
        counts["hitboxes"],
        counts["controllers"],
        counts["pose_parameters"],
    );
    println!("eye_position: {}", value["eye_position"]);
    println!("bounding_min: {}", value["bounding_min"]);
    println!("bounding_max: {}", value["bounding_max"]);
    println!("clipping_min: {}", value["clipping_min"]);
    println!("clipping_max: {}", value["clipping_max"]);
    if let Some(sequences) = value["sequences"].as_array() {
        let labels: Vec<String> = sequences
            .iter()
            .map(|seq| format!("{}:{}", seq["index"], seq["label"].as_str().unwrap_or("")))
            .collect();
        if !labels.is_empty() {
            println!("sequences: {}", labels.join(", "));
        }
    }
    if let Some(textures) = value["textures"].as_array() {
        let names: Vec<String> = textures
            .iter()
            .map(|tex| {
                format!(
                    "{}:{} ({}x{})",
                    tex["index"],
                    tex["name"].as_str().unwrap_or(""),
                    tex["width"],
                    tex["height"]
                )
            })
            .collect();
        if !names.is_empty() {
            println!("textures: {}", names.join(", "));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_validate(args: &[String]) -> Result<ExitCode, CliError> {
    let mut model: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("Usage: hlam-cli validate <model>");
                return Ok(ExitCode::SUCCESS);
            }
            other if other.starts_with('-') => {
                return Err(CliError::usage(format!(
                    "unknown option '{other}' for `hlam-cli validate` (try --help)"
                )));
            }
            other => {
                if model.is_some() {
                    return Err(CliError::usage(
                        "`hlam-cli validate` expects exactly one model path",
                    ));
                }
                model = Some(other.to_string());
            }
        }
    }
    let model = model.ok_or_else(|| CliError::usage("usage: hlam-cli validate <model>"))?;
    let (mut app, mut ctx) = open_model(&model)?;
    let done = call(&mut app, &mut ctx, "model_validate", json!({}))?;
    let value = &done.structured;
    let valid = value["valid"].as_bool().unwrap_or(false);
    let name = value["name"].as_str().unwrap_or(&model);
    let errors = value["errors"].as_array().cloned().unwrap_or_default();
    let warnings = value["warnings"].as_array().cloned().unwrap_or_default();
    for warning in &warnings {
        if let Some(text) = warning.as_str() {
            println!("warning: {text}");
        }
    }
    for error in &errors {
        if let Some(text) = error.as_str() {
            println!("error: {text}");
        }
    }
    if valid {
        println!("valid: {name}");
        Ok(ExitCode::SUCCESS)
    } else {
        println!(
            "invalid: {name} ({} error{}, {} warning{})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            warnings.len(),
            if warnings.len() == 1 { "" } else { "s" }
        );
        Ok(ExitCode::from(1))
    }
}

fn run_qc(args: &[String]) -> Result<ExitCode, CliError> {
    let mut model: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut index = 0usize;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "-h" | "--help" => {
                println!("Usage: hlam-cli qc <model> [-o <out.qc>]");
                return Ok(ExitCode::SUCCESS);
            }
            "-o" | "--output" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| CliError::usage(format!("{arg} requires a path")))?;
                if output.is_some() {
                    return Err(CliError::usage("--output was given more than once"));
                }
                output = Some(PathBuf::from(value));
            }
            other if other.starts_with('-') => {
                return Err(CliError::usage(format!(
                    "unknown option '{other}' for `hlam-cli qc` (try --help)"
                )));
            }
            other => {
                if model.is_some() {
                    return Err(CliError::usage(
                        "`hlam-cli qc` expects exactly one model path",
                    ));
                }
                model = Some(other.to_string());
            }
        }
        index += 1;
    }
    let model = model.ok_or_else(|| CliError::usage("usage: hlam-cli qc <model> [-o <out.qc>]"))?;
    let (mut app, mut ctx) = open_model(&model)?;
    let done = call(&mut app, &mut ctx, "export_qc", json!({}))?;
    let qc = done.structured["qc"].as_str().unwrap_or("").to_string();
    if let Some(output) = output {
        if let Some(parent) = output.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| {
                CliError::operation(format!(
                    "failed to create output folder {}: {err}",
                    parent.display()
                ))
            })?;
        }
        std::fs::write(&output, qc.as_bytes()).map_err(|err| {
            CliError::operation(format!("failed to write {}: {err}", output.display()))
        })?;
        println!(
            "wrote {} bytes of QC data to {}",
            qc.len(),
            output.display()
        );
    } else {
        print!("{qc}");
    }
    Ok(ExitCode::SUCCESS)
}

fn run_render(args: &[String]) -> Result<ExitCode, CliError> {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{RENDER_HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    if args.first().map(String::as_str) == Some("--batch") {
        return run_render_batch(&args[1..]);
    }
    let mut model: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut format: Option<String> = None;
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    let mut sequence: Option<i32> = None;
    let mut frame: Option<f32> = None;
    let mut pose_skeleton = false;
    let mut bodygroup: Option<i32> = None;
    let mut skin: Option<i32> = None;
    let mut transparent = false;
    let mut render_mode: Option<String> = None;
    let mut display_flags: Option<Vec<String>> = None;
    let mut ground: Option<bool> = None;
    let mut shadow: Option<bool> = None;
    let mut background: Option<Value> = None;
    let mut camera_kind: Option<String> = None;
    let mut camera_yaw: Option<f32> = None;
    let mut camera_pitch: Option<f32> = None;
    let mut camera_distance: Option<f32> = None;
    let mut camera_fov: Option<f32> = None;
    let mut camera_target: Option<[f32; 3]> = None;
    let mut composite_camera = false;
    let mut index = 0usize;
    while index < args.len() {
        let arg = &args[index];
        let mut next_value = |flag: &str| -> Result<String, CliError> {
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| CliError::usage(format!("{flag} requires a value")))
        };
        match arg.as_str() {
            "-o" | "--output" => {
                let value = next_value(arg)?;
                if output.is_some() {
                    return Err(CliError::usage("--output was given more than once"));
                }
                output = Some(PathBuf::from(value));
            }
            "--format" => {
                let value = next_value(arg)?;
                if format.is_some() {
                    return Err(CliError::usage("--format was given more than once"));
                }
                format = Some(value);
            }
            "--width" => {
                let value = next_value(arg)?;
                width = Some(value.parse().map_err(|_| {
                    CliError::usage(format!("--width expects an integer, got '{value}'"))
                })?);
            }
            "--height" => {
                let value = next_value(arg)?;
                height = Some(value.parse().map_err(|_| {
                    CliError::usage(format!("--height expects an integer, got '{value}'"))
                })?);
            }
            "--sequence" => {
                let value = next_value(arg)?;
                sequence = Some(value.parse().map_err(|_| {
                    CliError::usage(format!("--sequence expects an integer, got '{value}'"))
                })?);
            }
            "--frame" => {
                let value = next_value(arg)?;
                let parsed: f32 = value.parse().map_err(|_| {
                    CliError::usage(format!("--frame expects a number, got '{value}'"))
                })?;
                if !parsed.is_finite() || parsed < 0.0 {
                    return Err(CliError::usage(
                        "--frame must be a non-negative finite number",
                    ));
                }
                frame = Some(parsed);
            }
            "--pose-skeleton" => pose_skeleton = true,
            "--bodygroup" => {
                let value = next_value(arg)?;
                bodygroup = Some(value.parse().map_err(|_| {
                    CliError::usage(format!("--bodygroup expects an integer, got '{value}'"))
                })?);
            }
            "--skin" => {
                let value = next_value(arg)?;
                skin = Some(value.parse().map_err(|_| {
                    CliError::usage(format!("--skin expects an integer, got '{value}'"))
                })?);
            }
            "--transparent" => transparent = true,
            "--mode" => {
                let value = next_value(arg)?;
                let normalized = value.trim().to_ascii_lowercase().replace(['-', ' '], "_");
                let canonical = match normalized.as_str() {
                    "wireframe" => "wireframe",
                    "flat_shaded" => "flat_shaded",
                    "smooth_shaded" => "smooth_shaded",
                    "texture_shaded" | "textured" | "texture" => "texture_shaded",
                    _ => {
                        return Err(CliError::usage(format!(
                            "--mode expects wireframe, flat_shaded, smooth_shaded or texture_shaded, got '{value}'"
                        )));
                    }
                };
                render_mode = Some(canonical.to_string());
            }
            "--camera" => {
                let value = next_value(arg)?;
                let numbers = parse_csv_numbers(&value, "--camera")?;
                if numbers.len() != 6 {
                    return Err(CliError::usage(
                        "--camera expects yaw,pitch,dist,target_x,target_y,target_z",
                    ));
                }
                camera_yaw = Some(numbers[0]);
                camera_pitch = Some(numbers[1]);
                camera_distance = Some(numbers[2]);
                camera_target = Some([numbers[3], numbers[4], numbers[5]]);
                composite_camera = true;
            }
            "--camera-kind" => {
                let value = next_value(arg)?;
                camera_kind = Some(parse_camera_kind(&value)?);
            }
            "--yaw" => {
                let value = next_value(arg)?;
                camera_yaw = Some(parse_f32_arg(&value, "--yaw")?);
            }
            "--pitch" => {
                let value = next_value(arg)?;
                camera_pitch = Some(parse_f32_arg(&value, "--pitch")?);
            }
            "--distance" | "--dist" => {
                let value = next_value(arg)?;
                camera_distance = Some(parse_f32_arg(&value, "--distance")?);
            }
            "--fov" => {
                let value = next_value(arg)?;
                camera_fov = Some(parse_f32_arg(&value, "--fov")?);
            }
            "--target" => {
                let value = next_value(arg)?;
                let numbers = parse_csv_numbers(&value, "--target")?;
                if numbers.len() != 3 {
                    return Err(CliError::usage("--target expects x,y,z"));
                }
                camera_target = Some([numbers[0], numbers[1], numbers[2]]);
            }
            "--display-flags" => {
                let value = next_value(arg)?;
                let mut flags = Vec::new();
                for part in value
                    .split([',', ' '])
                    .filter(|part| !part.trim().is_empty())
                {
                    flags.push(parse_display_flag(part.trim())?.to_string());
                }
                if flags.is_empty() {
                    return Err(CliError::usage(
                        "--display-flags requires at least one flag",
                    ));
                }
                display_flags = Some(flags);
            }
            "--ground" => ground = Some(true),
            "--no-ground" => ground = Some(false),
            "--shadow" => shadow = Some(true),
            "--no-shadow" => shadow = Some(false),
            "--background" => {
                let value = next_value(arg)?;
                background = Some(parse_background_arg(&value)?);
            }
            other if other.starts_with('-') => {
                return Err(CliError::usage(format!(
                    "unknown option '{other}' for `hlam-cli render` (try --help)"
                )));
            }
            other => {
                if model.is_some() {
                    return Err(CliError::usage(
                        "`hlam-cli render` expects exactly one model path",
                    ));
                }
                model = Some(other.to_string());
            }
        }
        index += 1;
    }
    let model = model
        .ok_or_else(|| CliError::usage("usage: hlam-cli render <model> -o <out.png> [options]"))?;
    let output = output.ok_or_else(|| {
        CliError::usage("`hlam-cli render` requires -o/--output <path> (try --help)")
    })?;
    let format = match format {
        Some(raw) => Some(raw.to_ascii_lowercase()),
        None => output
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase()),
    };
    let format = match format.as_deref() {
        Some("png") => "png".to_string(),
        Some("bmp") => "bmp".to_string(),
        Some("jpg") | Some("jpeg") => "jpg".to_string(),
        Some("webp") => "webp".to_string(),
        Some(other) => {
            return Err(CliError::usage(format!(
                "unsupported --format '{other}'; expected png, bmp, jpg or webp"
            )));
        }
        None => "png".to_string(),
    };
    let (mut app, mut ctx) = open_model(&model)?;
    let mut arguments = serde_json::Map::new();
    arguments.insert("format".to_string(), json!(format));
    if let Some(width) = width {
        arguments.insert("width".to_string(), json!(width));
    }
    if let Some(height) = height {
        arguments.insert("height".to_string(), json!(height));
    }
    if let Some(sequence) = sequence {
        arguments.insert("sequence".to_string(), json!(sequence));
    }
    if let Some(frame) = frame {
        arguments.insert("frame".to_string(), json!(frame));
    }
    if pose_skeleton {
        arguments.insert("pose_skeleton".to_string(), json!(true));
    }
    if let Some(bodygroup) = bodygroup {
        arguments.insert(
            "bodygroup".to_string(),
            json!({ "index": 0, "value": bodygroup }),
        );
    }
    if let Some(skin) = skin {
        arguments.insert("skin".to_string(), json!(skin));
    }
    if transparent {
        arguments.insert("transparent".to_string(), json!(true));
    }
    if let Some(mode) = render_mode {
        arguments.insert("render_mode".to_string(), json!(mode));
    }
    if let Some(flags) = display_flags {
        arguments.insert("display_flags".to_string(), json!(flags));
    }
    if let Some(ground) = ground {
        arguments.insert("ground".to_string(), json!(ground));
    }
    if let Some(shadow) = shadow {
        arguments.insert("shadow".to_string(), json!(shadow));
    }
    if let Some(background) = background {
        arguments.insert("background".to_string(), background);
    }
    let effective_kind = camera_kind.or_else(|| composite_camera.then(|| "arc_ball".to_string()));
    if effective_kind.is_some()
        || camera_yaw.is_some()
        || camera_pitch.is_some()
        || camera_distance.is_some()
        || camera_fov.is_some()
        || camera_target.is_some()
    {
        let mut camera = serde_json::Map::new();
        if let Some(kind) = effective_kind {
            camera.insert("kind".to_string(), json!(kind));
        }
        if let Some(v) = camera_yaw {
            camera.insert("yaw".to_string(), json!(v));
        }
        if let Some(v) = camera_pitch {
            camera.insert("pitch".to_string(), json!(v));
        }
        if let Some(v) = camera_distance {
            camera.insert("distance".to_string(), json!(v));
        }
        if let Some(v) = camera_fov {
            camera.insert("fov".to_string(), json!(v));
        }
        if let Some(v) = camera_target {
            camera.insert("target".to_string(), json!(v));
        }
        arguments.insert("camera".to_string(), Value::Object(camera));
    }
    let done = call(&mut app, &mut ctx, "render_view", Value::Object(arguments))?;
    let bytes = decode_render_image(&done)?;
    write_output(&output, &bytes)?;
    let width = done.structured["width"].as_u64().unwrap_or(0);
    let height = done.structured["height"].as_u64().unwrap_or(0);
    let polygons = done.structured["drawn_polygons"].as_u64().unwrap_or(0);
    println!(
        "rendered {width}x{height} {format} ({} bytes, {polygons} polygons) to {}",
        bytes.len(),
        output.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn parse_f32_arg(value: &str, flag: &str) -> Result<f32, CliError> {
    let parsed: f32 = value
        .parse()
        .map_err(|_| CliError::usage(format!("{flag} expects a number, got '{value}'")))?;
    if !parsed.is_finite() {
        return Err(CliError::usage(format!("{flag} must be a finite number")));
    }
    Ok(parsed)
}

fn parse_csv_numbers(value: &str, flag: &str) -> Result<Vec<f32>, CliError> {
    let mut out = Vec::new();
    for part in value
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        out.push(parse_f32_arg(part, flag)?);
    }
    if out.is_empty() {
        return Err(CliError::usage(format!("{flag} requires numbers")));
    }
    Ok(out)
}

fn parse_camera_kind(value: &str) -> Result<String, CliError> {
    let normalized: String = value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "arcball" => Ok("arc_ball".to_string()),
        "freelook" => Ok("free_look".to_string()),
        "firstperson" => Ok("first_person".to_string()),
        _ => Err(CliError::usage(format!(
            "--camera-kind expects arc_ball, free_look or first_person, got '{value}'"
        ))),
    }
}

fn parse_display_flag(value: &str) -> Result<&'static str, CliError> {
    let normalized: String = value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "ground" => Ok("ground"),
        "bones" => Ok("bones"),
        "hitboxes" => Ok("hitboxes"),
        "attachments" => Ok("attachments"),
        "bbox" => Ok("bbox"),
        "cbox" => Ok("cbox"),
        "normals" => Ok("normals"),
        "axes" => Ok("axes"),
        "origin" => Ok("origin"),
        "crosshair" => Ok("crosshair"),
        "wireframeoverlay" => Ok("wireframe_overlay"),
        "eyeposition" => Ok("eye_position"),
        "shadow" => Ok("shadow"),
        _ => Err(CliError::usage(format!(
            "unknown display flag '{value}' (try --help for the list)"
        ))),
    }
}

fn parse_background_arg(value: &str) -> Result<Value, CliError> {
    let trimmed = value.trim();
    if trimmed.starts_with('#') {
        return Ok(json!(trimmed));
    }
    let numbers = parse_csv_numbers(trimmed, "--background")?;
    if numbers.len() != 3 && numbers.len() != 4 {
        return Err(CliError::usage(
            "--background expects #rrggbb or r,g,b[,a] in 0..1",
        ));
    }
    for number in &numbers {
        if !(0.0..=1.0).contains(number) {
            return Err(CliError::usage(
                "--background channel values must be between 0 and 1",
            ));
        }
    }
    Ok(json!(numbers))
}

fn decode_render_image(done: &ToolDone) -> Result<Vec<u8>, CliError> {
    let image_data = done.content.iter().find_map(|block| match block {
        hlam_mcp::ToolContent::Image { data, .. } => Some(data.clone()),
        _ => None,
    });
    let Some(image_data) = image_data else {
        return Err(CliError::operation("render_view did not return an image"));
    };
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(image_data)
        .map_err(|err| CliError::operation(format!("failed to decode rendered image: {err}")))
}

fn write_output(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            CliError::operation(format!(
                "failed to create output folder {}: {err}",
                parent.display()
            ))
        })?;
    }
    std::fs::write(path, bytes)
        .map_err(|err| CliError::operation(format!("failed to write {}: {err}", path.display())))
}

fn run_render_batch(args: &[String]) -> Result<ExitCode, CliError> {
    let Some(source) = args.first() else {
        return Err(CliError::usage(
            "usage: hlam-cli render --batch <jobs.json|->",
        ));
    };
    if args.len() != 1 {
        return Err(CliError::usage(
            "`hlam-cli render --batch` expects exactly one jobs path (or - for stdin)",
        ));
    }
    let text = if source == "-" {
        use std::io::Read as _;
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|err| CliError::operation(format!("failed to read batch stdin: {err}")))?;
        text
    } else {
        std::fs::read_to_string(source).map_err(|err| {
            CliError::operation(format!("failed to read batch file {source}: {err}"))
        })?
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|err| CliError::operation(format!("invalid batch JSON: {err}")))?;
    let jobs = match &value {
        Value::Array(jobs) => jobs,
        Value::Object(map) => map
            .get("jobs")
            .and_then(Value::as_array)
            .ok_or_else(|| CliError::operation("batch JSON object requires a `jobs` array"))?,
        _ => {
            return Err(CliError::operation(
                "batch JSON must be an object with `jobs` or a bare job array",
            ));
        }
    };
    if jobs.is_empty() {
        return Err(CliError::operation("batch JSON `jobs` must not be empty"));
    }
    let mut app = AppState::new();
    let mut ctx = ToolContext::default();
    let mut failures = 0usize;
    for (index, job) in jobs.iter().enumerate() {
        let Some(object) = job.as_object() else {
            println!(
                "{}",
                json!({ "index": index, "ok": false, "error": "job must be a JSON object" })
            );
            failures += 1;
            continue;
        };
        let Some(model) = object.get("model").and_then(Value::as_str) else {
            println!(
                "{}",
                json!({ "index": index, "ok": false, "error": "job requires string `model`" })
            );
            failures += 1;
            continue;
        };
        let Some(out) = object.get("out").and_then(Value::as_str) else {
            println!(
                "{}",
                json!({ "index": index, "ok": false, "model": model, "error": "job requires string `out`" })
            );
            failures += 1;
            continue;
        };
        let mut arguments = object.clone();
        arguments.remove("model");
        arguments.remove("out");
        // Jobs always render the model named by `model`; do not let a stale asset_id pick
        // another open model. `mode` is accepted as a CLI-friendly alias for `render_mode`.
        arguments.remove("asset_id");
        if let Some(mode) = arguments.remove("mode")
            && !arguments.contains_key("render_mode")
        {
            arguments.insert("render_mode".to_string(), mode);
        }
        if !arguments.contains_key("format")
            && let Some(ext) = Path::new(out)
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.to_ascii_lowercase())
        {
            let format = match ext.as_str() {
                "png" => Some("png"),
                "bmp" => Some("bmp"),
                "jpg" | "jpeg" => Some("jpg"),
                "webp" => Some("webp"),
                _ => None,
            };
            if let Some(format) = format {
                arguments.insert("format".to_string(), json!(format));
            }
        }
        let result = (|| -> Result<(Vec<u8>, Value), CliError> {
            let id = app
                .open_file(model)
                .map_err(|err| CliError::operation(format!("failed to open {model}: {err}")))?;
            app.set_active(Some(id));
            let done = call(&mut app, &mut ctx, "render_view", Value::Object(arguments))?;
            let bytes = decode_render_image(&done)?;
            write_output(Path::new(out), &bytes)?;
            Ok((bytes, done.structured))
        })();
        match result {
            Ok((bytes, metadata)) => {
                println!(
                    "{}",
                    json!({
                        "index": index,
                        "ok": true,
                        "model": model,
                        "out": out,
                        "width": metadata["width"],
                        "height": metadata["height"],
                        "format": metadata["format"],
                        "drawn_polygons": metadata["drawn_polygons"],
                        "bytes": bytes.len(),
                    })
                );
            }
            Err(CliError::Operation(message)) => {
                println!(
                    "{}",
                    json!({ "index": index, "ok": false, "model": model, "out": out, "error": message })
                );
                failures += 1;
            }
            Err(CliError::Usage(message)) => {
                println!(
                    "{}",
                    json!({ "index": index, "ok": false, "model": model, "out": out, "error": message })
                );
                failures += 1;
            }
        }
    }
    if failures > 0 {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}
