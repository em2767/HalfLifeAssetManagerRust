//! `ConvertToEditable` and model kind detection (mirrors legacy `StudioModelUtils.cpp`).

use crate::editable::*;
use crate::error::{Error, Result};
use crate::extensions::*;
use crate::flags::*;
use crate::format::*;
use crate::ids::{BoneControllerId, BoneId};
use crate::io::ByteCursor;
use crate::kind::StudioModelType;
use crate::math::Vec3;
use crate::model::*;

const STUDIO_IK_ERROR_HEADER_SIZE: usize = std::mem::size_of::<f32>() * 6 + 2 * 6;

fn read_at<T>(
    bytes: &[u8],
    offset: usize,
    mut read_one: impl FnMut(&mut ByteCursor<'_>) -> Result<T>,
) -> Option<T> {
    let mut cursor = ByteCursor::at(bytes, offset).ok()?;
    read_one(&mut cursor).ok()
}

fn read_typed_block<T>(
    bytes: &[u8],
    offset: i32,
    count: usize,
    _context: &'static str,
    mut read_one: impl FnMut(&mut ByteCursor<'_>) -> Result<T>,
) -> Option<Vec<T>> {
    if count == 0 {
        return Some(Vec::new());
    }
    if offset < 0 {
        return None;
    }
    let mut cursor = ByteCursor::at(bytes, offset as usize).ok()?;
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        out.push(read_one(&mut cursor).ok()?);
    }
    Some(out)
}

fn read_raw_bytes(bytes: &[u8], offset: i32, size: usize) -> Option<Vec<u8>> {
    if offset < 0 || size == 0 {
        return None;
    }
    let mut cursor = ByteCursor::at(bytes, offset as usize).ok()?;
    cursor.read_bytes(size).ok().map(<[u8]>::to_vec)
}

fn read_c_string(bytes: &[u8], offset: i32, max_length: usize) -> Option<Vec<u8>> {
    if offset < 0 {
        return None;
    }
    let start = offset as usize;
    if start >= bytes.len() {
        return None;
    }
    let limit = bytes.len().min(start.saturating_add(max_length));
    let mut out = Vec::new();
    for &byte in &bytes[start..limit] {
        out.push(byte);
        if byte == 0 {
            return Some(out);
        }
    }
    None
}

fn is_valid_block_offset(value: i32, size: usize) -> bool {
    value >= HEADER_SIZE as i32 && (value as usize) < size && (value % 4) == 0
}

/// Distinguishes the Source-like Xash sequence layout from the classic GoldSrc layout.
pub fn is_extended_sequence_layout(model: &StudioModel) -> bool {
    let header = &model.header;
    let data = model.main_bytes();
    let size = data.len();

    let sequence_count = header.numseq.clamp(0, 64) as usize;
    let sequence_offset = header.seqindex.max(0) as usize;

    let mut modern_score = 0i32;
    let mut classic_score = 0i32;

    for i in 0..sequence_count {
        let base = sequence_offset + i * EXTENDED_SEQ_DESC_SIZE;
        let Some(weight_list_index) = read_i32_at(data, base + 60) else {
            break;
        };
        let Some(ik_lock_index) = read_i32_at(data, base + 64) else {
            break;
        };
        let Some(blend_parent_or_group_size) = read_i32_at(data, base + 152) else {
            break;
        };
        let Some(node_flags) = read_i32_at(data, base + 168) else {
            break;
        };
        let Some(next_sequence_or_anim_desc_index) = read_i32_at(data, base + 172) else {
            break;
        };

        if is_valid_block_offset(next_sequence_or_anim_desc_index, size) {
            modern_score += 2;
        } else if next_sequence_or_anim_desc_index == -1 {
            classic_score += 2;
        } else if (0..16).contains(&next_sequence_or_anim_desc_index) {
            classic_score += 1;
        }

        if is_valid_block_offset(weight_list_index, size) {
            modern_score += 2;
        } else if weight_list_index > 0
            && weight_list_index <= MAXSTUDIOPIVOTS as i32
            && is_valid_block_offset(ik_lock_index, size)
        {
            classic_score += 2;
        }

        if blend_parent_or_group_size == -1 {
            classic_score += 2;
        } else if blend_parent_or_group_size >= 0
            && blend_parent_or_group_size < header.numseq
            && blend_parent_or_group_size <= 255
        {
            classic_score += 1;
        } else {
            modern_score += 2;
        }

        if (node_flags as u32 & 0xFFFF_FF00) != 0 {
            modern_score += 1;
        }
    }

    modern_score > classic_score
}

fn read_texture_at(bytes: &[u8], texture_index: i32, index: usize) -> Option<MStudioTexture> {
    let offset = (texture_index.max(0) as usize).checked_add(index.checked_mul(TEXTURE_SIZE)?)?;
    read_at(bytes, offset, MStudioTexture::read)
}

/// Detects features introduced by Svengine (Sven Co-op) and compilers that share them.
pub fn has_sven_coop_features(model: &StudioModel) -> bool {
    let header = &model.header;
    let texture_header = model.texture_header();
    let header_data = model.main_bytes();
    let texture_data = model.texture_bytes();
    let header_size = header_data.len();

    let texture_count = texture_header.numtextures.max(0) as usize;
    for i in 0..texture_count {
        let Some(texture) = read_texture_at(texture_data, texture_header.textureindex, i) else {
            break;
        };
        let flags = texture.flags as u32;
        if (flags & STUDIO_NF_FULLBRIGHT as u32) != 0 || (flags & STUDIO_NF_UV_COORDS) != 0 {
            return true;
        }
        if texture.width > 512 || texture.height > 512 {
            return true;
        }
        if (flags & STUDIO_NF_CHROME as u32) != 0 && (texture.width > 64 || texture.height > 64) {
            return true;
        }
    }

    let num_skin_ref = texture_header.numskinref;
    let skins_offset = texture_header.skinindex.max(0) as usize;
    let read_skin_ref = |index: i32| -> Option<i16> {
        if index < 0 || index >= num_skin_ref || texture_header.numskinfamilies <= 0 {
            return None;
        }
        let offset = skins_offset.checked_add(index as usize * 2)?;
        let raw: [u8; 2] = texture_data
            .get(offset..offset.checked_add(2)?)?
            .try_into()
            .ok()?;
        Some(i16::from_le_bytes(raw))
    };

    let bodypart_count = header.numbodyparts.clamp(0, 256) as usize;
    let bodyparts_offset = header.bodypartindex.max(0) as usize;
    for b in 0..bodypart_count {
        let Some(bodypart) = read_at(
            header_data,
            bodyparts_offset + b * BODYPART_SIZE,
            MStudioBodypart::read,
        ) else {
            break;
        };
        if bodypart.nummodels > MAXSTUDIOMODELS as i32 {
            return true;
        }
        if bodypart.nummodels <= 0 || bodypart.modelindex < 0 {
            continue;
        }
        for m in 0..bodypart.nummodels as usize {
            let model_offset = bodypart.modelindex as usize + m * MODEL_SIZE;
            let Some(raw_model) = read_at(header_data, model_offset, MStudioModel::read) else {
                break;
            };
            if raw_model.nummesh <= 0 || raw_model.meshindex < 0 {
                continue;
            }
            for mesh_index in 0..raw_model.nummesh as usize {
                let mesh_offset = raw_model.meshindex as usize + mesh_index * MESH_SIZE;
                let Some(mesh) = read_at(header_data, mesh_offset, MStudioMesh::read) else {
                    break;
                };
                let Some(texture_index) = read_skin_ref(mesh.skinref) else {
                    continue;
                };
                let Some(texture) = read_texture_at(
                    texture_data,
                    texture_header.textureindex,
                    texture_index as usize,
                ) else {
                    continue;
                };
                let flags = texture.flags as u32;
                if (flags & STUDIO_NF_CHROME as u32) != 0 || (flags & STUDIO_NF_UV_COORDS) != 0 {
                    continue;
                }
                if texture.width <= 0 || texture.height <= 0 || mesh.triindex < 0 {
                    continue;
                }
                let mut cmd_offset = mesh.triindex as usize;
                while cmd_offset + 2 <= header_size {
                    let Some(count) = read_i16_at(header_data, cmd_offset) else {
                        break;
                    };
                    cmd_offset += 2;
                    if count == 0 {
                        break;
                    }
                    let vertex_count = (i32::from(count)).unsigned_abs() as usize;
                    let Some(advance) = vertex_count.checked_mul(8) else {
                        break;
                    };
                    if cmd_offset + advance > header_size {
                        break;
                    }
                    for v in 0..vertex_count {
                        let vertex = cmd_offset + v * 8;
                        let Some((_vert, _norm, s, t)) = read_short_pair_at(header_data, vertex)
                            .and_then(|(vi, ni)| {
                                read_short_pair_at(header_data, vertex + 4)
                                    .map(|(s, t)| (vi, ni, s, t))
                            })
                        else {
                            return false;
                        };
                        if i32::from(s) < 0
                            || i32::from(s) >= texture.width
                            || i32::from(t) < 0
                            || i32::from(t) >= texture.height
                        {
                            return true;
                        }
                    }
                    cmd_offset += advance;
                }
            }
        }
    }

    false
}

pub fn determine_studio_model_type(model: &StudioModel) -> StudioModelType {
    let header = &model.header;
    let flags = header.flags as u32;
    if header.soundtable != 0
        || (flags & (STUDIO_HEADER_HAS_BONE_INFO | STUDIO_HEADER_HAS_BONE_WEIGHTS)) != 0
    {
        return if is_extended_sequence_layout(model) {
            StudioModelType::Xash
        } else {
            StudioModelType::XashLegacy
        };
    }
    if has_sven_coop_features(model) {
        StudioModelType::SvenCoop
    } else {
        StudioModelType::HalfLife
    }
}

fn vec3_from(value: Vec3f) -> Vec3 {
    Vec3::new(value[0], value[1], value[2])
}

fn convert_bone_controllers(model: &StudioModel) -> Result<Vec<StudioBoneController>> {
    let header = &model.header;
    let count = checked_count(header.numbonecontrollers, "numbonecontrollers")?;
    let raw = read_block(
        model.main_bytes(),
        header.bonecontrollerindex,
        header.numbonecontrollers,
        "bone controllers",
        MStudioBoneController::read,
    )?;
    debug_assert_eq!(raw.len(), count);
    Ok(raw.into_iter().map(StudioBoneController::from).collect())
}

fn convert_bones(
    model: &StudioModel,
    controllers: &[StudioBoneController],
) -> Result<Vec<StudioBone>> {
    let header = &model.header;
    let count = checked_count(header.numbones, "numbones")?;
    let raw = read_block(
        model.main_bytes(),
        header.boneindex,
        header.numbones,
        "bones",
        MStudioBone::read,
    )?;
    let mut result = Vec::with_capacity(count.min(4096));
    let mut parents = Vec::with_capacity(count.min(4096));
    for source in &raw {
        let mut axes = std::array::from_fn(|_| StudioBoneAxisData::default());
        for (j, axis) in axes.iter_mut().enumerate() {
            let controller_index = source.bonecontroller[j];
            if controller_index != -1 {
                let idx = usize::try_from(controller_index).map_err(|_| Error::InvalidValue {
                    context: "bone controller index",
                    value: i64::from(controller_index),
                })?;
                if idx >= controllers.len() {
                    return Err(Error::InvalidValue {
                        context: "bone controller index",
                        value: i64::from(controller_index),
                    });
                }
                axis.controller = Some(BoneControllerId(idx));
            }
            axis.value = source.value[j];
            axis.scale = source.scale[j];
        }
        parents.push(source.parent);
        result.push(StudioBone {
            name: source.name.clone(),
            parent: None,
            flags: source.flags,
            axes,
        });
    }
    for (i, parent) in parents.into_iter().enumerate() {
        if parent != -1 {
            let idx = usize::try_from(parent).map_err(|_| Error::InvalidValue {
                context: "bone parent index",
                value: i64::from(parent),
            })?;
            if idx >= result.len() {
                return Err(Error::InvalidValue {
                    context: "bone parent index",
                    value: i64::from(parent),
                });
            }
            result[i].parent = Some(BoneId(idx));
        }
    }
    Ok(result)
}

fn convert_hitboxes(model: &StudioModel, bones: &[StudioBone]) -> Result<Vec<StudioHitbox>> {
    let header = &model.header;
    let raw = read_block(
        model.main_bytes(),
        header.hitboxindex,
        header.numhitboxes,
        "hitboxes",
        MStudioBbox::read,
    )?;
    let mut result = Vec::with_capacity(raw.len());
    for source in raw {
        let bone = usize::try_from(source.bone).map_err(|_| Error::InvalidValue {
            context: "hitbox bone index",
            value: i64::from(source.bone),
        })?;
        if bone >= bones.len() {
            return Err(Error::InvalidValue {
                context: "hitbox bone index",
                value: i64::from(source.bone),
            });
        }
        result.push(StudioHitbox {
            bone: BoneId(bone),
            group: source.group,
            min: vec3_from(source.bbmin),
            max: vec3_from(source.bbmax),
        });
    }
    Ok(result)
}

fn convert_sequence_groups(model: &StudioModel) -> Result<Vec<StudioSequenceGroup>> {
    // Legacy always copies only group 0 (the main file).
    let group = model.read_sequence_group_raw(0)?;
    Ok(vec![StudioSequenceGroup { label: group.label }])
}

fn convert_events(
    model: &StudioModel,
    num_events: i32,
    event_index: i32,
) -> Result<Vec<StudioSequenceEvent>> {
    let count = checked_count(num_events, "numevents")?;
    let raw = read_block(
        model.main_bytes(),
        event_index,
        num_events,
        "events",
        MStudioEvent::read,
    )?;
    debug_assert_eq!(raw.len(), count);
    Ok(raw
        .into_iter()
        .map(|e| StudioSequenceEvent {
            frame: e.frame,
            event_id: e.event,
            type_: e.type_,
            options: e.options,
        })
        .collect())
}

fn sort_events(events: &[StudioSequenceEvent]) -> Vec<crate::ids::EventId> {
    let mut indices: Vec<usize> = (0..events.len()).collect();
    indices.sort_by_key(|&i| events[i].frame); // stable sort
    indices.into_iter().map(crate::ids::EventId).collect()
}

fn convert_pivots(
    model: &StudioModel,
    sequence: &MStudioSeqDesc,
) -> Result<Vec<StudioSequencePivot>> {
    let count = checked_count(sequence.numpivots, "numpivots")?;
    let raw = read_block(
        model.main_bytes(),
        sequence.pivotindex,
        sequence.numpivots,
        "pivots",
        MStudioPivot::read,
    )?;
    debug_assert_eq!(raw.len(), count);
    Ok(raw
        .into_iter()
        .map(|p| StudioSequencePivot {
            origin: vec3_from(p.org),
            start: p.start,
            end: p.end,
        })
        .collect())
}

fn convert_animation_blends(
    model: &StudioModel,
    seqgroup: i32,
    animindex: i32,
    numblends: i32,
    numframes: i32,
) -> Result<Vec<Vec<StudioAnimation>>> {
    let numblends = checked_count(numblends, "numblends")?;
    if numblends > 64 {
        return Err(Error::InvalidValue {
            context: "numblends",
            value: i64::try_from(numblends).unwrap_or(i64::MAX),
        });
    }
    let num_bones = checked_count(model.header.numbones, "numbones")?;
    let (bytes, base) = model.anim_location(seqgroup, animindex)?;
    let mut cursor = ByteCursor::at(bytes, base).map_err(|_| Error::InvalidOffset {
        offset: animindex,
        size: bytes.len(),
        context: "animation start",
    })?;

    let mut result: Vec<Vec<StudioAnimation>> = Vec::with_capacity(numblends.min(64));
    for _ in 0..numblends {
        let mut animations = Vec::with_capacity(num_bones.min(256));
        for _ in 0..num_bones {
            let anim_offset = cursor.pos();
            let anim = MStudioAnim::read(&mut cursor)?;
            let mut animation = StudioAnimation::default();
            for j in 0..STUDIO_NUM_COORDINATE_AXES {
                let offset = anim.offset[j];
                if offset == 0 {
                    continue;
                }
                let values_start =
                    anim_offset
                        .checked_add(usize::from(offset))
                        .ok_or(Error::InvalidOffset {
                            offset: i32::from(offset),
                            size: bytes.len(),
                            context: "animation value start",
                        })?;
                if values_start > bytes.len() {
                    return Err(Error::InvalidOffset {
                        offset: i32::from(offset),
                        size: bytes.len(),
                        context: "animation value start",
                    });
                }
                let mut values_end = values_start;
                if numframes > 0 {
                    let mut frames = 0i32;
                    let mut guard = 0usize;
                    while frames < numframes {
                        if values_end + 2 > bytes.len() {
                            return Err(Error::InvalidOffset {
                                offset: i32::try_from(values_end).unwrap_or(i32::MAX),
                                size: bytes.len(),
                                context: "animation value",
                            });
                        }
                        let valid = usize::from(bytes[values_end]);
                        let total = i32::from(bytes[values_end + 1]);
                        if total == 0 {
                            return Err(Error::InvalidValue {
                                context: "animation total",
                                value: 0,
                            });
                        }
                        frames = frames.checked_add(total).ok_or(Error::InvalidValue {
                            context: "animation frame count",
                            value: i64::from(numframes),
                        })?;
                        values_end = values_end.checked_add(2 * (1 + valid)).ok_or(
                            Error::InvalidOffset {
                                offset: i32::MAX,
                                size: bytes.len(),
                                context: "animation value end",
                            },
                        )?;
                        guard += 1;
                        if guard > 1_000_000 {
                            return Err(Error::InvalidValue {
                                context: "animation run length",
                                value: 1_000_000,
                            });
                        }
                    }
                } else {
                    values_end = values_end.checked_add(2).ok_or(Error::InvalidOffset {
                        offset: i32::MAX,
                        size: bytes.len(),
                        context: "animation value end",
                    })?;
                }
                if values_end > bytes.len() || values_start > values_end {
                    return Err(Error::InvalidOffset {
                        offset: i32::try_from(values_end).unwrap_or(i32::MAX),
                        size: bytes.len(),
                        context: "animation value end",
                    });
                }
                let count = (values_end - values_start) / 2;
                let mut values = Vec::with_capacity(count.min(4096));
                for k in 0..count {
                    values.push(MStudioAnimValue([
                        bytes[values_start + k * 2],
                        bytes[values_start + k * 2 + 1],
                    ]));
                }
                animation.data[j] = values;
            }
            animations.push(animation);
        }
        result.push(animations);
    }
    Ok(result)
}

fn validate_seqgroup(model: &StudioModel, seqgroup: i32) -> Result<()> {
    if seqgroup < 0 || (seqgroup != 0 && (seqgroup - 1) as usize >= model.seq_group_count()) {
        return Err(Error::InvalidValue {
            context: "seqgroup",
            value: i64::from(seqgroup),
        });
    }
    Ok(())
}

fn convert_sequences(
    model: &StudioModel,
    model_type: StudioModelType,
    extended_data: &mut ExtendedStudioData,
    can_preserve: &mut bool,
) -> Result<Vec<StudioSequence>> {
    let header = &model.header;
    let count = checked_count(header.numseq, "numseq")?;
    let is_xash = model_type == StudioModelType::Xash;
    let mut result = Vec::with_capacity(count.min(1024));
    if is_xash {
        extended_data.sequences.clear();
        extended_data.sequences.reserve(count.min(1024));
    }

    let mut seq_cursor = if count == 0 {
        None
    } else {
        Some(cursor_at(model.main_bytes(), header.seqindex, "seqindex")?)
    };

    for _ in 0..count {
        if is_xash {
            let source = {
                let cursor = seq_cursor.as_mut().ok_or(Error::InvalidOffset {
                    offset: header.seqindex,
                    size: model.main_bytes().len(),
                    context: "seqindex",
                })?;
                ExtendedSequenceDesc::read(cursor)?
            };
            validate_seqgroup(model, source.seqgroup)?;
            let events = convert_events(model, source.numevents, source.eventindex)?;
            let sorted_events = sort_events(&events);
            let animations = convert_animation_blends(
                model,
                source.seqgroup,
                source.animindex,
                source.numblends,
                source.numframes,
            )?;
            let sequence = StudioSequence {
                label: source.label.clone(),
                fps: source.fps,
                flags: source.flags,
                activity: source.activity,
                activity_weight: source.actweight,
                events,
                sorted_events,
                num_frames: source.numframes,
                pivots: Vec::new(),
                motion_type: source.motiontype,
                motion_bone: source.motionbone,
                linear_movement: vec3_from(source.linearmovement),
                bb_min: vec3_from(source.bbmin),
                bb_max: vec3_from(source.bbmax),
                animation_blends: animations,
                blend_data: [
                    StudioSequenceBlendData {
                        type_: source.blendtype[0],
                        start: source.blendstart[0],
                        end: source.blendend[0],
                    },
                    StudioSequenceBlendData {
                        type_: source.blendtype[1],
                        start: source.blendstart[1],
                        end: source.blendend[1],
                    },
                ],
                entry_node: source.entrynode,
                exit_node: source.exitnode,
                node_flags: i32::from(source.nodeflags),
                next_sequence: 0,
            };
            result.push(sequence);
            let mut sequence_data = SequenceData::default();
            load_extended_sequence_data(
                model,
                &source,
                header.numbones,
                &mut sequence_data,
                can_preserve,
            );
            extended_data.sequences.push(sequence_data);
        } else {
            let source = {
                let cursor = seq_cursor.as_mut().ok_or(Error::InvalidOffset {
                    offset: header.seqindex,
                    size: model.main_bytes().len(),
                    context: "seqindex",
                })?;
                MStudioSeqDesc::read(cursor)?
            };
            validate_seqgroup(model, source.seqgroup)?;
            let events = convert_events(model, source.numevents, source.eventindex)?;
            let sorted_events = sort_events(&events);
            let pivots = convert_pivots(model, &source)?;
            let animations = convert_animation_blends(
                model,
                source.seqgroup,
                source.animindex,
                source.numblends,
                source.numframes,
            )?;
            result.push(StudioSequence {
                label: source.label.clone(),
                fps: source.fps,
                flags: source.flags,
                activity: source.activity,
                activity_weight: source.actweight,
                events,
                sorted_events,
                num_frames: source.numframes,
                pivots,
                motion_type: source.motiontype,
                motion_bone: source.motionbone,
                linear_movement: vec3_from(source.linearmovement),
                bb_min: vec3_from(source.bbmin),
                bb_max: vec3_from(source.bbmax),
                animation_blends: animations,
                blend_data: [
                    StudioSequenceBlendData {
                        type_: source.blendtype[0],
                        start: source.blendstart[0],
                        end: source.blendend[0],
                    },
                    StudioSequenceBlendData {
                        type_: source.blendtype[1],
                        start: source.blendstart[1],
                        end: source.blendend[1],
                    },
                ],
                entry_node: source.entrynode,
                exit_node: source.exitnode,
                node_flags: source.nodeflags,
                next_sequence: source.nextseq,
            });
        }
    }
    Ok(result)
}

fn convert_attachments(model: &StudioModel, bones: &[StudioBone]) -> Result<Vec<StudioAttachment>> {
    let header = &model.header;
    let raw = read_block(
        model.main_bytes(),
        header.attachmentindex,
        header.numattachments,
        "attachments",
        MStudioAttachment::read,
    )?;
    let mut result = Vec::with_capacity(raw.len().min(256));
    for source in raw {
        let bone = usize::try_from(source.bone).map_err(|_| Error::InvalidValue {
            context: "attachment bone index",
            value: i64::from(source.bone),
        })?;
        if bone >= bones.len() {
            return Err(Error::InvalidValue {
                context: "attachment bone index",
                value: i64::from(source.bone),
            });
        }
        result.push(StudioAttachment {
            name: source.name,
            type_: source.type_,
            bone: BoneId(bone),
            origin: vec3_from(source.org),
            vectors: [
                vec3_from(source.vectors[0]),
                vec3_from(source.vectors[1]),
                vec3_from(source.vectors[2]),
            ],
        });
    }
    Ok(result)
}

fn convert_meshes(model: &StudioModel, raw_model: &MStudioModel) -> Result<Vec<StudioMesh>> {
    let count = checked_count(raw_model.nummesh, "nummesh")?;
    if count == 0 {
        return Ok(Vec::new());
    }
    let header = &model.header;
    let base = checked_offset(raw_model.meshindex, "meshindex")?;
    let mut meshes = Vec::with_capacity(count.min(256));
    for i in 0..count {
        let offset = base + i * MESH_SIZE;
        let source =
            read_at(model.main_bytes(), offset, MStudioMesh::read).ok_or(Error::InvalidOffset {
                offset: raw_model.meshindex,
                size: model.main_bytes().len(),
                context: "mesh",
            })?;
        let mut triangles = Vec::new();
        if source.triindex >= 0 {
            let mut cursor = cursor_at(model.main_bytes(), source.triindex, "triindex")?;
            loop {
                let count = cursor.read_i16()?;
                triangles.push(count);
                let vertex_count = i32::from(count).unsigned_abs() as usize;
                if vertex_count == 0 {
                    break;
                }
                let short_count = vertex_count.checked_mul(4).ok_or(Error::InvalidValue {
                    context: "triangle vertex count",
                    value: i64::from(count),
                })?;
                triangles.reserve(short_count.min(4096));
                for _ in 0..short_count {
                    triangles.push(cursor.read_i16()?);
                }
            }
        } else {
            return Err(Error::InvalidOffset {
                offset: source.triindex,
                size: model.main_bytes().len(),
                context: "triindex",
            });
        }
        let _ = header;
        meshes.push(StudioMesh {
            triangles,
            num_triangles: source.numtris,
            num_norms: source.numnorms,
            skin_ref: source.skinref,
        });
    }
    Ok(meshes)
}

fn convert_vertex_info(
    model: &StudioModel,
    bones: &[StudioBone],
    vertex_index: i32,
    vertex_info_index: i32,
    count: i32,
) -> Result<Vec<StudioModelVertexInfo>> {
    let count = checked_count(count, "vertex count")?;
    if count == 0 {
        return Ok(Vec::new());
    }
    let data = model.main_bytes();
    let mut vertex_cursor = cursor_at(data, vertex_index, "vertexindex")?;
    let mut info_cursor = cursor_at(data, vertex_info_index, "vertexinfoindex")?;
    // Validate the full blocks like the legacy ValidateMemoryAddress calls.
    if vertex_index >= 0 {
        let end = (vertex_index as usize)
            .checked_add(count * 12)
            .ok_or(Error::InvalidOffset {
                offset: vertex_index,
                size: data.len(),
                context: "vertices",
            })?;
        if end > data.len() {
            return Err(Error::InvalidOffset {
                offset: vertex_index,
                size: data.len(),
                context: "vertices",
            });
        }
    }
    if vertex_info_index >= 0 {
        let end = (vertex_info_index as usize)
            .checked_add(count)
            .ok_or(Error::InvalidOffset {
                offset: vertex_info_index,
                size: data.len(),
                context: "vertexinfo",
            })?;
        if end > data.len() {
            return Err(Error::InvalidOffset {
                offset: vertex_info_index,
                size: data.len(),
                context: "vertexinfo",
            });
        }
    }
    let mut result = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let vertex = read_vec3(&mut vertex_cursor)?;
        let bone_index = usize::from(info_cursor.read_u8()?);
        if bone_index >= bones.len() {
            return Err(Error::InvalidValue {
                context: "vertex bone index",
                value: bone_index as i64,
            });
        }
        result.push(StudioModelVertexInfo {
            vertex: vec3_from(vertex),
            bone: BoneId(bone_index),
        });
    }
    Ok(result)
}

