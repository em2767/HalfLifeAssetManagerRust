//! `DumpModelInfo` golden text writer (mirrors legacy `DumpModelInfo.cpp`).

use std::fmt::Write as _;
use std::path::Path;

use crate::editable::EditableStudioModel;
use crate::error::Result;
use crate::format::*;
use crate::io::ByteCursor;
use crate::model::cursor_at;
use crate::save::convert_from_editable;

fn read_struct<T>(
    bytes: &[u8],
    offset: usize,
    mut read: impl FnMut(&mut ByteCursor<'_>) -> Result<T>,
) -> Result<T> {
    let mut cursor = ByteCursor::at(bytes, offset)?;
    read(&mut cursor)
}

fn read_list<T>(
    bytes: &[u8],
    offset: i32,
    count: i32,
    mut read: impl FnMut(&mut ByteCursor<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    if count <= 0 {
        return Ok(Vec::new());
    }
    let mut cursor = cursor_at(bytes, offset, "dump list")?;
    let mut out = Vec::with_capacity((count as usize).min(4096));
    for _ in 0..count {
        out.push(read(&mut cursor)?);
    }
    Ok(out)
}

/// Formats the exact `DumpModelInfo` text for an editable model + file name.
pub fn dump_model_info(file_name: &Path, model: &EditableStudioModel) -> Result<String> {
    let packed = convert_from_editable(file_name, model)?;
    let header = read_struct(&packed, 0, StudioHeader::read)?;
    let texture_header = &header;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "ID Tag: {}{}{}{}",
        char::from(header.id[0]),
        char::from(header.id[1]),
        char::from(header.id[2]),
        char::from(header.id[3])
    );
    let _ = writeln!(out, "Version: {}", header.version);
    let _ = writeln!(out, "Name: \"{}\"", header.name);
    let _ = writeln!(out, "Length: {}", header.length);
    let _ = writeln!(
        out,
        "Has external texture file: {}",
        if model.has_external_texture_file {
            "Yes"
        } else {
            "No"
        }
    );
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "Eye Position: {:.6} {:.6} {:.6}",
        header.eyeposition[0], header.eyeposition[1], header.eyeposition[2]
    );
    let _ = writeln!(
        out,
        "Min: {:.6} {:.6} {:.6}",
        header.min[0], header.min[1], header.min[2]
    );
    let _ = writeln!(
        out,
        "Max: {:.6} {:.6} {:.6}",
        header.max[0], header.max[1], header.max[2]
    );
    let _ = writeln!(
        out,
        "Bounding Box Min: {:.6} {:.6} {:.6}",
        header.bbmin[0], header.bbmin[1], header.bbmin[2]
    );
    let _ = writeln!(
        out,
        "Bounding Box Max: {:.6} {:.6} {:.6}",
        header.bbmax[0], header.bbmax[1], header.bbmax[2]
    );
    let _ = writeln!(out, "Flags: {}", header.flags);
    let _ = writeln!(out);

    let _ = writeln!(out, "Number of Bones: {}", header.numbones);
    let _ = writeln!(out);
    let bones = read_list(
        &packed,
        header.boneindex,
        header.numbones,
        MStudioBone::read,
    )?;
    for (i, bone) in bones.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Bone {index} Name: \"{}\"", bone.name);
        let _ = writeln!(out, "Bone {index} Parent: {}", bone.parent);
        let _ = writeln!(out, "Bone {index} Flags: {}", bone.flags);
        let _ = writeln!(
            out,
            "Bone {index} Bonecontroller: {} {} {} {} {} {}",
            bone.bonecontroller[0],
            bone.bonecontroller[1],
            bone.bonecontroller[2],
            bone.bonecontroller[3],
            bone.bonecontroller[4],
            bone.bonecontroller[5]
        );
        let _ = writeln!(
            out,
            "Bone {index} Value: {:.6} {:.6} {:.6} {:.6} {:.6} {:.6}",
            bone.value[0],
            bone.value[1],
            bone.value[2],
            bone.value[3],
            bone.value[4],
            bone.value[5]
        );
        let _ = writeln!(
            out,
            "Bone {index} Scale: {:.6} {:.6} {:.6} {:.6} {:.6} {:.6}",
            bone.scale[0],
            bone.scale[1],
            bone.scale[2],
            bone.scale[3],
            bone.scale[4],
            bone.scale[5]
        );
        let _ = writeln!(out);
    }

    let _ = writeln!(
        out,
        "Number of Bone Controllers: {}",
        header.numbonecontrollers
    );
    let _ = writeln!(out);
    let controllers = read_list(
        &packed,
        header.bonecontrollerindex,
        header.numbonecontrollers,
        MStudioBoneController::read,
    )?;
    for (i, controller) in controllers.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Bone Controller {index} Bone: {}", controller.bone);
        let _ = writeln!(out, "Bone Controller {index} Type: {}", controller.type_);
        let _ = writeln!(
            out,
            "Bone Controller {index} Start: {:.6}",
            controller.start
        );
        let _ = writeln!(out, "Bone Controller {index} End: {:.6}", controller.end);
        let _ = writeln!(out, "Bone Controller {index} Rest: {}", controller.rest);
        let _ = writeln!(out, "Bone Controller {index} Index: {}", controller.index);
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "Number of Hitboxes: {}", header.numhitboxes);
    let _ = writeln!(out);
    let hitboxes = read_list(
        &packed,
        header.hitboxindex,
        header.numhitboxes,
        MStudioBbox::read,
    )?;
    for (i, hitbox) in hitboxes.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Hitbox {index} Bone: {}", hitbox.bone);
        let _ = writeln!(out, "Hitbox {index} Group: {}", hitbox.group);
        let _ = writeln!(
            out,
            "Hitbox {index} Bounding Box Min: {:.6} {:.6} {:.6}",
            hitbox.bbmin[0], hitbox.bbmin[1], hitbox.bbmin[2]
        );
        let _ = writeln!(
            out,
            "Hitbox {index} Bounding Box Max: {:.6} {:.6} {:.6}",
            hitbox.bbmax[0], hitbox.bbmax[1], hitbox.bbmax[2]
        );
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "Number of Sequences: {}", header.numseq);
    let _ = writeln!(out);
    let sequences = read_list(
        &packed,
        header.seqindex,
        header.numseq,
        MStudioSeqDesc::read,
    )?;
    for (i, seq) in sequences.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Sequence {index} Label: \"{}\"", seq.label);
        let _ = writeln!(out, "Sequence {index} Frames per sec: {:.6}", seq.fps);
        let _ = writeln!(out, "Sequence {index} Flags: {}", seq.flags);
        let _ = writeln!(out, "Sequence {index} Events: {}", seq.numevents);
        let _ = writeln!(out);
        let events = read_list(&packed, seq.eventindex, seq.numevents, MStudioEvent::read)?;
        for (event_i, event) in events.iter().enumerate() {
            let event_index = event_i + 1;
            let _ = writeln!(out, "\tEvent {event_index} Frame: {}", event.frame);
            let _ = writeln!(out, "\tEvent {event_index} Event: {}", event.event);
            let _ = writeln!(out, "\tEvent {event_index} Options: {}", event.options);
            let _ = writeln!(out, "\tEvent {event_index} Type: {}", event.type_);
            let _ = writeln!(out);
        }
    }

    let _ = writeln!(out, "Number of Sequence Groups: {}", header.numseqgroups);
    let _ = writeln!(out);
    let groups = read_list(
        &packed,
        header.seqgroupindex,
        header.numseqgroups,
        MStudioSeqGroup::read,
    )?;
    for (i, group) in groups.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Sequence Group {index} Label: \"{}\"", group.label);
        let _ = writeln!(out);
        let _ = writeln!(out, "Sequence Group {index} Name: \"{}\"", group.name);
        let _ = writeln!(out);
        let _ = writeln!(out, "Sequence Group {index} Data: {}", group.unused1);
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "Number of Textures: {}", texture_header.numtextures);
    let _ = writeln!(out, "Texture Index: {}", texture_header.textureindex);
    let _ = writeln!(
        out,
        "Texture Data Index: {}",
        texture_header.texturedataindex
    );
    let _ = writeln!(out);
    let textures = read_list(
        &packed,
        texture_header.textureindex,
        texture_header.numtextures,
        MStudioTexture::read,
    )?;
    for (i, texture) in textures.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Texture {index} Name: \"{}\"", texture.name);
        let _ = writeln!(out, "Texture {index} Flags: {}", texture.flags);
        let _ = writeln!(out, "Texture {index} Width: {}", texture.width);
        let _ = writeln!(out, "Texture {index} Height: {}", texture.height);
        let _ = writeln!(out, "Texture {index} Index: {}", texture.index);
        let _ = writeln!(out);
    }

    let _ = writeln!(
        out,
        "Number of Skin References: {}",
        texture_header.numskinref
    );
    let _ = writeln!(
        out,
        "Number of Skin Families: {}",
        texture_header.numskinfamilies
    );
    let _ = writeln!(out);

    let _ = writeln!(out, "Number of Body Parts: {}", header.numbodyparts);
    let _ = writeln!(out);
    let bodyparts = read_list(
        &packed,
        header.bodypartindex,
        header.numbodyparts,
        MStudioBodypart::read,
    )?;
    for (i, bodypart) in bodyparts.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Body Part {index} Name: \"{}\"", bodypart.name);
        let _ = writeln!(
            out,
            "Body Part {index} Number of Models: {}",
            bodypart.nummodels
        );
        let _ = writeln!(out, "Body Part {index} Base: {}", bodypart.base);
        let _ = writeln!(
            out,
            "Body Part {index} Model Index: {}",
            bodypart.modelindex
        );
        let _ = writeln!(out);
        let models = read_list(
            &packed,
            bodypart.modelindex,
            bodypart.nummodels,
            MStudioModel::read,
        )?;
        for (model_i, submodel) in models.iter().enumerate() {
            let model_index = model_i + 1;
            let _ = writeln!(out, "\tSub Model {model_index} Name: \"{}\"", submodel.name);
            let _ = writeln!(out, "\tSub Model {model_index} Type: {}", submodel.type_);
            let _ = writeln!(
                out,
                "\tSub Model {model_index} Meshes: {}",
                submodel.nummesh
            );
            let _ = writeln!(
                out,
                "\tSub Model {model_index} Vertices: {}",
                submodel.numverts
            );
            let _ = writeln!(
                out,
                "\tSub Model {model_index} Normals: {}",
                submodel.numnorms
            );
            let _ = writeln!(
                out,
                "\tSub Model {model_index} Deformation Groups: {}",
                submodel.numgroups
            );
            let _ = writeln!(out);
            let meshes = read_list(
                &packed,
                submodel.meshindex,
                submodel.nummesh,
                MStudioMesh::read,
            )?;
            for (mesh_i, mesh) in meshes.iter().enumerate() {
                let mesh_index = mesh_i + 1;
                let _ = writeln!(
                    out,
                    "\t\tSub Model {model_index}, Mesh {mesh_index} Total Triangles: {}",
                    mesh.numtris
                );
                let _ = writeln!(
                    out,
                    "\t\tSub Model {model_index}, Mesh {mesh_index} Triangle Index: {}",
                    mesh.triindex
                );
                let _ = writeln!(
                    out,
                    "\t\tSub Model {model_index}, Mesh {mesh_index} Skin Reference: {}",
                    mesh.skinref
                );
                let _ = writeln!(
                    out,
                    "\t\tSub Model {model_index}, Mesh {mesh_index} Total Normals: {}",
                    mesh.numnorms
                );
                let _ = writeln!(
                    out,
                    "\t\tSub Model {model_index}, Mesh {mesh_index} Normals Index: {}",
                    mesh.normindex
                );
                let _ = writeln!(out);
            }
        }
    }

    let _ = writeln!(out, "Number of Attachments: {}", header.numattachments);
    let attachments = read_list(
        &packed,
        header.attachmentindex,
        header.numattachments,
        MStudioAttachment::read,
    )?;
    for (i, attachment) in attachments.iter().enumerate() {
        let index = i + 1;
        let _ = writeln!(out, "Attachment {index} Name: \"{}\"", attachment.name);
    }

    Ok(out)
}

/// Writes `DumpModelInfo` output to a file.
pub fn dump_model_info_to_file(
    file_name: &Path,
    model: &EditableStudioModel,
    out: &Path,
) -> Result<()> {
    let text = dump_model_info(file_name, model)?;
    std::fs::write(out, text)?;
    Ok(())
}
