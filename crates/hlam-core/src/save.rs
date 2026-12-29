//! `ConvertFromEditable` + save (mirrors legacy `StudioModelUtils.cpp` / `StudioModelIO.cpp`).

use std::path::Path;

use crate::editable::*;
use crate::error::{Error, Result};
use crate::extensions::*;
use crate::flags::*;
use crate::format::*;
use crate::io::ByteWriter;
use crate::kind::StudioModelType;

const STUDIO_MODEL_BUFFER_SIZE: usize = 16 * 1024 * 1024;

fn should_preserve_extended_data(model: &EditableStudioModel) -> bool {
    model.model_type.is_xash() && model.can_preserve_extended_data
}

fn write_events(model: &StudioSequence, writer: &mut ByteWriter) -> i32 {
    let event_index = writer.len() as i32;
    for event in &model.sorted_events {
        if let Some(event) = model.events.get(event.index()) {
            let raw = MStudioEvent {
                frame: event.frame,
                event: event.event_id,
                type_: event.type_,
                options: event.options.clone(),
            };
            raw.write(writer);
        }
    }
    writer.align4();
    event_index
}

fn encode<T>(value: &T, write_fn: impl FnOnce(&T, &mut ByteWriter)) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    write_fn(value, &mut writer);
    writer.into_vec()
}

fn write_bones(model: &EditableStudioModel, header: &mut StudioHeader, writer: &mut ByteWriter) {
    let mut bone_controller_to_bone_map = [0i32; MAXSTUDIOCONTROLLERS];
    {
        header.numbones = model.bones.len() as i32;
        header.boneindex = writer.len() as i32;
        for (i, source) in model.bones.iter().enumerate() {
            let mut dest = MStudioBone {
                name: source.name.clone(),
                parent: source.parent.map_or(-1, |parent| parent.index() as i32),
                flags: source.flags,
                bonecontroller: [-1; 6],
                value: [0.0; 6],
                scale: [0.0; 6],
            };
            for j in 0..STUDIO_NUM_COORDINATE_AXES {
                let axis = &source.axes[j];
                if let Some(controller) = axis.controller {
                    dest.bonecontroller[j] = controller.index() as i32;
                    if let Some(slot) = bone_controller_to_bone_map.get_mut(controller.index()) {
                        *slot = i as i32;
                    }
                }
                dest.value[j] = axis.value;
                dest.scale[j] = axis.scale;
            }
            dest.write(writer);
        }

        let ext = &model.extended_data;
        if should_preserve_extended_data(model)
            && !ext.bone_info.is_empty()
            && ext.bone_info.len() == model.bones.len()
        {
            let mut infos = ext.bone_info.clone();
            for info in &mut infos {
                info[68..72].copy_from_slice(&0i32.to_le_bytes());
            }
            let bone_info_offset = writer.reserve(infos.len() * BONE_INFO_SIZE);
            for (i, info) in infos.iter_mut().enumerate() {
                let rule = ext.bone_proc_rules.get(i).map(Vec::as_slice).unwrap_or(&[]);
                if rule.is_empty() {
                    continue;
                }
                let rule_offset = writer.len() as i32;
                let proc_type = i32::from_le_bytes([info[64], info[65], info[66], info[67]]);
                if proc_type == STUDIO_PROC_QUAT_INTERP && rule.len() >= QUAT_INTERP_BONE_SIZE {
                    let mut interp = rule[..QUAT_INTERP_BONE_SIZE].to_vec();
                    let trigger_index = rule_offset.wrapping_add(QUAT_INTERP_BONE_SIZE as i32);
                    interp[8..12].copy_from_slice(&trigger_index.to_le_bytes());
                    writer.write_bytes(&interp);
                    writer.write_bytes(&rule[QUAT_INTERP_BONE_SIZE..]);
                } else {
                    writer.write_bytes(rule);
                }
                writer.align4();
                info[68..72].copy_from_slice(&rule_offset.to_le_bytes());
            }
            for (i, info) in infos.iter().enumerate() {
                let _ = writer.patch(bone_info_offset + i * BONE_INFO_SIZE, info);
            }
        }
    }

    {
        header.numbonecontrollers = model.bone_controllers.len() as i32;
        header.bonecontrollerindex = writer.len() as i32;
        for (i, source) in model.bone_controllers.iter().enumerate() {
            let dest = MStudioBoneController {
                bone: bone_controller_to_bone_map.get(i).copied().unwrap_or(0),
                type_: source.type_,
                start: source.start,
                end: source.end,
                rest: 0,
                index: source.index,
            };
            dest.write(writer);
        }
        writer.align4();
    }
}