fn convert_bodyparts(model: &StudioModel, bones: &[StudioBone]) -> Result<Vec<StudioBodypart>> {
    let header = &model.header;
    let count = checked_count(header.numbodyparts, "numbodyparts")?;
    if count == 0 {
        return Ok(Vec::new());
    }
    let bodypart_base = checked_offset(header.bodypartindex, "bodypartindex")?;
    let mut result = Vec::with_capacity(count.min(256));
    for i in 0..count {
        let source = read_at(
            model.main_bytes(),
            bodypart_base + i * BODYPART_SIZE,
            MStudioBodypart::read,
        )
        .ok_or(Error::InvalidOffset {
            offset: header.bodypartindex,
            size: model.main_bytes().len(),
            context: "bodypart",
        })?;
        let num_models = checked_count(source.nummodels, "bodypart nummodels")?;
        let mut models = Vec::with_capacity(num_models.min(256));
        let model_base = checked_offset(source.modelindex, "bodypart modelindex")?;
        for m in 0..num_models {
            let raw_model = read_at(
                model.main_bytes(),
                model_base + m * MODEL_SIZE,
                MStudioModel::read,
            )
            .ok_or(Error::InvalidOffset {
                offset: source.modelindex,
                size: model.main_bytes().len(),
                context: "submodel",
            })?;
            let meshes = convert_meshes(model, &raw_model)?;
            let vertices = convert_vertex_info(
                model,
                bones,
                raw_model.vertindex,
                raw_model.vertinfoindex,
                raw_model.numverts,
            )?;
            let normals = convert_vertex_info(
                model,
                bones,
                raw_model.normindex,
                raw_model.norminfoindex,
                raw_model.numnorms,
            )?;
            models.push(StudioSubModel {
                name: raw_model.name,
                type_: raw_model.type_,
                bounding_radius: raw_model.boundingradius,
                meshes,
                vertices,
                normals,
                vertex_weights: Vec::new(),
                normal_weights: Vec::new(),
            });
        }
        result.push(StudioBodypart {
            name: source.name,
            base: source.base,
            models,
        });
    }
    Ok(result)
}

