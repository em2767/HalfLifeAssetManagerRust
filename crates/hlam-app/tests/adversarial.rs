//! T6.12 adversarial verification: editing, undo/redo, save/reopen and asset lifecycle.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use glam::Vec3;
use hlam_app::{AppError, AppState};
use hlam_assets::{ModelCommand, SequenceProps};
use hlam_core::editable::StudioSequenceEvent;
use hlam_core::flags::STUDIO_NF_FULLBRIGHT;
use hlam_core::ids::{BoneControllerId, BoneId, EventId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("models")
        .join(name)
        .join(format!("{name}.mdl"))
}

fn temp_case(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hlam-adversarial-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn adversarial_edit_undo_save_and_reopen_in_fresh_state() {
    let dir = temp_case("roundtrip");
    let work = dir.join("work.mdl");
    std::fs::copy(fixture("multi"), &work).unwrap();

    let mut app = AppState::new();
    let id = app.open_file(&work).unwrap();
    let baseline_model = app.asset(id).unwrap().editable.clone();
    let baseline_bytes = hlam_core::convert_from_editable(&work, &baseline_model).unwrap();

    macro_rules! apply_cmd {
        ($app:expr, $id:expr, $cmd:expr $(,)?) => {{
            let command = $cmd;
            assert!($app.apply_command($id, command), "command applies");
        }};
    }

    apply_cmd!(
        &mut app,
        id,
        ModelCommand::set_eye_position(&app.asset(id).unwrap().editable, Vec3::new(7.0, 8.0, 9.0)),
    );
    apply_cmd!(
        &mut app,
        id,
        ModelCommand::set_bounding_box(
            &app.asset(id).unwrap().editable,
            Vec3::new(-6.0, -7.0, -8.0),
            Vec3::new(6.0, 7.0, 8.0),
        ),
    );
    apply_cmd!(
        &mut app,
        id,
        ModelCommand::set_clipping_box(
            &app.asset(id).unwrap().editable,
            Vec3::new(-9.0, -9.0, -9.0),
            Vec3::new(9.0, 9.0, 9.0),
        ),
    );
    apply_cmd!(
        &mut app,
        id,
        ModelCommand::set_flags(&app.asset(id).unwrap().editable, 0x1234),
    );
    apply_cmd!(
        &mut app,
        id,
        ModelCommand::move_origin(&app.asset(id).unwrap().editable, Vec3::new(1.0, -2.0, 3.0)),
    );

    let renamed_bone = {
        let asset = app.asset(id).unwrap();
        let mut bone = asset.editable.bones[1].clone();
        bone.name = "spine_edited".to_string();
        bone.flags = 5;
        bone.axes[0].value = 2.5;
        bone.axes[0].scale = 0.5;
        ModelCommand::change_bone(&asset.editable, 1, bone).unwrap()
    };
    apply_cmd!(&mut app, id, renamed_bone);

    let renamed_submodel = {
        let asset = app.asset(id).unwrap();
        ModelCommand::change_submodel_name(&asset.editable, 0, 1, "upper_custom".to_string())
            .unwrap()
    };
    apply_cmd!(&mut app, id, renamed_submodel);

    let changed_hitbox = {
        let asset = app.asset(id).unwrap();
        let mut hitbox = asset.editable.hitboxes[1].clone();
        hitbox.group = 4;
        hitbox.min = Vec3::splat(-2.0);
        hitbox.max = Vec3::splat(2.0);
        ModelCommand::change_hitbox(&asset.editable, 1, hitbox).unwrap()
    };
    apply_cmd!(&mut app, id, changed_hitbox);

    let changed_controller = {
        let asset = app.asset(id).unwrap();
        let mut controller = asset.editable.bone_controllers[0];
        controller.start = -4.0;
        controller.end = 4.0;
        controller.rest = 1;
        controller.index = 2;
        ModelCommand::change_bone_controller(&asset.editable, 0, controller, Some((1, 0))).unwrap()
    };
    apply_cmd!(&mut app, id, changed_controller);

    let changed_sequence = {
        let asset = app.asset(id).unwrap();
        let mut props = SequenceProps::from_sequence(&asset.editable.sequences[0]);
        props.label = "edited_seq".to_string();
        props.fps = 33.5;
        props.looping = false;
        props.activity = 3;
        props.activity_weight = 7;
        props.linear_movement = Vec3::new(1.0, 2.0, 3.0);
        ModelCommand::change_sequence_props(&asset.editable, 0, props).unwrap()
    };
    apply_cmd!(&mut app, id, changed_sequence);

    let changed_event = {
        let asset = app.asset(id).unwrap();
        let mut event = asset.editable.sequences[0].events[1].clone();
        event.frame = 1;
        event.event_id = 1337;
        event.type_ = 3;
        event.options = "boom".to_string();
        ModelCommand::change_event(&asset.editable, 0, 1, event).unwrap()
    };
    apply_cmd!(&mut app, id, changed_event);

    let added_event = {
        let asset = app.asset(id).unwrap();
        ModelCommand::add_event(
            &asset.editable,
            1,
            0,
            StudioSequenceEvent {
                frame: 0,
                event_id: 9001,
                type_: 2,
                options: "added".to_string(),
            },
        )
        .unwrap()
    };
    apply_cmd!(&mut app, id, added_event);

    let removed_event = {
        let asset = app.asset(id).unwrap();
        ModelCommand::remove_event(&asset.editable, 0, 0).unwrap()
    };
    apply_cmd!(&mut app, id, removed_event);

    let renamed_texture = {
        let asset = app.asset(id).unwrap();
        ModelCommand::change_texture_name(&asset.editable, 0, "custom_a.bmp".to_string()).unwrap()
    };
    apply_cmd!(&mut app, id, renamed_texture);

    let flagged_texture = {
        let asset = app.asset(id).unwrap();
        ModelCommand::change_texture_flags(&asset.editable, 1, STUDIO_NF_FULLBRIGHT).unwrap()
    };
    apply_cmd!(&mut app, id, flagged_texture);

    let imported_texture = {
        let asset = app.asset(id).unwrap();
        let data = hlam_core::editable::StudioTextureData {
            width: 4,
            height: 4,
            pixels: vec![0; 16],
            ..hlam_core::editable::StudioTextureData::default()
        };
        ModelCommand::import_texture(&asset.editable, 1, data).unwrap()
    };
    apply_cmd!(&mut app, id, imported_texture);

    let added_attachment = {
        let asset = app.asset(id).unwrap();
        ModelCommand::add_attachment(
            &asset.editable,
            0,
            hlam_core::editable::StudioAttachment {
                name: "custom_attach".to_string(),
                type_: 1,
                bone: BoneId(1),
                origin: Vec3::new(1.0, 2.0, 3.0),
                vectors: [Vec3::X, Vec3::Y, Vec3::Z],
            },
        )
        .unwrap()
    };
    apply_cmd!(&mut app, id, added_attachment);

    let flipped_normals = {
        let asset = app.asset(id).unwrap();
        ModelCommand::flip_normals(&asset.editable)
    };
    apply_cmd!(&mut app, id, flipped_normals);

    // Adversarial: redo stack must be cleared by a new edit, and undo beyond history is None.
    let depth = app.asset(id).unwrap().undo.undo_depth();
    assert_eq!(depth, 18);
    let edited_model = app.asset(id).unwrap().editable.clone();
    let edited_bytes = hlam_core::convert_from_editable(&work, &edited_model).unwrap();
    for _ in 0..depth {
        assert!(app.undo(id).is_some());
        assert!(app.can_redo(id));
    }
    assert!(app.undo(id).is_none());
    assert!(app.can_redo(id));
    assert_eq!(
        hlam_core::convert_from_editable(&work, &app.asset(id).unwrap().editable).unwrap(),
        baseline_bytes,
        "undoing every edit restores the exact original model bytes"
    );
    for _ in 0..depth {
        assert!(app.redo(id).is_some());
    }
    assert!(app.redo(id).is_none());
    assert_eq!(
        hlam_core::convert_from_editable(&work, &app.asset(id).unwrap().editable).unwrap(),
        edited_bytes
    );
    assert_eq!(
        app.asset(id)
            .unwrap()
            .editable
            .extended_data
            .bone_info
            .len(),
        0
    );

    // Undo FlipNormals, then a new edit (re-flip) clears redo; final state is flipped again.
    assert!(app.undo(id).is_some());
    assert!(app.can_redo(id));
    apply_cmd!(
        &mut app,
        id,
        ModelCommand::flip_normals(&app.asset(id).unwrap().editable)
    );
    assert!(!app.can_redo(id));
    apply_cmd!(
        &mut app,
        id,
        ModelCommand::set_flags(&app.asset(id).unwrap().editable, 0x77)
    );
    assert!(!app.can_redo(id));

    // Save As to a fresh path and reload in a fresh AppState.
    let saved = dir.join("final.mdl");
    app.save_asset_as(id, &saved).unwrap();
    assert!(!app.asset(id).unwrap().modified);
    assert_eq!(app.asset(id).unwrap().path, saved);

    let mut fresh = AppState::new();
    let rid = fresh.open_file(&saved).unwrap();
    let restored = fresh.asset(rid).unwrap();
    assert_eq!(restored.editable.flags, 0x77);
    assert_eq!(restored.editable.eye_position, Vec3::new(7.0, 8.0, 9.0));
    assert_eq!(restored.editable.bounding_min, Vec3::new(-6.0, -7.0, -8.0));
    assert_eq!(restored.editable.bounding_max, Vec3::new(6.0, 7.0, 8.0));
    assert_eq!(restored.editable.clipping_min, Vec3::new(-9.0, -9.0, -9.0));
    assert_eq!(restored.editable.clipping_max, Vec3::new(9.0, 9.0, 9.0));
    let root = &restored.editable.bones[0];
    assert!((root.axes[0].value - 1.0).abs() < 1e-5);
    assert_eq!(restored.editable.bones[1].name, "spine_edited");
    assert_eq!(restored.editable.bones[1].flags, 5);
    assert_eq!(
        restored.editable.bodyparts[0].models[1].name,
        "upper_custom"
    );
    assert_eq!(restored.editable.hitboxes[1].group, 4);
    assert_eq!(restored.editable.bone_controllers[0].start, -4.0);
    assert_eq!(restored.editable.bone_controllers[0].index, 2);
    assert_eq!(
        restored.editable.bones[1].axes[0].controller,
        Some(BoneControllerId(0))
    );
    assert_eq!(restored.editable.sequences[0].label, "edited_seq");
    assert_eq!(restored.editable.sequences[0].fps, 33.5);
    assert_eq!(restored.editable.sequences[0].flags & 1, 0);
    assert_eq!(restored.editable.sequences[0].events.len(), 1);
    assert_eq!(restored.editable.sequences[0].events[0].event_id, 1337);
    assert_eq!(restored.editable.sequences[0].events[0].frame, 1);
    assert_eq!(
        restored.editable.sequences[0].sorted_events,
        vec![EventId(0)]
    );
    assert_eq!(restored.editable.sequences[1].events.len(), 1);
    assert_eq!(restored.editable.sequences[1].events[0].event_id, 9001);
    assert_eq!(restored.editable.textures[0].name, "custom_a.bmp");
    assert_eq!(restored.editable.textures[1].flags, STUDIO_NF_FULLBRIGHT);
    assert_eq!(restored.editable.textures[1].data.width, 4);
    assert_eq!(restored.editable.textures[1].data.height, 4);
    assert_eq!(restored.editable.attachments.len(), 1);
    assert_eq!(restored.editable.attachments[0].name, "custom_attach");
    assert_eq!(
        restored.editable.attachments[0].origin,
        Vec3::new(1.0, 2.0, 3.0)
    );
    let baseline_normals: Vec<Vec3> = baseline_model
        .bodyparts
        .iter()
        .flat_map(|bodypart| &bodypart.models)
        .flat_map(|model| &model.normals)
        .map(|normal| normal.vertex)
        .collect();
    let restored_normals: Vec<Vec3> = restored
        .editable
        .bodyparts
        .iter()
        .flat_map(|bodypart| &bodypart.models)
        .flat_map(|model| &model.normals)
        .map(|normal| normal.vertex)
        .collect();
    assert_eq!(
        restored_normals,
        baseline_normals.iter().map(|n| -*n).collect::<Vec<_>>(),
        "flipped normals persist across save/reload"
    );
    assert!(
        !fresh.can_undo(rid),
        "fresh context starts with no undo history"
    );
    assert_eq!(
        fresh
            .settings
            .recent_files
            .first()
            .and_then(|p| p.file_name()),
        saved.file_name()
    );

    // Adversarial: malformed save target fails without marking the asset clean or moving path.
    let bad = dir.join("missing-parent").join("nested").join("bad.mdl");
    let error = fresh.save_asset_as(rid, &bad).unwrap_err();
    assert!(matches!(error, AppError::Save(_)));
    assert_eq!(
        fresh.asset(rid).unwrap().path,
        saved.canonicalize().unwrap()
    );
    assert!(!fresh.asset(rid).unwrap().modified);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn adversarial_close_guard_one_asset_and_undo_after_undo_all() {
    let dir = temp_case("lifecycle");
    let work = dir.join("basic.mdl");
    std::fs::copy(fixture("basic"), &work).unwrap();

    let mut app = AppState::new();
    app.settings.one_asset_at_a_time = true;
    let id = app.open_file(&work).unwrap();
    assert!(app.apply_command(
        id,
        ModelCommand::set_eye_position(&app.asset(id).unwrap().editable, Vec3::new(4.0, 5.0, 6.0))
    ));
    assert!(matches!(
        app.close_asset(id, false),
        Err(AppError::UnsavedChanges)
    ));
    assert_eq!(app.assets().len(), 1);
    // One-asset-at-a-time replaces the old asset when opening another file; refusing to
    // close the modified one leaves both untouched and returns the error.
    assert!(matches!(
        app.open_file(fixture("multi")),
        Err(AppError::UnsavedChanges)
    ));
    assert_eq!(app.assets().len(), 1);
    assert!(app.asset(id).unwrap().modified);

    let before_save =
        hlam_core::convert_from_editable(&work, &app.asset(id).unwrap().editable).unwrap();
    app.save_asset(id).unwrap();
    assert!(!app.asset(id).unwrap().modified);
    let disk = std::fs::read(&work).unwrap();
    assert_eq!(disk, before_save);

    // Reopen after close starts clean with a fresh undo stack; reloading the saved file keeps
    // the edit.
    app.close_asset(id, true).unwrap();
    assert!(app.assets().is_empty());
    assert!(app.active_id().is_none());
    let reopened = app.open_file(&work).unwrap();
    assert_eq!(
        app.asset(reopened).unwrap().editable.eye_position,
        Vec3::new(4.0, 5.0, 6.0)
    );
    assert!(!app.can_undo(reopened));
    assert!(!app.can_redo(reopened));
    assert!(app.undo(reopened).is_none());
    assert!(app.redo(reopened).is_none());

    // Undo all, then save: the resulting file reloads to the original eye position.
    assert!(app.apply_command(
        reopened,
        ModelCommand::set_eye_position(&app.asset(reopened).unwrap().editable, Vec3::ZERO)
    ));
    assert!(app.undo(reopened).is_some());
    app.save_asset(reopened).unwrap();
    let bytes_after_undo = std::fs::read(&work).unwrap();
    let model = hlam_core::load_from_path(&work).unwrap();
    let editable = hlam_core::convert_to_editable(&model).unwrap();
    assert_eq!(editable.eye_position, Vec3::new(4.0, 5.0, 6.0));
    assert!(bytes_after_undo.starts_with(b"IDST"));

    // One-asset mode closes the clean asset when opening the next one.
    let multi = app.open_file(fixture("multi")).unwrap();
    assert_eq!(app.assets().len(), 1);
    assert_eq!(app.active_id(), Some(multi));
    assert_eq!(app.asset(multi).unwrap().display_name(), "multi.mdl");

    // Opening the same path again reuses the existing tab.
    let again = app.open_file(fixture("multi")).unwrap();
    assert_eq!(again, multi);
    assert_eq!(app.assets().len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}