fn write_attachments(
    model: &EditableStudioModel,
    header: &mut StudioHeader,
    writer: &mut ByteWriter,
) {
    header.numattachments = model.attachments.len() as i32;
    header.attachmentindex = writer.len() as i32;
    for source in &model.attachments {
        let dest = MStudioAttachment {
            name: source.name.clone(),
            type_: source.type_,
            bone: source.bone.index() as i32,
            org: source.origin.to_array(),
            vectors: [
                source.vectors[0].to_array(),
                source.vectors[1].to_array(),
                source.vectors[2].to_array(),
            ],
        };
        dest.write(writer);
    }
    writer.align4();
}

fn write_hitboxes(model: &EditableStudioModel, header: &mut StudioHeader, writer: &mut ByteWriter) {
    header.numhitboxes = model.hitboxes.len() as i32;
    header.hitboxindex = writer.len() as i32;
    for source in &model.hitboxes {
        let dest = MStudioBbox {
            bone: source.bone.index() as i32,
            group: source.group,
            bbmin: source.min.to_array(),
            bbmax: source.max.to_array(),
        };
        dest.write(writer);
    }
    writer.align4();
}

fn write_animations(model: &EditableStudioModel, writer: &mut ByteWriter) -> Vec<i32> {
    let mut indices = Vec::with_capacity(model.sequences.len());
    let bone_count = model.bones.len();
    for source in &model.sequences {
        let anim_count = source.animation_blends.len() * bone_count;
        let mut animations = vec![MStudioAnim::default(); anim_count];
        indices.push(writer.len() as i32);
        let animation_start = writer.reserve(anim_count * ANIM_SIZE);
        for (blend, bones) in source.animation_blends.iter().enumerate() {
            for bone in 0..bone_count {
                let index = blend * bone_count + bone;
                let Some(animation) = bones.get(bone) else {
                    continue;
                };
                for axis in 0..STUDIO_NUM_COORDINATE_AXES {
                    let values = &animation.data[axis];
                    if values.is_empty() {
                        animations[index].offset[axis] = 0;
                    } else {
                        let relative = writer.len() as i64 - animation_start as i64;
                        let field_offset = (index * ANIM_SIZE) as i64;
                        animations[index].offset[axis] = (relative - field_offset) as u16;
                        for value in values {
                            writer.write_bytes(&value.0);
                        }
                    }
                }
            }
        }
        writer.align4();
        for (i, anim) in animations.iter().enumerate() {
            if let Err(err) = writer.patch(
                animation_start + i * ANIM_SIZE,
                &encode(anim, |a, w| a.write(w)),
            ) {
                // Patching a reserved block should never fail; keep the error observable in debug.
                debug_assert!(false, "animation patch failed: {err}");
            }
        }
    }
    indices
}

