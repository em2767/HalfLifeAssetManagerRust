//! Editing operations behind the editor panels: validated form fields, undoable commands, texture
//! import/export and timeline controls.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use hlam_app::{AssetId, LogLevel};
use hlam_assets::texture::{indexed_to_rgba, rgba_to_indexed};
use hlam_assets::validate::{
    parse_f32_in_range, parse_i32_in_range, parse_i32_or_hex, parse_vec3_in_range,
    validate_attachment_name, validate_bone_name, validate_model_name, validate_texture_name,
};
use hlam_assets::{ModelCommand, SequenceProps};
use hlam_core::editable::{
    EditableStudioModel, StudioAttachment, StudioBone, StudioHitbox, StudioSequenceEvent,
    StudioTextureData,
};
use hlam_core::flags::STUDIO_MAX_EVENT_OPTIONS_LENGTH;
use hlam_core::ids::{BoneControllerId, BoneId};
use hlam_core::validators::{ValidationState, validate_byte_length};
use hlam_render::RenderImage;
use rune::{FileDialogOptions, Phase, TextEdit, Tx};

use super::{BoneDragState, ShellState};

/// Editable bone axis fields: (field key, axis index 0..6, edits scale instead of value).
pub(super) const BONE_AXIS_FIELDS: [(&str, usize, bool); 12] = [
    ("bone_pos_x", 0, false),
    ("bone_pos_y", 1, false),
    ("bone_pos_z", 2, false),
    ("bone_rot_x", 3, false),
    ("bone_rot_y", 4, false),
    ("bone_rot_z", 5, false),
    ("bone_rot_scale_x", 3, true),
    ("bone_rot_scale_y", 4, true),
    ("bone_rot_scale_z", 5, true),
    ("bone_pos_scale_x", 0, true),
    ("bone_pos_scale_y", 1, true),
    ("bone_pos_scale_z", 2, true),
];

pub(super) fn bone_axis_field(key: &str) -> Option<(usize, bool)> {
    BONE_AXIS_FIELDS
        .iter()
        .find(|(name, _, _)| *name == key)
        .map(|(_, axis, use_scale)| (*axis, *use_scale))
}

pub(super) fn is_bone_field(key: &str) -> bool {
    matches!(key, "bone_name" | "bone_flags" | "bone_parent") || bone_axis_field(key).is_some()
}

fn bone_axis_field_key(axis: usize, use_scale: bool) -> Option<&'static str> {
    BONE_AXIS_FIELDS
        .iter()
        .find(|(_, candidate_axis, candidate_scale)| {
            *candidate_axis == axis && *candidate_scale == use_scale
        })
        .map(|(name, _, _)| *name)
}

pub(super) fn bone_axis_label(axis: usize, use_scale: bool) -> &'static str {
    match (axis, use_scale) {
        (0, false) => "Position X",
        (1, false) => "Position Y",
        (2, false) => "Position Z",
        (3, false) => "Rotation X",
        (4, false) => "Rotation Y",
        (5, false) => "Rotation Z",
        (3, true) => "Rotation Scale X",
        (4, true) => "Rotation Scale Y",
        (5, true) => "Rotation Scale Z",
        (0, true) => "Position Scale X",
        (1, true) => "Position Scale Y",
        _ => "Position Scale Z",
    }
}

pub(super) fn format_bone_value(value: f32) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        format!("{value}")
    }
}

pub(crate) const FIELD_KEYS: &[&str] = &[
    "eye",
    "bbox_min",
    "bbox_max",
    "cbox_min",
    "cbox_max",
    "flags",
    "submodel_name",
    "seq_label",
    "seq_fps",
    "seq_activity",
    "seq_weight",
    "event_frame",
    "event_id",
    "event_options",
    "texture_name",
    "texture_flags",
    "top_color",
    "bottom_color",
    "bone_name",
    "bone_flags",
    "bone_parent",
    "bone_pos_x",
    "bone_pos_y",
    "bone_pos_z",
    "bone_rot_x",
    "bone_rot_y",
    "bone_rot_z",
    "bone_rot_scale_x",
    "bone_rot_scale_y",
    "bone_rot_scale_z",
    "bone_pos_scale_x",
    "bone_pos_scale_y",
    "bone_pos_scale_z",
    "attach_name",
    "attach_bone",
    "attach_origin",
    "hitbox_bone",
    "hitbox_group",
    "hitbox_min",
    "hitbox_max",
    "controller_start",
    "controller_end",
    "controller_rest",
    "controller_index",
    "controller_bone",
    "controller_axis",
    "controller_value",
    "pose_value",
    "camera_fov",
    "light_direction",
    "light_color",
    "light_ambient",
    "light_shade",
    "light_pitch",
    "light_yaw",
    "transform_origin",
    "transform_angles",
    "transform_scale",
    "ground_length",
    "ground_origin",
    "ground_alpha",
    "ground_color",
    "background_color",
    "background_image_path",
    "color_picker_hex",
    "color_picker_r",
    "color_picker_g",
    "color_picker_b",
    "controller_value",
    "opt_tick_rate",
    "opt_max_recent",
    "opt_mouse_sensitivity",
    "opt_mouse_wheel_speed",
    "opt_style_path",
    "opt_color_value",
    "opt_external_exe",
    "opt_external_args",
    "opt_ground_length",
    "opt_sound_events",
    "opt_gc_name",
    "opt_gc_exe",
    "opt_gc_base",
    "opt_gc_mod",
    "opt_steam_language",
    "wizard_game_dir",
    "wizard_exe",
    "wizard_base",
    "file_browser_path",
    "timeline_speed",
    "uv_image_size",
    "uv_line_width",
];

pub(crate) fn empty_fields() -> HashMap<String, TextEdit> {
    FIELD_KEYS
        .iter()
        .map(|key| ((*key).to_string(), TextEdit::default()))
        .collect()
}

fn controller_bone_axis(
    model: &hlam_core::editable::EditableStudioModel,
    index: usize,
) -> Option<(usize, usize)> {
    let id = BoneControllerId(index);
    for (bone_index, bone) in model.bones.iter().enumerate() {
        for (axis_index, axis) in bone.axes.iter().enumerate() {
            if axis.controller == Some(id) {
                return Some((bone_index, axis_index));
            }
        }
    }
    None
}

impl ShellState {
    fn field_text(&self, key: &str) -> String {
        self.fields
            .get(key)
            .map(|edit| edit.text.clone())
            .unwrap_or_default()
    }

    pub(super) fn clear_field(&mut self, key: &str) {
        if let Some(edit) = self.fields.get_mut(key) {
            edit.text.clear();
            edit.anchor = 0;
            edit.focus = 0;
        }
        self.field_errors.remove(key);
    }

    pub fn clear_field_key(&mut self, key: &str) {
        if is_bone_field(key) {
            self.sync_bone_fields();
        } else {
            self.clear_field(key);
        }
    }

    pub(super) fn fail_field(&mut self, key: &str, message: String) {
        self.field_errors.insert(key.to_string(), message.clone());
        self.app.log_message(LogLevel::Warning, message);
    }

