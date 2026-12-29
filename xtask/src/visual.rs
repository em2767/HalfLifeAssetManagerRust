//! Visual reference scenes and `cargo xtask diff-visual` implementation.

use std::fs;
use std::path::Path;

use hlam_core::bones::{BoneTransformInfo, BoneTransformer};
use hlam_render::camera::StudioCamera;
use hlam_render::glam::Vec3;
use hlam_render::scene::{RenderMode, SceneState};
use hlam_render::{LegacyGpuRenderer, RenderImage};

pub struct SceneDef {
    pub name: &'static str,
    pub fixture: &'static str,
    pub width: u32,
    pub height: u32,
    pub setup: fn(&mut SceneState, &mut StudioCamera),
}

fn default_setup(scene: &mut SceneState, _camera: &mut StudioCamera) {
    scene.show_ground = false;
    scene.render_mode = RenderMode::TextureShaded;
    scene.show_shadow = false;
}

fn rotated_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    // Legacy ArcBall after a +60 px / -40 px drag from the initial centered view.
    *camera = StudioCamera::arc_ball(Vec3::ZERO, 40.0, 120.0, 8.0);
}

fn wireframe_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.render_mode = RenderMode::Wireframe;
}

fn flat_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.render_mode = RenderMode::FlatShaded;
}

fn smooth_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.render_mode = RenderMode::SmoothShaded;
}

fn overlays_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.show_hitboxes = true;
    scene.show_bones = true;
    scene.show_attachments = true;
    scene.show_eye_position = true;
    scene.show_bbox = true;
    scene.show_cbox = true;
    scene.show_normals = true;
    scene.show_axes = true;
    scene.show_wireframe_overlay = true;
    scene.show_crosshair = true;
}

fn ground_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.show_ground = true;
    scene.show_shadow = true;
    // Legacy ArcBall after dragging +25 px vertically (pitch -25, yaw 180).
    *camera = StudioCamera::arc_ball(Vec3::ZERO, -25.0, 180.0, 8.0);
}

fn alpha_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.transparent_background = true;
}

fn ui_setup(scene: &mut SceneState, camera: &mut StudioCamera) {
    default_setup(scene, camera);
    scene.show_bones = true;
    scene.show_ground = true;
    // Legacy ArcBall after a +20 px / +20 px drag (yaw 160, pitch -20).
    *camera = StudioCamera::arc_ball(Vec3::ZERO, -20.0, 160.0, 8.0);
}

pub const SCENES: &[SceneDef] = &[
    SceneDef {
        name: "basic_smoke",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: default_setup,
    },
    SceneDef {
        name: "multi_texture",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: rotated_setup,
    },
    SceneDef {
        name: "xash_weighted",
        fixture: "visual_xash",
        width: 1918,
        height: 1078,
        setup: default_setup,
    },
    SceneDef {
        name: "multi_wireframe",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: wireframe_setup,
    },
    SceneDef {
        name: "multi_flat",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: flat_setup,
    },
    SceneDef {
        name: "multi_smooth",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: smooth_setup,
    },
    SceneDef {
        name: "sven_fullbright",
        fixture: "visual_sven",
        width: 1918,
        height: 1078,
        setup: default_setup,
    },
    SceneDef {
        name: "basic_overlays",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: overlays_setup,
    },
    SceneDef {
        name: "basic_ground",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: ground_setup,
    },
    SceneDef {
        name: "basic_alpha",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: alpha_setup,
    },
    SceneDef {
        name: "dol_texture",
        fixture: "visual_dol",
        width: 1918,
        height: 1078,
        setup: default_setup,
    },
    SceneDef {
        name: "ui_boot",
        fixture: "visual",
        width: 1918,
        height: 1078,
        setup: ui_setup,
    },
];

pub fn scenes_for_set(set: &str) -> Option<Vec<&'static SceneDef>> {
    let all = || SCENES.iter().collect::<Vec<_>>();
    match set {
        "smoke" => Some(SCENES.iter().filter(|s| s.name == "basic_smoke").collect()),
        "tex" => Some(
            SCENES
                .iter()
                .filter(|s| matches!(s.name, "multi_texture" | "xash_weighted" | "dol_texture"))
                .collect(),
        ),
        "modes" => Some(
            SCENES
                .iter()
                .filter(|s| {
                    matches!(
                        s.name,
                        "multi_wireframe" | "multi_flat" | "multi_smooth" | "sven_fullbright"
                    )
                })
                .collect(),
        ),
        "overlays" => Some(
            SCENES
                .iter()
                .filter(|s| s.name == "basic_overlays")
                .collect(),
        ),
        "scene" => Some(
            SCENES
                .iter()
                .filter(|s| matches!(s.name, "basic_ground" | "basic_alpha"))
                .collect(),
        ),
        "ui" => Some(SCENES.iter().filter(|s| s.name == "ui_boot").collect()),
        "all" => Some(all()),
        _ => None,
    }
}

pub struct PreparedScene {
    pub editable: hlam_core::editable::EditableStudioModel,
    pub bones: Vec<hlam_render::glam::Mat4>,
    pub camera: StudioCamera,
    pub scene: SceneState,
}