fn write_sequences(
    model: &EditableStudioModel,
    animation_indices: &[i32],
    header: &mut StudioHeader,
    writer: &mut ByteWriter,
) {
    let write_extended =
        should_preserve_extended_data(model) && model.model_type == StudioModelType::Xash;
    header.numseq = model.sequences.len() as i32;
    header.seqindex = writer.len() as i32;
    let seq_offset = writer.reserve(model.sequences.len() * SEQ_DESC_SIZE);
    let ext = &model.extended_data;

    let mut classic_sequences = Vec::with_capacity(model.sequences.len());
    let mut extended_sequences = Vec::with_capacity(model.sequences.len());

    for (i, source) in model.sequences.iter().enumerate() {
        let blend_data = source.blend_data;
        if write_extended {
            let mut dest = ExtendedSequenceDesc {
                label: source.label.clone(),
                fps: source.fps,
                flags: source.flags,
                activity: source.activity,
                actweight: source.activity_weight,
                numframes: source.num_frames,
                numblends: source.animation_blends.len() as i32,
                motiontype: source.motion_type,
                motionbone: source.motion_bone,
                linearmovement: source.linear_movement.to_array(),
                seqgroup: 0,
                animindex: animation_indices.get(i).copied().unwrap_or(0),
                blendtype: [blend_data[0].type_, blend_data[1].type_],
                blendstart: [blend_data[0].start, blend_data[1].start],
                blendend: [blend_data[0].end, blend_data[1].end],
                bbmin: source.bb_min.to_array(),
                bbmax: source.bb_max.to_array(),
                entrynode: source.entry_node,
                exitnode: source.exit_node,
                nodeflags: source.node_flags as u8,
                ..ExtendedSequenceDesc::default()
            };
            let sequence_data = ext.sequences.get(i);
            if let Some(data) = sequence_data {
                dest.groupsize = data.group_size;
                dest.numautolayers = (data.auto_layers.len() / AUTO_LAYER_SIZE) as u8;
                dest.numiklocks = (data.ik_locks.len() / IK_LOCK_SIZE) as u8;
                dest.cycleposeindex = data.cycle_pose_index;
                dest.fadeintime = data.fade_in_time;
                dest.fadeouttime = data.fade_out_time;
            }
            dest.eventindex = write_events(source, writer);
            dest.numevents = source.sorted_events.len() as i32;

            if let Some(data) = sequence_data {
                if !data.weight_list.is_empty() {
                    dest.weightlistindex = writer.len() as i32;
                    writer.write_bytes(&data.weight_list);
                    writer.align4();
                }
                if !data.key_values.is_empty() {
                    dest.keyvalueindex = writer.len() as i32;
                    writer.write_bytes(&data.key_values);
                    writer.align4();
                }
                if !data.auto_layers.is_empty() {
                    dest.autolayerindex = writer.len() as i32;
                    writer.write_bytes(&data.auto_layers);
                    writer.align4();
                }
                if !data.ik_locks.is_empty() {
                    dest.iklockindex = writer.len() as i32;
                    writer.write_bytes(&data.ik_locks);
                    writer.align4();
                }
                if !data.anim_descriptions.is_empty() {
                    let anim_desc_offset = writer.len() as i32;
                    let count = data.anim_descriptions.len();
                    let desc_offset = writer.reserve(count * ANIM_DESC_SIZE);
                    let mut descriptions: Vec<StudioAnimDesc> = Vec::with_capacity(count);
                    for description in &data.anim_descriptions {
                        let mut desc = description.desc.clone();
                        desc.movement_index = 0;
                        desc.ik_rule_index = 0;
                        descriptions.push(desc);
                    }
                    for (d, description) in data.anim_descriptions.iter().enumerate() {
                        if !description.movements.is_empty() {
                            descriptions[d].movement_index = writer.len() as i32;
                            writer.write_bytes(&description.movements);
                            writer.align4();
                        }
                        if !description.ik_rules.is_empty() {
                            let rule_count = description.ik_rules.len() / IK_RULE_SIZE;
                            let mut rules =
                                description.ik_rules[..rule_count * IK_RULE_SIZE].to_vec();
                            for r in 0..rule_count {
                                rules[r * IK_RULE_SIZE + 64..r * IK_RULE_SIZE + 68]
                                    .copy_from_slice(&0i32.to_le_bytes());
                                let error = description.ik_errors.get(r).filter(|e| !e.is_empty());
                                if let Some(error) = error {
                                    let error_offset = writer.len() as i32;
                                    rules[r * IK_RULE_SIZE + 64..r * IK_RULE_SIZE + 68]
                                        .copy_from_slice(&error_offset.to_le_bytes());
                                    writer.write_bytes(error);
                                    writer.align4();
                                }
                            }
                            descriptions[d].ik_rule_index = writer.len() as i32;
                            writer.write_bytes(&rules);
                            writer.align4();
                        }
                    }
                    let mut desc_bytes = ByteWriter::with_capacity(count * ANIM_DESC_SIZE);
                    for desc in &descriptions {
                        desc.write(&mut desc_bytes);
                    }
                    let _ = writer.patch(desc_offset, desc_bytes.as_slice());
                    dest.animdescindex = anim_desc_offset;
                }
            }
            extended_sequences.push(dest);
        } else {
            let mut dest = MStudioSeqDesc {
                label: source.label.clone(),
                fps: source.fps,
                flags: source.flags,
                activity: source.activity,
                actweight: source.activity_weight,
                numframes: source.num_frames,
                numblends: source.animation_blends.len() as i32,
                motiontype: source.motion_type,
                motionbone: source.motion_bone,
                linearmovement: source.linear_movement.to_array(),
                seqgroup: 0,
                animindex: animation_indices.get(i).copied().unwrap_or(0),
                blendtype: [blend_data[0].type_, blend_data[1].type_],
                blendstart: [blend_data[0].start, blend_data[1].start],
                blendend: [blend_data[0].end, blend_data[1].end],
                bbmin: source.bb_min.to_array(),
                bbmax: source.bb_max.to_array(),
                entrynode: source.entry_node,
                exitnode: source.exit_node,
                nodeflags: source.node_flags,
                nextseq: source.next_sequence,
                ..MStudioSeqDesc::default()
            };
            dest.eventindex = write_events(source, writer);
            dest.numevents = source.sorted_events.len() as i32;

            dest.pivotindex = writer.len() as i32;
            dest.numpivots = source.pivots.len() as i32;
            for pivot in &source.pivots {
                let raw = MStudioPivot {
                    org: pivot.origin.to_array(),
                    start: pivot.start,
                    end: pivot.end,
                };
                raw.write(writer);
            }
            writer.align4();
            classic_sequences.push(dest);
        }
    }

    let mut array_writer = ByteWriter::with_capacity(model.sequences.len() * SEQ_DESC_SIZE);
    if write_extended {
        for sequence in &extended_sequences {
            sequence.write(&mut array_writer);
        }
    } else {
        for sequence in &classic_sequences {
            sequence.write(&mut array_writer);
        }
    }
    let _ = writer.patch(seq_offset, array_writer.as_slice());
}