fn checked_offset(offset: i32, context: &'static str) -> Result<usize> {
    if offset < 0 {
        return Err(Error::InvalidOffset {
            offset,
            size: 0,
            context,
        });
    }
    Ok(offset as usize)
}

fn convert_dol_textures(model: &StudioModel) -> Result<Vec<StudioTexture>> {
    let header = model.texture_header();
    let count = checked_count(header.numtextures, "numtextures")?;
    let data = model.texture_bytes();
    if count == 0 {
        return Ok(Vec::new());
    }
    let tex_base = checked_offset(header.textureindex, "textureindex")?;
    let mut result = Vec::with_capacity(count.min(256));
    for i in 0..count {
        let source = read_at(data, tex_base + i * TEXTURE_SIZE, MStudioTexture::read).ok_or(
            Error::InvalidOffset {
                offset: header.textureindex,
                size: data.len(),
                context: "texture",
            },
        )?;
        let index = checked_offset(source.index, "texture index")?;
        let palette_offset = index.checked_add(32).ok_or(Error::InvalidOffset {
            offset: source.index,
            size: data.len(),
            context: "dol palette",
        })?;
        let palette_end = palette_offset + 1024;
        if palette_end > data.len() {
            return Err(Error::InvalidOffset {
                offset: source.index,
                size: data.len(),
                context: "dol palette",
            });
        }
        let mut palette_entries = [Rgb24::default(); 256];
        for (e, entry) in palette_entries.iter_mut().enumerate() {
            let off = palette_offset + e * 4;
            entry.r = data[off];
            entry.g = data[off + 1];
            entry.b = data[off + 2];
        }
        let palette = RgbPalette {
            entries: palette_entries,
        };
        let size = i64::from(source.width) * i64::from(source.height);
        if size < 0 {
            return Err(Error::InvalidValue {
                context: "dol texture size",
                value: size,
            });
        }
        let size = size as usize;
        let pixels_start = palette_end;
        let pixels_end = pixels_start.checked_add(size).ok_or(Error::InvalidOffset {
            offset: source.index,
            size: data.len(),
            context: "dol pixels",
        })?;
        if pixels_end > data.len() {
            return Err(Error::InvalidOffset {
                offset: source.index,
                size: data.len(),
                context: "dol pixels",
            });
        }
        let mut pixels = Vec::with_capacity(size.min(1 << 20));
        for &raw in &data[pixels_start..pixels_end] {
            let mut pixel = i32::from(raw);
            let masked = pixel & 0x1F;
            if masked >= 8 {
                if masked >= 16 {
                    if masked < 24 {
                        pixel -= 8;
                    }
                } else {
                    pixel += 8;
                }
            }
            pixels.push(pixel as u8);
        }
        result.push(StudioTexture {
            name: source.name,
            flags: source.flags,
            data: StudioTextureData {
                width: source.width,
                height: source.height,
                pixels,
                palette,
            },
        });
    }
    Ok(result)
}