pub fn prepare_scene(root: &Path, def: &SceneDef) -> Result<PreparedScene, String> {
    let dir = root
        .join("fixtures")
        .join("visual")
        .join("models")
        .join(def.fixture);
    let mdl = dir.join(format!("{}.mdl", def.fixture));
    let dol = dir.join(format!("{}.dol", def.fixture));
    let path = if mdl.is_file() { mdl } else { dol };
    let model =
        hlam_core::load_from_path(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let editable = hlam_core::convert_to_editable(&model).map_err(|err| err.to_string())?;
    let seq = if editable.sequences.is_empty() { -1 } else { 0 };
    let info = BoneTransformInfo::with_sequence(seq, 0.0);
    let bones = {
        let mut transformer = BoneTransformer::new();
        transformer.set_up_bones(&editable, &info)[..].to_vec()
    };
    let mut scene = SceneState::default();
    let mut camera = if let Some(sequence) = editable.sequences.first() {
        StudioCamera::centered_x(sequence.bb_min, sequence.bb_max)
    } else {
        StudioCamera::default()
    };
    (def.setup)(&mut scene, &mut camera);
    camera.set_window_size(def.width, def.height);
    Ok(PreparedScene {
        editable,
        bones,
        camera,
        scene,
    })
}

pub fn render_scene_gpu(
    gpu: &mut LegacyGpuRenderer,
    root: &Path,
    def: &SceneDef,
) -> Result<RenderImage, String> {
    let prepared = prepare_scene(root, def)?;
    gpu.render(
        &prepared.editable,
        &prepared.bones,
        &prepared.camera,
        &prepared.scene,
        def.width,
        def.height,
    )
}

pub fn run(root: &Path, set: &str, generate: bool) -> Result<(), String> {
    let Some(scenes) = scenes_for_set(set) else {
        return Err(format!(
            "unknown visual set '{set}' (known: smoke, tex, modes, overlays, scene, ui, all)"
        ));
    };
    let reference_dir = root.join("fixtures").join("visual").join("all");
    let scratch = root.join("target").join("xtask");
    fs::create_dir_all(&scratch).map_err(|err| format!("cannot create scratch dir: {err}"))?;
    if generate {
        fs::create_dir_all(&reference_dir)
            .map_err(|err| format!("cannot create {}: {err}", reference_dir.display()))?;
    }
    let mut gpu = LegacyGpuRenderer::new()?;
    let mut entries = Vec::new();
    for def in &scenes {
        let actual = render_scene_gpu(&mut gpu, root, def)?;
        let _ = actual.save_png(&scratch.join(format!("actual-{set}-{}.png", def.name)));
        let reference_path = reference_dir.join(format!("{}.png", def.name));
        if generate {
            actual
                .save_png(&reference_path)
                .map_err(|err| format!("cannot write {}: {err}", reference_path.display()))?;
            println!("diff-visual {set}/{}: generated reference", def.name);
            entries.push(format!(
                "{{\"scene\":\"{}\",\"status\":\"generated\"}}",
                def.name
            ));
            continue;
        }
        let reference_bytes = fs::read(&reference_path).map_err(|_| {
            format!(
                "missing visual reference {}; run `cargo xtask diff-visual --set {set} --generate` (new baselines only)",
                reference_path.display()
            )
        })?;
        let reference = RenderImage::from_png(&reference_bytes)
            .ok_or_else(|| format!("cannot decode {}", reference_path.display()))?;
        let (stats, diff) = hlam_render::compare_images(&reference, &actual)?;
        let diff_path = scratch.join(format!("diff-{set}-{}.png", def.name));
        diff.save_png(&diff_path)
            .map_err(|err| format!("cannot write {}: {err}", diff_path.display()))?;
        let pass = hlam_render::passes(&stats);
        println!(
            "diff-visual {set}/{}: ssim {:.6}, changed {:.3}% ({} px), max diff {}, {}",
            def.name,
            stats.ssim,
            stats.changed_pixel_percent,
            stats.changed_pixels,
            stats.max_channel_diff,
            if pass { "pass" } else { "FAIL" }
        );
        entries.push(format!(
            "{{\"scene\":\"{}\",\"ssim\":{:.6},\"changed_percent\":{:.4},\"changed_pixels\":{},\"max_diff\":{},\"pass\":{}}}",
            def.name,
            stats.ssim,
            stats.changed_pixel_percent,
            stats.changed_pixels,
            stats.max_channel_diff,
            pass
        ));
        if !pass {
            return Err(format!(
                "visual regression in {set}/{}: ssim {} < 0.95 or changed {}% > 0.1% (one-pixel tolerance) or max diff {} > 64 (diff {})",
                def.name,
                stats.ssim,
                stats.changed_pixel_percent,
                stats.max_channel_diff,
                diff_path.display()
            ));
        }
    }
    let json = format!(
        "{{\"schema\":1,\"command\":\"diff-visual\",\"set\":\"{set}\",\"mode\":\"{}\",\"scenes\":[{}],\"status\":\"ok\"}}\n",
        if generate { "generate" } else { "check" },
        entries.join(",")
    );
    fs::write(scratch.join("diff-visual.json"), json)
        .map_err(|err| format!("cannot write diff-visual.json: {err}"))?;
    println!(
        "diff-visual {set}: {} scene(s) {}",
        scenes.len(),
        if generate { "generated" } else { "passed" }
    );
    Ok(())
}
