//! Workspace task runner for HLAM (`cargo xtask <command>`).
//!
//! Commands: `verify`, `goldens --check <set>`, `diff-visual --set <set>`,
//! `ui-headless --flow <flow>`, `bench --check <bench>`, `fuzz --target <mdl|dol> --secs <n>`.

#![forbid(unsafe_code)]

mod fuzz;
mod goldens;
mod visual;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("verify") => verify(),
        Some("goldens") => goldens_cmd(&args[1..]),
        Some("diff-visual") => diff_visual_cmd(&args[1..]),
        Some("ui-headless") => ui_headless_cmd(&args[1..]),
        Some("bench") => bench_cmd(&args[1..]),
        Some("fuzz") => fuzz_cmd(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            print_help();
            Ok(())
        }
        Some(other) => Err(format!(
            "unknown command '{other}' (try `cargo xtask --help`)"
        )),
    }
}

fn print_help() {
    println!("usage: cargo xtask <command>");
    println!("  verify                          fmt + clippy + workspace tests");
    println!("  goldens --check <set>           compare Rust tool output with frozen goldens");
    println!("  diff-visual --set <set>         visual reference comparison");
    println!(
        "  ui-headless --flow <flow>       headless Rune UI flow (boot, file-menu, tabs, dock, viewport, timeline, all)"
    );
    println!("  bench --check <bench>           performance threshold checks");
    println!("  fuzz --target <mdl|dol> --secs <n>  parser fuzz loop");
}

fn verify() -> Result<(), String> {
    let root = workspace_root();
    let result: Result<(), String> = (|| {
        step("cargo fmt --check", || {
            cargo(&["fmt", "--all", "--", "--check"])
        })?;
        step("cargo clippy", || {
            cargo(&[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ])
        })?;
        step("cargo test", || cargo(&["test", "--workspace"]))?;
        Ok(())
    })();
    let out_dir = root.join("target").join("xtask");
    let _ = fs::create_dir_all(&out_dir);
    let status = if result.is_ok() { "ok" } else { "failed" };
    let _ = fs::write(
        out_dir.join("verify.json"),
        format!("{{\"schema\":1,\"command\":\"verify\",\"status\":\"{status}\"}}\n"),
    );
    result?;
    println!("verify: OK");
    Ok(())
}

fn goldens_cmd(args: &[String]) -> Result<(), String> {
    let root = workspace_root();
    match args {
        [flag, set] if flag == "--check" => goldens::check(&root, set),
        _ => Err("usage: cargo xtask goldens --check <set>".to_string()),
    }
}

fn diff_visual_cmd(args: &[String]) -> Result<(), String> {
    let mut set: Option<&str> = None;
    let mut generate = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--set" => set = iter.next().map(String::as_str),
            "--generate" => generate = true,
            other => return Err(format!("unknown diff-visual argument '{other}'")),
        }
    }
    let set =
        set.ok_or_else(|| "usage: cargo xtask diff-visual --set <set> [--generate]".to_string())?;
    visual::run(&workspace_root(), set, generate)
}

const UI_FLOWS: &[&str] = &[
    "boot",
    "file-menu",
    "tabs",
    "dock",
    "viewport",
    "timeline",
    "panels-scene",
    "sequences",
    "bodyparts",
    "textures",
    "bones",
    "cameras",
    "timeline-full",
    "validation",
    "panels-p1",
    "files",
    "dialogs",
    "options",
    "gameconfigs",
    "external",
];

struct ScriptBuilder {
    t: f64,
    events: Vec<String>,
}

impl ScriptBuilder {
    fn new() -> Self {
        Self {
            t: 0.1,
            events: Vec::new(),
        }
    }

    fn wait(&mut self, dt: f64) {
        self.t += dt;
    }

    fn event(&mut self, json: String) {
        self.events.push(json);
    }

    fn menu(&mut self, id: &str) {
        let t = self.t;
        self.event(format!("{{\"t\":{t},\"menu\":\"{id}\"}}"));
        self.t += 0.2;
    }

    fn tap(&mut self, key: &str) {
        let t = self.t;
        self.event(format!("{{\"t\":{t},\"type\":\"tap\",\"key\":\"{key}\"}}"));
        self.t += 0.18;
    }

    fn drag_to(&mut self, key: &str, to: &str, dur: f64) {
        let t = self.t;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"drag\",\"key\":\"{key}\",\"to\":\"{to}\",\"dur\":{dur}}}"
        ));
        self.t += dur + 0.2;
    }

    fn scroll(&mut self, key: &str, dy: f32) {
        let t = self.t;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"scroll\",\"key\":\"{key}\",\"dx\":0,\"dy\":{dy},\"dur\":0.1}}"
        ));
        self.wait(0.4);
    }

    fn open(&mut self, path: &Path) {
        self.menu("file-open");
        let t = self.t;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"file-dialog\",\"path\":\"{}\"}}",
            json_path(path)
        ));
        self.t += 0.25;
    }

    fn answer_dialog(&mut self, path: &Path) {
        let t = self.t;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"file-dialog\",\"path\":\"{}\"}}",
            json_path(path)
        ));
        self.t += 0.25;
    }

    fn select_input_text(&mut self, key: &str) {
        let t = self.t;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"triple-click\",\"key\":\"input-{key}\"}}"
        ));
        self.t += 0.6;
    }

    fn field(&mut self, key: &str, text: &str) {
        self.select_input_text(key);
        let t = self.t;
        let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
        let chars = text.chars().count().max(1) as f64;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"type\",\"text\":\"{escaped}\",\"every\":0.01}}"
        ));
        self.t += chars * 0.012 + 0.12;
        self.tap(&format!("apply-{key}"));
    }

    fn type_into(&mut self, key: &str, text: &str) {
        self.select_input_text(key);
        let t = self.t;
        let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
        let chars = text.chars().count().max(1) as f64;
        self.event(format!(
            "{{\"t\":{t},\"type\":\"type\",\"text\":\"{escaped}\",\"every\":0.01}}"
        ));
        self.t += chars * 0.012 + 0.12;
    }

    fn finish(self, extra: f64) -> (String, f64) {
        (format!("[{}]", self.events.join(",")), self.t + extra)
    }
}

struct FlowCase {
    name: &'static str,
    script: String,
    at: f64,
    has: Vec<String>,
    lacks: Vec<String>,
    min_png_bytes: usize,
    extra_args: Vec<String>,
}

impl FlowCase {
    fn new(name: &'static str, script: String, at: f64) -> Self {
        Self {
            name,
            script,
            at,
            has: Vec::new(),
            lacks: Vec::new(),
            min_png_bytes: 1024,
            extra_args: Vec::new(),
        }
    }