fn write_sequence_groups(
    model: &EditableStudioModel,
    header: &mut StudioHeader,
    writer: &mut ByteWriter,
) {
    header.numseqgroups = model.sequence_groups.len() as i32;
    header.seqgroupindex = writer.len() as i32;
    for source in &model.sequence_groups {
        let dest = MStudioSeqGroup {
            label: source.label.clone(),
            name: String::new(),
            unused1: 0,
            unused2: 0,
        };
        dest.write(writer);
    }
    writer.align4();
}

fn write_transitions(
    model: &EditableStudioModel,
    header: &mut StudioHeader,
    writer: &mut ByteWriter,
) {
    let count = model.transitions.len();
    header.numtransitions = count as i32;
    header.transitionindex = writer.len() as i32;
    let offset = writer.write_zeros(count * count);
    for (i, row) in model.transitions.iter().enumerate() {
        let row_offset = offset + i * count;
        let len = row.len().min(count);
        let _ = writer.patch(row_offset, &row[..len]);
    }
    writer.align4();
}

fn write_bodyparts(
    model: &EditableStudioModel,
    header: &mut StudioHeader,
    writer: &mut ByteWriter,
) {
    header.numbodyparts = model.bodyparts.len() as i32;
    header.bodypartindex = writer.len() as i32;
    let bodypart_array_offset = writer.reserve(model.bodyparts.len() * BODYPART_SIZE);

    let models_count: usize = model.bodyparts.iter().map(|b| b.models.len()).sum();
    let mut models_offset = writer.len() as i64;
    writer.reserve(models_count * MODEL_SIZE);

    let mut bodyparts: Vec<MStudioBodypart> = Vec::with_capacity(model.bodyparts.len());

    for source_bodypart in &model.bodyparts {
        let bodypart = MStudioBodypart {
            name: source_bodypart.name.clone(),
            nummodels: source_bodypart.models.len() as i32,
            base: source_bodypart.base,
            modelindex: models_offset as i32,
        };
        models_offset += (bodypart.nummodels as i64) * MODEL_SIZE as i64;

        let mut models: Vec<MStudioModel> = Vec::with_capacity(source_bodypart.models.len());
        for source_model in &source_bodypart.models {
            let mut dest_model = MStudioModel {
                name: source_model.name.clone(),
                ..MStudioModel::default()
            };

            {
                dest_model.numverts = source_model.vertices.len() as i32;
                dest_model.vertinfoindex = writer.len() as i32;
                let count = source_model.vertices.len();
                let block = writer.write_zeros(count);
                for (j, vertex) in source_model.vertices.iter().enumerate() {
                    let _ = writer.patch(block + j, &[vertex.bone.index() as u8]);
                }
                writer.align4();
            }
            {
                dest_model.numnorms = source_model.normals.len() as i32;
                dest_model.norminfoindex = writer.len() as i32;
                let count = source_model.normals.len();
                let block = writer.write_zeros(count);
                for (j, normal) in source_model.normals.iter().enumerate() {
                    let _ = writer.patch(block + j, &[normal.bone.index() as u8]);
                }
                writer.align4();
            }
            {
                dest_model.vertindex = writer.len() as i32;
                for vertex in &source_model.vertices {
                    writer.write_bytes(
                        &vertex
                            .vertex
                            .to_array()
                            .iter()
                            .flat_map(|v| v.to_le_bytes())
                            .collect::<Vec<u8>>(),
                    );
                }
                writer.align4();
            }
            {
                dest_model.normindex = writer.len() as i32;
                for normal in &source_model.normals {
                    writer.write_bytes(
                        &normal
                            .vertex
                            .to_array()
                            .iter()
                            .flat_map(|v| v.to_le_bytes())
                            .collect::<Vec<u8>>(),
                    );
                }
                writer.align4();
            }
            {
                dest_model.nummesh = source_model.meshes.len() as i32;
                dest_model.meshindex = writer.len() as i32;
                let mesh_array = writer.reserve(source_model.meshes.len() * MESH_SIZE);
                let mut meshes = Vec::with_capacity(source_model.meshes.len());
                for source_mesh in &source_model.meshes {
                    writer.align4();
                    let dest_mesh = MStudioMesh {
                        numtris: source_mesh.num_triangles,
                        skinref: source_mesh.skin_ref,
                        numnorms: source_mesh.num_norms,
                        normindex: 0,
                        triindex: writer.len() as i32,
                    };
                    for triangle in &source_mesh.triangles {
                        writer.write_i16(*triangle);
                    }
                    writer.align4();
                    meshes.push(dest_mesh);
                }
                let mut mesh_bytes = ByteWriter::with_capacity(meshes.len() * MESH_SIZE);
                for mesh in &meshes {
                    mesh.write(&mut mesh_bytes);
                }
                let _ = writer.patch(mesh_array, mesh_bytes.as_slice());
            }
            if should_preserve_extended_data(model) {
                if !source_model.vertex_weights.is_empty()
                    && source_model.vertex_weights.len() == source_model.vertices.len()
                {
                    dest_model.numgroups = writer.len() as i32;
                    for weight in &source_model.vertex_weights {
                        let bytes = encode(weight, |w, writer| w.write(writer));
                        writer.write_bytes(&bytes);
                    }
                    writer.align4();
                }
                if !source_model.normal_weights.is_empty()
                    && source_model.normal_weights.len() == source_model.normals.len()
                {
                    dest_model.groupindex = writer.len() as i32;
                    for weight in &source_model.normal_weights {
                        let bytes = encode(weight, |w, writer| w.write(writer));
                        writer.write_bytes(&bytes);
                    }
                    writer.align4();
                }
            }
            models.push(dest_model);
        }

        let mut model_bytes = ByteWriter::with_capacity(models.len() * MODEL_SIZE);
        for model in &models {
            model.write(&mut model_bytes);
        }
        let model_start = bodypart.modelindex as usize;
        let _ = writer.patch(model_start, model_bytes.as_slice());
        bodyparts.push(bodypart);
    }
    writer.align4();
    let mut bp_bytes = ByteWriter::with_capacity(bodyparts.len() * BODYPART_SIZE);
    for bp in &bodyparts {
        bp.write(&mut bp_bytes);
    }
    let _ = writer.patch(bodypart_array_offset, bp_bytes.as_slice());
}