fn convert_mdl_textures(model: &StudioModel) -> Result<Vec<StudioTexture>> {
    let header = model.texture_header();
    let count = checked_count(header.numtextures, "numtextures")?;
    let data = model.texture_bytes();
    if count == 0 {
        return Ok(Vec::new());
    }
    let tex_base = checked_offset(header.textureindex, "textureindex")?;
    let mut result = Vec::with_capacity(count.min(256));
    for i in 0..count {
        let source = read_at(data, tex_base + i * TEXTURE_SIZE, MStudioTexture::read).ok_or(
            Error::InvalidOffset {
                offset: header.textureindex,
                size: data.len(),
                context: "texture",
            },
        )?;
        let index = checked_offset(source.index, "texture index")?;
        let size_i64 = i64::from(source.width) * i64::from(source.height);
        if size_i64 < 0 {
            return Err(Error::InvalidValue {
                context: "texture size",
                value: size_i64,
            });
        }
        let size = size_i64 as usize;
        let palette_offset = index.checked_add(size).ok_or(Error::InvalidOffset {
            offset: source.index,
            size: data.len(),
            context: "texture palette",
        })?;
        let palette_end = palette_offset
            .checked_add(768)
            .ok_or(Error::InvalidOffset {
                offset: source.index,
                size: data.len(),
                context: "texture palette",
            })?;
        if palette_end > data.len() {
            return Err(Error::InvalidOffset {
                offset: source.index,
                size: data.len(),
                context: "texture palette",
            });
        }
        let mut palette_bytes = [0u8; 768];
        palette_bytes.copy_from_slice(&data[palette_offset..palette_end]);
        let palette = RgbPalette::from_bytes(&palette_bytes);
        let pixels = data[index..index + size].to_vec();
        result.push(StudioTexture {
            name: source.name,
            flags: source.flags,
            data: StudioTextureData {
                width: source.width,
                height: source.height,
                pixels,
                palette,
            },
        });
    }
    Ok(result)
}