    fn succeed_field(&mut self, key: &str) {
        if is_bone_field(key) {
            self.sync_bone_fields();
        } else {
            self.clear_field(key);
        }
        self.refresh_menus();
    }

    pub(super) fn apply_command_active(&mut self, command: ModelCommand) -> Option<&'static str> {
        let id = self.app.active_id()?;
        let label = command.label();
        if self.app.apply_command(id, command) {
            self.sync_bone_fields();
            self.refresh_menus();
            Some(label)
        } else {
            None
        }
    }

    pub fn undo_active(&mut self) {
        let Some(id) = self.app.active_id() else {
            return;
        };
        if self.app.undo(id).is_some() {
            self.sync_bone_fields();
            self.refresh_menus();
        }
    }

    pub fn redo_active(&mut self) {
        let Some(id) = self.app.active_id() else {
            return;
        };
        if self.app.redo(id).is_some() {
            self.sync_bone_fields();
            self.refresh_menus();
        }
    }

    pub fn apply_field(&mut self, key: &str) {
        let text = self.field_text(key);
        if let Some(result) = super::color_picker::apply_color_picker_field(self, key, &text) {
            match result {
                Ok(_) => {
                    self.refresh_menus();
                }
                Err(message) => self.fail_field(key, message),
            }
            return;
        }
        if let Some(result) = super::options::apply_aux_field(self, key, &text)
            .or_else(|| super::dialogs::apply_uv_field(self, key, &text))
        {
            match result {
                Ok(_) => {
                    self.clear_field(key);
                    self.refresh_menus();
                }
                Err(message) => self.fail_field(key, message),
            }
            return;
        }
        let direct: Option<Result<String, String>> = match key {
            "top_color" | "bottom_color" => {
                let result = self.apply_colormap_text(key, &text);
                Some(result)
            }
            "pose_value" => Some(self.apply_pose_text(&text)),
            "camera_fov" => Some(self.apply_camera_fov_text(&text)),
            "timeline_speed" => Some(self.apply_timeline_speed_text(&text)),
            key if bone_axis_field(key).is_some() => Some(self.apply_bone_axis_text(key, &text)),
            "light_direction" | "light_color" | "light_ambient" | "light_shade" | "light_pitch"
            | "light_yaw" | "transform_origin" | "transform_angles" | "transform_scale"
            | "ground_length" | "ground_origin" | "ground_alpha" | "ground_color"
            | "background_color" | "controller_value" => Some(self.apply_p1_text(key, &text)),
            "background_image_path" => Some(self.apply_background_image_text(&text)),
            _ => None,
        };
        if let Some(result) = direct {
            match result {
                Ok(_) => {
                    if is_bone_field(key) {
                        self.sync_bone_fields();
                    } else {
                        self.clear_field(key);
                    }
                    self.refresh_menus();
                }
                Err(message) => self.fail_field(key, message),
            }
            return;
        }
        let result: Result<ModelCommand, String> = (|| {
            let id = self
                .app
                .active_id()
                .ok_or_else(|| "No active asset".to_string())?;
            let asset = self
                .app
                .asset(id)
                .ok_or_else(|| "No active asset".to_string())?;
            let model = &asset.editable;
            let command = match key {
                "eye" => {
                    let value = parse_vec3_in_range(&text, -16384.0, 16384.0, "Eye position")?;
                    ModelCommand::set_eye_position(model, value)
                }
                "bbox_min" => {
                    let value = parse_vec3_in_range(&text, -16384.0, 16384.0, "Bounding min")?;
                    ModelCommand::set_bounding_box(model, value, model.bounding_max)
                }
                "bbox_max" => {
                    let value = parse_vec3_in_range(&text, -16384.0, 16384.0, "Bounding max")?;
                    if model.bounding_min.x > value.x
                        || model.bounding_min.y > value.y
                        || model.bounding_min.z > value.z
                    {
                        return Err("Bounding max must not be below bounding min".to_string());
                    }
                    ModelCommand::set_bounding_box(model, model.bounding_min, value)
                }
                "cbox_min" => {
                    let value = parse_vec3_in_range(&text, -16384.0, 16384.0, "Clipping min")?;
                    ModelCommand::set_clipping_box(model, value, model.clipping_max)
                }
                "cbox_max" => {
                    let value = parse_vec3_in_range(&text, -16384.0, 16384.0, "Clipping max")?;
                    if model.clipping_min.x > value.x
                        || model.clipping_min.y > value.y
                        || model.clipping_min.z > value.z
                    {
                        return Err("Clipping max must not be below clipping min".to_string());
                    }
                    ModelCommand::set_clipping_box(model, model.clipping_min, value)
                }
                "flags" => {
                    let value = parse_i32_or_hex(&text, "Flags")?;
                    ModelCommand::set_flags(model, value)
                }
                "submodel_name" => {
                    let (bodypart, submodel) = self.selected_submodel;
                    let name = text.trim().to_string();
                    validate_model_name(model, bodypart, submodel, &name)?;
                    ModelCommand::change_submodel_name(model, bodypart, submodel, name)
                        .ok_or_else(|| "No such body part model".to_string())?
                }
                "seq_label" => {
                    let index = sequence_index(asset);
                    let label = text.trim().to_string();
                    if label.is_empty() {
                        return Err("Sequence label is required".to_string());
                    }
                    if validate_byte_length(&label, 32) != ValidationState::Acceptable {
                        return Err("Sequence label must be at most 32 bytes".to_string());
                    }
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    let mut props = SequenceProps::from_sequence(sequence);
                    props.label = label;
                    ModelCommand::change_sequence_props(model, index, props)
                        .ok_or_else(|| "No active sequence".to_string())?
                }
                "seq_fps" => {
                    let index = sequence_index(asset);
                    let fps = parse_f32_in_range(&text, 0.01, 1000.0, "Sequence FPS")?;
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    let mut props = SequenceProps::from_sequence(sequence);
                    props.fps = fps;
                    ModelCommand::change_sequence_props(model, index, props)
                        .ok_or_else(|| "No active sequence".to_string())?
                }
                "seq_activity" => {
                    let index = sequence_index(asset);
                    let activity = parse_i32_in_range(&text, 0, 1_000_000, "Sequence activity")?;
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    let mut props = SequenceProps::from_sequence(sequence);
                    props.activity = activity;
                    ModelCommand::change_sequence_props(model, index, props)
                        .ok_or_else(|| "No active sequence".to_string())?
                }
                "seq_weight" => {
                    let index = sequence_index(asset);
                    let weight = parse_i32_in_range(&text, 0, 1_000_000, "Activity weight")?;
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    let mut props = SequenceProps::from_sequence(sequence);
                    props.activity_weight = weight;
                    ModelCommand::change_sequence_props(model, index, props)
                        .ok_or_else(|| "No active sequence".to_string())?
                }
                "event_frame" => {
                    let index = sequence_index(asset);
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    let max = sequence.num_frames.max(0);
                    let frame = parse_i32_in_range(&text, 0, max, "Event frame")?;
                    let event_index = self
                        .selected_event
                        .min(sequence.events.len().saturating_sub(1));
                    let mut event = sequence
                        .events
                        .get(event_index)
                        .cloned()
                        .ok_or_else(|| "No event selected".to_string())?;
                    event.frame = frame;
                    ModelCommand::change_event(model, index, event_index, event)
                        .ok_or_else(|| "No event selected".to_string())?
                }
                "event_id" => {
                    let index = sequence_index(asset);
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    let event_id = parse_i32_in_range(&text, -1_000_000, 1_000_000, "Event id")?;
                    let event_index = self
                        .selected_event
                        .min(sequence.events.len().saturating_sub(1));
                    let mut event = sequence
                        .events
                        .get(event_index)
                        .cloned()
                        .ok_or_else(|| "No event selected".to_string())?;
                    event.event_id = event_id;
                    ModelCommand::change_event(model, index, event_index, event)
                        .ok_or_else(|| "No event selected".to_string())?
                }
                "event_options" => {
                    let index = sequence_index(asset);
                    let sequence = model
                        .sequences
                        .get(index)
                        .ok_or_else(|| "No active sequence".to_string())?;
                    if validate_byte_length(&text, STUDIO_MAX_EVENT_OPTIONS_LENGTH)
                        != ValidationState::Acceptable
                    {
                        return Err(format!(
                            "Event options must be at most {STUDIO_MAX_EVENT_OPTIONS_LENGTH} bytes"
                        ));
                    }
                    let event_index = self
                        .selected_event
                        .min(sequence.events.len().saturating_sub(1));
                    let mut event = sequence
                        .events
                        .get(event_index)
                        .cloned()
                        .ok_or_else(|| "No event selected".to_string())?;
                    event.options = text;
                    ModelCommand::change_event(model, index, event_index, event)
                        .ok_or_else(|| "No event selected".to_string())?
                }
                "texture_name" => {
                    let index = self.selected_texture;
                    let name = text.trim().to_string();
                    validate_texture_name(model, index, &name)?;
                    ModelCommand::change_texture_name(model, index, name)
                        .ok_or_else(|| "No texture selected".to_string())?
                }
                "texture_flags" => {
                    let index = self.selected_texture;
                    let flags = parse_i32_or_hex(&text, "Texture flags")?;
                    ModelCommand::change_texture_flags(model, index, flags)
                        .ok_or_else(|| "No texture selected".to_string())?
                }
                "bone_name" => {
                    let index = self.selected_bone;
                    let name = text.trim().to_string();
                    validate_bone_name(model, index, &name)?;
                    let mut bone = model
                        .bones
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No bone selected".to_string())?;
                    bone.name = name;
                    ModelCommand::change_bone(model, index, bone)
                        .ok_or_else(|| "No bone selected".to_string())?
                }
                "bone_flags" => {
                    let index = self.selected_bone;
                    let flags = parse_i32_or_hex(&text, "Bone flags")?;
                    let mut bone = model
                        .bones
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No bone selected".to_string())?;
                    bone.flags = flags;
                    ModelCommand::change_bone(model, index, bone)
                        .ok_or_else(|| "No bone selected".to_string())?
                }
                "bone_parent" => {
                    let index = self.selected_bone;
                    let parent = parse_bone_parent(model, index, &text)?;
                    let mut bone = model
                        .bones
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No bone selected".to_string())?;
                    bone.parent = parent;
                    ModelCommand::change_bone(model, index, bone)
                        .ok_or_else(|| "No bone selected".to_string())?
                }
                "attach_name" => {
                    let index = self.selected_attachment;
                    let name = text.trim().to_string();
                    validate_attachment_name(model, index, &name)?;
                    let mut attachment = model
                        .attachments
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No attachment selected".to_string())?;
                    attachment.name = name;
                    ModelCommand::change_attachment(model, index, attachment)
                        .ok_or_else(|| "No attachment selected".to_string())?
                }
                "attach_bone" => {
                    let index = self.selected_attachment;
                    let bone = parse_i32_in_range(
                        &text,
                        0,
                        model.bones.len() as i32 - 1,
                        "Attachment bone",
                    )?;
                    let mut attachment = model
                        .attachments
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No attachment selected".to_string())?;
                    attachment.bone = BoneId(bone as usize);
                    ModelCommand::change_attachment(model, index, attachment)
                        .ok_or_else(|| "No attachment selected".to_string())?
                }
                "attach_origin" => {
                    let index = self.selected_attachment;
                    let origin =
                        parse_vec3_in_range(&text, -16384.0, 16384.0, "Attachment origin")?;
                    let mut attachment = model
                        .attachments
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No attachment selected".to_string())?;
                    attachment.origin = origin;
                    ModelCommand::change_attachment(model, index, attachment)
                        .ok_or_else(|| "No attachment selected".to_string())?
                }
                "hitbox_bone" => {
                    let index = self.selected_hitbox;
                    let bone =
                        parse_i32_in_range(&text, 0, model.bones.len() as i32 - 1, "Hitbox bone")?;
                    let mut hitbox = model
                        .hitboxes
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No hitbox selected".to_string())?;
                    hitbox.bone = BoneId(bone as usize);
                    ModelCommand::change_hitbox(model, index, hitbox)
                        .ok_or_else(|| "No hitbox selected".to_string())?
                }
                "hitbox_group" => {
                    let index = self.selected_hitbox;
                    let group = parse_i32_in_range(&text, 0, 1024, "Hitbox group")?;
                    let mut hitbox = model
                        .hitboxes
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No hitbox selected".to_string())?;
                    hitbox.group = group;
                    ModelCommand::change_hitbox(model, index, hitbox)
                        .ok_or_else(|| "No hitbox selected".to_string())?
                }
                "hitbox_min" => {
                    let index = self.selected_hitbox;
                    let min = parse_vec3_in_range(&text, -16384.0, 16384.0, "Hitbox min")?;
                    let mut hitbox = model
                        .hitboxes
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No hitbox selected".to_string())?;
                    if min.x > hitbox.max.x || min.y > hitbox.max.y || min.z > hitbox.max.z {
                        return Err("Hitbox min must not exceed hitbox max".to_string());
                    }
                    hitbox.min = min;
                    ModelCommand::change_hitbox(model, index, hitbox)
                        .ok_or_else(|| "No hitbox selected".to_string())?
                }
                "hitbox_max" => {
                    let index = self.selected_hitbox;
                    let max = parse_vec3_in_range(&text, -16384.0, 16384.0, "Hitbox max")?;
                    let mut hitbox = model
                        .hitboxes
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "No hitbox selected".to_string())?;
                    if hitbox.min.x > max.x || hitbox.min.y > max.y || hitbox.min.z > max.z {
                        return Err("Hitbox max must not be below hitbox min".to_string());
                    }
                    hitbox.max = max;
                    ModelCommand::change_hitbox(model, index, hitbox)
                        .ok_or_else(|| "No hitbox selected".to_string())?
                }
                "controller_start" | "controller_end" | "controller_rest" | "controller_index" => {
                    let index = self.selected_controller;
                    let mut controller = *model
                        .bone_controllers
                        .get(index)
                        .ok_or_else(|| "No bone controller selected".to_string())?;
                    match key {
                        "controller_start" => {
                            controller.start =
                                parse_f32_in_range(&text, -10000.0, 10000.0, "Controller start")?;
                        }
                        "controller_end" => {
                            controller.end =
                                parse_f32_in_range(&text, -10000.0, 10000.0, "Controller end")?;
                        }
                        "controller_rest" => {
                            controller.rest =
                                parse_i32_in_range(&text, -100000, 100000, "Controller rest")?;
                        }
                        _ => {
                            controller.index =
                                parse_i32_in_range(&text, -100000, 100000, "Controller index")?;
                        }
                    }
                    let axis = controller_bone_axis(model, index);
                    ModelCommand::change_bone_controller(model, index, controller, axis)
                        .ok_or_else(|| "No bone controller selected".to_string())?
                }
                "controller_bone" | "controller_axis" => {
                    let index = self.selected_controller;
                    let controller = *model
                        .bone_controllers
                        .get(index)
                        .ok_or_else(|| "No bone controller selected".to_string())?;
                    let current = controller_bone_axis(model, index);
                    let axis = if key == "controller_bone" {
                        let bone = parse_i32_in_range(
                            &text,
                            -1,
                            model.bones.len() as i32 - 1,
                            "Controller bone",
                        )?;
                        if bone < 0 {
                            None
                        } else {
                            let axis_text = self.field_text("controller_axis");
                            let axis_value = if axis_text.trim().is_empty() {
                                current.map(|(_, a)| a as i32).unwrap_or(0)
                            } else {
                                parse_i32_in_range(&axis_text, 0, 5, "Controller axis")?
                            };
                            Some((bone as usize, axis_value as usize))
                        }
                    } else {
                        let axis = parse_i32_in_range(&text, 0, 5, "Controller axis")?;
                        let bone = current
                            .map(|(b, _)| b as i32)
                            .or_else(|| {
                                parse_i32_in_range(
                                    &self.field_text("controller_bone"),
                                    0,
                                    model.bones.len() as i32 - 1,
                                    "Controller bone",
                                )
                                .ok()
                            })
                            .unwrap_or(0);
                        Some((bone as usize, axis as usize))
                    };
                    ModelCommand::change_bone_controller(model, index, controller, axis)
                        .ok_or_else(|| "No bone controller selected".to_string())?
                }
                "pose_value" => {
                    let index = self.selected_pose;
                    let pose = model
                        .pose_parameters
                        .get(index)
                        .ok_or_else(|| "No pose parameter selected".to_string())?;
                    let value = parse_f32_in_range(
                        &text,
                        pose.start.min(pose.end),
                        pose.start.max(pose.end),
                        "Pose value",
                    )?;
                    let _ = value;
                    return Err("Pose value is applied directly".to_string());
                }
                _ => return Err(format!("Unknown field {key}")),
            };
            Ok(command)
        })();

        match result {
            Ok(command) => {
                if let Some(id) = self.app.active_id() {
                    if self.app.apply_command(id, command) {
                        self.succeed_field(key);
                    } else {
                        self.fail_field(key, "No active asset".to_string());
                    }
                } else {
                    self.fail_field(key, "No active asset".to_string());
                }
            }
            Err(message) => self.fail_field(key, message),
        }
    }

    pub fn set_background_image_from_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        match hlam_render::BackgroundImage::load(path) {
            Ok(image) => {
                let (width, height) = (image.width(), image.height());
                if let Some(asset) = self.app.asset_mut(id) {
                    asset.background.path = path.display().to_string();
                    asset.background.image = Some(image);
                    asset.background.show_background = true;
                    asset.background.error = None;
                }
                self.bump_frame();
                self.notify(format!(
                    "Background image loaded: {} ({width}x{height})",
                    path.display()
                ));
                self.refresh_menus();
                Ok(())
            }
            Err(err) => {
                if let Some(asset) = self.app.asset_mut(id) {
                    asset.background.error = Some(err.clone());
                }
                self.notify_error(format!("Background image error: {err}"));
                Err(err)
            }
        }
    }

    fn apply_background_image_text(&mut self, text: &str) -> Result<String, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Background image path is required".to_string());
        }
        let path = PathBuf::from(trimmed);
        self.set_background_image_from_path(&path)?;
        let dimensions = self
            .app
            .active_asset()
            .and_then(|asset| asset.background.image.as_ref())
            .map(|image| (image.width(), image.height()));
        Ok(match dimensions {
            Some((width, height)) => {
                format!(
                    "Background image loaded: {} ({width}x{height})",
                    path.display()
                )
            }
            None => format!("Background image loaded: {}", path.display()),
        })
    }

    pub fn clear_background_image(&mut self) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.background.image = None;
            asset.background.path.clear();
            asset.background.error = None;
            asset.background.show_background = true;
        }
        self.bump_frame();
    }

    pub fn toggle_background_show(&mut self) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.background.show_background = !asset.background.show_background;
        }
        self.bump_frame();
    }

    pub fn set_background_fit(&mut self, fit: hlam_render::BackgroundFit) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.background.fit = fit;
        }
        self.bump_frame();
    }

    pub(super) fn apply_p1_text(&mut self, key: &str, text: &str) -> Result<String, String> {
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        if key == "transform_origin" {
            let offset = parse_vec3_in_range(text, -16384.0, 16384.0, "Origin offset")?;
            let command = {
                let asset = self
                    .app
                    .asset(id)
                    .ok_or_else(|| "No active asset".to_string())?;
                ModelCommand::move_origin(&asset.editable, offset)
            };
            if self.apply_command_active(command).is_some() {
                return Ok("Edited: Change model origin".to_string());
            }
            return Err("No active asset".to_string());
        }
        let asset = self
            .app
            .asset_mut(id)
            .ok_or_else(|| "No active asset".to_string())?;
        let message = match key {
            "light_direction" => {
                let value = parse_vec3_in_range(text, -10.0, 10.0, "Light direction")?;
                if value.length_squared() < 1e-8 {
                    return Err("Light direction must not be zero".to_string());
                }
                let direction = value.normalize();
                asset.scene.sky_light.direction = direction;
                format!("Light direction set to {}", fmt_vec(direction))
            }
            "light_color" => {
                let value = parse_vec3_in_range(text, 0.0, 1.0, "Light color")?;
                asset.scene.sky_light.color = value;
                format!("Light color set to {}", fmt_vec(value))
            }
            "light_ambient" => {
                let value = parse_i32_in_range(text, 0, 255, "Ambient")?;
                asset.scene.sky_light.ambient = value as u8;
                format!("Ambient set to {value}")
            }
            "light_shade" => {
                let value = parse_i32_in_range(text, 0, 255, "Shade")?;
                asset.scene.sky_light.shade = value as u8;
                format!("Shade set to {value}")
            }
            "light_pitch" | "light_yaw" => {
                let value = parse_f32_in_range(text, -360.0, 360.0, "Light angle")?;
                let (pitch, yaw) = if key == "light_pitch" {
                    (
                        value.to_radians(),
                        asset
                            .scene
                            .sky_light
                            .direction
                            .y
                            .atan2(asset.scene.sky_light.direction.x),
                    )
                } else {
                    (
                        asset.scene.sky_light.direction.z.clamp(-1.0, 1.0).asin(),
                        value.to_radians(),
                    )
                };
                let direction = hlam_render::glam::Vec3::new(
                    pitch.cos() * yaw.cos(),
                    pitch.cos() * yaw.sin(),
                    pitch.sin(),
                );
                asset.scene.sky_light.direction = direction;
                format!("Light direction set to {}", fmt_vec(direction))
            }
            "transform_angles" => {
                let value = parse_vec3_in_range(text, -360.0, 360.0, "Transform angles")?;
                asset.entity.angles = value;
                format!("Transform angles set to {}", fmt_vec(value))
            }
            "transform_scale" => {
                let value = parse_vec3_in_range(text, 0.01, 100.0, "Transform scale")?;
                asset.entity.scale = value;
                format!("Transform scale set to {}", fmt_vec(value))
            }
            "ground_length" => {
                let value = parse_i32_in_range(text, 0, 2048, "Ground length")?;
                asset.scene.ground_length = value as f32;
                self.app.settings.ground_length = value;
                format!("Ground length set to {value}")
            }
            "ground_origin" => {
                let value = parse_vec3_in_range(text, -16384.0, 16384.0, "Ground origin")?;
                asset.scene.ground_origin = [value.x, value.y, value.z];
                format!("Ground origin set to {}", fmt_vec(value))
            }
            "ground_alpha" => {
                let value = parse_f32_in_range(text, 0.0, 1.0, "Ground alpha")?;
                asset.scene.ground_alpha = value;
                format!("Ground alpha set to {value:.2}")
            }
            "ground_color" => {
                let value = parse_vec3_in_range(text, 0.0, 255.0, "Ground color")?;
                asset.scene.ground_color = [
                    value.x.round().clamp(0.0, 255.0) as u8,
                    value.y.round().clamp(0.0, 255.0) as u8,
                    value.z.round().clamp(0.0, 255.0) as u8,
                ];
                format!(
                    "Ground color set to {}, {}, {}",
                    asset.scene.ground_color[0],
                    asset.scene.ground_color[1],
                    asset.scene.ground_color[2]
                )
            }
            "background_color" => {
                let value = parse_vec3_in_range(text, 0.0, 1.0, "Background color")?;
                asset.scene.background_color[0] = value.x;
                asset.scene.background_color[1] = value.y;
                asset.scene.background_color[2] = value.z;
                format!("Background color set to {}", fmt_vec(value))
            }
            "controller_value" => {
                let value = parse_f32_in_range(text, -10000.0, 10000.0, "Controller value")?;
                self.controller_value = value;
                asset.entity.controllers[0] = value;
                format!("Controller value set to {value:.2}")
            }
            _ => return Err(format!("Unknown P1 field {key}")),
        };
        self.app.frame_key = self.app.frame_key.wrapping_add(1);
        Ok(message)
    }

    pub fn flip_normals_active(&mut self) {
        let command = self
            .app
            .active_asset()
            .map(|asset| ModelCommand::flip_normals(&asset.editable));
        if let Some(command) = command {
            self.apply_command_active(command);
        }
    }

    /// Requests a refresh of the active asset from disk (Tools > Refresh / F5). Unsaved edits
    /// prompt to Save, Discard or Cancel first, matching the legacy application.
    /// Selects a bone and refreshes the Bones panel drafts from the model.
    pub fn select_bone(&mut self, index: usize) {
        self.selected_bone = index;
        self.bone_drag = None;
        self.sync_bone_fields();
        self.bump_frame();
    }

    /// Copies the selected bone's current values into the Bones panel input drafts.
    pub(super) fn sync_bone_fields(&mut self) {
        let values: Option<Vec<(&'static str, String)>> = {
            let Some(asset) = self.app.active_asset() else {
                return;
            };
            let Some(bone) = asset.editable.bones.get(self.selected_bone) else {
                return;
            };
            let parent_text = match bone.parent {
                None => "-1".to_string(),
                Some(parent) => asset
                    .editable
                    .bones
                    .get(parent.index())
                    .map(|parent_bone| parent_bone.name.clone())
                    .unwrap_or_else(|| parent.index().to_string()),
            };
            let mut values = vec![
                ("bone_name", bone.name.clone()),
                ("bone_flags", format!("0x{:X}", bone.flags)),
                ("bone_parent", parent_text),
            ];
            for (key, axis, use_scale) in BONE_AXIS_FIELDS {
                let value = if use_scale {
                    bone.axes[axis].scale
                } else {
                    bone.axes[axis].value
                };
                values.push((key, format_bone_value(value)));
            }
            Some(values)
        };
        let Some(values) = values else {
            return;
        };
        for (key, value) in values {
            if let Some(edit) = self.fields.get_mut(key)
                && edit.text != value
            {
                edit.text = value;
                edit.anchor = edit.text.len();
                edit.focus = edit.text.len();
            }
            self.field_errors.remove(key);
        }
    }

    fn apply_bone_edit(&mut self, index: usize, bone: StudioBone) -> Result<(), String> {
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        let command = {
            let asset = self
                .app
                .asset(id)
                .ok_or_else(|| "No active asset".to_string())?;
            ModelCommand::change_bone(&asset.editable, index, bone)
        };
        let Some(command) = command else {
            return Err("No bone selected".to_string());
        };
        self.apply_command_active(command);
        self.sync_bone_fields();
        Ok(())
    }

    fn apply_bone_axis_text(&mut self, key: &str, text: &str) -> Result<String, String> {
        let (axis, use_scale) =
            bone_axis_field(key).ok_or_else(|| format!("Unknown bone axis field {key}"))?;
        let label = bone_axis_label(axis, use_scale);
        let range = if !use_scale && axis < 3 {
            (-16384.0, 16384.0)
        } else {
            (-1_000_000.0, 1_000_000.0)
        };
        let value = parse_f32_in_range(text, range.0, range.1, label)?;
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        let index = self.selected_bone;
        let bone = {
            let asset = self
                .app
                .asset(id)
                .ok_or_else(|| "No active asset".to_string())?;
            let mut bone = asset
                .editable
                .bones
                .get(index)
                .cloned()
                .ok_or_else(|| "No bone selected".to_string())?;
            if use_scale {
                bone.axes[axis].scale = value;
            } else {
                bone.axes[axis].value = value;
            }
            bone
        };
        self.apply_bone_edit(index, bone)?;
        Ok(format!("{label} set to {}", format_bone_value(value)))
    }

    fn try_set_bone_parent(&mut self, parent: Option<usize>) -> Result<(), String> {
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        let index = self.selected_bone;
        let bone = {
            let asset = self
                .app
                .asset(id)
                .ok_or_else(|| "No active asset".to_string())?;
            validate_bone_parent(&asset.editable, index, parent)?;
            let mut bone = asset
                .editable
                .bones
                .get(index)
                .cloned()
                .ok_or_else(|| "No bone selected".to_string())?;
            bone.parent = parent.map(BoneId);
            bone
        };
        self.apply_bone_edit(index, bone)
    }

    /// Applies a parent picked from the Bones panel's parent combobox.
    pub fn apply_bone_parent_choice(&mut self, parent: Option<usize>) {
        if let Err(message) = self.try_set_bone_parent(parent) {
            self.field_errors
                .insert("bone_parent".to_string(), message.clone());
            self.notify_warning(message);
        } else {
            self.sync_bone_fields();
        }
    }

    /// Restores one bone axis to its value from the file (load/refresh/save baseline).
    pub fn reset_bone_axis(&mut self, axis: usize, use_scale: bool) {
        let Some(id) = self.app.active_id() else {
            return;
        };
        let index = self.selected_bone;
        let (old_value, original_value, mut bone) = {
            let Some(asset) = self.app.asset(id) else {
                return;
            };
            let Some(bone) = asset.editable.bones.get(index).cloned() else {
                return;
            };
            let original_value = asset
                .original_bones
                .get(index)
                .map(|original| {
                    if use_scale {
                        original.axes[axis].scale
                    } else {
                        original.axes[axis].value
                    }
                })
                .unwrap_or(if use_scale {
                    bone.axes[axis].scale
                } else {
                    bone.axes[axis].value
                });
            let old_value = if use_scale {
                bone.axes[axis].scale
            } else {
                bone.axes[axis].value
            };
            (old_value, original_value, bone)
        };
        if old_value == original_value {
            return;
        }
        if use_scale {
            bone.axes[axis].scale = original_value;
        } else {
            bone.axes[axis].value = original_value;
        }
        let _ = self.apply_bone_edit(index, bone);
    }

    /// Live slider drag: updates the bone while moving and commits one undo command on release.
    pub fn drag_bone_axis(
        &mut self,
        id: AssetId,
        index: usize,
        axis: usize,
        use_scale: bool,
        value: f32,
        phase: Phase,
    ) {
        match phase {
            Phase::Down => {
                let Some(old) = self
                    .app
                    .asset(id)
                    .and_then(|asset| asset.editable.bones.get(index))
                    .cloned()
                else {
                    return;
                };
                self.bone_drag = Some(BoneDragState {
                    asset: id,
                    bone: index,
                    axis,
                    use_scale,
                    old,
                });
                self.apply_bone_axis_live(id, index, axis, use_scale, value);
            }
            Phase::Move => {
                let matches = self.bone_drag.as_ref().is_some_and(|drag| {
                    drag.asset == id
                        && drag.bone == index
                        && drag.axis == axis
                        && drag.use_scale == use_scale
                });
                if matches {
                    self.apply_bone_axis_live(id, index, axis, use_scale, value);
                }
            }
            Phase::Up => {
                let Some(drag) = self.bone_drag.take() else {
                    return;
                };
                if drag.asset != id
                    || drag.bone != index
                    || drag.axis != axis
                    || drag.use_scale != use_scale
                {
                    return;
                }
                let Some(new_bone) = self
                    .app
                    .asset(id)
                    .and_then(|asset| asset.editable.bones.get(index))
                    .cloned()
                else {
                    return;
                };
                let changed = if use_scale {
                    new_bone.axes[axis].scale != drag.old.axes[axis].scale
                } else {
                    new_bone.axes[axis].value != drag.old.axes[axis].value
                };
                if !changed {
                    self.sync_bone_fields();
                    return;
                }
                if let Some(asset) = self.app.asset_mut(id) {
                    asset.editable.bones[index] = drag.old;
                }
                let command = self
                    .app
                    .asset(id)
                    .and_then(|asset| ModelCommand::change_bone(&asset.editable, index, new_bone));
                if let Some(command) = command {
                    self.apply_command_active(command);
                }
                self.sync_bone_fields();
                self.bump_frame();
            }
        }
    }

    fn apply_bone_axis_live(
        &mut self,
        id: AssetId,
        index: usize,
        axis: usize,
        use_scale: bool,
        value: f32,
    ) {
        if let Some(asset) = self.app.asset_mut(id)
            && let Some(bone) = asset.editable.bones.get_mut(index)
        {
            if use_scale {
                bone.axes[axis].scale = value;
            } else {
                bone.axes[axis].value = value;
            }
        } else {
            return;
        }
        if let Some(field_key) = bone_axis_field_key(axis, use_scale) {
            let text = format_bone_value(value);
            if let Some(edit) = self.fields.get_mut(field_key)
                && edit.text != text
            {
                edit.text = text;
                edit.anchor = edit.text.len();
                edit.focus = edit.text.len();
            }
            self.field_errors.remove(field_key);
        }
        self.app.frame_key = self.app.frame_key.wrapping_add(1);
    }

    pub fn refresh_active(&mut self) {
        let Some(id) = self.app.active_id() else {
            self.notify_warning("No active asset to refresh");
            return;
        };
        if self.app.asset(id).is_some_and(|asset| asset.modified) {
            self.dialog = Some(super::Dialog::RefreshUnsaved(id));
        } else {
            self.reload_asset_now(id);
        }
    }

    pub fn confirm_refresh_save(&mut self, id: AssetId) {
        self.dialog = None;
        if let Err(err) = self.app.save_asset(id) {
            self.notify_error(format!("Refresh failed: {err}"));
            return;
        }
        self.reload_asset_now(id);
    }

    pub fn confirm_refresh_discard(&mut self, id: AssetId) {
        self.dialog = None;
        self.reload_asset_now(id);
    }

    fn reload_asset_now(&mut self, id: AssetId) {
        match self.app.reload_asset(id) {
            Ok(()) => {
                self.selected_bone = 0;
                self.selected_texture = 0;
                self.selected_attachment = 0;
                self.selected_hitbox = 0;
                self.selected_event = 0;
                self.selected_controller = 0;
                self.selected_submodel = (0, 0);
                self.selected_pose = 0;
                self.sync_timeline_speed_field();
                self.sync_bone_fields();
                self.refresh_menus();
                self.bump_frame();
            }
            Err(err) => self.notify_error(format!("Refresh failed: {err}")),
        }
    }

    pub fn add_attachment(&mut self) {
        let command = self.app.active_asset().and_then(|asset| {
            let index = asset.editable.attachments.len();
            let bone = hlam_core::ids::BoneId(
                self.selected_bone
                    .min(asset.editable.bones.len().saturating_sub(1)),
            );
            ModelCommand::add_attachment(
                &asset.editable,
                index,
                StudioAttachment {
                    name: format!("attachment{index}"),
                    type_: 0,
                    bone,
                    origin: hlam_render::glam::Vec3::ZERO,
                    vectors: [
                        hlam_render::glam::Vec3::X,
                        hlam_render::glam::Vec3::Y,
                        hlam_render::glam::Vec3::Z,
                    ],
                },
            )
        });
        if let Some(command) = command {
            let new_index = self
                .app
                .active_asset()
                .map(|asset| asset.editable.attachments.len())
                .unwrap_or(0);
            if self.apply_command_active(command).is_some() {
                self.selected_attachment = new_index;
            }
        }
    }

    pub fn remove_selected_attachment(&mut self) {
        let command = self.app.active_asset().and_then(|asset| {
            ModelCommand::remove_attachment(&asset.editable, self.selected_attachment)
        });
        if let Some(command) = command
            && self.apply_command_active(command).is_some()
        {
            self.selected_attachment = self.selected_attachment.saturating_sub(1);
        }
    }

    pub fn add_hitbox(&mut self) {
        let command = self.app.active_asset().map(|asset| {
            let index = asset.editable.hitboxes.len();
            let bone = hlam_core::ids::BoneId(
                self.selected_bone
                    .min(asset.editable.bones.len().saturating_sub(1)),
            );
            ModelCommand::add_hitbox(
                &asset.editable,
                index,
                StudioHitbox {
                    bone,
                    group: 0,
                    min: hlam_render::glam::Vec3::splat(-1.0),
                    max: hlam_render::glam::Vec3::splat(1.0),
                },
            )
        });
        if let Some(command) = command {
            let new_index = self
                .app
                .active_asset()
                .map(|asset| asset.editable.hitboxes.len())
                .unwrap_or(0);
            if self.apply_command_active(command).is_some() {
                self.selected_hitbox = new_index;
            }
        }
    }

    pub fn remove_selected_hitbox(&mut self) {
        let command = self
            .app
            .active_asset()
            .and_then(|asset| ModelCommand::remove_hitbox(&asset.editable, self.selected_hitbox));
        if let Some(command) = command
            && self.apply_command_active(command).is_some()
        {
            self.selected_hitbox = self.selected_hitbox.saturating_sub(1);
        }
    }

    fn apply_colormap_text(&mut self, key: &str, text: &str) -> Result<String, String> {
        let value = parse_i32_in_range(
            text,
            0,
            255,
            if key == "top_color" {
                "Colormap top"
            } else {
                "Colormap bottom"
            },
        )?;
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        {
            let asset = self
                .app
                .asset_mut(id)
                .ok_or_else(|| "No active asset".to_string())?;
            if key == "top_color" {
                asset.editable.top_color = value;
            } else {
                asset.editable.bottom_color = value;
            }
        }
        self.app.mark_modified(id);
        let message = if key == "top_color" {
            format!("Colormap top {value}")
        } else {
            format!("Colormap bottom {value}")
        };
        self.app.log_message(LogLevel::Info, message.clone());
        Ok(message)
    }

    fn apply_pose_text(&mut self, text: &str) -> Result<String, String> {
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        let (start, end) = {
            let asset = self
                .app
                .asset(id)
                .ok_or_else(|| "No active asset".to_string())?;
            let pose = asset
                .editable
                .pose_parameters
                .get(self.selected_pose)
                .ok_or_else(|| "No pose parameter selected".to_string())?;
            (pose.start.min(pose.end), pose.start.max(pose.end))
        };
        let value = parse_f32_in_range(text, start, end, "Pose value")?;
        {
            let asset = self
                .app
                .asset_mut(id)
                .ok_or_else(|| "No active asset".to_string())?;
            if let Some(pose) = asset.editable.pose_parameters.get_mut(self.selected_pose) {
                pose.value = value;
            }
        }
        self.app.mark_modified(id);
        Ok(format!("Pose value {value:.2}"))
    }

    fn apply_camera_fov_text(&mut self, text: &str) -> Result<String, String> {
        let fov = parse_f32_in_range(text, 1.0, 179.0, "Camera FOV")?;
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        if let Some(asset) = self.app.asset_mut(id) {
            asset.camera.fov = fov;
        }
        self.bump_frame();
        Ok(format!("Camera FOV {fov:.1}"))
    }

    pub fn select_event(&mut self, index: usize) {
        self.selected_event = index;
    }

    pub fn toggle_sequence_looping(&mut self) {
        let Some(id) = self.app.active_id() else {
            return;
        };
        let command = self.app.asset(id).and_then(|asset| {
            let index = sequence_index(asset);
            let sequence = asset.editable.sequences.get(index)?;
            let mut props = SequenceProps::from_sequence(sequence);
            props.looping = !props.looping;
            let looping = props.looping;
            ModelCommand::change_sequence_props(&asset.editable, index, props)
                .map(|command| (command, looping))
        });
        if let Some((command, looping)) = command {
            self.apply_command_active(command);
            if let Some(asset) = self.app.asset_mut(id) {
                asset.entity.looping = looping;
            }
        }
        self.bump_frame();
    }

    pub fn add_sequence_event(&mut self) {
        let (command, index) = match self.app.active_asset() {
            Some(asset) => {
                let seq = sequence_index(asset);
                let len = asset
                    .editable
                    .sequences
                    .get(seq)
                    .map(|sequence| sequence.events.len())
                    .unwrap_or(0);
                let event = StudioSequenceEvent {
                    frame: 0,
                    event_id: 1000,
                    type_: 0,
                    options: String::new(),
                };
                (
                    ModelCommand::add_event(&asset.editable, seq, len, event),
                    len,
                )
            }
            None => (None, 0),
        };
        if let Some(command) = command {
            self.selected_event = index;
            self.apply_command_active(command);
        }
    }

    pub fn remove_selected_event(&mut self) {
        let command = self.app.active_asset().and_then(|asset| {
            let seq = sequence_index(asset);
            let len = asset.editable.sequences.get(seq)?.events.len();
            if len == 0 {
                return None;
            }
            let index = self.selected_event.min(len - 1);
            ModelCommand::remove_event(&asset.editable, seq, index)
        });
        if let Some(command) = command {
            self.selected_event = self.selected_event.saturating_sub(1);
            self.apply_command_active(command);
        }
    }

    pub fn toggle_texture_flag(&mut self, flag: i32) {
        let command = self.app.active_asset().and_then(|asset| {
            let index = self.selected_texture;
            let texture = asset.editable.textures.get(index)?;
            ModelCommand::change_texture_flags(&asset.editable, index, texture.flags ^ flag)
        });
        if let Some(command) = command {
            self.apply_command_active(command);
        }
    }

    pub fn toggle_pause_on_timeline_click(&mut self) {
        self.app.settings.pause_animations_on_timeline_click =
            !self.app.settings.pause_animations_on_timeline_click;
    }

    /// Updates the active asset's playback speed multiplier and its numeric field.
    pub fn set_frame_rate(&mut self, rate: f32) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.set_frame_rate((rate * 100.0).round() / 100.0);
        }
        self.sync_timeline_speed_field();
        self.bump_frame();
    }

    pub(super) fn sync_timeline_speed_field(&mut self) {
        let Some(rate) = self.app.active_asset().map(|asset| asset.entity.frame_rate) else {
            return;
        };
        let value = format!("{rate:.2}");
        if let Some(edit) = self.fields.get_mut("timeline_speed")
            && edit.text != value
        {
            edit.text = value;
            edit.anchor = edit.text.len();
            edit.focus = edit.text.len();
        }
        self.field_errors.remove("timeline_speed");
    }

    fn apply_timeline_speed_text(&mut self, text: &str) -> Result<String, String> {
        let rate = parse_f32_in_range(
            text,
            hlam_app::MIN_FRAME_RATE,
            hlam_app::MAX_FRAME_RATE,
            "Playback speed",
        )?;
        let id = self
            .app
            .active_id()
            .ok_or_else(|| "No active asset".to_string())?;
        if let Some(asset) = self.app.asset_mut(id) {
            asset.set_frame_rate(rate);
        }
        self.sync_timeline_speed_field();
        self.bump_frame();
        Ok(format!("Speed {rate:.2}x"))
    }
}