fn write_textures(model: &EditableStudioModel, header: &mut StudioHeader, writer: &mut ByteWriter) {
    header.numtextures = model.textures.len() as i32;
    header.textureindex = writer.len() as i32;
    let texture_array = writer.reserve(model.textures.len() * TEXTURE_SIZE);
    writer.align4();

    header.numskinfamilies = model.skin_families.len() as i32;
    header.numskinref = model
        .skin_families
        .first()
        .map_or(0, |family| family.len() as i32);
    header.skinindex = writer.len() as i32;
    for family in &model.skin_families {
        for entry in family {
            writer.write_i16(*entry);
        }
    }
    writer.align4();
    header.texturedataindex = writer.len() as i32;

    let mut textures = Vec::with_capacity(model.textures.len());
    for source in &model.textures {
        let dest = MStudioTexture {
            name: source.name.clone(),
            flags: source.flags,
            width: source.data.width,
            height: source.data.height,
            index: writer.len() as i32,
        };
        writer.write_bytes(&source.data.pixels);
        writer.write_bytes(&source.data.palette.to_bytes());
        textures.push(dest);
    }
    writer.align4();
    let mut tex_bytes = ByteWriter::with_capacity(textures.len() * TEXTURE_SIZE);
    for tex in &textures {
        tex.write(&mut tex_bytes);
    }
    let _ = writer.patch(texture_array, tex_bytes.as_slice());
}

