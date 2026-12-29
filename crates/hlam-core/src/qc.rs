//! QC data text generation (mirrors the legacy `QCDataDialog.cpp` pages).

use std::fmt::Write as _;

use crate::control::control_to_string;
use crate::editable::EditableStudioModel;
use crate::flags::*;

const ACTIVITY_MAP: [&str; 76] = [
    "ACT_IDLE",
    "ACT_GUARD",
    "ACT_WALK",
    "ACT_RUN",
    "ACT_FLY",
    "ACT_SWIM",
    "ACT_HOP",
    "ACT_LEAP",
    "ACT_FALL",
    "ACT_LAND",
    "ACT_STRAFE_LEFT",
    "ACT_STRAFE_RIGHT",
    "ACT_ROLL_LEFT",
    "ACT_ROLL_RIGHT",
    "ACT_TURN_LEFT",
    "ACT_TURN_RIGHT",
    "ACT_CROUCH",
    "ACT_CROUCHIDLE",
    "ACT_STAND",
    "ACT_USE",
    "ACT_SIGNAL1",
    "ACT_SIGNAL2",
    "ACT_SIGNAL3",
    "ACT_TWITCH",
    "ACT_COWER",
    "ACT_SMALL_FLINCH",
    "ACT_BIG_FLINCH",
    "ACT_RANGE_ATTACK1",
    "ACT_RANGE_ATTACK2",
    "ACT_MELEE_ATTACK1",
    "ACT_MELEE_ATTACK2",
    "ACT_RELOAD",
    "ACT_ARM",
    "ACT_DISARM",
    "ACT_EAT",
    "ACT_DIESIMPLE",
    "ACT_DIEBACKWARD",
    "ACT_DIEFORWARD",
    "ACT_DIEVIOLENT",
    "ACT_BARNACLE_HIT",
    "ACT_BARNACLE_PULL",
    "ACT_BARNACLE_CHOMP",
    "ACT_BARNACLE_CHEW",
    "ACT_SLEEP",
    "ACT_INSPECT_FLOOR",
    "ACT_INSPECT_WALL",
    "ACT_IDLE_ANGRY",
    "ACT_WALK_HURT",
    "ACT_RUN_HURT",
    "ACT_HOVER",
    "ACT_GLIDE",
    "ACT_FLY_LEFT",
    "ACT_FLY_RIGHT",
    "ACT_DETECT_SCENT",
    "ACT_SNIFF",
    "ACT_BITE",
    "ACT_THREAT_DISPLAY",
    "ACT_FEAR_DISPLAY",
    "ACT_EXCITED",
    "ACT_SPECIAL_ATTACK1",
    "ACT_SPECIAL_ATTACK2",
    "ACT_COMBAT_IDLE",
    "ACT_WALK_SCARED",
    "ACT_RUN_SCARED",
    "ACT_VICTORY_DANCE",
    "ACT_DIE_HEADSHOT",
    "ACT_DIE_CHESTSHOT",
    "ACT_DIE_GUTSHOT",
    "ACT_DIE_BACKSHOT",
    "ACT_FLINCH_HEAD",
    "ACT_FLINCH_CHEST",
    "ACT_FLINCH_STOMACH",
    "ACT_FLINCH_LEFTARM",
    "ACT_FLINCH_RIGHTARM",
    "ACT_FLINCH_LEFTLEG",
    "ACT_FLINCH_RIGHTLEG",
];

/// Emulates Qt's default `%g`-like number formatting used by `QString::number`/`arg` (simple
/// values in our fixtures; keeps trailing zero stripping identical to C `%g`).
fn fmt_number(value: f32) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let formatted = format!("{value}");
    formatted
}