fn convert_textures(model: &StudioModel) -> Result<Vec<StudioTexture>> {
    if model.is_dol() {
        convert_dol_textures(model)
    } else {
        convert_mdl_textures(model)
    }
}

fn convert_skin_families(model: &StudioModel) -> Result<Vec<Vec<i16>>> {
    let header = model.texture_header();
    let num_skin_ref = checked_count(header.numskinref, "numskinref")?;
    let num_families = checked_count(header.numskinfamilies, "numskinfamilies")?;
    let data = model.texture_bytes();
    if num_families == 0 || num_skin_ref == 0 {
        return Ok(Vec::new());
    }
    let mut cursor = cursor_at(data, header.skinindex, "skinindex")?;
    let total = num_families
        .checked_mul(num_skin_ref)
        .ok_or(Error::InvalidValue {
            context: "skin family size",
            value: i64::MAX,
        })?;
    let byte_count = total.checked_mul(2).ok_or(Error::InvalidValue {
        context: "skin family bytes",
        value: i64::MAX,
    })?;
    if (header.skinindex.max(0) as usize)
        .checked_add(byte_count)
        .is_none_or(|end| end > data.len())
    {
        return Err(Error::InvalidOffset {
            offset: header.skinindex,
            size: data.len(),
            context: "skinindex",
        });
    }
    let mut result = Vec::with_capacity(num_families.min(256));
    for _ in 0..num_families {
        let mut family = Vec::with_capacity(num_skin_ref.min(256));
        for _ in 0..num_skin_ref {
            family.push(cursor.read_i16()?);
        }
        result.push(family);
    }
    Ok(result)
}