    fn arg(mut self, arg: &str) -> Self {
        self.extra_args.push(arg.to_string());
        self
    }

    fn has(mut self, value: &str) -> Self {
        self.has.push(value.to_string());
        self
    }

    fn lacks(mut self, value: &str) -> Self {
        self.lacks.push(value.to_string());
        self
    }

    fn min_png(mut self, bytes: usize) -> Self {
        self.min_png_bytes = bytes;
        self
    }
}

fn json_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace('"', "\\\"")
}

fn open_events(t: f64, path: &Path) -> String {
    format!(
        "{{\"t\":{t},\"menu\":\"file-open\"}},{{\"t\":{},\"type\":\"file-dialog\",\"path\":\"{}\"}}",
        t + 0.1,
        json_path(path)
    )
}

fn fixture_mdl(root: &Path, name: &str) -> PathBuf {
    root.join("fixtures")
        .join("models")
        .join(name)
        .join(format!("{name}.mdl"))
}

fn visual_mdl(root: &Path, name: &str) -> PathBuf {
    root.join("fixtures")
        .join("visual")
        .join("models")
        .join(name)
        .join(format!("{name}.mdl"))
}

fn flow_cases(root: &Path, scratch: &Path, flow: &str) -> Result<Vec<FlowCase>, String> {
    match flow {
        "boot" => Ok(vec![FlowCase::new("boot", "[]".to_string(), 0.2)
            .has("\"key\": \"window-title\"")
            .has("\"key\": \"viewport-empty\"")
            .has("\"key\": \"dock-tab-Scene\"")
            .has("\"key\": \"panel-body-Scene\"")
            .has("No asset loaded")]),
        "file-menu" => {
            let dir = scratch.join("ui-file-menu");
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir)
                .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
            let work = dir.join("work.mdl");
            let saved = dir.join("saved.mdl");
            fs::copy(fixture_mdl(root, "basic"), &work)
                .map_err(|err| format!("cannot copy fixture: {err}"))?;
            let script = format!(
                "[{},{{\"t\":0.4,\"menu\":\"file-save\"}},{{\"t\":0.6,\"menu\":\"file-save-as\"}},{{\"t\":0.7,\"type\":\"file-dialog\",\"path\":\"{}\"}},{{\"t\":0.9,\"menu\":\"file-close\"}},{{\"t\":1.0,\"menu\":\"file-recent-0\"}},{{\"t\":1.2,\"type\":\"tap\",\"key\":\"dock-tab-Messages\"}}]",
                open_events(0.1, &work),
                json_path(&saved)
            );
            let cases = vec![FlowCase::new("file-menu", script, 1.5)
                .has("\"key\": \"dock-tab-Messages\"")
                .has("Loaded asset")
                .has("Saved asset")
                .has("saved.mdl - Half-Life Asset Manager")
                .has("\"key\": \"panel-body-Messages\"")
                .min_png(20000)];
            Ok(cases)
        }
        "tabs" => {
            let script = format!(
                "[{}, {},{{\"t\":0.6,\"type\":\"tap\",\"key\":\"asset-tab-0\"}},{{\"t\":0.7,\"type\":\"tap\",\"key\":\"asset-tab-1\"}},{{\"t\":0.8,\"type\":\"tap\",\"key\":\"ctrl-play\"}},{{\"t\":0.9,\"type\":\"tap\",\"key\":\"ctrl-seq-next\"}},{{\"t\":1.0,\"type\":\"tap\",\"key\":\"ctrl-camera\"}},{{\"t\":1.1,\"type\":\"tap\",\"key\":\"ctrl-bodygroup-0\"}},{{\"t\":1.2,\"type\":\"tap\",\"key\":\"ctrl-skin\"}}]",
                open_events(0.1, &fixture_mdl(root, "basic")),
                open_events(0.3, &fixture_mdl(root, "multi"))
            );
            Ok(vec![FlowCase::new("tabs", script, 1.5)
                .has("\"key\": \"asset-tab-0\"")
                .has("\"key\": \"asset-tab-1\"")
                .has("multi.mdl - Half-Life Asset Manager")
                .has("Camera: Free Look")
                .has("Seq 1: two")
                .has("upper: 1")
                .has("Skin 1")
                .has("\"text\": \"Paused\"")
                .min_png(20000)])
        }
        "dock" => Ok(vec![
            FlowCase::new(
                "hidden",
                "[{\"t\":0.1,\"type\":\"tap\",\"key\":\"dock-hide-Scene\"}]".to_string(),
                1.0,
            )
            .lacks("\"key\": \"panel-body-Scene\"")
            .lacks("\"key\": \"dock-tab-Scene\""),
            FlowCase::new(
                "restore",
                "[{\"t\":0.1,\"type\":\"tap\",\"key\":\"dock-hide-Scene\"},{\"t\":0.3,\"menu\":\"view-panel-Scene\"}]".to_string(),
                0.6,
            )
            .has("\"key\": \"panel-body-Scene\""),
            FlowCase::new(
                "dragdrop",
                "[{\"t\":0.1,\"type\":\"drag\",\"key\":\"dock-tab-Model-Display\",\"to\":\"dock-group-Cameras\",\"dur\":0.3}]".to_string(),
                1.4,
            )
            .has("\"key\": \"panel-body-Model-Display\"")
            .lacks("\"key\": \"panel-body-Cameras\""),
            FlowCase::new(
                "reset",
                "[{\"t\":0.1,\"type\":\"tap\",\"key\":\"dock-hide-Scene\"},{\"t\":0.3,\"menu\":\"view-reset-layout\"}]".to_string(),
                0.6,
            )
            .has("\"key\": \"panel-body-Scene\"")
            .has("\"key\": \"dock-tab-Lighting\""),
        ]),
        "viewport" => Ok(vec![FlowCase::new(
            "viewport",
            format!(
                "[{}]",
                open_events(0.1, &visual_mdl(root, "visual"))
            ),
            2.0,
        )
        .has("\"key\": \"viewport-slot\"")
        .has("\"key\": \"asset-tab-0\"")
        .has("visual.mdl - Half-Life Asset Manager")
        .min_png(50000)]),
        "timeline" => Ok(vec![
            FlowCase::new(
                "scrub",
                format!(
                    "[{},{{\"t\":0.3,\"type\":\"tap\",\"key\":\"timeline-play\"}},{{\"t\":0.4,\"type\":\"drag\",\"key\":\"timeline-track\",\"to\":\"timeline-frame\",\"dur\":0.2}}]",
                    open_events(0.1, &fixture_mdl(root, "multi"))
                ),
                0.9,
            )
            .has("\"text\": \"Paused\"")
            .has("\"key\": \"timeline-track\"")
            .has("\"key\": \"timeline-frame\"")
            .has("Frame 1.0 / 1"),
            FlowCase::new(
                "play",
                format!(
                    "[{},{{\"t\":0.6,\"type\":\"tap\",\"key\":\"timeline-play\"}}]",
                    open_events(0.1, &fixture_mdl(root, "multi"))
                ),
                0.9,
            )
            .has("\"text\": \"Paused\"")
            .has("\"key\": \"timeline-frame\"")
            .lacks("Frame 0.0 / 1"),
        ]),
        "panels-scene" => {
            let mut scene = ScriptBuilder::new();
            scene.open(&fixture_mdl(root, "multi"));
            scene.tap("mode-Wireframe");
            scene.tap("flag-bones");
            scene.tap("flag-hitboxes");
            scene.tap("flag-eye");
            let (scene_script, scene_at) = scene.finish(0.8);
            let mut display = ScriptBuilder::new();
            display.open(&fixture_mdl(root, "multi"));
            display.tap("dock-tab-Model-Display");
            display.tap("display-mode-smooth");
            display.tap("display-backface");
            display.tap("display-chromify");
            display.tap("display-attach-colors");
            let (display_script, display_at) = display.finish(0.8);
            Ok(vec![
                FlowCase::new("scene", scene_script, scene_at)
                    .has("\"key\": \"panel-body-Scene\"")
                    .has("Mode: Wireframe | Ground: Off | Bones: On | Hitboxes: On | Attachments: Off | Eye: On | BBox: Off | Crosshair: Off | Shadow: Off"),
                FlowCase::new("model-display", display_script, display_at)
                    .has("\"key\": \"panel-body-Model-Display\"")
                    .has("Mode: SmoothShaded | Backface: Off | Chromify: On | Attachment colors: On | Overlay: Off")
                    .has("Mode: SmoothShaded"),
            ])
        }
        "sequences" => {
            let mut s = ScriptBuilder::new();
            s.open(&fixture_mdl(root, "multi"));
            s.tap("dock-tab-Sequences");
            s.field("seq_label", "edited");
            s.field("seq_fps", "48");
            s.tap("seq-looping");
            s.scroll("panel-body-Sequences", -260.0);
            s.tap("event-select-1");
            s.field("event_id", "777");
            s.field("event_frame", "1");
            s.tap("event-add");
            s.menu("edit-undo");
            s.menu("edit-redo");
            let (script, at) = s.finish(1.0);
            Ok(vec![FlowCase::new("sequences", script, at)
                .has("\"key\": \"panel-body-Sequences\"")
                .has("0: edited")
                .has("1: frame 1 id 777")
                .has("Seq 0: edited | FPS 48.00 | Flags 0x0 | Frames 2 | Events 3 | Selected event 2")])
        }
        "bodyparts" => {
            let mut s = ScriptBuilder::new();
            s.open(&fixture_mdl(root, "multi"));
            s.tap("dock-tab-Body-Parts");
            s.tap("body-0-1");
            s.tap("skin-1");
            s.field("submodel_name", "upper_renamed");
            let (script, at) = s.finish(0.8);
            Ok(vec![FlowCase::new("bodyparts", script, at)
                .has("\"key\": \"panel-body-Body-Parts\"")
                .has("Body: upper=1, lower=0 | Skin 1 | Model 0:1 upper_renamed")
                .has("upper: 1")
                .has("Skin 1")])
        }
        "textures" => {
            let dir = scratch.join("ui-textures");
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir)
                .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
            let exported = dir.join("exported.png");
            let mut s = ScriptBuilder::new();
            s.open(&fixture_mdl(root, "multi"));
            s.tap("dock-tab-Textures");
            s.field("texture_name", "multi_renamed.bmp");
            s.tap("tex-flag-fullbright");
            s.tap("tex-flag-masked");
            s.scroll("panel-body-Textures", -320.0);
            s.tap("texture-chromify");
            s.tap("texture-overlay-uv");
            s.field("top_color", "128");
            s.field("bottom_color", "64");
            s.tap("texture-export");
            s.answer_dialog(&exported);
            s.tap("texture-import");
            s.answer_dialog(&exported);
            let (script, at) = s.finish(1.2);
            Ok(vec![FlowCase::new("textures", script, at)
                .has("\"key\": \"panel-body-Textures\"")
                .has("\"key\": \"texture-preview\"")
                .has("Texture 0: multi_renamed.bmp | 16x16 | Flags 0x44 | Chromify: On | Overlay: On | Colormap 128..64")])
        }
        "bones" => {
            let mut bones = ScriptBuilder::new();
            bones.open(&fixture_mdl(root, "multi"));
            bones.tap("dock-tab-Bones");
            bones.tap("bone-select-1");
            bones.field("bone_name", "spine_renamed");
            bones.field("bone_flags", "0x3");
            bones.field("bone_parent", "-1");
            let (bones_script, bones_at) = bones.finish(0.8);
            let mut data = ScriptBuilder::new();
            data.open(&fixture_mdl(root, "multi"));
            data.tap("dock-tab-Model-Data");
            data.field("eye", "4 5 6");
            data.field("bbox_min", "-2 -3 -4");
            data.scroll("panel-body-Model-Data", -350.0);
            data.field("flags", "0x20");
            data.field("cbox_max", "12 13 14");
            data.menu("edit-undo");
            data.menu("edit-redo");
            let (data_script, data_at) = data.finish(0.8);
            Ok(vec![
                FlowCase::new("bones", bones_script, bones_at)
                    .has("\"key\": \"panel-body-Bones\"")
                    .has("1: spine_renamed")
                    .has("Bone 1: spine_renamed | Parent: None (root) | Flags 0x3 (Normals | Vertices)")
                    .has("\"key\": \"bone_pos_x-slider\"")
                    .has("\"key\": \"bone_pos_x-reset\""),
                FlowCase::new("model-data", data_script, data_at)
                    .has("\"key\": \"panel-body-Model-Data\"")
                    .has("Eye 4.00, 5.00, 6.00 | Min -2.00, -3.00, -4.00 | Max 4.00, 4.00, 4.00 | CMin -5.00, -5.00, -5.00 | CMax 12.00, 13.00, 14.00 | Flags 0x00000020"),
            ])
        }
        "cameras" => {
            let mut s = ScriptBuilder::new();
            s.open(&fixture_mdl(root, "multi"));
            s.tap("dock-tab-Cameras");
            s.tap("camera-freelook");
            s.tap("camera-center");
            s.tap("camera-freelook");
            s.tap("camera-save-view");
            s.tap("camera-firstperson");
            s.tap("camera-restore-view");
            s.field("camera_fov", "75");
            let (script, at) = s.finish(0.8);
            Ok(vec![FlowCase::new("cameras", script, at)
                .has("\"key\": \"panel-body-Cameras\"")
                .has("Kind: Free Look | FOV: 75.0")
                .has("Saved view: Yes")])
        }
        "timeline-full" => {
            let mut s = ScriptBuilder::new();
            s.open(&fixture_mdl(root, "multi"));
            s.tap("timeline-play");
            s.tap("timeline-pause-on-click");
            s.tap("timeline-play");
            s.drag_to("timeline-track", "timeline-frame", 0.2);
            s.tap("timeline-play");
            s.drag_to("timeline-track", "timeline-frame", 0.2);
            s.tap("timeline-prev");
            s.tap("timeline-next");
            s.tap("timeline-prev");
            s.tap("timeline-skip-back");
            s.tap("timeline-skip-forward");
            s.tap("timeline-loop");
            s.tap("timeline-speed-up");
            let (script, at) = s.finish(1.0);
            Ok(vec![FlowCase::new("timeline-full", script, at)
                .has("\"key\": \"timeline-skip-back\"")
                .has("\"key\": \"timeline-prev\"")
                .has("\"key\": \"timeline-next\"")
                .has("\"key\": \"timeline-skip-forward\"")
                .has("\"key\": \"timeline-loop\"")
                .has("Loop: Off")
                .has("\"key\": \"timeline-speed\"")
                .has("\"key\": \"timeline-speed-up\"")
                .has("\"key\": \"input-timeline_speed\"")
                .lacks("\"key\": \"timeline-zoom\"")
                .lacks("\"key\": \"timeline-tickrate\"")
                .has("Pause on click: Off")
                .has("Events: 2 @ 0, 0")
                .has("Frame 0.0 / 1")
                .has("\"text\": \"Paused\"")])
        }
        "validation" => {
            let mut numeric = ScriptBuilder::new();
            numeric.open(&fixture_mdl(root, "multi"));
            numeric.tap("dock-tab-Model-Data");
            numeric.tap("input-eye");
            numeric.type_into("eye", "1,2");
            numeric.tap("apply-eye");
            let (numeric_script, numeric_at) = numeric.finish(1.0);

            let mut range = ScriptBuilder::new();
            range.open(&fixture_mdl(root, "multi"));
            range.tap("dock-tab-Model-Data");
            range.tap("input-eye");
            range.type_into("eye", "999999 0 0");
            range.tap("apply-eye");
            let (range_script, range_at) = range.finish(1.0);

            let mut unique = ScriptBuilder::new();
            unique.open(&fixture_mdl(root, "multi"));
            unique.tap("dock-tab-Bones");
            unique.tap("bone-select-1");
            unique.field("bone_name", "root");
            let (unique_script, unique_at) = unique.finish(1.0);

            let mut recover = ScriptBuilder::new();
            recover.open(&fixture_mdl(root, "multi"));
            recover.tap("dock-tab-Model-Data");
            recover.tap("input-eye");
            recover.type_into("eye", "1,2");
            recover.tap("apply-eye");
            recover.tap("clear-eye");
            recover.tap("input-eye");
            recover.type_into("eye", "4,5,6");
            recover.tap("apply-eye");
            let (recover_script, recover_at) = recover.finish(1.0);

            Ok(vec![
                FlowCase::new("numeric-error", numeric_script, numeric_at)
                    .has("\"key\": \"error-eye\"")
                    .has("Eye position must have three numbers"),
                FlowCase::new("range-error", range_script, range_at)
                    .has("\"key\": \"error-eye\"")
                    .has("Eye position X must be between -16384 and 16384"),
                FlowCase::new("unique-name-error", unique_script, unique_at)
                    .has("\"key\": \"error-bone_name\"")
                    .has("Bone name must be unique"),
                FlowCase::new("recover", recover_script, recover_at)
                    .has("Eye 4.00, 5.00, 6.00")
                    .lacks("\"key\": \"error-eye\""),
            ])
        }
        "panels-p1" => {
            let mut light = ScriptBuilder::new();
            light.open(&fixture_mdl(root, "multi"));
            light.tap("dock-tab-Lighting");
            light.scroll("panel-body-Lighting", -160.0);
            light.field("light_direction", "-1 0 0");
            light.field("light_color", "1 0.5 0.25");
            light.field("light_ambient", "64");
            light.field("light_shade", "200");
            let (light_script, light_at) = light.finish(0.8);

            let mut transform = ScriptBuilder::new();
            transform.open(&fixture_mdl(root, "basic"));
            transform.tap("dock-tab-Transformation");
            transform.field("transform_origin", "1 2 3");
            transform.field("transform_angles", "10 20 30");
            transform.field("transform_scale", "2 2 2");
            let (transform_script, transform_at) = transform.finish(0.8);

            let mut attach = ScriptBuilder::new();
            attach.open(&fixture_mdl(root, "basic"));
            attach.tap("dock-tab-Attachments");
            attach.field("attach_name", "renamed_attach");
            attach.field("attach_origin", "4 5 6");
            attach.tap("attachment-add");
            attach.tap("attachment-remove");
            let (attach_script, attach_at) = attach.finish(0.8);

            let mut hitbox = ScriptBuilder::new();
            hitbox.open(&fixture_mdl(root, "multi"));
            hitbox.tap("dock-tab-Hitboxes");
            hitbox.tap("hitbox-select-0");
            hitbox.field("hitbox_group", "5");
            hitbox.field("hitbox_max", "3 3 3");
            hitbox.tap("hitbox-add");
            hitbox.tap("hitbox-remove");
            hitbox.tap("hitbox-select-0");
            let (hitbox_script, hitbox_at) = hitbox.finish(0.8);

            let mut controller = ScriptBuilder::new();
            controller.open(&fixture_mdl(root, "basic"));
            controller.tap("dock-tab-Bone-Controllers");
            controller.field("controller_start", "-4");
            controller.field("controller_end", "9");
            controller.field("controller_bone", "0");
            controller.field("controller_axis", "2");
            controller.field("controller_value", "0.5");
            let (controller_script, controller_at) = controller.finish(0.8);

            let mut pose = ScriptBuilder::new();
            pose.open(&fixture_mdl(root, "xash"));
            pose.tap("dock-tab-Pose-Parameters");
            pose.tap("pose-select-0");
            pose.field("pose_value", "0.75");
            let (pose_script, pose_at) = pose.finish(0.8);

            let mut scene_extra = ScriptBuilder::new();
            scene_extra.open(&fixture_mdl(root, "multi"));
            scene_extra.tap("dock-tab-Ground");
            scene_extra.field("ground_length", "150");
            scene_extra.field("ground_alpha", "0.5");
            scene_extra.field("ground_color", "10 20 30");
            scene_extra.tap("dock-tab-Background");
            scene_extra.field("background_color", "0.2 0.4 0.8");
            let (scene_extra_script, scene_extra_at) = scene_extra.finish(0.8);

            Ok(vec![
                FlowCase::new("lighting", light_script, light_at)
                    .has("\"key\": \"panel-body-Lighting\"")
                    .has("Ambient: 64 | Shade: 200 | Direction: -1.00, 0.00, 0.00 | Color: 1.00, 0.50, 0.25"),
                FlowCase::new("transform", transform_script, transform_at)
                    .has("\"key\": \"panel-body-Transformation\"")
                    .has("Root position 2.00, 2.00, 3.00 | Angles 10.00, 20.00, 30.00 | Scale 2.00, 2.00, 2.00 | Origin offset 0.00, 0.00, 0.00"),
                FlowCase::new("attachments", attach_script, attach_at)
                    .has("\"key\": \"panel-body-Attachments\"")
                    .has("Attachment 0: renamed_attach | bone 0 | origin 4.00, 5.00, 6.00"),
                FlowCase::new("hitboxes", hitbox_script, hitbox_at)
                    .has("\"key\": \"panel-body-Hitboxes\"")
                    .has("Hitbox 0: bone 0 | group 5 | min -2.00, -2.00, -2.00 | max 3.00, 3.00, 3.00"),
                FlowCase::new("controller", controller_script, controller_at)
                    .has("\"key\": \"panel-body-Bone-Controllers\"")
                    .has("start -4.00 | end 9.00")
                    .has("Preview value 0.50"),
                FlowCase::new("pose", pose_script, pose_at)
                    .has("\"key\": \"panel-body-Pose-Parameters\"")
                    .has("Pose 0: body = 0.75"),
                FlowCase::new("scene-extra", scene_extra_script, scene_extra_at)
                    .has("\"key\": \"panel-body-Background\"")
                    .has("Background: 0.20, 0.40, 0.80 | Transparent: Off"),
            ])
        }
        "files" => {
            let dir = scratch.join("ui-files");
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir)
                .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
            let bad = dir.join("not_a_model.txt");
            fs::write(&bad, b"not a model").map_err(|err| format!("write bad file: {err}"))?;
            let mut s = ScriptBuilder::new();
            s.menu("file-open");
            s.answer_dialog(&bad);
            s.tap("messages-clear");
            s.tap("dock-tab-File-Browser");
            s.field("file_browser_path", "fixtures/models/basic");
            s.tap("fb-entry-basic.mdl");
            s.tap("fb-up");
            s.tap("fb-refresh");
            let (script, at) = s.finish(1.0);
            Ok(vec![FlowCase::new("files", script, at)
                .has("\"key\": \"panel-body-File-Browser\"")
                .has("basic.mdl - Half-Life Asset Manager")
                .has("Dir: fixtures/models")])
        }
        "dialogs" => {
            let dir = scratch.join("ui-dialogs");
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir)
                .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
            let uv_png = dir.join("uv.png");

            let mut qc = ScriptBuilder::new();
            qc.open(&fixture_mdl(root, "multi"));
            qc.menu("asset-qc-data");
            let (qc_script, qc_at) = qc.finish(1.0);

            let mut uv = ScriptBuilder::new();
            uv.open(&fixture_mdl(root, "multi"));
            uv.menu("asset-export-uv");
            uv.field("uv_image_size", "200");
            uv.field("uv_line_width", "2");
            uv.tap("uv-export");
            uv.answer_dialog(&uv_png);
            let (uv_script, uv_at) = uv.finish(1.0);

            let mut about = ScriptBuilder::new();
            about.open(&fixture_mdl(root, "multi"));
            about.menu("help-about");
            let (about_script, about_at) = about.finish(0.8);

            Ok(vec![
                FlowCase::new("qc", qc_script, qc_at)
                    .has("\"key\": \"qc-dialog\"")
                    .has("\"key\": \"qc-data-text\"")
                    .has("== Bones ==")
                    .has("== Sequences =="),
                FlowCase::new("uv", uv_script, uv_at)
                    .has("\"key\": \"uv-dialog\"")
                    .has("\"key\": \"uv-preview\"")
                    .has("Texture: multi_a.bmp | Image scale: 200% | Line width: 2.0"),
                FlowCase::new("about", about_script, about_at)
                    .has("\"key\": \"about-dialog\"")
                    .has("Half-Life Asset Manager 1.0.1 (Rust + Rune rewrite)"),
            ])
        }
        "options" => {
            let mut edit = ScriptBuilder::new();
            edit.open(&fixture_mdl(root, "basic"));
            edit.menu("tools-options");
            edit.tap("opt-pause-timeline");
            edit.tap("opt-one-asset");
            edit.field("opt_tick_rate", "144");
            edit.field("opt_max_recent", "4");
            edit.scroll("options-content", -360.0);
            edit.tap("opt-min-filter");
            edit.tap("options-page-style");
            edit.scroll("options-content", 2000.0);
            edit.field("opt_style_path", "custom.qss");
            edit.tap("options-page-colors");
            edit.scroll("options-content", 2000.0);
            edit.tap("opt-color-BackgroundColor");
            edit.field("opt_color_value", "0.1,0.2,0.3,1");
            edit.tap("options-page-external");
            edit.scroll("options-content", 2000.0);
            edit.tap("opt-program-0");
            edit.field("opt_external_exe", "cmd.exe");
            edit.field("opt_external_args", "/C exit 0");
            edit.tap("options-apply");
            edit.tap("dock-tab-Messages");
            let (edit_script, edit_at) = edit.finish(1.0);

            let mut persisted = ScriptBuilder::new();
            persisted.menu("tools-options");
            persisted.tap("options-page-filesystem");
            persisted.scroll("options-content", 2000.0);
            persisted.tap("opt-fs-hd");
            persisted.field("opt_steam_language", "spanish");
            persisted.tap("options-page-gameconfigs");
            persisted.scroll("options-content", 2000.0);
            persisted.tap("opt-gc-add");
            persisted.field("opt_gc_name", "Test Game");
            persisted.field("opt_gc_exe", "C:/games/hl.exe");
            persisted.field("opt_gc_base", "C:/games/valve");
            persisted.field("opt_gc_mod", "C:/games/cstrike");
            persisted.tap("opt-gc-default");
            persisted.tap("options-page-studiomodel");
            persisted.scroll("options-content", 2000.0);
            persisted.field("opt_ground_length", "175");
            persisted.field("opt_sound_events", "1004, 5008");
            persisted.tap("opt-auto-viewmodels");
            persisted.tap("options-apply");
            persisted.tap("dock-tab-Messages");
            let (persisted_script, persisted_at) = persisted.finish(1.0);

            let mut reloaded = ScriptBuilder::new();
            reloaded.menu("tools-options");
            let (reloaded_script, reloaded_at) = reloaded.finish(1.0);

            Ok(vec![
                FlowCase::new("edit-save", edit_script, edit_at)
                    .has("\"key\": \"panel-body-Messages\"")
                    .has("Saved settings to"),
                FlowCase::new("persisted-and-more", persisted_script, persisted_at)
                    .has("Saved settings to"),
                FlowCase::new("reloaded", reloaded_script, reloaded_at)
                    .has("\"key\": \"options-dialog\"")
                    .has("TickRate: 144")
                    .has("MaxRecent: 4")
                    .has("PauseTimeline: Off")
                    .has("OneAsset: On")
                    .has("Min: Point"),
            ])
        }
        "gameconfigs" => {
            let dir = scratch.join("ui-gameconfigs");
            let _ = fs::remove_dir_all(&dir);
            let valve = dir.join("valve");
            let cstrike = dir.join("cstrike");
            fs::create_dir_all(&valve).map_err(|err| format!("mkdir: {err}"))?;
            fs::create_dir_all(&cstrike).map_err(|err| format!("mkdir: {err}"))?;
            fs::write(valve.join("liblist.gam"), "game \"Half-Life\"\n")
                .map_err(|err| format!("write liblist: {err}"))?;
            fs::write(cstrike.join("liblist.gam"), "game \"Counter-Strike\"\n")
                .map_err(|err| format!("write liblist: {err}"))?;
            let exe = dir.join("hl.exe");
            fs::write(&exe, b"MZ").map_err(|err| format!("write exe: {err}"))?;
            let mut s = ScriptBuilder::new();
            s.menu("tools-options");
            s.tap("options-page-gameconfigs");
            s.tap("opt-gc-autodetect");
            s.field("wizard_game_dir", &json_path(&dir));
            s.field("wizard_exe", &json_path(&exe));
            s.field("wizard_base", &json_path(&valve));
            s.tap("wizard-scan");
            s.tap("wizard-add-0");
            s.tap("wizard-add-0");
            s.tap("wizard-finish");
            s.tap("opt-gc-select-0");
            s.tap("opt-gc-default");
            s.tap("options-apply");
            s.tap("dock-tab-Messages");
            let (script, at) = s.finish(1.0);
            Ok(vec![FlowCase::new("gameconfigs", script, at)
                .has("Saved settings to")])
        }
        "external" => {
            let mut prompt = ScriptBuilder::new();
            prompt.menu("tools-options");
            prompt.tap("options-page-external");
            prompt.tap("opt-program-0");
            prompt.field("opt_external_exe", "cmd.exe");
            prompt.field("opt_external_args", "/C exit 0");
            prompt.tap("options-apply");
            prompt.menu("tools-crowbar");
            let (prompt_script, prompt_at) = prompt.finish(1.0);

            let mut confirm = ScriptBuilder::new();
            confirm.menu("tools-crowbar");
            confirm.tap("external-confirm");
            confirm.tap("dock-tab-Messages");
            let (confirm_script, confirm_at) = confirm.finish(1.0);

            let mut no_prompt = ScriptBuilder::new();
            no_prompt.menu("tools-options");
            no_prompt.tap("options-page-external");
            no_prompt.tap("opt-prompt-external");
            no_prompt.tap("options-apply");
            no_prompt.menu("tools-crowbar");
            no_prompt.tap("dock-tab-Messages");
            let (no_prompt_script, no_prompt_at) = no_prompt.finish(1.0);

            let basic_path = fixture_mdl(root, "basic");
            let mut argv = ScriptBuilder::new();
            argv.wait(0.2);
            let (argv_script, argv_at) = argv.finish(1.0);

            let external_dir = scratch.join("ui-external");
            let _ = fs::remove_dir_all(&external_dir);
            fs::create_dir_all(&external_dir).map_err(|err| format!("mkdir: {err}"))?;
            let forward = external_dir.join("fake_source1.mdl");
            let mut bytes = vec![0u8; 64];
            bytes[0..4].copy_from_slice(b"IDST");
            bytes[4..8].copy_from_slice(&44i32.to_le_bytes());
            fs::write(&forward, bytes).map_err(|err| format!("write forwarding file: {err}"))?;
            let mut forwarding = ScriptBuilder::new();
            forwarding.menu("tools-options");
            forwarding.tap("options-page-external");
            forwarding.tap("opt-program-1");
            forwarding.field("opt_external_exe", "cmd.exe");
            forwarding.field("opt_external_args", "/C exit 0");
            forwarding.tap("options-apply");
            forwarding.menu("file-open");
            forwarding.answer_dialog(&forward);
            forwarding.tap("dock-tab-Messages");
            let (forward_script, forward_at) = forwarding.finish(1.0);

            Ok(vec![
                FlowCase::new("crowbar-prompt", prompt_script, prompt_at)
                    .has("\"key\": \"external-dialog\"")
                    .has("Launch Crowbar (De)compiler?"),
                FlowCase::new("crowbar-confirm", confirm_script, confirm_at)
                    .has("Launched Crowbar (De)compiler"),
                FlowCase::new("crowbar-no-prompt", no_prompt_script, no_prompt_at)
                    .has("Launched Crowbar (De)compiler")
                    .lacks("\"key\": \"external-dialog\""),
                FlowCase::new("argv", argv_script, argv_at)
                    .arg(&basic_path.to_string_lossy())
                    .has("basic.mdl - Half-Life Asset Manager")
                    .has("\"key\": \"asset-tab-0\""),
                FlowCase::new("forwarding", forward_script, forward_at)
                    .has("Forwarded")
                    .has("Source 1 Model Viewer")
                    .lacks("\"key\": \"asset-tab-0\""),
            ])
        }
        other => Err(format!(
            "unknown UI flow '{other}' (available: {})",
            UI_FLOWS.join(", ")
        )),
    }
}

