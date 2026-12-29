//! Undo/redo stack and StudioModel editing commands (T6.1/T6.2).

use glam::Vec3;
use hlam_core::editable::{
    EditableStudioModel, StudioAttachment, StudioBone, StudioBoneController, StudioHitbox,
    StudioSequence, StudioSequenceEvent, StudioSubModel, StudioTextureData,
};
use hlam_core::flags::STUDIO_LOOPING;
use hlam_core::ids::{BoneControllerId, BoneId, EventId};

pub const MAX_UNDO_DEPTH: usize = 256;

/// Stable sort of event indices by frame, mirroring `SortEventsList`.
pub fn sort_events(events: &[StudioSequenceEvent]) -> Vec<EventId> {
    let mut indices: Vec<usize> = (0..events.len()).collect();
    indices.sort_by_key(|index| events[*index].frame);
    indices.into_iter().map(EventId).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct SequenceProps {
    pub label: String,
    pub fps: f32,
    pub flags: i32,
    pub looping: bool,
    pub activity: i32,
    pub activity_weight: i32,
    pub linear_movement: Vec3,
}

impl SequenceProps {
    pub fn from_sequence(sequence: &StudioSequence) -> Self {
        Self {
            label: sequence.label.clone(),
            fps: sequence.fps,
            flags: sequence.flags,
            looping: (sequence.flags & STUDIO_LOOPING) != 0,
            activity: sequence.activity,
            activity_weight: sequence.activity_weight,
            linear_movement: sequence.linear_movement,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneControllerState {
    pub controller: StudioBoneController,
    /// Bone and axis (0..6) whose bone controller slot references this controller.
    pub bone_axis: Option<(usize, usize)>,
}

fn controller_attachment(
    model: &EditableStudioModel,
    controller_index: usize,
) -> Option<(usize, usize)> {
    let id = BoneControllerId(controller_index);
    for (bone_index, bone) in model.bones.iter().enumerate() {
        for (axis_index, axis) in bone.axes.iter().enumerate() {
            if axis.controller == Some(id) {
                return Some((bone_index, axis_index));
            }
        }
    }
    None
}

fn read_controller_state(
    model: &EditableStudioModel,
    controller_index: usize,
) -> Option<BoneControllerState> {
    let controller = *model.bone_controllers.get(controller_index)?;
    Some(BoneControllerState {
        controller,
        bone_axis: controller_attachment(model, controller_index),
    })
}

fn apply_controller_state(
    model: &mut EditableStudioModel,
    controller_index: usize,
    state: &BoneControllerState,
) {
    let id = BoneControllerId(controller_index);
    for bone in &mut model.bones {
        for axis in &mut bone.axes {
            if axis.controller == Some(id) {
                axis.controller = None;
            }
        }
    }
    if let Some((bone_index, axis_index)) = state.bone_axis
        && axis_index < 6
        && let Some(bone) = model.bones.get_mut(bone_index)
    {
        bone.axes[axis_index].controller = Some(id);
    }
    if let Some(slot) = model.bone_controllers.get_mut(controller_index) {
        *slot = state.controller;
    }
}

/// One reversible model edit. `apply` performs the change; `revert` restores the exact
/// previous state.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum ModelCommand {
    SetEyePosition {
        old: Vec3,
        new: Vec3,
    },
    SetBoundingBox {
        old: (Vec3, Vec3),
        new: (Vec3, Vec3),
    },
    SetClippingBox {
        old: (Vec3, Vec3),
        new: (Vec3, Vec3),
    },
    SetFlags {
        old: i32,
        new: i32,
    },
    /// Offset the root bones' first three axis values (legacy `ChangeModelOrigin`).
    MoveOrigin {
        /// `(bone index, old axis 0..3 values)` for each root bone captured at creation.
        roots: Vec<(usize, [f32; 3])>,
        offset: Vec3,
    },
    ChangeSubModelName {
        bodypart: usize,
        model: usize,
        old: String,
        new: String,
    },
    ChangeBone {
        index: usize,
        old: StudioBone,
        new: StudioBone,
    },
    ChangeAttachment {
        index: usize,
        old: StudioAttachment,
        new: StudioAttachment,
    },
    AddAttachment {
        index: usize,
        value: StudioAttachment,
    },
    RemoveAttachment {
        index: usize,
        old: StudioAttachment,
    },
    ChangeBoneController {
        index: usize,
        old: BoneControllerState,
        new: BoneControllerState,
    },
    ChangeHitbox {
        index: usize,
        old: StudioHitbox,
        new: StudioHitbox,
    },
    AddHitbox {
        index: usize,
        value: StudioHitbox,
    },
    RemoveHitbox {
        index: usize,
        old: StudioHitbox,
    },
    ChangeSequenceProps {
        index: usize,
        old: SequenceProps,
        new: SequenceProps,
    },
    ChangeEvent {
        sequence: usize,
        event: usize,
        old: StudioSequenceEvent,
        new: StudioSequenceEvent,
    },
    AddEvent {
        sequence: usize,
        event_index: usize,
        value: StudioSequenceEvent,
    },
    RemoveEvent {
        sequence: usize,
        event_index: usize,
        old: StudioSequenceEvent,
    },
    ChangeTextureName {
        index: usize,
        old: String,
        new: String,
    },
    ChangeTextureFlags {
        index: usize,
        old: i32,
        new: i32,
    },
    ImportTexture {
        index: usize,
        old: StudioTextureData,
        new: StudioTextureData,
    },
    FlipNormals {
        old: Vec<Vec3>,
    },
    SetPoseValue {
        index: usize,
        old: f32,
        new: f32,
    },
}

impl ModelCommand {
    pub fn label(&self) -> &'static str {
        match self {
            Self::SetEyePosition { .. } => "Change eye position",
            Self::SetBoundingBox { .. } => "Change bounding box",
            Self::SetClippingBox { .. } => "Change clipping box",
            Self::SetFlags { .. } => "Change model flags",
            Self::MoveOrigin { .. } => "Change model origin",
            Self::ChangeSubModelName { .. } => "Change model name",
            Self::ChangeBone { .. } => "Change bone properties",
            Self::ChangeAttachment { .. } => "Change attachment properties",
            Self::AddAttachment { .. } => "Add attachment",
            Self::RemoveAttachment { .. } => "Remove attachment",
            Self::ChangeBoneController { .. } => "Change bone controller properties",
            Self::ChangeHitbox { .. } => "Change hitbox properties",
            Self::AddHitbox { .. } => "Add hitbox",
            Self::RemoveHitbox { .. } => "Remove hitbox",
            Self::ChangeSequenceProps { .. } => "Change sequence properties",
            Self::ChangeEvent { .. } => "Change event",
            Self::AddEvent { .. } => "Add event",
            Self::RemoveEvent { .. } => "Remove event",
            Self::ChangeTextureName { .. } => "Change texture name",
            Self::ChangeTextureFlags { .. } => "Change texture flags",
            Self::ImportTexture { .. } => "Import texture",
            Self::FlipNormals { .. } => "Flip normals",
            Self::SetPoseValue { .. } => "Change pose parameter value",
        }
    }

    pub fn set_eye_position(model: &EditableStudioModel, new: Vec3) -> Self {
        Self::SetEyePosition {
            old: model.eye_position,
            new,
        }
    }

    pub fn set_bounding_box(model: &EditableStudioModel, min: Vec3, max: Vec3) -> Self {
        Self::SetBoundingBox {
            old: (model.bounding_min, model.bounding_max),
            new: (min, max),
        }
    }

    pub fn set_clipping_box(model: &EditableStudioModel, min: Vec3, max: Vec3) -> Self {
        Self::SetClippingBox {
            old: (model.clipping_min, model.clipping_max),
            new: (min, max),
        }
    }

    pub fn set_flags(model: &EditableStudioModel, new: i32) -> Self {
        Self::SetFlags {
            old: model.flags,
            new,
        }
    }

    pub fn move_origin(model: &EditableStudioModel, offset: Vec3) -> Self {
        let roots = model
            .bones
            .iter()
            .enumerate()
            .filter(|(_, bone)| bone.parent.is_none())
            .map(|(index, bone)| {
                (
                    index,
                    [bone.axes[0].value, bone.axes[1].value, bone.axes[2].value],
                )
            })
            .collect();
        Self::MoveOrigin { roots, offset }
    }

    pub fn change_submodel_name(
        model: &EditableStudioModel,
        bodypart: usize,
        submodel: usize,
        new: String,
    ) -> Option<Self> {
        let old = model
            .bodyparts
            .get(bodypart)?
            .models
            .get(submodel)?
            .name
            .clone();
        Some(Self::ChangeSubModelName {
            bodypart,
            model: submodel,
            old,
            new,
        })
    }

    pub fn change_bone(model: &EditableStudioModel, index: usize, new: StudioBone) -> Option<Self> {
        let old = model.bones.get(index)?.clone();
        Some(Self::ChangeBone { index, old, new })
    }

    pub fn change_attachment(
        model: &EditableStudioModel,
        index: usize,
        new: StudioAttachment,
    ) -> Option<Self> {
        let old = model.attachments.get(index)?.clone();
        Some(Self::ChangeAttachment { index, old, new })
    }

    pub fn add_attachment(
        model: &EditableStudioModel,
        index: usize,
        value: StudioAttachment,
    ) -> Option<Self> {
        let index = index.min(model.attachments.len());
        Some(Self::AddAttachment { index, value })
    }

    pub fn remove_attachment(model: &EditableStudioModel, index: usize) -> Option<Self> {
        let old = model.attachments.get(index)?.clone();
        Some(Self::RemoveAttachment { index, old })
    }

    pub fn change_bone_controller(
        model: &EditableStudioModel,
        index: usize,
        new_controller: StudioBoneController,
        new_bone_axis: Option<(usize, usize)>,
    ) -> Option<Self> {
        let old = read_controller_state(model, index)?;
        let new = BoneControllerState {
            controller: new_controller,
            bone_axis: new_bone_axis,
        };
        Some(Self::ChangeBoneController { index, old, new })
    }

    pub fn change_hitbox(
        model: &EditableStudioModel,
        index: usize,
        new: StudioHitbox,
    ) -> Option<Self> {
        let old = model.hitboxes.get(index)?.clone();
        Some(Self::ChangeHitbox { index, old, new })
    }

    pub fn add_hitbox(model: &EditableStudioModel, index: usize, value: StudioHitbox) -> Self {
        Self::AddHitbox {
            index: index.min(model.hitboxes.len()),
            value,
        }
    }

    pub fn remove_hitbox(model: &EditableStudioModel, index: usize) -> Option<Self> {
        let old = model.hitboxes.get(index)?.clone();
        Some(Self::RemoveHitbox { index, old })
    }

    pub fn change_sequence_props(
        model: &EditableStudioModel,
        index: usize,
        new: SequenceProps,
    ) -> Option<Self> {
        let sequence = model.sequences.get(index)?;
        Some(Self::ChangeSequenceProps {
            index,
            old: SequenceProps::from_sequence(sequence),
            new,
        })
    }

    pub fn change_event(
        model: &EditableStudioModel,
        sequence: usize,
        event: usize,
        new: StudioSequenceEvent,
    ) -> Option<Self> {
        let old = model.sequences.get(sequence)?.events.get(event)?.clone();
        Some(Self::ChangeEvent {
            sequence,
            event,
            old,
            new,
        })
    }

    pub fn add_event(
        model: &EditableStudioModel,
        sequence: usize,
        event_index: usize,
        value: StudioSequenceEvent,
    ) -> Option<Self> {
        let len = model.sequences.get(sequence)?.events.len();
        Some(Self::AddEvent {
            sequence,
            event_index: event_index.min(len),
            value,
        })
    }

    pub fn remove_event(
        model: &EditableStudioModel,
        sequence: usize,
        event_index: usize,
    ) -> Option<Self> {
        let old = model
            .sequences
            .get(sequence)?
            .events
            .get(event_index)?
            .clone();
        Some(Self::RemoveEvent {
            sequence,
            event_index,
            old,
        })
    }

    pub fn change_texture_name(
        model: &EditableStudioModel,
        index: usize,
        new: String,
    ) -> Option<Self> {
        let old = model.textures.get(index)?.name.clone();
        Some(Self::ChangeTextureName { index, old, new })
    }

    pub fn change_texture_flags(
        model: &EditableStudioModel,
        index: usize,
        new: i32,
    ) -> Option<Self> {
        let old = model.textures.get(index)?.flags;
        Some(Self::ChangeTextureFlags { index, old, new })
    }

    pub fn import_texture(
        model: &EditableStudioModel,
        index: usize,
        new: StudioTextureData,
    ) -> Option<Self> {
        let old = model.textures.get(index)?.data.clone();
        Some(Self::ImportTexture { index, old, new })
    }

    pub fn flip_normals(model: &EditableStudioModel) -> Self {
        let mut old = Vec::new();
        for bodypart in &model.bodyparts {
            for submodel in &bodypart.models {
                for normal in &submodel.normals {
                    old.push(normal.vertex);
                }
            }
        }
        Self::FlipNormals { old }
    }

    pub fn set_pose_value(model: &EditableStudioModel, index: usize, new: f32) -> Option<Self> {
        let old = model.pose_parameters.get(index)?.value;
        Some(Self::SetPoseValue { index, old, new })
    }

    pub fn apply(&self, model: &mut EditableStudioModel) {
        match self {
            Self::SetEyePosition { new, .. } => model.eye_position = *new,
            Self::SetBoundingBox { new, .. } => {
                model.bounding_min = new.0;
                model.bounding_max = new.1;
            }
            Self::SetClippingBox { new, .. } => {
                model.clipping_min = new.0;
                model.clipping_max = new.1;
            }
            Self::SetFlags { new, .. } => model.flags = *new,
            Self::MoveOrigin { roots, offset } => {
                for (index, old) in roots {
                    if let Some(bone) = model.bones.get_mut(*index) {
                        for (axis, value) in old.iter().enumerate().take(3) {
                            bone.axes[axis].value = *value + offset[axis];
                        }
                    }
                }
            }
            Self::ChangeSubModelName {
                bodypart,
                model: submodel,
                new,
                ..
            } => {
                if let Some(part) = model.bodyparts.get_mut(*bodypart)
                    && let Some(target) = part.models.get_mut(*submodel)
                {
                    target.name = new.clone();
                }
            }
            Self::ChangeBone { index, new, .. } => {
                if let Some(slot) = model.bones.get_mut(*index) {
                    *slot = new.clone();
                }
            }
            Self::ChangeAttachment { index, new, .. } => {
                if let Some(slot) = model.attachments.get_mut(*index) {
                    *slot = new.clone();
                }
            }
            Self::AddAttachment { index, value } => {
                let index = (*index).min(model.attachments.len());
                model.attachments.insert(index, value.clone());
            }
            Self::RemoveAttachment { index, .. } => {
                if *index < model.attachments.len() {
                    model.attachments.remove(*index);
                }
            }
            Self::ChangeBoneController { index, new, .. } => {
                apply_controller_state(model, *index, new);
            }
            Self::ChangeHitbox { index, new, .. } => {
                if let Some(slot) = model.hitboxes.get_mut(*index) {
                    *slot = new.clone();
                }
            }
            Self::AddHitbox { index, value } => {
                let index = (*index).min(model.hitboxes.len());
                model.hitboxes.insert(index, value.clone());
            }
            Self::RemoveHitbox { index, .. } => {
                if *index < model.hitboxes.len() {
                    model.hitboxes.remove(*index);
                }
            }
            Self::ChangeSequenceProps { index, new, .. } => {
                if let Some(sequence) = model.sequences.get_mut(*index) {
                    sequence.label = new.label.clone();
                    sequence.fps = new.fps;
                    sequence.flags = if new.looping {
                        new.flags | STUDIO_LOOPING
                    } else {
                        new.flags & !STUDIO_LOOPING
                    };
                    sequence.activity = new.activity;
                    sequence.activity_weight = new.activity_weight;
                    sequence.linear_movement = new.linear_movement;
                }
            }
            Self::ChangeEvent {
                sequence,
                event,
                new,
                ..
            } => {
                if let Some(seq) = model.sequences.get_mut(*sequence)
                    && let Some(slot) = seq.events.get_mut(*event)
                {
                    *slot = new.clone();
                    seq.sorted_events = sort_events(&seq.events);
                }
            }
            Self::AddEvent {
                sequence,
                event_index,
                value,
            } => {
                if let Some(seq) = model.sequences.get_mut(*sequence) {
                    let index = (*event_index).min(seq.events.len());
                    seq.events.insert(index, value.clone());
                    seq.sorted_events = sort_events(&seq.events);
                }
            }
            Self::RemoveEvent {
                sequence,
                event_index,
                ..
            } => {
                if let Some(seq) = model.sequences.get_mut(*sequence)
                    && *event_index < seq.events.len()
                {
                    seq.events.remove(*event_index);
                    seq.sorted_events = sort_events(&seq.events);
                }
            }
            Self::ChangeTextureName { index, new, .. } => {
                if let Some(texture) = model.textures.get_mut(*index) {
                    texture.name = new.clone();
                }
            }
            Self::ChangeTextureFlags { index, new, .. } => {
                if let Some(texture) = model.textures.get_mut(*index) {
                    texture.flags = *new;
                }
            }
            Self::ImportTexture { index, new, .. } => {
                if let Some(texture) = model.textures.get_mut(*index) {
                    texture.data = new.clone();
                }
            }
            Self::FlipNormals { .. } => {
                let mut position = 0usize;
                for bodypart in &mut model.bodyparts {
                    for submodel in &mut bodypart.models {
                        for normal in &mut submodel.normals {
                            let _ = position;
                            position += 1;
                            normal.vertex = -normal.vertex;
                        }
                    }
                }
            }
            Self::SetPoseValue { index, new, .. } => {
                if let Some(pose) = model.pose_parameters.get_mut(*index) {
                    pose.value = *new;
                }
            }
        }
    }

    pub fn revert(&self, model: &mut EditableStudioModel) {
        match self {
            Self::SetEyePosition { old, .. } => model.eye_position = *old,
            Self::SetBoundingBox { old, .. } => {
                model.bounding_min = old.0;
                model.bounding_max = old.1;
            }
            Self::SetClippingBox { old, .. } => {
                model.clipping_min = old.0;
                model.clipping_max = old.1;
            }
            Self::SetFlags { old, .. } => model.flags = *old,
            Self::MoveOrigin { roots, .. } => {
                for (index, old) in roots {
                    if let Some(bone) = model.bones.get_mut(*index) {
                        for (axis, value) in old.iter().enumerate().take(3) {
                            bone.axes[axis].value = *value;
                        }
                    }
                }
            }
            Self::ChangeSubModelName {
                bodypart,
                model: submodel,
                old,
                ..
            } => {
                if let Some(part) = model.bodyparts.get_mut(*bodypart)
                    && let Some(target) = part.models.get_mut(*submodel)
                {
                    target.name = old.clone();
                }
            }
            Self::ChangeBone { index, old, .. } => {
                if let Some(slot) = model.bones.get_mut(*index) {
                    *slot = old.clone();
                }
            }
            Self::ChangeAttachment { index, old, .. } => {
                if let Some(slot) = model.attachments.get_mut(*index) {
                    *slot = old.clone();
                }
            }
            Self::AddAttachment { index, .. } => {
                if *index < model.attachments.len() {
                    model.attachments.remove(*index);
                }
            }
            Self::RemoveAttachment { index, old } => {
                let index = (*index).min(model.attachments.len());
                model.attachments.insert(index, old.clone());
            }
            Self::ChangeBoneController { index, old, .. } => {
                apply_controller_state(model, *index, old);
            }
            Self::ChangeHitbox { index, old, .. } => {
                if let Some(slot) = model.hitboxes.get_mut(*index) {
                    *slot = old.clone();
                }
            }
            Self::AddHitbox { index, .. } => {
                if *index < model.hitboxes.len() {
                    model.hitboxes.remove(*index);
                }
            }
            Self::RemoveHitbox { index, old } => {
                let index = (*index).min(model.hitboxes.len());
                model.hitboxes.insert(index, old.clone());
            }
            Self::ChangeSequenceProps { index, old, .. } => {
                if let Some(sequence) = model.sequences.get_mut(*index) {
                    sequence.label = old.label.clone();
                    sequence.fps = old.fps;
                    sequence.flags = if old.looping {
                        old.flags | STUDIO_LOOPING
                    } else {
                        old.flags & !STUDIO_LOOPING
                    };
                    sequence.activity = old.activity;
                    sequence.activity_weight = old.activity_weight;
                    sequence.linear_movement = old.linear_movement;
                }
            }
            Self::ChangeEvent {
                sequence,
                event,
                old,
                ..
            } => {
                if let Some(seq) = model.sequences.get_mut(*sequence)
                    && let Some(slot) = seq.events.get_mut(*event)
                {
                    *slot = old.clone();
                    seq.sorted_events = sort_events(&seq.events);
                }
            }
            Self::AddEvent {
                sequence,
                event_index,
                ..
            } => {
                if let Some(seq) = model.sequences.get_mut(*sequence)
                    && *event_index < seq.events.len()
                {
                    seq.events.remove(*event_index);
                    seq.sorted_events = sort_events(&seq.events);
                }
            }
            Self::RemoveEvent {
                sequence,
                event_index,
                old,
            } => {
                if let Some(seq) = model.sequences.get_mut(*sequence) {
                    let index = (*event_index).min(seq.events.len());
                    seq.events.insert(index, old.clone());
                    seq.sorted_events = sort_events(&seq.events);
                }
            }
            Self::ChangeTextureName { index, old, .. } => {
                if let Some(texture) = model.textures.get_mut(*index) {
                    texture.name = old.clone();
                }
            }
            Self::ChangeTextureFlags { index, old, .. } => {
                if let Some(texture) = model.textures.get_mut(*index) {
                    texture.flags = *old;
                }
            }
            Self::ImportTexture { index, old, .. } => {
                if let Some(texture) = model.textures.get_mut(*index) {
                    texture.data = old.clone();
                }
            }
            Self::FlipNormals { old } => {
                let mut position = 0usize;
                for bodypart in &mut model.bodyparts {
                    for submodel in &mut bodypart.models {
                        for normal in &mut submodel.normals {
                            if let Some(value) = old.get(position) {
                                normal.vertex = *value;
                            }
                            position += 1;
                        }
                    }
                }
            }
            Self::SetPoseValue { index, old, .. } => {
                if let Some(pose) = model.pose_parameters.get_mut(*index) {
                    pose.value = *old;
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct UndoStack {
    undo: Vec<ModelCommand>,
    redo: Vec<ModelCommand>,
    limit: usize,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: MAX_UNDO_DEPTH,
        }
    }

    pub fn with_limit(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    pub fn execute(&mut self, model: &mut EditableStudioModel, command: ModelCommand) {
        command.apply(model);
        self.undo.push(command);
        if self.undo.len() > self.limit {
            let excess = self.undo.len() - self.limit;
            self.undo.drain(0..excess);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, model: &mut EditableStudioModel) -> Option<&'static str> {
        let command = self.undo.pop()?;
        command.revert(model);
        let label = command.label();
        self.redo.push(command);
        Some(label)
    }

    pub fn redo(&mut self, model: &mut EditableStudioModel) -> Option<&'static str> {
        let command = self.redo.pop()?;
        command.apply(model);
        let label = command.label();
        self.undo.push(command);
        Some(label)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&'static str> {
        self.undo.last().map(ModelCommand::label)
    }

    pub fn redo_label(&self) -> Option<&'static str> {
        self.redo.last().map(ModelCommand::label)
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[allow(dead_code)]
fn _assert_models(_: &StudioSubModel, _: BoneId, _: &StudioTextureData) {}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use hlam_core::editable::{StudioBodypart, StudioBoneAxisData, StudioTexture};
    use hlam_core::flags::STUDIO_NF_FULLBRIGHT;
    use std::path::{Path, PathBuf};

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("models")
            .join(name)
            .join(format!("{name}.mdl"))
    }

    fn load(name: &str) -> EditableStudioModel {
        let model = hlam_core::load_from_path(&fixture(name)).unwrap();
        hlam_core::convert_to_editable(&model).unwrap()
    }

    macro_rules! exec {
        ($stack:ident, $model:ident, $cmd:expr $(,)?) => {{
            let command = $cmd;
            $stack.execute(&mut $model, command);
        }};
    }

    fn snapshot(model: &EditableStudioModel) -> String {
        format!("{model:#?}")
    }

    #[test]
    fn model_property_commands_apply_and_revert() {
        let original = load("basic");
        let before = snapshot(&original);
        let mut model = original.clone();
        let mut stack = UndoStack::new();

        exec!(
            stack,
            model,
            ModelCommand::set_eye_position(&model, Vec3::new(4.0, 5.0, 6.0))
        );
        assert_eq!(model.eye_position, Vec3::new(4.0, 5.0, 6.0));
        exec!(
            stack,
            model,
            ModelCommand::set_bounding_box(&model, Vec3::splat(-1.0), Vec3::splat(2.0))
        );
        exec!(
            stack,
            model,
            ModelCommand::set_clipping_box(&model, Vec3::splat(-2.0), Vec3::splat(3.0))
        );
        exec!(stack, model, ModelCommand::set_flags(&model, 0x20));
        exec!(
            stack,
            model,
            ModelCommand::move_origin(&model, Vec3::new(1.0, 2.0, 3.0))
        );
        let renamed =
            ModelCommand::change_submodel_name(&model, 0, 0, "renamed".to_string()).unwrap();
        exec!(stack, model, renamed);
        assert_eq!(model.bodyparts[0].models[0].name, "renamed");
        assert_eq!(model.bones[0].axes[0].value, 2.0);
        assert_eq!(stack.undo_depth(), 6);

        while stack.can_undo() {
            let label = stack.undo(&mut model).unwrap();
            assert!(!label.is_empty());
        }
        assert_eq!(snapshot(&model), before);
        assert!(!stack.can_undo());
        assert!(stack.can_redo());
        while stack.can_redo() {
            stack.redo(&mut model).unwrap();
        }
        assert_eq!(model.bodyparts[0].models[0].name, "renamed");
        assert_eq!(model.bones[0].axes[0].value, 2.0);
        assert_eq!(model.flags, 0x20);
        // New edit clears redo history.
        stack.undo(&mut model).unwrap();
        assert!(stack.can_redo());
        exec!(
            stack,
            model,
            ModelCommand::set_eye_position(&model, Vec3::ZERO)
        );
        assert!(!stack.can_redo());
    }

    #[test]
    fn bone_attachment_hitbox_controller_commands_roundtrip() {
        let original = load("basic");
        let before = snapshot(&original);
        let mut model = original.clone();
        let mut stack = UndoStack::new();

        let mut bone = model.bones[0].clone();
        bone.name = "root_renamed".to_string();
        bone.flags = 3;
        bone.axes[0].value = 1.5;
        bone.axes[0].scale = 2.0;
        exec!(
            stack,
            model,
            ModelCommand::change_bone(&model, 0, bone).unwrap()
        );
        assert_eq!(model.bones[0].name, "root_renamed");

        let mut attachment = model.attachments[0].clone();
        attachment.name = "attach_renamed".to_string();
        attachment.origin = Vec3::new(1.0, 2.0, 3.0);
        attachment.bone = BoneId(0);
        exec!(
            stack,
            model,
            ModelCommand::change_attachment(&model, 0, attachment).unwrap()
        );
        exec!(
            stack,
            model,
            ModelCommand::add_attachment(
                &model,
                99,
                StudioAttachment {
                    name: "new".to_string(),
                    bone: BoneId(0),
                    ..StudioAttachment::default()
                }
            )
            .unwrap(),
        );
        assert_eq!(model.attachments.len(), original.attachments.len() + 1);
        exec!(
            stack,
            model,
            ModelCommand::remove_attachment(&model, 1).unwrap()
        );
        assert_eq!(model.attachments.len(), original.attachments.len());

        let mut hitbox = model.hitboxes[0].clone();
        hitbox.group = 7;
        hitbox.min = Vec3::splat(-3.0);
        hitbox.max = Vec3::splat(3.0);
        exec!(
            stack,
            model,
            ModelCommand::change_hitbox(&model, 0, hitbox).unwrap()
        );
        assert_eq!(model.hitboxes[0].group, 7);
        exec!(
            stack,
            model,
            ModelCommand::add_hitbox(&model, 99, StudioHitbox::default())
        );
        exec!(
            stack,
            model,
            ModelCommand::remove_hitbox(&model, 1).unwrap()
        );
        assert_eq!(model.hitboxes.len(), original.hitboxes.len());

        let mut controller = model.bone_controllers[0];
        controller.start = -5.0;
        controller.end = 5.0;
        controller.rest = 2;
        controller.index = 3;
        controller.type_ = 1 << 2;
        exec!(
            stack,
            model,
            ModelCommand::change_bone_controller(&model, 0, controller, Some((0, 2))).unwrap(),
        );
        assert_eq!(model.bone_controllers[0].start, -5.0);
        assert_eq!(model.bone_controllers[0].type_, 1 << 2);
        assert_eq!(model.bones[0].axes[2].controller, Some(BoneControllerId(0)));

        while stack.can_undo() {
            stack.undo(&mut model).unwrap();
        }
        assert_eq!(snapshot(&model), before);
        while stack.can_redo() {
            stack.redo(&mut model).unwrap();
        }
        assert_eq!(model.bones[0].name, "root_renamed");
        assert_eq!(model.hitboxes[0].group, 7);
        assert_eq!(model.bone_controllers[0].end, 5.0);
    }

    #[test]
    fn sequence_event_texture_and_flip_commands_roundtrip() {
        let original = load("multi");
        let before = snapshot(&original);
        let mut model = original.clone();
        let mut stack = UndoStack::new();

        let mut props = SequenceProps::from_sequence(&model.sequences[0]);
        props.label = "edited".to_string();
        props.fps = 48.0;
        props.looping = false;
        props.activity = 4;
        props.activity_weight = 9;
        exec!(
            stack,
            model,
            ModelCommand::change_sequence_props(&model, 0, props).unwrap()
        );
        assert_eq!(model.sequences[0].label, "edited");
        assert_eq!(model.sequences[0].fps, 48.0);
        assert_eq!(model.sequences[0].flags & STUDIO_LOOPING, 0);

        let mut event = model.sequences[0].events[0].clone();
        event.frame = 1;
        event.event_id = 777;
        event.options = "changed".to_string();
        exec!(
            stack,
            model,
            ModelCommand::change_event(&model, 0, 0, event).unwrap()
        );
        assert_eq!(model.sequences[0].events[0].event_id, 777);
        assert_eq!(
            model.sequences[0].sorted_events.last().copied(),
            Some(EventId(0))
        );
        exec!(
            stack,
            model,
            ModelCommand::add_event(
                &model,
                1,
                0,
                StudioSequenceEvent {
                    frame: 5,
                    event_id: 42,
                    type_: 1,
                    options: "new".to_string(),
                }
            )
            .unwrap(),
        );
        assert_eq!(model.sequences[1].events.len(), 1);
        assert_eq!(model.sequences[1].sorted_events, vec![EventId(0)]);
        exec!(
            stack,
            model,
            ModelCommand::remove_event(&model, 0, 0).unwrap()
        );
        assert_eq!(model.sequences[0].events.len(), 1);

        exec!(
            stack,
            model,
            ModelCommand::change_texture_name(&model, 0, "renamed.bmp".to_string()).unwrap()
        );
        exec!(
            stack,
            model,
            ModelCommand::change_texture_flags(&model, 0, STUDIO_NF_FULLBRIGHT).unwrap()
        );
        assert_eq!(model.textures[0].name, "renamed.bmp");
        assert_eq!(model.textures[0].flags, STUDIO_NF_FULLBRIGHT);

        let data = StudioTextureData {
            width: 4,
            height: 4,
            pixels: vec![1, 2, 3, 4],
            ..StudioTextureData::default()
        };
        exec!(
            stack,
            model,
            ModelCommand::import_texture(&model, 1, data).unwrap()
        );
        assert_eq!(model.textures[1].data.width, 4);

        let normals_before: Vec<Vec3> = model
            .bodyparts
            .iter()
            .flat_map(|bp| &bp.models)
            .flat_map(|m| &m.normals)
            .map(|n| n.vertex)
            .collect();
        exec!(stack, model, ModelCommand::flip_normals(&model));
        let normals_after: Vec<Vec3> = model
            .bodyparts
            .iter()
            .flat_map(|bp| &bp.models)
            .flat_map(|m| &m.normals)
            .map(|n| n.vertex)
            .collect();
        assert_eq!(normals_after.len(), normals_before.len());
        for (a, b) in normals_after.iter().zip(&normals_before) {
            assert_eq!(*a, -*b);
        }

        while stack.can_undo() {
            stack.undo(&mut model).unwrap();
        }
        assert_eq!(snapshot(&model), before);
        while stack.can_redo() {
            stack.redo(&mut model).unwrap();
        }
        assert_eq!(model.textures[0].name, "renamed.bmp");
        assert_eq!(model.sequences[0].label, "edited");
    }

    #[test]
    fn stack_limit_and_clear_and_out_of_range_commands() {
        let mut model = load("basic");
        let mut stack = UndoStack::with_limit(2);
        exec!(stack, model, ModelCommand::set_flags(&model, 1));
        exec!(stack, model, ModelCommand::set_flags(&model, 2));
        exec!(stack, model, ModelCommand::set_flags(&model, 3));
        assert_eq!(stack.undo_depth(), 2);
        stack.undo(&mut model).unwrap();
        stack.undo(&mut model).unwrap();
        assert_eq!(model.flags, 1);
        assert!(!stack.can_undo());
        stack.clear();
        assert!(!stack.can_redo());

        // Direct commands with invalid indices never panic.
        let before = model.clone();
        let invalid = [
            ModelCommand::ChangeBone {
                index: 99,
                old: StudioBone::default(),
                new: StudioBone {
                    name: "x".into(),
                    axes: std::array::from_fn(|_| StudioBoneAxisData::default()),
                    ..StudioBone::default()
                },
            },
            ModelCommand::ChangeHitbox {
                index: 99,
                old: StudioHitbox::default(),
                new: StudioHitbox::default(),
            },
            ModelCommand::ChangeSequenceProps {
                index: 99,
                old: SequenceProps::from_sequence(&StudioSequence::default()),
                new: SequenceProps::from_sequence(&StudioSequence::default()),
            },
            ModelCommand::ChangeEvent {
                sequence: 99,
                event: 0,
                old: StudioSequenceEvent::default(),
                new: StudioSequenceEvent::default(),
            },
            ModelCommand::ChangeTextureName {
                index: 99,
                old: "a".into(),
                new: "b".into(),
            },
            ModelCommand::AddEvent {
                sequence: 0,
                event_index: 99,
                value: StudioSequenceEvent::default(),
            },
            ModelCommand::RemoveEvent {
                sequence: 0,
                event_index: 99,
                old: StudioSequenceEvent::default(),
            },
            ModelCommand::RemoveAttachment {
                index: 99,
                old: StudioAttachment::default(),
            },
            ModelCommand::RemoveHitbox {
                index: 99,
                old: StudioHitbox::default(),
            },
        ];
        for command in &invalid {
            command.apply(&mut model);
            command.revert(&mut model);
        }
        let _ = StudioBodypart::default();
        let _ = StudioTexture::default();
        assert_eq!(model.bones.len(), before.bones.len());
    }
}