fn convert_transitions(model: &StudioModel) -> Result<Vec<Vec<u8>>> {
    let header = &model.header;
    let count = checked_count(header.numtransitions, "numtransitions")?;
    if count == 0 {
        return Ok(Vec::new());
    }
    let data = model.main_bytes();
    // NOTE: legacy `studiohdr_t::GetTransitions()` adds `attachmentindex` (not transitionindex);
    // the reference golden captures this behavior, so mirror it exactly.
    let base = checked_offset(header.attachmentindex, "transitions base")?;
    let total = count.checked_mul(count).ok_or(Error::InvalidValue {
        context: "transitions size",
        value: i64::MAX,
    })?;
    let end = base.checked_add(total).ok_or(Error::InvalidOffset {
        offset: header.attachmentindex,
        size: data.len(),
        context: "transitions",
    })?;
    if end > data.len() {
        return Err(Error::InvalidOffset {
            offset: header.attachmentindex,
            size: data.len(),
            context: "transitions",
        });
    }
    let mut result = Vec::with_capacity(count.min(256));
    for i in 0..count {
        let start = base + i * count;
        result.push(data[start..start + count].to_vec());
    }
    Ok(result)
}

fn compute_ik_error_size(model: &StudioModel, offset: i32, num_frames: i32) -> Option<usize> {
    if offset < 0 || num_frames <= 0 {
        return None;
    }
    let data = model.main_bytes();
    let start = offset as usize;
    if start > data.len() || STUDIO_IK_ERROR_HEADER_SIZE > data.len() - start {
        return None;
    }
    let mut stream_offsets = [0u16; 6];
    for (i, slot) in stream_offsets.iter_mut().enumerate() {
        let off = start + 24 + i * 2;
        *slot = u16::from_le_bytes([data[off], data[off + 1]]);
    }
    let mut end = STUDIO_IK_ERROR_HEADER_SIZE;
    for stream_offset in stream_offsets {
        let mut position = start.checked_add(usize::from(stream_offset))?;
        if position > data.len() {
            return None;
        }
        let mut frames = 0i32;
        let mut guard = 0usize;
        while frames < num_frames {
            if position + 2 > data.len() {
                return None;
            }
            let valid = usize::from(data[position]);
            let total = i32::from(data[position + 1]);
            if total == 0 {
                return None;
            }
            frames = frames.checked_add(total)?;
            position = position.checked_add(2 + valid * 2)?;
            guard += 1;
            if guard > 1_000_000 {
                return None;
            }
        }
        if position > data.len() {
            return None;
        }
        end = end.max(position - start);
    }
    Some(end)
}

fn load_extended_sequence_data(
    model: &StudioModel,
    source: &ExtendedSequenceDesc,
    num_bones: i32,
    dest: &mut SequenceData,
    can_preserve: &mut bool,
) {
    dest.group_size = source.groupsize;
    dest.cycle_pose_index = source.cycleposeindex;
    dest.fade_in_time = source.fadeintime;
    dest.fade_out_time = source.fadeouttime;

    let data = model.main_bytes();

    if source.weightlistindex != 0 && num_bones > 0 {
        let size = (num_bones as usize).saturating_mul(4);
        match read_raw_bytes(data, source.weightlistindex, size) {
            Some(bytes) => dest.weight_list = bytes,
            None => *can_preserve = false,
        }
    }
    if source.keyvalueindex != 0 {
        match read_c_string(data, source.keyvalueindex, 4096) {
            Some(bytes) => dest.key_values = bytes,
            None => *can_preserve = false,
        }
    }
    if source.numautolayers > 0 {
        let size = usize::from(source.numautolayers) * AUTO_LAYER_SIZE;
        match read_raw_bytes(data, source.autolayerindex, size) {
            Some(bytes) => dest.auto_layers = bytes,
            None => *can_preserve = false,
        }
    }
    if source.numiklocks > 0 {
        let size = usize::from(source.numiklocks) * IK_LOCK_SIZE;
        match read_raw_bytes(data, source.iklockindex, size) {
            Some(bytes) => dest.ik_locks = bytes,
            None => *can_preserve = false,
        }
    }

    if source.numblends > 0 && source.animdescindex != 0 {
        let count = checked_count(source.numblends, "numblends").unwrap_or(0);
        let Some(descriptions) = read_typed_block(
            data,
            source.animdescindex,
            count,
            "anim descriptions",
            StudioAnimDesc::read,
        ) else {
            *can_preserve = false;
            return;
        };
        dest.anim_descriptions
            .resize(descriptions.len(), SequenceAnimDescription::default());
        for (i, desc) in descriptions.iter().enumerate() {
            dest.anim_descriptions[i].desc = desc.clone();
            if desc.num_movements < 0 || desc.num_ik_rules < 0 {
                *can_preserve = false;
                continue;
            }
            if desc.num_movements > 0 {
                let size = desc.num_movements as usize * MOVEMENT_SIZE;
                match read_raw_bytes(data, desc.movement_index, size) {
                    Some(bytes) => dest.anim_descriptions[i].movements = bytes,
                    None => *can_preserve = false,
                }
            }
            if desc.num_ik_rules > 0 {
                if desc.ik_rule_index == 0 {
                    *can_preserve = false;
                    continue;
                }
                let rules_count = desc.num_ik_rules as usize;
                let Some(mut rules) =
                    read_raw_bytes(data, desc.ik_rule_index, rules_count * IK_RULE_SIZE)
                else {
                    *can_preserve = false;
                    continue;
                };
                let mut errors: Vec<Vec<u8>> = vec![Vec::new(); rules_count];
                let mut success = true;
                for (r, error) in errors.iter_mut().enumerate() {
                    let Some(error_offset) = read_i32_at(&rules, r * IK_RULE_SIZE + 64) else {
                        success = false;
                        break;
                    };
                    if error_offset == 0 {
                        continue;
                    }
                    let Some(error_size) =
                        compute_ik_error_size(model, error_offset, desc.num_frames)
                    else {
                        success = false;
                        break;
                    };
                    match read_raw_bytes(data, error_offset, error_size) {
                        Some(bytes) => *error = bytes,
                        None => {
                            success = false;
                            break;
                        }
                    }
                }
                if !success {
                    *can_preserve = false;
                    continue;
                }
                // Keep raw rules unchanged (ikerrorindex offsets already point into the model file).
                let _ = &mut rules;
                dest.anim_descriptions[i].ik_rules = rules;
                dest.anim_descriptions[i].ik_errors = errors;
            }
        }
    }
}