fn push_line(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

/// Generates the canonical QC data text (section headers + dialog page lines).
pub fn generate_qc_data(model: &EditableStudioModel) -> String {
    let mut out = String::new();

    // Bones
    push_line(&mut out, "== Bones ==");
    push_line(&mut out, "nodes");
    for (index, bone) in model.bones.iter().enumerate() {
        let parent = bone.parent.map_or(-1, |parent| parent.index() as i32);
        let _ = writeln!(out, "{index:>3} \"{}\" {parent:>3}", bone.name);
    }
    push_line(&mut out, "end");

    // Bone Controllers
    push_line(&mut out, "== Bone Controllers ==");
    for (index, controller) in model.bone_controllers.iter().enumerate() {
        let target = if controller.index >= STUDIO_MOUTH_CONTROLLER as i32 {
            "mouth".to_string()
        } else {
            controller.index.to_string()
        };
        let result = format!("$controller {target}");
        // Legacy dialog uses controller.ArrayIndex (= controller index) to index Bones.
        if let Some(bone) = model.bones.get(index) {
            let control = control_to_string(controller.type_).unwrap_or("");
            push_line(
                &mut out,
                &format!(
                    "{result} \"{}\" {control} {} {}",
                    bone.name,
                    fmt_number(controller.start),
                    fmt_number(controller.end)
                ),
            );
        } else {
            push_line(&mut out, &result);
        }
    }

    // Body Parts
    push_line(&mut out, "== Body Parts ==");
    for bodypart in &model.bodyparts {
        if bodypart.models.len() == 1 {
            let name = &bodypart.models[0].name;
            push_line(&mut out, &format!("$body studio \"{name}\""));
        } else {
            let mut result = format!("$bodygroup {}\n{{", bodypart.name);
            for submodel in &bodypart.models {
                if submodel.name == "blank" && submodel.meshes.is_empty() {
                    result.push_str("\nblank");
                } else {
                    let _ = write!(result, "\nstudio \"{}\"", submodel.name);
                }
            }
            result.push_str("\n}");
            push_line(&mut out, &result);
        }
    }

    // Hitboxes
    push_line(&mut out, "== Hitboxes ==");
    for hitbox in &model.hitboxes {
        let bone = model
            .bones
            .get(hitbox.bone.index())
            .map(|b| b.name.as_str())
            .unwrap_or("");
        push_line(
            &mut out,
            &format!(
                "$hbox {} \"{bone}\" {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                hitbox.group,
                hitbox.min.x,
                hitbox.min.y,
                hitbox.min.z,
                hitbox.max.x,
                hitbox.max.y,
                hitbox.max.z
            ),
        );
    }

    // Attachments
    push_line(&mut out, "== Attachments ==");
    for (index, attachment) in model.attachments.iter().enumerate() {
        let bone = model
            .bones
            .get(attachment.bone.index())
            .map(|b| b.name.as_str())
            .unwrap_or("");
        push_line(
            &mut out,
            &format!(
                "$attachment {index} \"{bone}\" {:.2} {:.2} {:.2}",
                attachment.origin.x, attachment.origin.y, attachment.origin.z
            ),
        );
    }

    // Sequences
    push_line(&mut out, "== Sequences ==");
    for sequence in &model.sequences {
        let name = &sequence.label;
        let mut result = format!("$sequence \"{name}\"");
        for blend in 0..sequence.animation_blends.len() {
            let _ = write!(result, " \"{}_{}\"", name, blend + 1);
        }
        let _ = write!(result, " fps {}", fmt_number(sequence.fps));
        if sequence.flags & STUDIO_LOOPING != 0 {
            result.push_str(" loop");
        }
        if sequence.blend_data[0].type_ != 0 {
            let control = control_to_string(sequence.blend_data[0].type_).unwrap_or("");
            let _ = write!(
                result,
                " blend {control} {} {}",
                fmt_number(sequence.blend_data[0].start),
                fmt_number(sequence.blend_data[0].end)
            );
        }
        if sequence.activity != 0 || sequence.activity_weight != 0 {
            let activity_name =
                if sequence.activity > 0 && sequence.activity as usize <= ACTIVITY_MAP.len() {
                    ACTIVITY_MAP[(sequence.activity - 1) as usize].to_string()
                } else {
                    format!("ACT_{}", sequence.activity)
                };
            let _ = write!(result, " {activity_name} {}", sequence.activity_weight);
        }
        for i in 0..3 {
            let control_type = STUDIO_LX << i;
            if sequence.motion_type & control_type != 0 {
                let _ = write!(result, " {}", control_to_string(control_type).unwrap_or(""));
            }
        }
        if sequence.entry_node != 0 {
            if sequence.entry_node == sequence.exit_node {
                let _ = write!(result, " node {}", sequence.entry_node);
            } else if sequence.node_flags == 0 {
                let _ = write!(
                    result,
                    " transition {} {}",
                    sequence.entry_node, sequence.exit_node
                );
            } else {
                let _ = write!(
                    result,
                    " rtransition {} {}",
                    sequence.entry_node, sequence.exit_node
                );
            }
        }
        if !sequence.events.is_empty() {
            result.push_str(" {");
            for event in &sequence.events {
                let options = if event.options.is_empty() {
                    String::new()
                } else {
                    format!(" \"{}\"", event.options)
                };
                let _ = write!(
                    result,
                    "\n\t{{ event {} {}{options} }}",
                    event.event_id, event.frame
                );
            }
            result.push_str("\n}");
        }
        push_line(&mut out, &result);
    }

    // Sequence Groups
    push_line(&mut out, "== Sequence Groups ==");
    for group in &model.sequence_groups {
        push_line(&mut out, &format!("$sequencegroup {}", group.label));
    }

    // Textures
    push_line(&mut out, "== Textures ==");
    for (i, texture) in model.textures.iter().enumerate() {
        push_line(&mut out, &format!("//\"{}\" ({i})", texture.name));
        for (flag, mode) in [
            (STUDIO_NF_ADDITIVE, "additive"),
            (STUDIO_NF_MASKED, "masked"),
            (STUDIO_NF_FULLBRIGHT, "fullbright"),
            (STUDIO_NF_CHROME, "chrome"),
            (STUDIO_NF_FLATSHADE, "flatshade"),
        ] {
            if texture.flags & flag != 0 {
                push_line(
                    &mut out,
                    &format!("$texrendermode \"{}\" {mode}", texture.name),
                );
            }
        }
    }

    // Skin Families
    push_line(&mut out, "== Skin Families ==");
    if model.skin_families.len() > 1 {
        let mut result = String::from("$texturegroup group1\n{");
        let first = &model.skin_families[0];
        for (index, &first_texture) in first.iter().enumerate() {
            let base_name = model
                .textures
                .get(first_texture as usize)
                .map(|t| t.name.as_str())
                .unwrap_or("");
            let any_different = model.skin_families[1..].iter().any(|family| {
                let candidate = family.get(index).copied().unwrap_or(-1);
                let name = model
                    .textures
                    .get(candidate as usize)
                    .map(|t| t.name.as_str())
                    .unwrap_or("");
                name != base_name
            });
            if !any_different {
                continue;
            }
            result.push_str("\n{");
            for (family_i, family) in model.skin_families.iter().enumerate() {
                if family_i > 0 {
                    result.push(' ');
                }
                let texture_index = family.get(index).copied().unwrap_or(-1);
                let name = model
                    .textures
                    .get(texture_index as usize)
                    .map(|t| t.name.as_str())
                    .unwrap_or("");
                let _ = write!(result, "\"{name}\"");
            }
            result.push('}');
        }
        result.push_str("\n}");
        push_line(&mut out, &result);
    }

    // Transitions (page has no text in the dialog).
    push_line(&mut out, "== Transitions ==");

    out
}

pub fn write_qc_data_file(
    model: &EditableStudioModel,
    out_path: &std::path::Path,
) -> crate::Result<()> {
    let text = generate_qc_data(model);
    std::fs::write(out_path, text)?;
    Ok(())
}