fn write_extended_header(
    model: &EditableStudioModel,
    header: &mut StudioHeader,
    writer: &mut ByteWriter,
) {
    if !should_preserve_extended_data(model) || !model.extended_data.has_header2 {
        return;
    }
    let ext = &model.extended_data;
    let mut header2 = ext.header2;
    header2.poseparamindex = 0;
    header2.ikautoplaylockindex = 0;
    header2.ikchainindex = 0;
    header2.keyvalueindex = 0;
    header2.hitboxsetindex = 0;

    writer.align4();

    if !model.pose_parameters.is_empty() {
        let mut bytes =
            ByteWriter::with_capacity(model.pose_parameters.len() * POSE_PARAM_DESC_SIZE);
        for param in &model.pose_parameters {
            let desc = StudioPoseParamDesc {
                name: param.name.clone(),
                flags: param.flags,
                start: param.start,
                end: param.end,
                loop_: param.loop_,
            };
            desc.write(&mut bytes);
        }
        header2.numposeparameters = model.pose_parameters.len() as i32;
        header2.poseparamindex = writer.len() as i32;
        writer.write_bytes(bytes.as_slice());
        writer.align4();
    } else if !ext.pose_params.is_empty() {
        header2.poseparamindex = writer.len() as i32;
        writer.write_bytes(&ext.pose_params);
        writer.align4();
    }

    if !ext.ik_autoplay_locks.is_empty() {
        header2.ikautoplaylockindex = writer.len() as i32;
        writer.write_bytes(&ext.ik_autoplay_locks);
        writer.align4();
    }

    if !ext.ik_chains.is_empty() {
        let chains_offset = writer.len() as i32;
        let mut chains = ext.ik_chains.clone();
        for chain in &mut chains {
            chain.link_index = 0;
        }
        let chains_array = writer.reserve(chains.len() * IK_CHAIN_SIZE);
        for (i, chain) in chains.iter_mut().enumerate() {
            if let Some(links) = ext.ik_chain_links.get(i).filter(|links| !links.is_empty()) {
                chain.link_index = writer.len() as i32;
                writer.write_bytes(links);
                writer.align4();
            }
        }
        let mut bytes = ByteWriter::with_capacity(chains.len() * IK_CHAIN_SIZE);
        for chain in &chains {
            chain.write(&mut bytes);
        }
        let _ = writer.patch(chains_array, bytes.as_slice());
        header2.ikchainindex = chains_offset;
    }

    if !ext.key_values.is_empty() {
        header2.keyvalueindex = writer.len() as i32;
        header2.keyvaluesize = ext.key_values.len() as i32;
        writer.write_bytes(&ext.key_values);
        writer.align4();
    }

    if !ext.hitbox_sets.is_empty() {
        let sets_offset = writer.len() as i32;
        let mut sets = ext.hitbox_sets.clone();
        for set in &mut sets {
            set.hitbox_index = 0;
        }
        let sets_array = writer.reserve(sets.len() * HITBOX_SET_SIZE);
        for (i, set) in sets.iter_mut().enumerate() {
            if let Some(hitboxes) = ext
                .hitbox_set_hitboxes
                .get(i)
                .filter(|hitboxes| !hitboxes.is_empty())
            {
                set.hitbox_index = writer.len() as i32;
                writer.write_bytes(hitboxes);
                writer.align4();
            }
        }
        let mut bytes = ByteWriter::with_capacity(sets.len() * HITBOX_SET_SIZE);
        for set in &sets {
            set.write(&mut bytes);
        }
        let _ = writer.patch(sets_array, bytes.as_slice());
        header2.hitboxsetindex = sets_offset;
    }

    writer.align4();
    let header2_offset = writer.len() as i32;
    header2.write(writer);
    writer.align4();
    header.soundtable = header2_offset;
}