fn load_extended_header_data(model: &StudioModel, editable: &mut EditableStudioModel) {
    let header = &model.header;
    if header.soundtable <= 0 {
        return;
    }
    let data = model.main_bytes();
    let Some(header2) = read_at(data, header.soundtable as usize, StudioHeader2::read) else {
        editable.can_preserve_extended_data = false;
        return;
    };
    editable.extended_data.has_header2 = true;
    editable.extended_data.header2 = header2;

    if header2.numposeparameters > 0 {
        let count = header2.numposeparameters as usize;
        let size = count.saturating_mul(POSE_PARAM_DESC_SIZE);
        match read_raw_bytes(data, header2.poseparamindex, size) {
            Some(bytes) => editable.extended_data.pose_params = bytes,
            None => editable.can_preserve_extended_data = false,
        }
    }
    if !editable.extended_data.pose_params.is_empty() {
        let pose_bytes = editable.extended_data.pose_params.clone();
        let count = pose_bytes.len() / POSE_PARAM_DESC_SIZE;
        editable
            .pose_parameters
            .resize(count, StudioPoseParam::default());
        for i in 0..count {
            let slice = &pose_bytes[i * POSE_PARAM_DESC_SIZE..(i + 1) * POSE_PARAM_DESC_SIZE];
            if let Some(desc) = read_at(slice, 0, StudioPoseParamDesc::read) {
                let mut param = StudioPoseParam {
                    name: desc.name,
                    flags: desc.flags,
                    start: desc.start,
                    end: desc.end,
                    loop_: desc.loop_,
                    value: 0.5,
                };
                if desc.start < 0.0 && desc.end > 0.0 && desc.end != desc.start {
                    param.value = -desc.start / (desc.end - desc.start);
                }
                editable.pose_parameters[i] = param;
            }
        }
    }

    if header2.numikautoplaylocks > 0 {
        let size = header2.numikautoplaylocks as usize * IK_LOCK_SIZE;
        match read_raw_bytes(data, header2.ikautoplaylockindex, size) {
            Some(bytes) => editable.extended_data.ik_autoplay_locks = bytes,
            None => editable.can_preserve_extended_data = false,
        }
    }

    if header2.numikchains > 0 {
        let count = checked_count(header2.numikchains, "numikchains").unwrap_or(0);
        match read_typed_block(
            data,
            header2.ikchainindex,
            count,
            "ik chains",
            StudioIkChain::read,
        ) {
            None => editable.can_preserve_extended_data = false,
            Some(chains) => {
                editable.extended_data.ik_chain_links = vec![Vec::new(); chains.len()];
                for (i, chain) in chains.iter().enumerate() {
                    if chain.num_links < 0
                        || (chain.num_links > 0
                            && read_raw_bytes(
                                data,
                                chain.link_index,
                                chain.num_links as usize * IK_LINK_SIZE,
                            )
                            .map(|bytes| {
                                editable.extended_data.ik_chain_links[i] = bytes;
                            })
                            .is_none())
                    {
                        editable.can_preserve_extended_data = false;
                        break;
                    }
                }
                editable.extended_data.ik_chains = chains;
            }
        }
    }

    if header2.keyvaluesize > 0 {
        match read_raw_bytes(data, header2.keyvalueindex, header2.keyvaluesize as usize) {
            Some(bytes) => editable.extended_data.key_values = bytes,
            None => editable.can_preserve_extended_data = false,
        }
    }

    if header2.numhitboxsets > 0 {
        let count = checked_count(header2.numhitboxsets, "numhitboxsets").unwrap_or(0);
        match read_typed_block(
            data,
            header2.hitboxsetindex,
            count,
            "hitbox sets",
            StudioHitboxSet::read,
        ) {
            None => editable.can_preserve_extended_data = false,
            Some(sets) => {
                editable.extended_data.hitbox_set_hitboxes = vec![Vec::new(); sets.len()];
                for (i, set) in sets.iter().enumerate() {
                    if set.num_hitboxes < 0
                        || (set.num_hitboxes > 0
                            && read_raw_bytes(
                                data,
                                set.hitbox_index,
                                set.num_hitboxes as usize * 32,
                            )
                            .map(|bytes| {
                                editable.extended_data.hitbox_set_hitboxes[i] = bytes;
                            })
                            .is_none())
                    {
                        editable.can_preserve_extended_data = false;
                        break;
                    }
                }
                editable.extended_data.hitbox_sets = sets;
            }
        }
    }
}

fn load_bone_info_data(model: &StudioModel, editable: &mut EditableStudioModel) {
    let header = &model.header;
    if (header.flags as u32 & STUDIO_HEADER_HAS_BONE_INFO) == 0 || header.numbones <= 0 {
        return;
    }
    let Some(offset) = (header.boneindex as i64)
        .checked_add(i64::from(header.numbones) * BONE_SIZE as i64)
        .filter(|v| *v <= i64::from(i32::MAX))
    else {
        editable.can_preserve_extended_data = false;
        return;
    };
    let data = model.main_bytes();
    let count = header.numbones as usize;
    let size = count.saturating_mul(BONE_INFO_SIZE);
    let Some(raw) = read_raw_bytes(data, offset as i32, size) else {
        editable.can_preserve_extended_data = false;
        return;
    };
    let mut infos: Vec<[u8; BONE_INFO_SIZE]> = Vec::with_capacity(count.min(256));
    for chunk in raw.as_chunks::<BONE_INFO_SIZE>().0 {
        infos.push(*chunk);
    }
    editable.extended_data.bone_info = infos;
    editable.extended_data.bone_proc_rules = vec![Vec::new(); count];

    for i in 0..count {
        let info = editable.extended_data.bone_info[i];
        let proc_index = i32::from_le_bytes([info[68], info[69], info[70], info[71]]);
        if proc_index == 0 {
            continue;
        }
        let proc_type = i32::from_le_bytes([info[64], info[65], info[66], info[67]]);
        let rule = read_bone_proc_rule(model, proc_type, proc_index);
        match rule {
            Some(bytes) => editable.extended_data.bone_proc_rules[i] = bytes,
            None => editable.can_preserve_extended_data = false,
        }
    }
}