fn run_flow_case(
    root: &Path,
    exe: &Path,
    scratch: &Path,
    flow: &str,
    case: &FlowCase,
) -> Result<usize, String> {
    let script_path = scratch.join(format!("ui-{flow}-{}.script.json", case.name));
    let png = scratch.join(format!("ui-{flow}-{}.png", case.name));
    let tree = scratch.join(format!("ui-{flow}-{}.json", case.name));
    fs::write(&script_path, &case.script)
        .map_err(|err| format!("cannot write {}: {err}", script_path.display()))?;
    let mut command = Command::new(exe);
    command
        .arg("--portable")
        .arg("--snap")
        .arg(&png)
        .arg("--tree")
        .arg(&tree)
        .arg("--script")
        .arg(&script_path)
        .arg("--size")
        .arg("1280x800")
        .arg("--scale")
        .arg("1")
        .arg("--fps")
        .arg("60")
        .arg("--at")
        .arg(format!("{}", case.at));
    for arg in &case.extra_args {
        command.arg(arg);
    }
    let status = command
        .current_dir(root)
        .status()
        .map_err(|err| format!("cannot run {}: {err}", exe.display()))?;
    if !status.success() {
        return Err(format!(
            "hlam --snap --tree --script exited with {status} (flow {flow}/{})",
            case.name
        ));
    }
    let bytes = fs::read(&png).map_err(|err| format!("cannot read {}: {err}", png.display()))?;
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Err(format!("{} is not a PNG", png.display()));
    }
    if bytes.len() < case.min_png_bytes {
        return Err(format!(
            "flow {flow}/{}: snapshot {} is only {} bytes (expected >= {})",
            case.name,
            png.display(),
            bytes.len(),
            case.min_png_bytes
        ));
    }
    let tree_text = fs::read_to_string(&tree)
        .map_err(|err| format!("cannot read {}: {err}", tree.display()))?;
    for want in &case.has {
        if !tree_text.contains(want) {
            return Err(format!(
                "flow {flow}/{}: tree missing {want:?} (see {})",
                case.name,
                tree.display()
            ));
        }
    }
    for forbidden in &case.lacks {
        if tree_text.contains(forbidden) {
            return Err(format!(
                "flow {flow}/{}: tree unexpectedly contains {forbidden:?} (see {})",
                case.name,
                tree.display()
            ));
        }
    }
    Ok(bytes.len())
}