/// Converts an editable model back into a canonical MDL v10 byte buffer (mirrors legacy
/// `ConvertFromEditable`). `file_name` is only used for the header `name` field (file name part).
pub fn convert_from_editable(file_name: &Path, model: &EditableStudioModel) -> Result<Vec<u8>> {
    let mut header = StudioHeader::default();
    let mut writer = ByteWriter::with_capacity(STUDIO_MODEL_BUFFER_SIZE);
    header.write(&mut writer);

    header.id = STUDIOMDL_HDR_ID;
    header.version = STUDIO_VERSION;
    let name = file_name
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    header.name = name;
    header.eyeposition = model.eye_position.to_array();
    header.min = model.bounding_min.to_array();
    header.max = model.bounding_max.to_array();
    header.bbmin = model.clipping_min.to_array();
    header.bbmax = model.clipping_max.to_array();
    header.flags = model.flags;
    if model.model_type.is_xash() && !should_preserve_extended_data(model) {
        header.flags &= !((STUDIO_HEADER_HAS_BONE_INFO | STUDIO_HEADER_HAS_BONE_WEIGHTS) as i32);
    }

    write_bones(model, &mut header, &mut writer);
    write_attachments(model, &mut header, &mut writer);
    write_hitboxes(model, &mut header, &mut writer);
    let animation_indices = write_animations(model, &mut writer);
    write_sequences(model, &animation_indices, &mut header, &mut writer);
    write_sequence_groups(model, &mut header, &mut writer);
    write_transitions(model, &mut header, &mut writer);
    write_bodyparts(model, &mut header, &mut writer);
    write_textures(model, &mut header, &mut writer);
    write_extended_header(model, &mut header, &mut writer);

    header.length = writer.len() as i32;

    let mut header_writer = ByteWriter::with_capacity(HEADER_SIZE);
    header.write(&mut header_writer);
    let _ = writer.patch(0, header_writer.as_slice());
    Ok(writer.into_vec())
}

/// Writes a packed studio model to disk (mirrors `SaveStudioModel` for the main file).
pub fn save_studio_model(file_name: &Path, bytes: &[u8]) -> Result<()> {
    if file_name.as_os_str().is_empty() {
        return Err(Error::InvalidValue {
            context: "filename",
            value: 0,
        });
    }
    std::fs::write(file_name, bytes)?;
    Ok(())
}
