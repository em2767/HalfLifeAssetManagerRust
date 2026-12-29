//! Parser / converter tests over the original fixtures (T2.3–T2.8).

use std::path::{Path, PathBuf};

use hlam_core::flags::*;
use hlam_core::{Error, StudioModelType};

fn fixture(name: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("models")
        .join(name)
        .join(file)
}

fn load(name: &str) -> hlam_core::StudioModel {
    let path = fixture(name, &format!("{name}.mdl"));
    hlam_core::load_from_path(&path).expect("fixture loads")
}

#[test]
fn header_and_sections_are_bounds_checked() {
    let model = load("basic");
    let header = model.header();
    assert_eq!(header.id, STUDIOMDL_HDR_ID);
    assert_eq!(header.version, STUDIO_VERSION);
    assert_eq!(header.name, "basic.mdl");
    assert_eq!(header.numbones, 1);
    assert_eq!(header.numbodyparts, 1);
    assert_eq!(header.numtextures, 1);

    // Parse header from truncated/garbage data: typed errors, no panics.
    assert!(matches!(
        hlam_core::parse_model_bytes(vec![0u8; 10]),
        Err(Error::UnexpectedEof { .. })
    ));
    let mut bad_id = model.main_bytes().to_vec();
    bad_id[0..4].copy_from_slice(b"XXXX");
    assert!(matches!(
        hlam_core::parse_model_bytes(bad_id),
        Err(Error::InvalidHeaderId { .. })
    ));
    let mut bad_version = model.main_bytes().to_vec();
    bad_version[4..8].copy_from_slice(&11i32.to_le_bytes());
    assert!(matches!(
        hlam_core::parse_model_bytes(bad_version),
        Err(Error::UnsupportedVersion { found: 11, .. })
    ));
}

#[test]
fn sequences_events_pivots_and_animations_parse() {
    let model = load("basic");
    let editable = hlam_core::convert_to_editable(&model).expect("editable");
    assert_eq!(editable.sequences.len(), 1);
    let seq = &editable.sequences[0];
    assert_eq!(seq.label, "idle");
    assert!((seq.fps - 30.0).abs() < 1e-6);
    assert_eq!(seq.flags, STUDIO_LOOPING);
    assert_eq!(seq.num_frames, 4);
    assert_eq!(seq.events.len(), 1);
    assert_eq!(seq.events[0].frame, 1);
    assert_eq!(seq.events[0].event_id, 5001);
    assert_eq!(seq.events[0].options, "empty");
    assert_eq!(seq.sorted_events.len(), 1);
    assert_eq!(seq.pivots.len(), 1);
    assert_eq!(seq.pivots[0].origin.to_array(), [1.0, 0.0, 0.0]);
    assert_eq!(seq.pivots[0].start, 0);
    assert_eq!(seq.pivots[0].end, 4);
    assert_eq!(seq.animation_blends.len(), 1);
    assert_eq!(seq.animation_blends[0].len(), 1);
    assert_eq!(seq.next_sequence, -1);

    // Multi fixture: two sequences and stable sorting of same-frame events.
    let multi = load("multi");
    let editable = hlam_core::convert_to_editable(&multi).expect("editable");
    assert_eq!(editable.sequences.len(), 2);
    assert_eq!(editable.sequences[0].events.len(), 2);
    assert_eq!(
        editable.sequences[0]
            .sorted_event(0)
            .expect("event 0")
            .event_id,
        1000
    );
    assert_eq!(
        editable.sequences[0]
            .sorted_event(1)
            .expect("event 1")
            .event_id,
        1001
    );
    assert_eq!(editable.sequences[1].label, "two");
    assert_eq!(editable.sequences[1].fps, 12.0);
}

#[test]
fn bodyparts_meshes_vertices_and_textures_parse() {
    let model = load("basic");
    let editable = hlam_core::convert_to_editable(&model).expect("editable");
    assert_eq!(editable.bones.len(), 1);
    assert_eq!(editable.bones[0].name, "root");
    assert_eq!(editable.bone_controllers.len(), 1);
    assert_eq!(editable.hitboxes.len(), 1);
    assert_eq!(editable.hitboxes[0].group, 1);
    assert_eq!(editable.attachments.len(), 1);
    assert_eq!(editable.attachments[0].name, "attach1");
    assert_eq!(editable.bodyparts.len(), 1);
    let bodypart = &editable.bodyparts[0];
    assert_eq!(bodypart.name, "body");
    assert_eq!(bodypart.models.len(), 1);
    let sub = &bodypart.models[0];
    assert_eq!(sub.name, "body");
    assert_eq!(sub.vertices.len(), 3);
    assert_eq!(sub.normals.len(), 3);
    assert_eq!(sub.meshes.len(), 1);
    assert_eq!(sub.meshes[0].num_triangles, 1);
    assert_eq!(sub.meshes[0].skin_ref, 0);
    // One fan command: count=3, 3*(vert,norm,s,t), terminator=0 -> 14 shorts.
    assert_eq!(sub.meshes[0].triangles.len(), 14);
    assert_eq!(sub.meshes[0].triangles[0], 3);
    assert_eq!(*sub.meshes[0].triangles.last().expect("terminator"), 0);

    assert_eq!(editable.textures.len(), 1);
    let tex = &editable.textures[0];
    assert_eq!(tex.name, "basic.bmp");
    assert_eq!((tex.data.width, tex.data.height), (16, 16));
    assert_eq!(tex.data.pixels.len(), 256);
    assert_eq!(tex.data.palette.to_bytes().len(), 768);
    assert_eq!(editable.skin_families, vec![vec![0i16]]);
    assert_eq!(editable.transitions.len(), 1);

    // Multi: two bodyparts, two skin families, two textures, two bones (parented).
    let multi = load("multi");
    let editable = hlam_core::convert_to_editable(&multi).expect("editable");
    assert_eq!(editable.bodyparts.len(), 2);
    assert_eq!(editable.bodyparts[0].models.len(), 2);
    assert_eq!(editable.skin_families.len(), 2);
    assert_eq!(editable.textures.len(), 2);
    assert_eq!(editable.bones.len(), 2);
    assert_eq!(editable.bones[1].parent.map(|b| b.index()), Some(0));
}