fn ui_headless_cmd(args: &[String]) -> Result<(), String> {
    let flow = match args {
        [flag, flow] if flag == "--flow" => flow.as_str(),
        _ => return Err("usage: cargo xtask ui-headless --flow <flow>".to_string()),
    };
    let root = workspace_root();
    let flows: Vec<&str> = if flow == "all" {
        UI_FLOWS.to_vec()
    } else if UI_FLOWS.contains(&flow) {
        vec![flow]
    } else {
        return Err(format!(
            "unknown UI flow '{flow}' (available: {}, all)",
            UI_FLOWS.join(", ")
        ));
    };
    cargo(&["build", "-q", "-p", "hlam"])?;
    let exe =
        root.join("target")
            .join("debug")
            .join(if cfg!(windows) { "hlam.exe" } else { "hlam" });
    let scratch = target_dir(&root)?;
    let mut entries = Vec::new();
    for name in &flows {
        for portable in [
            "Half-Life Asset Manager.ron",
            "Half-Life Asset Manager.ini",
            "HLAM-Log.txt",
        ] {
            let _ = fs::remove_file(root.join("target").join("debug").join(portable));
        }
        let cases = flow_cases(&root, &scratch, name)?;
        for case in &cases {
            let bytes = run_flow_case(&root, &exe, &scratch, name, case)?;
            println!("ui-headless {name}/{}: pass ({} bytes)", case.name, bytes);
            entries.push(format!(
                "{{\"flow\":\"{}\",\"case\":\"{}\",\"png_bytes\":{},\"pass\":true}}",
                name, case.name, bytes
            ));
        }
        if *name == "file-menu" {
            let saved = scratch.join("ui-file-menu").join("saved.mdl");
            let bytes = fs::read(&saved)
                .map_err(|err| format!("saved asset missing at {}: {err}", saved.display()))?;
            if !bytes.starts_with(b"IDST") {
                return Err(format!("{} is not a StudioModel", saved.display()));
            }
        }
        if *name == "textures" {
            let exported = scratch.join("ui-textures").join("exported.png");
            let bytes = fs::read(&exported).map_err(|err| {
                format!("exported texture missing at {}: {err}", exported.display())
            })?;
            if !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                return Err(format!("{} is not a PNG", exported.display()));
            }
        }
        if *name == "dialogs" {
            let uv = scratch.join("ui-dialogs").join("uv.png");
            let bytes = fs::read(&uv)
                .map_err(|err| format!("UV export missing at {}: {err}", uv.display()))?;
            if !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                return Err(format!("{} is not a PNG", uv.display()));
            }
        }
        if *name == "files" {
            let log = root.join("target").join("debug").join("HLAM-Log.txt");
            let text = fs::read_to_string(&log)
                .map_err(|err| format!("log file missing at {}: {err}", log.display()))?;
            if !text.contains("Loaded asset") {
                return Err(format!("{} does not contain Loaded asset", log.display()));
            }
        }
        if *name == "options" || *name == "gameconfigs" {
            let ron = root
                .join("target")
                .join("debug")
                .join("Half-Life Asset Manager.ron");
            let text = fs::read_to_string(&ron)
                .map_err(|err| format!("settings RON missing at {}: {err}", ron.display()))?;
            if *name == "options" {
                for want in [
                    "tick_rate: 144",
                    "style_path: \"custom.qss\"",
                    "steam_language: \"spanish\"",
                    "Test Game",
                    "ground_length: 175",
                    "1004",
                    "5008",
                ] {
                    if !text.contains(want) {
                        return Err(format!("settings RON missing {:?}", want));
                    }
                }
            }
            if *name == "gameconfigs" {
                for want in [
                    "Counter-Strike",
                    "Half-Life",
                    "default_game_config_id: Some(",
                ] {
                    if !text.contains(want) {
                        return Err(format!("settings RON missing {:?}", want));
                    }
                }
            }
        }
    }
    let json = format!(
        "{{\"schema\":1,\"command\":\"ui-headless\",\"flow\":\"{}\",\"cases\":[{}],\"status\":\"ok\"}}\n",
        flow,
        entries.join(",")
    );
    fs::write(scratch.join("ui-headless.json"), json)
        .map_err(|err| format!("cannot write ui-headless.json: {err}"))?;
    println!(
        "ui-headless {flow}: {} case(s) passed, png/tree in {}",
        entries.len(),
        scratch.display()
    );
    Ok(())
}

