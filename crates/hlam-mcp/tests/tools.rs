#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use hlam_app::{AppState, AssetId};
use hlam_mcp::{RootPolicy, ToolContext, ToolDone, ToolError, call_tool};
use hlam_render::RenderImage;
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hlam-mcp-tools-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Fixture {
    app: AppState,
    ctx: ToolContext,
    out: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let out = temp_dir(tag);
        let fixtures = repo_root().join("fixtures");
        let roots = RootPolicy::from_roots(Some(fixtures), Some(out.clone())).unwrap();
        Self {
            app: AppState::new(),
            ctx: ToolContext::new(roots),
            out,
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Result<ToolDone, ToolError> {
        call_tool(&mut self.app, &mut self.ctx, name, Some(&args))
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args)
            .unwrap_or_else(|err| panic!("{name} failed: {err:?}"))
            .structured
    }

    fn open(&mut self, path: &str) -> u64 {
        self.ok("model_open", json!({ "path": path }))["asset_id"]
            .as_u64()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.out);
    }
}

fn debug_model(app: &AppState, id: u64) -> String {
    format!("{:?}", app.asset(AssetId(id as usize)).unwrap().editable)
}

#[test]
fn read_tools_paginate_and_guard_paths() {
    let mut fx = Fixture::new("read");
    let opened = fx.ok("model_open", json!({ "path": "models/multi/multi.mdl" }));
    assert_eq!(opened["asset_id"], 0);
    assert_eq!(opened["name"], "multi.mdl");
    assert_eq!(opened["counts"]["bones"], 2);
    assert_eq!(opened["counts"]["sequences"], 2);

    let list = fx.ok("model_list", json!({}));
    assert_eq!(list["assets"].as_array().unwrap().len(), 1);
    assert_eq!(list["assets"][0]["active"], true);

    let overview = fx.ok("model_overview", json!({}));
    assert_eq!(overview["counts"]["textures"], 2);
    assert_eq!(overview["sequences"][0]["label"], "one");
    assert_eq!(overview["undo"]["can_undo"], false);

    let page = fx.ok(
        "model_section",
        json!({ "section": "bones", "offset": 0, "limit": 1 }),
    );
    assert_eq!(page["total"], 2);
    assert_eq!(page["returned"], 1);
    assert_eq!(page["truncated"], true);
    assert_eq!(page["items"][0]["index"], 0);

    let second = fx.ok(
        "model_section",
        json!({ "section": "bones", "offset": 1, "limit": 1 }),
    );
    assert_eq!(second["items"][0]["index"], 1);
    assert_eq!(second["truncated"], false);

    let events = fx.ok(
        "model_section",
        json!({ "section": "events", "sequence": 0, "limit": 1 }),
    );
    assert_eq!(events["total"], 2);
    assert_eq!(events["returned"], 1);

    let metadata = fx.ok("model_section", json!({ "section": "metadata" }));
    assert_eq!(metadata["total"], 1);
    assert_eq!(metadata["items"][0]["name"], "multi.mdl");

    let err = fx
        .call("model_section", json!({ "section": "bogus" }))
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    let err = fx
        .call("model_section", json!({ "section": "bones", "limit": 201 }))
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    let err = fx
        .call("model_section", json!({ "section": "bones", "bogus": 1 }))
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    let err = fx.call("model_open", json!({ "path": 5 })).unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));

    // Path traversal / outside-root access is refused with actionable execution errors.
    for path in [
        "../Cargo.toml",
        "models/../Cargo.toml",
        "\\\\server\\share\\x.mdl",
        "C:\\Windows\\win.ini",
    ] {
        let err = fx.call("model_open", json!({ "path": path })).unwrap_err();
        assert!(
            matches!(err, ToolError::Execution(_)),
            "path {path} should be refused, got {err:?}"
        );
    }
    let outside = temp_dir("outside");
    let outside_file = outside.join("out.mdl");
    std::fs::copy(
        repo_root().join("fixtures/models/basic/basic.mdl"),
        &outside_file,
    )
    .unwrap();
    let err = fx
        .call(
            "model_open",
            json!({ "path": outside_file.to_string_lossy() }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    let _ = std::fs::remove_dir_all(&outside);

    // Without roots file access is not granted.
    let mut no_roots = AppState::new();
    let mut empty_ctx = ToolContext::default();
    let err = call_tool(
        &mut no_roots,
        &mut empty_ctx,
        "model_open",
        Some(&json!({ "path": "models/basic/basic.mdl" })),
    )
    .unwrap_err();
    assert!(err.message().contains("not granted"));

    // Unknown tool / argument.
    let mut fx2 = Fixture::new("unknown");
    let err = fx2.call("not_a_tool", json!({})).unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    let err = fx2
        .call(
            "model_open",
            json!({ "path": "models/basic/basic.mdl", "x": 1 }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    assert_eq!(fx2.app.assets().len(), 0);
}

#[test]
fn edits_are_validated_undoable_and_save_reopens() {
    let mut fx = Fixture::new("edit");
    let id = fx.open("models/multi/multi.mdl");
    let before = debug_model(&fx.app, id);

    let done = fx.ok(
        "model_set_properties",
        json!({
            "eye": [1.0, 2.0, 3.0],
            "flags": 32,
            "origin_offset": [1.0, 0.0, 0.0]
        }),
    );
    assert_eq!(done["modified"], true);
    let overview = fx.ok("model_overview", json!({}));
    assert_eq!(overview["eye_position"], json!([1.0, 2.0, 3.0]));
    assert_eq!(overview["flags"], 32);
    assert_eq!(overview["undo"]["can_undo"], true);

    fx.ok(
        "model_edit_bone",
        json!({
            "index": 0,
            "name": "root_renamed",
            "flags": 3,
            "parent": null,
            "axes": [{ "value": 1.5, "scale": 2.0, "controller": null }]
        }),
    );
    let bones = fx.ok("model_section", json!({ "section": "bones" }));
    assert_eq!(bones["items"][0]["name"], "root_renamed");
    assert_eq!(bones["items"][0]["axes"][0]["value"], 1.5);

    fx.ok(
        "model_rename_submodel",
        json!({ "bodypart": 0, "model": 0, "name": "upper_renamed" }),
    );
    let parts = fx.ok("model_section", json!({ "section": "bodyparts" }));
    assert_eq!(parts["items"][0]["models"][0]["name"], "upper_renamed");

    fx.ok(
        "model_edit_sequence",
        json!({
            "index": 0,
            "label": "renamed_one",
            "fps": 30.0,
            "looping": false,
            "activity": 5,
            "activity_weight": 2
        }),
    );
    let seqs = fx.ok("model_section", json!({ "section": "sequences" }));
    assert_eq!(seqs["items"][0]["label"], "renamed_one");
    assert_eq!(seqs["items"][0]["fps"], 30.0);
    assert_eq!(seqs["items"][0]["looping"], false);

    fx.ok(
        "model_edit_event",
        json!({
            "sequence": 0,
            "action": "add",
            "frame": 1,
            "event_id": 77,
            "type": 1,
            "options": "opt"
        }),
    );
    let events = fx.ok(
        "model_section",
        json!({ "section": "events", "sequence": 0 }),
    );
    assert_eq!(events["total"], 3);
    assert_eq!(events["items"][2]["event_id"], 77);
    fx.ok(
        "model_edit_event",
        json!({
            "sequence": 0,
            "action": "update",
            "index": 2,
            "frame": 2,
            "event_id": 78,
            "options": "opt2"
        }),
    );
    let events = fx.ok(
        "model_section",
        json!({ "section": "events", "sequence": 0 }),
    );
    assert_eq!(events["items"][2]["event_id"], 78);
    assert_eq!(events["items"][2]["options"], "opt2");
    fx.ok(
        "model_edit_event",
        json!({ "sequence": 0, "action": "remove", "index": 2 }),
    );
    assert_eq!(
        fx.ok(
            "model_section",
            json!({ "section": "events", "sequence": 0 })
        )["total"],
        2
    );
    let err = fx
        .call(
            "model_edit_event",
            json!({ "sequence": 0, "action": "add", "frame": 99 }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));

    fx.ok(
        "model_edit_attachment",
        json!({
            "action": "add",
            "name": "muzzle",
            "bone": 1,
            "origin": [1.0, 2.0, 3.0]
        }),
    );
    let attachments = fx.ok("model_section", json!({ "section": "attachments" }));
    assert_eq!(attachments["total"], 1);
    assert_eq!(attachments["items"][0]["name"], "muzzle");
    fx.ok(
        "model_edit_attachment",
        json!({
            "action": "update",
            "index": 0,
            "name": "muzzle2",
            "bone": 0,
            "origin": [4.0, 5.0, 6.0],
            "vectors": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
        }),
    );
    let attachments = fx.ok("model_section", json!({ "section": "attachments" }));
    assert_eq!(attachments["items"][0]["name"], "muzzle2");
    fx.ok(
        "model_edit_attachment",
        json!({ "action": "remove", "index": 0 }),
    );
    assert_eq!(
        fx.ok("model_section", json!({ "section": "attachments" }))["total"],
        0
    );

    fx.ok(
        "model_edit_hitbox",
        json!({
            "action": "update",
            "index": 0,
            "bone": 0,
            "group": 2,
            "min": [-1.0, -1.0, -1.0],
            "max": [1.0, 1.0, 1.0]
        }),
    );
    let hitboxes = fx.ok("model_section", json!({ "section": "hitboxes" }));
    assert_eq!(hitboxes["items"][0]["group"], 2);
    fx.ok(
        "model_edit_hitbox",
        json!({
            "action": "add",
            "bone": 1,
            "group": 1,
            "min": [0.0, 0.0, 0.0],
            "max": [2.0, 2.0, 2.0]
        }),
    );
    let hitboxes = fx.ok("model_section", json!({ "section": "hitboxes" }));
    assert_eq!(hitboxes["total"], 3);
    fx.ok(
        "model_edit_hitbox",
        json!({ "action": "remove", "index": 2 }),
    );
    assert_eq!(
        fx.ok("model_section", json!({ "section": "hitboxes" }))["total"],
        2
    );

    fx.ok(
        "model_edit_controller",
        json!({
            "index": 0,
            "type": 1,
            "start": -10.0,
            "end": 10.0,
            "rest": 0,
            "index_value": 1,
            "bone": 1,
            "axis": 3
        }),
    );
    let controllers = fx.ok("model_section", json!({ "section": "controllers" }));
    assert_eq!(controllers["items"][0]["bone"], 1);
    assert_eq!(controllers["items"][0]["axis"], 3);
    assert_eq!(controllers["items"][0]["end"], 10.0);

    fx.ok(
        "model_edit_texture",
        json!({
            "index": 0,
            "name": "renamed_tex.bmp",
            "flags": 4,
            "flip_normals": true
        }),
    );
    let textures = fx.ok("model_section", json!({ "section": "textures" }));
    assert_eq!(textures["items"][0]["name"], "renamed_tex.bmp");
    assert_eq!(textures["items"][0]["flags"], 4);

    let image_path = fx.out.join("import.png");
    let mut image = RenderImage::new(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            image.set_pixel(x, y, [x as u8 * 20, y as u8 * 20, 100, 255]);
        }
    }
    image.save_image(&image_path).unwrap();
    fx.ok(
        "model_import_texture",
        json!({ "index": 1, "path": "import.png" }),
    );
    let textures = fx.ok("model_section", json!({ "section": "textures" }));
    assert_eq!(textures["items"][1]["width"], 8);
    assert_eq!(textures["items"][1]["height"], 8);

    // Validation catches or accepts; saving in place outside the write root is refused.
    let validation = fx.ok("model_validate", json!({}));
    assert_eq!(validation["valid"], true, "validation: {validation}");
    let err = fx.call("model_save", json!({})).unwrap_err();
    assert!(
        err.message().contains("write root"),
        "unexpected save error: {}",
        err.message()
    );

    // Invalid edit leaves no partial state.
    let snapshot = debug_model(&fx.app, id);
    let err = fx
        .call(
            "model_edit_hitbox",
            json!({
                "action": "update",
                "index": 0,
                "min": [10.0, 10.0, 10.0],
                "max": [1.0, 1.0, 1.0]
            }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    assert_eq!(debug_model(&fx.app, id), snapshot);
    let other_bone_name = fx.ok("model_section", json!({ "section": "bones" }))["items"][1]["name"]
        .as_str()
        .unwrap()
        .to_string();
    let err = fx
        .call(
            "model_edit_bone",
            json!({ "index": 0, "name": other_bone_name }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    assert_eq!(debug_model(&fx.app, id), snapshot);

    // Undo everything restores the exact original model; redo restores the edits.
    let mut undone = 0usize;
    while fx.call("model_undo", json!({})).is_ok() {
        undone += 1;
    }
    assert!(undone >= 14, "expected many undo entries, got {undone}");
    assert_eq!(debug_model(&fx.app, id), before);
    let mut redone = 0usize;
    while fx.call("model_redo", json!({})).is_ok() {
        redone += 1;
    }
    assert_eq!(redone, undone);
    assert_eq!(debug_model(&fx.app, id), snapshot);
    assert!(fx.call("model_redo", json!({})).is_err());

    // Save-as inside the write root, then reopen through relative write-root fallback.
    let saved = fx.ok("model_save", json!({ "path": "saved.mdl" }));
    assert_eq!(saved["saved"], true);
    assert!(fx.out.join("saved.mdl").is_file());
    // save-as keeps the same asset open and points it at the new path.
    let saved_id = fx.open("saved.mdl");
    assert_eq!(saved_id, id);
    let check = fx.ok("model_validate", json!({ "asset_id": saved_id }));
    assert_eq!(check["valid"], true, "saved validation: {check}");
    let open_assets = fx.ok("model_list", json!({}));
    assert_eq!(open_assets["assets"].as_array().unwrap().len(), 1);
    assert!(
        open_assets["assets"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("saved.mdl")
    );
    // Edit after saving, then close: no-discard is refused and discard closes it.
    fx.ok("model_set_properties", json!({ "flags": 64 }));
    let err = fx
        .call("model_close", json!({ "asset_id": id }))
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    let closed = fx.ok("model_close", json!({ "asset_id": id, "discard": true }));
    assert_eq!(closed["closed"], true);
    assert_eq!(
        fx.ok("model_list", json!({}))["assets"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn pose_parameters_are_editable_and_validated() {
    let mut fx = Fixture::new("pose");
    let id = fx.open("models/xash/xash.mdl");
    let before = debug_model(&fx.app, id);
    let poses = fx.ok("model_section", json!({ "section": "pose_parameters" }));
    assert_eq!(poses["total"], 1);
    let item = &poses["items"][0];
    let start = item["start"].as_f64().unwrap();
    let end = item["end"].as_f64().unwrap();
    assert!(end >= start);
    let value = start + (end - start) * 0.25;
    fx.ok("model_edit_pose", json!({ "index": 0, "value": value }));
    let poses = fx.ok("model_section", json!({ "section": "pose_parameters" }));
    assert!((poses["items"][0]["value"].as_f64().unwrap() - value).abs() < 1e-4);
    let err = fx
        .call(
            "model_edit_pose",
            json!({ "index": 0, "value": end + 100.0 }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    fx.ok("model_undo", json!({}));
    assert_eq!(debug_model(&fx.app, id), before);
}

#[test]
fn all_fixtures_validate() {
    let mut fx = Fixture::new("validate");
    for path in [
        "models/basic/basic.mdl",
        "models/multi/multi.mdl",
        "models/xash/xash.mdl",
        "models/sven/sven.mdl",
        "models/dol/dol.dol",
        "models/seqgroups/seqgroups.mdl",
        "models/exttex/exttex.mdl",
    ] {
        fx.open(path);
        let report = fx.ok("model_validate", json!({}));
        assert_eq!(report["valid"], true, "{path}: {report}");
        assert_eq!(report["roundtrip"]["ok"], true, "{path}: {report}");
    }
}

fn image_block(done: &ToolDone) -> (Vec<u8>, String) {
    let (data, mime) = done
        .content
        .iter()
        .find_map(|block| match block {
            hlam_mcp::ToolContent::Image { data, mime_type } => {
                Some((data.clone(), mime_type.clone()))
            }
            _ => None,
        })
        .expect("image content block");
    (
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap(),
        mime,
    )
}

fn render_ok(fx: &mut Fixture, args: Value) -> (Vec<u8>, String, Value) {
    match fx.call("render_view", args) {
        Ok(done) => {
            let (bytes, mime) = image_block(&done);
            (bytes, mime, done.structured)
        }
        Err(ToolError::Execution(message)) if message.contains("GPU renderer unavailable") => {
            panic!("GPU required for render tests: {message}")
        }
        Err(err) => panic!("render_view failed: {err:?}"),
    }
}

#[test]
fn render_and_exports_cover_formats_overrides_and_paths() {
    let mut fx = Fixture::new("render");
    // Skip gracefully when the test host has no GPU adapter (matching hlam-render GPU tests).
    if hlam_render::LegacyGpuRenderer::new().is_err() {
        return;
    }
    let id = fx.open("models/multi/multi.mdl");
    let (base_bytes, base_mime, base_meta) =
        render_ok(&mut fx, json!({ "width": 48, "height": 48 }));
    assert_eq!(base_mime, "image/png");
    assert_eq!(base_meta["width"], 48);
    assert_eq!(base_meta["height"], 48);
    assert_eq!(base_meta["format"], "png");
    let base_image = RenderImage::from_bytes(&base_bytes).unwrap();
    assert_eq!((base_image.width, base_image.height), (48, 48));
    assert!(!base_image.is_fully_transparent());

    let visual = fx.open("visual/models/visual/visual.mdl");
    let (visual_bytes, _, visual_meta) = render_ok(
        &mut fx,
        json!({ "asset_id": visual, "width": 64, "height": 64 }),
    );
    assert!(visual_meta["drawn_polygons"].as_u64().unwrap() > 0);
    let (_, _, visual_meta_2) = render_ok(
        &mut fx,
        json!({ "asset_id": visual, "width": 64, "height": 64, "pose_skeleton": true }),
    );
    assert!(visual_meta_2["width"].as_u64().unwrap() == 64);
    let (body_bytes, _, _) = render_ok(
        &mut fx,
        json!({
            "asset_id": visual,
            "width": 64,
            "height": 64,
            "bodygroup": { "index": 0, "value": 1 }
        }),
    );
    assert_ne!(
        body_bytes, visual_bytes,
        "bodygroup should change the render"
    );
    fx.app.set_active(Some(AssetId(id as usize)));
    let _ = base_meta;
    let (wire_bytes, _, _) = render_ok(
        &mut fx,
        json!({ "width": 48, "height": 48, "render_mode": "wireframe" }),
    );
    assert_ne!(
        wire_bytes, base_bytes,
        "render_mode should change the render"
    );
    let (flag_bytes, _, _) = render_ok(
        &mut fx,
        json!({ "width": 48, "height": 48, "display_flags": ["bones", "axes"] }),
    );
    assert_ne!(
        flag_bytes, base_bytes,
        "display flags should change the render"
    );
    let (cam_bytes, _, _) = render_ok(
        &mut fx,
        json!({
            "width": 48,
            "height": 48,
            "camera": { "kind": "arc_ball", "pitch": 20.0, "yaw": 120.0, "distance": 10.0, "fov": 40.0 }
        }),
    );
    assert_ne!(
        cam_bytes, base_bytes,
        "camera override should change the render"
    );
    let (transparent_bytes, _, _) = render_ok(
        &mut fx,
        json!({ "width": 48, "height": 48, "transparent": true }),
    );
    let transparent = RenderImage::from_bytes(&transparent_bytes).unwrap();
    assert_eq!(transparent.get_pixel(0, 0)[3], 0);
    assert_eq!(transparent.get_pixel(47, 47)[3], 0);
    let (_, _, seq_meta) = render_ok(
        &mut fx,
        json!({ "width": 48, "height": 48, "sequence": 1, "frame": 0 }),
    );
    assert_eq!(seq_meta["width"], 48);

    for (format, expected_mime) in [
        ("png", "image/png"),
        ("bmp", "image/bmp"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("webp", "image/webp"),
    ] {
        let (bytes, mime, meta) = render_ok(
            &mut fx,
            json!({ "width": 32, "height": 32, "format": format }),
        );
        assert_eq!(mime, expected_mime, "{format}");
        let decoded = RenderImage::from_bytes(&bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (32, 32), "{format}");
        assert_eq!(
            meta["format"],
            if format == "jpeg" { "jpg" } else { format }
        );
    }

    let (_, _, clamped) = render_ok(&mut fx, json!({ "width": 1, "height": 8 }));
    assert_eq!(clamped["width"], 16);
    assert_eq!(clamped["height"], 16);
    let (_, _, clamped_high) = render_ok(&mut fx, json!({ "width": 5000, "height": 16 }));
    assert_eq!(clamped_high["width"], 4096);
    assert_eq!(clamped_high["height"], 16);

    let written = fx
        .call(
            "render_view",
            json!({ "width": 32, "height": 32, "path": "renders/test.webp" }),
        )
        .unwrap();
    assert_eq!(written.structured["format"], "webp");
    let written_path = fx.out.join("renders").join("test.webp");
    assert!(written_path.is_file());
    let decoded = RenderImage::from_bytes(&std::fs::read(&written_path).unwrap()).unwrap();
    assert_eq!((decoded.width, decoded.height), (32, 32));
    assert_eq!(image_block(&written).1, "image/webp");
    let err = fx
        .call(
            "render_view",
            json!({ "width": 16, "height": 16, "path": "../escape.png" }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    let err = fx
        .call(
            "render_view",
            json!({ "width": 16, "height": 16, "path": "renders/out.xyz" }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));

    // Saved view overrides apply to subsequent renders until cleared.
    let set = fx.ok(
        "view_set",
        json!({
            "width": 32,
            "height": 24,
            "render_mode": "wireframe",
            "camera": { "kind": "arc_ball", "fov": 45.0 }
        }),
    );
    assert_eq!(set["view"]["width"], 32);
    let got = fx.ok("view_get", json!({}));
    assert_eq!(got["view"]["render_mode"], "wireframe");
    let (viewed_bytes, _, viewed_meta) = render_ok(&mut fx, json!({}));
    assert_eq!(viewed_meta["width"], 32);
    assert_eq!(viewed_meta["height"], 24);
    assert!(!viewed_bytes.is_empty());
    let overridden = fx.ok("view_set", json!({ "width": 16 }));
    assert_eq!(overridden["view"]["width"], 16);
    assert_eq!(overridden["view"]["height"], 24);
    let cleared = fx.ok("view_set", json!({}));
    assert_eq!(cleared["view"], json!({}));
    let err = fx.call("view_set", json!({ "sequence": 99 })).unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    assert_eq!(fx.ok("view_get", json!({}))["view"], json!({}));

    // Texture export (with nearest scale), UV map export and QC export.
    let exported = fx.ok(
        "export_texture",
        json!({ "index": 0, "path": "tex.bmp", "scale": 2.0 }),
    );
    assert_eq!(exported["width"], 32);
    assert_eq!(exported["height"], 32);
    assert_eq!(exported["format"], "bmp");
    let tex_bytes = std::fs::read(fx.out.join("tex.bmp")).unwrap();
    assert_eq!(&tex_bytes[0..2], b"BM");
    let decoded = RenderImage::from_bytes(&tex_bytes).unwrap();
    assert_eq!((decoded.width, decoded.height), (32, 32));

    let uv = fx.ok("export_uv_map", json!({ "index": 0, "path": "uv.webp" }));
    assert_eq!(uv["format"], "webp");
    let uv_image =
        RenderImage::from_bytes(&std::fs::read(fx.out.join("uv.webp")).unwrap()).unwrap();
    assert_eq!((uv_image.width, uv_image.height), (16, 16));

    let qc = fx.ok("export_qc", json!({}));
    let qc_text = qc["qc"].as_str().unwrap();
    assert!(qc_text.contains("nodes"));
    let qc_file = fx.ok("export_qc", json!({ "path": "model.qc" }));
    assert!(qc_file["path"].as_str().unwrap().ends_with("model.qc"));
    assert_eq!(
        std::fs::read_to_string(fx.out.join("model.qc")).unwrap(),
        qc_text
    );

    let imported = fx.ok(
        "model_import_texture",
        json!({ "index": 0, "path": "tex.bmp" }),
    );
    assert_eq!(imported["asset_id"], id);
    let textures = fx.ok("model_section", json!({ "section": "textures" }));
    assert_eq!(textures["items"][0]["width"], 32);
    assert_eq!(textures["items"][0]["height"], 32);

    let err = fx
        .call(
            "export_texture",
            json!({ "index": 0, "path": "../out.png" }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    let err = fx
        .call("export_qc", json!({ "path": "C:\\Windows\\out.qc" }))
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));

    // Batch render: compact metadata + files by default, inline images only when requested.
    let batch = fx.ok(
        "render_views",
        json!({
            "jobs": [
                { "asset_id": visual, "width": 32, "height": 32, "path": "batch/first.png" },
                { "asset_id": visual, "width": 24, "height": 24, "path": "batch/second.webp" }
            ]
        }),
    );
    assert_eq!(batch["count"], 2);
    assert_eq!(batch["inline"], false);
    assert_eq!(batch["results"].as_array().unwrap().len(), 2);
    assert_eq!(batch["results"][0]["width"], 32);
    assert_eq!(batch["results"][1]["format"], "webp");
    assert!(fx.out.join("batch/first.png").is_file());
    assert!(fx.out.join("batch/second.webp").is_file());
    let batch_done = fx
        .call(
            "render_views",
            json!({
                "jobs": [
                    { "asset_id": visual, "width": 32, "height": 32, "path": "batch/first.png" },
                    { "asset_id": visual, "width": 24, "height": 24, "path": "batch/second.webp" }
                ]
            }),
        )
        .unwrap();
    assert!(
        !batch_done
            .content
            .iter()
            .any(|block| matches!(block, hlam_mcp::ToolContent::Image { .. })),
        "non-inline batch must not return image blocks"
    );

    let inline = fx
        .call(
            "render_views",
            json!({
                "inline": true,
                "jobs": [
                    { "asset_id": visual, "width": 16, "height": 16, "format": "png" },
                    { "asset_id": visual, "width": 16, "height": 16, "format": "webp", "path": "batch/inline.webp" }
                ]
            }),
        )
        .unwrap();
    assert_eq!(inline.structured["count"], 2);
    let images: Vec<_> = inline
        .content
        .iter()
        .filter(|block| matches!(block, hlam_mcp::ToolContent::Image { .. }))
        .collect();
    assert_eq!(images.len(), 2);
    assert_eq!(inline.structured["results"][1]["format"], "webp");
    assert!(fx.out.join("batch/inline.webp").is_file());

    // Batch validation happens before writing any output.
    let err = fx
        .call(
            "render_views",
            json!({
                "jobs": [
                    { "asset_id": visual, "width": 16, "height": 16, "path": "batch/never.png" },
                    { "asset_id": visual, "width": 16, "height": 16, "bogus": 1, "path": "batch/never2.png" }
                ]
            }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    assert!(!fx.out.join("batch/never.png").exists());
    let err = fx
        .call(
            "render_views",
            json!({ "jobs": [{ "asset_id": visual, "width": 16, "height": 16 }] }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    assert!(
        err.message().contains("path") && err.message().contains("inline"),
        "unexpected error: {}",
        err.message()
    );
    let err = fx.call("render_views", json!({ "jobs": [] })).unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    let too_many: Vec<Value> = (0..33)
        .map(|_| json!({ "asset_id": visual, "width": 16, "height": 16, "path": "batch/x.png" }))
        .collect();
    let err = fx
        .call("render_views", json!({ "jobs": too_many }))
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidParams(_)));
    let err = fx
        .call(
            "render_views",
            json!({
                "jobs": [
                    { "asset_id": visual, "width": 16, "height": 16, "path": "batch/bad.png", "sequence": 99 }
                ]
            }),
        )
        .unwrap_err();
    assert!(matches!(err, ToolError::Execution(_)));
    assert!(err.message().contains("jobs[0]"), "{}", err.message());
    assert!(!fx.out.join("batch/bad.png").exists());
}

#[test]
fn multiple_read_roots_are_searched_in_order() {
    let out = temp_dir("multi-out");
    let extra = temp_dir("multi-extra");
    std::fs::create_dir_all(extra.join("nested")).unwrap();
    let models = repo_root().join("fixtures").join("models");
    let roots =
        RootPolicy::from_read_roots(vec![models, extra.clone()], Some(out.clone())).unwrap();
    let mut app = AppState::new();
    let mut ctx = ToolContext::new(roots);
    // A file from the first root opens by its path relative to that root.
    let first = call_tool(
        &mut app,
        &mut ctx,
        "model_open",
        Some(&json!({ "path": "basic/basic.mdl" })),
    )
    .unwrap();
    assert_eq!(first.structured["name"], "basic.mdl");
    // A file only present in the second read root is found after the first root misses.
    let copied = extra.join("nested").join("basic.mdl");
    std::fs::copy(repo_root().join("fixtures/models/basic/basic.mdl"), &copied).unwrap();
    let second = call_tool(
        &mut app,
        &mut ctx,
        "model_open",
        Some(&json!({ "path": "nested/basic.mdl" })),
    )
    .unwrap();
    assert_eq!(second.structured["name"], "basic.mdl");
    // Writes still work only under the single write root.
    let exported = call_tool(
        &mut app,
        &mut ctx,
        "export_texture",
        Some(&json!({ "asset_id": 0, "index": 0, "path": "from-batch.png" })),
    )
    .unwrap();
    assert!(
        exported.structured["path"]
            .as_str()
            .unwrap()
            .ends_with("from-batch.png")
    );
    assert!(out.join("from-batch.png").is_file());
    let outside = call_tool(
        &mut app,
        &mut ctx,
        "export_texture",
        Some(&json!({
            "asset_id": 0,
            "index": 0,
            "path": extra.join("escape.png").to_string_lossy()
        })),
    )
    .unwrap_err();
    assert!(matches!(outside, ToolError::Execution(_)));
    let _ = std::fs::remove_dir_all(&extra);
    let _ = std::fs::remove_dir_all(&out);
}