#[test]
fn external_texture_file_dol_and_kinds_are_handled() {
    let exttex = load("exttex");
    let editable = hlam_core::convert_to_editable(&exttex).expect("editable");
    assert!(editable.has_external_texture_file);
    assert_eq!(editable.textures.len(), 1);
    assert_eq!(editable.textures[0].name, "exttex.bmp");
    assert_eq!(editable.skin_families, vec![vec![0i16]]);
    assert_eq!(editable.model_type, StudioModelType::HalfLife);

    let seqgroups = load("seqgroups");
    assert_eq!(seqgroups.seq_group_count(), 1);
    assert_eq!(seqgroups.sequence_groups[0].header.name, "seqgroups01");
    let editable = hlam_core::convert_to_editable(&seqgroups).expect("editable");
    assert_eq!(editable.sequences.len(), 2);
    assert_eq!(editable.sequences[1].label, "grouped");
    assert_eq!(editable.sequences[1].fps, 15.0);

    let sven = load("sven");
    assert_eq!(
        hlam_core::determine_studio_model_type(&sven),
        StudioModelType::SvenCoop
    );

    let dol_path = fixture("dol", "dol.dol");
    let dol = hlam_core::load_from_path(&dol_path).expect("dol loads");
    assert!(dol.is_dol());
    let editable = hlam_core::convert_to_editable(&dol).expect("dol editable");
    assert_eq!(editable.textures.len(), 1);
    assert_eq!(editable.textures[0].data.pixels.len(), 64);
    assert_eq!(editable.textures[0].data.palette.to_bytes().len(), 768);
    assert_eq!(editable.model_type, StudioModelType::HalfLife);

    // XashLegacy detection: flags advertise bone info but the sequence layout is classic.
    let basic = load("basic");
    let mut bytes = basic.main_bytes().to_vec();
    let flags = u32::from_le_bytes([bytes[136], bytes[137], bytes[138], bytes[139]]);
    bytes[136..140].copy_from_slice(&(flags | STUDIO_HEADER_HAS_BONE_INFO).to_le_bytes());
    let legacy = hlam_core::parse_model_bytes(bytes).expect("parse");
    assert_eq!(
        hlam_core::determine_studio_model_type(&legacy),
        StudioModelType::XashLegacy
    );
}

#[test]
fn xash_extended_data_is_parsed_and_preserved() {
    let model = load("xash");
    assert!(model.header().soundtable != 0);
    assert!(model.header().flags as u32 & STUDIO_HEADER_HAS_BONE_INFO != 0);
    assert!(model.header().flags as u32 & STUDIO_HEADER_HAS_BONE_WEIGHTS != 0);
    assert_eq!(
        hlam_core::determine_studio_model_type(&model),
        StudioModelType::Xash
    );
    let editable = hlam_core::convert_to_editable(&model).expect("editable");
    assert_eq!(editable.model_type, StudioModelType::Xash);
    assert!(editable.can_preserve_extended_data);
    let ext = &editable.extended_data;
    assert!(ext.has_header2);
    assert_eq!(editable.pose_parameters.len(), 1);
    assert_eq!(editable.pose_parameters[0].name, "body");
    assert!((editable.pose_parameters[0].value - 0.5).abs() < 1e-6);
    assert_eq!(ext.bone_info.len(), 1);
    assert_eq!(ext.bone_proc_rules.len(), 1);
    assert_eq!(ext.bone_proc_rules[0].len(), 140);
    assert_eq!(ext.ik_chains.len(), 1);
    assert_eq!(ext.ik_chain_links.len(), 1);
    assert_eq!(ext.ik_chain_links[0].len(), 28);
    assert_eq!(ext.ik_autoplay_locks.len(), 32);
    assert_eq!(ext.hitbox_sets.len(), 1);
    assert_eq!(ext.hitbox_set_hitboxes[0].len(), 32);
    assert!(ext.key_values.starts_with(b"globalkv=1\0"));
    assert_eq!(ext.key_values.len(), 17);
    assert_eq!(ext.sequences.len(), 1);
    assert_eq!(ext.sequences[0].weight_list.len(), 4);
    assert_eq!(ext.sequences[0].ik_locks.len(), 32);
    assert_eq!(ext.sequences[0].key_values, b"kv=1\0");
    assert_eq!(ext.sequences[0].anim_descriptions.len(), 1);
    assert_eq!(ext.sequences[0].anim_descriptions[0].desc.label, "anim");
    let sub = &editable.bodyparts[0].models[0];
    assert_eq!(sub.vertex_weights.len(), 3);
    assert_eq!(sub.normal_weights.len(), 1);
    assert_eq!(sub.vertex_weights[0].weight, [255, 0, 0, 0]);
    assert_eq!(sub.vertex_weights[0].bone, [0, -1, -1, -1]);
}