fn bench_cmd(args: &[String]) -> Result<(), String> {
    let name = match args {
        [flag, name] if flag == "--check" => name.as_str(),
        _ => return Err("usage: cargo xtask bench --check <bench>".to_string()),
    };
    match name {
        "bones" => bench_bones(),
        "frame" => bench_frame(),
        other => Err(format!("unknown bench '{other}' (planned: bones, frame)")),
    }
}

fn bench_frame() -> Result<(), String> {
    let root = workspace_root();
    let def = visual::SCENES
        .iter()
        .find(|scene| scene.name == "basic_smoke")
        .ok_or_else(|| "missing basic_smoke scene".to_string())?;
    let prepared = visual::prepare_scene(&root, def)?;
    let mut gpu = hlam_render::LegacyGpuRenderer::new()?;
    let mut image = hlam_render::RenderImage::new(def.width, def.height);
    for _ in 0..2 {
        gpu.render_into(
            &prepared.editable,
            &prepared.bones,
            &prepared.camera,
            &prepared.scene,
            def.width,
            def.height,
            &mut image,
        )?;
    }
    // Idle-mode check: an unchanged frame key skips rendering entirely.
    let idle_key = 0x1234_5678u64;
    let rendered = gpu.render_into_if_dirty(
        idle_key,
        &prepared.editable,
        &prepared.bones,
        &prepared.camera,
        &prepared.scene,
        def.width,
        def.height,
        &mut image,
    )?;
    let idle_skipped = !gpu.render_into_if_dirty(
        idle_key,
        &prepared.editable,
        &prepared.bones,
        &prepared.camera,
        &prepared.scene,
        def.width,
        def.height,
        &mut image,
    )?;
    if !rendered || !idle_skipped {
        return Err("idle-mode cache did not skip an unchanged frame".to_string());
    }
    let iterations = 20u32;
    let start = std::time::Instant::now();
    for _ in 0..iterations {
        gpu.render_into(
            &prepared.editable,
            &prepared.bones,
            &prepared.camera,
            &prepared.scene,
            def.width,
            def.height,
            &mut image,
        )?;
    }
    let elapsed = start.elapsed();
    let avg_ms = elapsed.as_secs_f64() * 1e3 / f64::from(iterations);
    let threshold_ms = 250.0;
    let status = if avg_ms <= threshold_ms { "ok" } else { "slow" };
    let scratch = target_dir(&root)?;
    let json = format!(
        "{{\"schema\":1,\"command\":\"bench\",\"bench\":\"frame\",\"scene\":\"basic_smoke\",\"iterations\":{iterations},\"avg_ms\":{avg_ms:.3},\"threshold_ms\":{threshold_ms},\"idle_mode\":\"ok\",\"status\":\"{status}\"}}\n"
    );
    fs::write(scratch.join("bench-frame.json"), json)
        .map_err(|err| format!("cannot write bench-frame.json: {err}"))?;
    println!(
        "bench frame: {avg_ms:.3} ms/frame (threshold {threshold_ms} ms, {iterations} iterations, cached pipelines/textures/targets, idle skip ok)"
    );
    if avg_ms <= threshold_ms {
        Ok(())
    } else {
        Err(format!(
            "bench frame too slow: {avg_ms:.3} ms > {threshold_ms} ms"
        ))
    }
}