fn read_bone_proc_rule(model: &StudioModel, proc_type: i32, proc_index: i32) -> Option<Vec<u8>> {
    let data = model.main_bytes();
    match proc_type {
        STUDIO_PROC_AXIS_INTERP => read_raw_bytes(data, proc_index, AXIS_INTERP_BONE_SIZE),
        STUDIO_PROC_AIM_AT_BONE | STUDIO_PROC_AIM_AT_ATTACHMENT => {
            read_raw_bytes(data, proc_index, AIM_AT_BONE_SIZE)
        }
        STUDIO_PROC_JIGGLE => read_raw_bytes(data, proc_index, JIGGLE_BONE_SIZE),
        STUDIO_PROC_QUAT_INTERP => {
            let head = read_raw_bytes(data, proc_index, QUAT_INTERP_BONE_SIZE)?;
            let num_triggers = i32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            if num_triggers < 0 {
                return None;
            }
            let trigger_index = i32::from_le_bytes([head[8], head[9], head[10], head[11]]);
            let extra_size = (num_triggers as usize).checked_mul(QUAT_INTERP_INFO_SIZE)?;
            let mut rule = Vec::new();
            rule.extend_from_slice(&head);
            if num_triggers > 0 {
                let extra = read_raw_bytes(data, trigger_index, extra_size)?;
                rule.extend_from_slice(&extra);
            }
            Some(rule)
        }
        _ => None,
    }
}

fn load_bone_weights_data(model: &StudioModel, editable: &mut EditableStudioModel) {
    let header = &model.header;
    if (header.flags as u32 & STUDIO_HEADER_HAS_BONE_WEIGHTS) == 0 {
        return;
    }
    let data = model.main_bytes();
    let bodypart_count = header.numbodyparts.max(0) as usize;
    for b in 0..bodypart_count.min(editable.bodyparts.len()) {
        let Some(raw_bodypart) = read_at(
            data,
            header.bodypartindex.max(0) as usize + b * BODYPART_SIZE,
            MStudioBodypart::read,
        ) else {
            continue;
        };
        if raw_bodypart.nummodels <= 0 {
            continue;
        }
        let model_count = (raw_bodypart.nummodels as usize).min(editable.bodyparts[b].models.len());
        for m in 0..model_count {
            let raw_model_offset = raw_bodypart.modelindex.max(0) as usize + m * MODEL_SIZE;
            if raw_bodypart.modelindex < 0 {
                editable.can_preserve_extended_data = false;
                return;
            }
            let Some(raw_model) = read_at(data, raw_model_offset, MStudioModel::read) else {
                editable.can_preserve_extended_data = false;
                return;
            };
            let submodel = &mut editable.bodyparts[b].models[m];
            if raw_model.numgroups != 0 && raw_model.numverts > 0 {
                let count = raw_model.numverts as usize;
                match read_raw_bytes(data, raw_model.numgroups, count * BONE_WEIGHT_SIZE) {
                    Some(bytes) => {
                        let mut weights = Vec::with_capacity(count.min(4096));
                        for chunk in bytes.as_chunks::<BONE_WEIGHT_SIZE>().0 {
                            if let Some(weight) = StudioBoneWeight::read_bytes(chunk) {
                                weights.push(weight);
                            }
                        }
                        submodel.vertex_weights = weights;
                    }
                    None => editable.can_preserve_extended_data = false,
                }
            }
            if raw_model.groupindex != 0 && raw_model.numnorms > 0 {
                let count = raw_model.numnorms as usize;
                match read_raw_bytes(data, raw_model.groupindex, count * BONE_WEIGHT_SIZE) {
                    Some(bytes) => {
                        let mut weights = Vec::with_capacity(count.min(4096));
                        for chunk in bytes.as_chunks::<BONE_WEIGHT_SIZE>().0 {
                            if let Some(weight) = StudioBoneWeight::read_bytes(chunk) {
                                weights.push(weight);
                            }
                        }
                        submodel.normal_weights = weights;
                    }
                    None => editable.can_preserve_extended_data = false,
                }
            }
        }
    }
}

/// Converts a loaded studio model into the editable document (mirrors `ConvertToEditable`).
pub fn convert_to_editable(model: &StudioModel) -> Result<EditableStudioModel> {
    let header = model.header().clone();
    let texture_header = model.texture_header().clone();

    let model_type = determine_studio_model_type(model);

    checked_count(header.numbones, "numbones")?;
    checked_count(header.numbonecontrollers, "numbonecontrollers")?;
    checked_count(header.numhitboxes, "numhitboxes")?;
    checked_count(header.numseq, "numseq")?;
    checked_count(header.numseqgroups, "numseqgroups")?;
    checked_count(texture_header.numtextures, "numtextures")?;
    checked_count(texture_header.numskinfamilies, "numskinfamilies")?;
    checked_count(texture_header.numskinref, "numskinref")?;
    checked_count(header.numbodyparts, "numbodyparts")?;
    checked_count(header.numattachments, "numattachments")?;
    checked_count(header.numtransitions, "numtransitions")?;

    let mut result = EditableStudioModel::new();
    result.eye_position = vec3_from(header.eyeposition);
    result.bounding_min = vec3_from(header.min);
    result.bounding_max = vec3_from(header.max);
    result.clipping_min = vec3_from(header.bbmin);
    result.clipping_max = vec3_from(header.bbmax);
    result.flags = header.flags;

    result.bone_controllers = convert_bone_controllers(model)?;
    result.bones = convert_bones(model, &result.bone_controllers)?;
    result.hitboxes = convert_hitboxes(model, &result.bones)?;
    result.sequence_groups = convert_sequence_groups(model)?;
    {
        let mut extended = std::mem::take(&mut result.extended_data);
        let mut can_preserve = result.can_preserve_extended_data;
        result.sequences = convert_sequences(model, model_type, &mut extended, &mut can_preserve)?;
        result.extended_data = extended;
        result.can_preserve_extended_data = can_preserve;
    }
    result.attachments = convert_attachments(model, &result.bones)?;
    result.bodyparts = convert_bodyparts(model, &result.bones)?;
    result.textures = convert_textures(model)?;
    result.skin_families = convert_skin_families(model)?;
    result.transitions = convert_transitions(model)?;
    result.has_external_texture_file = model.has_separate_texture_header();
    result.model_type = model_type;

    if model_type.is_xash() {
        load_extended_header_data(model, &mut result);
        load_bone_info_data(model, &mut result);
        load_bone_weights_data(model, &mut result);
        if !result.can_preserve_extended_data {
            result.extended_data = ExtendedStudioData::default();
            for bodypart in &mut result.bodyparts {
                for submodel in &mut bodypart.models {
                    submodel.vertex_weights.clear();
                    submodel.normal_weights.clear();
                }
            }
        }
    }

    Ok(result)
}