fn validate_bone_parent(
    model: &EditableStudioModel,
    index: usize,
    parent: Option<usize>,
) -> Result<(), String> {
    let Some(parent) = parent else {
        return Ok(());
    };
    if parent == index {
        return Err("Bone cannot be its own parent".to_string());
    }
    if parent >= model.bones.len() {
        return Err(format!(
            "Bone parent must be between 0 and {}",
            model.bones.len().saturating_sub(1)
        ));
    }
    let mut cursor = Some(parent);
    let mut steps = 0usize;
    while let Some(current) = cursor {
        if current == index {
            return Err("Bone parent would create a cycle".to_string());
        }
        cursor = model
            .bones
            .get(current)
            .and_then(|bone| bone.parent)
            .map(|parent| parent.index());
        steps += 1;
        if steps > model.bones.len() {
            return Err("Bone parent would create a cycle".to_string());
        }
    }
    Ok(())
}

fn parse_bone_parent(
    model: &EditableStudioModel,
    index: usize,
    text: &str,
) -> Result<Option<BoneId>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed == "-1"
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("root")
    {
        return Ok(None);
    }
    let parent_index = if let Ok(value) = trimmed.parse::<i32>() {
        if value == -1 {
            return Ok(None);
        }
        if value < 0 || value as usize >= model.bones.len() {
            return Err(format!(
                "Bone parent must be -1 or between 0 and {}",
                model.bones.len().saturating_sub(1)
            ));
        }
        value as usize
    } else {
        model
            .bones
            .iter()
            .position(|bone| bone.name == trimmed)
            .ok_or_else(|| "Bone parent must be a bone index or name".to_string())?
    };
    validate_bone_parent(model, index, Some(parent_index))?;
    Ok(Some(BoneId(parent_index)))
}