fn bench_bones() -> Result<(), String> {
    let root = workspace_root();
    let path = root
        .join("fixtures")
        .join("models")
        .join("xash")
        .join("xash.mdl");
    let studio = hlam_core::load_from_path(&path).map_err(|err| err.to_string())?;
    let editable = hlam_core::convert_to_editable(&studio).map_err(|err| err.to_string())?;
    let seq = if editable.sequences.is_empty() { -1 } else { 0 };
    let info = hlam_core::bones::BoneTransformInfo::with_sequence(seq, 0.0);
    let mut transformer = hlam_core::bones::BoneTransformer::new();
    // Warm up.
    for _ in 0..10 {
        transformer.set_up_bones(&editable, &info);
    }
    let iterations = 2_000u32;
    let start = std::time::Instant::now();
    for _ in 0..iterations {
        transformer.set_up_bones(&editable, &info);
    }
    let elapsed = start.elapsed();
    let avg_us = elapsed.as_secs_f64() * 1e6 / f64::from(iterations);
    let threshold_us = 1_000.0;
    let status = if avg_us <= threshold_us { "ok" } else { "slow" };
    let scratch = target_dir(&root)?;
    let json = format!(
        "{{\"schema\":1,\"command\":\"bench\",\"bench\":\"bones\",\"fixture\":\"xash\",\"iterations\":{iterations},\"avg_us\":{avg_us:.3},\"threshold_us\":{threshold_us},\"status\":\"{status}\"}}\n"
    );
    fs::write(scratch.join("bench-bones.json"), json)
        .map_err(|err| format!("cannot write bench-bones.json: {err}"))?;
    println!(
        "bench bones: {avg_us:.3} us/transform (threshold {threshold_us} us, {iterations} iterations)"
    );
    if avg_us <= threshold_us {
        Ok(())
    } else {
        Err(format!(
            "bench bones too slow: {avg_us:.3} us > {threshold_us} us"
        ))
    }
}

fn fuzz_cmd(args: &[String]) -> Result<(), String> {
    let mut target: Option<&str> = None;
    let mut secs: Option<u64> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--target" => target = iter.next().map(String::as_str),
            "--secs" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--secs needs a value".to_string())?;
                secs = Some(
                    raw.parse::<u64>()
                        .map_err(|_| format!("--secs expects an integer, got '{raw}'"))?,
                );
            }
            other => return Err(format!("unknown fuzz argument '{other}'")),
        }
    }
    let target = target.ok_or_else(|| "missing --target <mdl|dol>".to_string())?;
    let secs = secs.unwrap_or(60);
    fuzz::run(&workspace_root(), target, secs)
}

fn step(label: &str, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    println!("==> {label}");
    f().map_err(|err| format!("{label} failed: {err}"))
}

fn workspace_root() -> PathBuf {
    // xtask lives at <root>/xtask, so its manifest dir's parent is the workspace root.
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| manifest_dir.to_path_buf())
}

fn cargo(args: &[&str]) -> Result<(), String> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(args)
        .status()
        .map_err(|err| format!("could not run cargo: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`cargo {}` failed ({status})", args.join(" ")))
    }
}

fn target_dir(root: &Path) -> Result<PathBuf, String> {
    let dir = root.join("target").join("xtask");
    fs::create_dir_all(&dir).map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    Ok(dir)
}