fn fmt_vec(v: hlam_render::glam::Vec3) -> String {
    format!("{:.2}, {:.2}, {:.2}", v.x, v.y, v.z)
}

fn sequence_index(asset: &hlam_app::AssetDocument) -> usize {
    usize::try_from(asset.entity.sequence).unwrap_or(usize::MAX)
}

pub(crate) fn image_open_options(title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: title.into(),
        ..Default::default()
    }
    .filter("Image Files", &["png", "bmp", "jpg", "jpeg", "webp"])
    .filter("All Files", &["*"])
}

pub(crate) fn image_save_options(title: &str, file_name: String) -> FileDialogOptions {
    FileDialogOptions {
        title: title.into(),
        file_name: Some(file_name),
        ..Default::default()
    }
    .filter("PNG Image", &["png"])
    .filter("BMP Image", &["bmp"])
    .filter("JPEG Image", &["jpg", "jpeg"])
    .filter("WebP Image", &["webp"])
    .filter("All Files", &["*"])
}

pub(crate) fn image_save_path(path: PathBuf, filter_index: Option<usize>) -> PathBuf {
    if path.extension().is_some() {
        return path;
    }
    let ext = match filter_index {
        Some(0) => "png",
        Some(1) => "bmp",
        Some(2) => "jpg",
        Some(3) => "webp",
        _ => "png",
    };
    path.with_extension(ext)
}

pub fn take_screenshot_dialog(s: &mut ShellState, tx: &mut Tx) {
    if s.app.active_asset().is_none() {
        s.notify_warning("No active asset for screenshot");
        return;
    }
    let options = image_save_options("Take Screenshot", "screenshot.png".to_string());
    tx.save_file_with_filter(
        options,
        move |s: &mut ShellState, result, _tx| match result {
            Ok(Some(choice)) => {
                let path = image_save_path(choice.path, choice.filter_index);
                let width = s.viewport_stats.width.load(Ordering::Relaxed);
                let height = s.viewport_stats.height.load(Ordering::Relaxed);
                let (width, height) = if width > 0 && height > 0 {
                    (width, height)
                } else {
                    (1280, 720)
                };
                let Some(image) = super::viewport::render_asset_screenshot(s, width, height) else {
                    s.notify_error("Screenshot failed: no active view");
                    return;
                };
                match image.save_image(&path) {
                    Ok(()) => {
                        s.notify(format!("Screenshot saved to {}", path.display()));
                    }
                    Err(err) => s.notify_error(format!("Screenshot failed: {err}")),
                }
            }
            Ok(None) => {}
            Err(err) => s.notify_error(format!("Screenshot dialog error: {err}")),
        },
    );
}

pub fn export_texture_dialog(s: &mut ShellState, tx: &mut Tx) {
    let Some(id) = s.app.active_id() else {
        s.notify_warning("No active asset to export");
        return;
    };
    let Some(asset) = s.app.asset(id) else {
        s.notify_warning("No active asset to export");
        return;
    };
    let index = s.selected_texture;
    let Some(texture) = asset.editable.textures.get(index) else {
        s.notify_warning("No texture selected");
        return;
    };
    let file_name = format!("{}.png", texture.name.replace('.', "_"));
    let options = image_save_options("Export Texture", file_name);
    tx.save_file_with_filter(
        options,
        move |s: &mut ShellState, result, _tx| match result {
            Ok(Some(choice)) => {
                let path = image_save_path(choice.path, choice.filter_index);
                let Some(asset) = s.app.asset(id) else {
                    s.notify_warning("No active asset to export");
                    return;
                };
                let Some(texture) = asset.editable.textures.get(index) else {
                    s.notify_warning("No texture selected");
                    return;
                };
                let (w, h, pixels) = indexed_to_rgba(&texture.data);
                let image = RenderImage {
                    width: w.max(1),
                    height: h.max(1),
                    pixels,
                };
                match image.save_image(&path) {
                    Ok(()) => {
                        s.notify(format!("Exported texture to {}", path.display()));
                    }
                    Err(err) => s.notify_error(format!("Export failed: {err}")),
                }
            }
            Ok(None) => {}
            Err(err) => s.notify_error(format!("Export dialog error: {err}")),
        },
    );
}

pub fn import_texture_dialog(s: &mut ShellState, tx: &mut Tx) {
    let Some(id) = s.app.active_id() else {
        s.notify_warning("No active asset to import into");
        return;
    };
    let index = s.selected_texture;
    let options = image_open_options("Import Texture");
    tx.open_file(
        options,
        move |s: &mut ShellState, result, _tx| match result {
            Ok(Some(path)) => {
                let bytes = match fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        s.notify_error(format!("Import failed: {err}"));
                        return;
                    }
                };
                let Some(image) = RenderImage::from_bytes(&bytes) else {
                    s.notify_error("Import failed: unsupported image");
                    return;
                };
                let data: StudioTextureData =
                    rgba_to_indexed(image.width, image.height, &image.pixels);
                let command = s
                    .app
                    .asset(id)
                    .and_then(|asset| ModelCommand::import_texture(&asset.editable, index, data));
                if let Some(command) = command {
                    if let Some(active) = s.app.active_id()
                        && s.app.apply_command(active, command)
                    {
                        s.refresh_menus();
                    }
                } else {
                    s.notify_warning("No texture selected");
                }
            }
            Ok(None) => {}
            Err(err) => s.notify_error(format!("Import dialog error: {err}")),
        },
    );
}

#[allow(dead_code)]
fn _uses_asset_id(_: AssetId) {}
