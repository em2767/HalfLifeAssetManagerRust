//! Editable studio model document used by dump/QC/render/editing (mirrors `EditableStudioModel`).

use crate::extensions::{ExtendedStudioData, StudioBoneWeight, StudioPoseParam};
use crate::format::{MStudioAnimValue, MStudioBoneController, RgbPalette};
use crate::ids::{
    AttachmentId, BoneControllerId, BoneId, EventId, HitboxId, SequenceId, TextureId,
};
use crate::kind::StudioModelType;
use crate::math::Vec3;

#[derive(Clone, Debug, Default)]
pub struct StudioBoneAxisData {
    pub controller: Option<BoneControllerId>,
    pub value: f32,
    pub scale: f32,
}

#[derive(Clone, Debug, Default)]
pub struct StudioBone {
    pub name: String,
    pub parent: Option<BoneId>,
    pub flags: i32,
    pub axes: [StudioBoneAxisData; 6],
}

impl StudioBone {
    pub fn axis_controller(&self, axis: usize) -> Option<BoneControllerId> {
        self.axes.get(axis).and_then(|axis| axis.controller)
    }
}

/// Editable bone controller (`Type/Start/End/Rest/Index`; the attached bone is derived from
/// `StudioBone::axes` like the legacy `StudioBoneController`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StudioBoneController {
    pub type_: i32,
    pub start: f32,
    pub end: f32,
    pub rest: i32,
    pub index: i32,
}

impl From<MStudioBoneController> for StudioBoneController {
    fn from(source: MStudioBoneController) -> Self {
        Self {
            type_: source.type_,
            start: source.start,
            end: source.end,
            rest: source.rest,
            index: source.index,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StudioHitbox {
    pub bone: BoneId,
    pub group: i32,
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for StudioHitbox {
    fn default() -> Self {
        Self {
            bone: BoneId(0),
            group: 0,
            min: Vec3::ZERO,
            max: Vec3::ZERO,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct StudioSequenceGroup {
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct StudioSequenceEvent {
    pub frame: i32,
    pub event_id: i32,
    pub type_: i32,
    pub options: String,
}

#[derive(Clone, Debug, Default)]
pub struct StudioAnimation {
    pub data: [Vec<MStudioAnimValue>; 6],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StudioSequenceBlendData {
    pub type_: i32,
    pub start: f32,
    pub end: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StudioSequencePivot {
    pub origin: Vec3,
    pub start: i32,
    pub end: i32,
}

#[derive(Clone, Debug, Default)]
pub struct StudioSequence {
    pub label: String,
    pub fps: f32,
    pub flags: i32,
    pub activity: i32,
    pub activity_weight: i32,
    /// Events in file order (used by the UI); `sorted_events` indexes them by frame.
    pub events: Vec<StudioSequenceEvent>,
    /// Indices into `events`, stable-sorted by frame (the file save/playback order).
    pub sorted_events: Vec<EventId>,
    pub num_frames: i32,
    pub pivots: Vec<StudioSequencePivot>,
    pub motion_type: i32,
    pub motion_bone: i32,
    pub linear_movement: Vec3,
    pub bb_min: Vec3,
    pub bb_max: Vec3,
    /// `[blend][bone].data[axis]` raw animation value lists.
    pub animation_blends: Vec<Vec<StudioAnimation>>,
    pub blend_data: [StudioSequenceBlendData; 2],
    pub entry_node: i32,
    pub exit_node: i32,
    pub node_flags: i32,
    pub next_sequence: i32,
}

impl StudioSequence {
    pub fn sorted_event(&self, index: usize) -> Option<&StudioSequenceEvent> {
        self.sorted_events
            .get(index)
            .and_then(|event| self.events.get(event.index()))
    }
}

#[derive(Clone, Debug)]
pub struct StudioAttachment {
    pub name: String,
    pub type_: i32,
    pub bone: BoneId,
    pub origin: Vec3,
    pub vectors: [Vec3; 3],
}

impl Default for StudioAttachment {
    fn default() -> Self {
        Self {
            name: String::new(),
            type_: 0,
            bone: BoneId(0),
            origin: Vec3::ZERO,
            vectors: [Vec3::ZERO; 3],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct StudioMesh {
    pub triangles: Vec<i16>,
    pub num_triangles: i32,
    pub num_norms: i32,
    pub skin_ref: i32,
}

#[derive(Clone, Debug)]
pub struct StudioModelVertexInfo {
    pub vertex: Vec3,
    pub bone: BoneId,
}

impl Default for StudioModelVertexInfo {
    fn default() -> Self {
        Self {
            vertex: Vec3::ZERO,
            bone: BoneId(0),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct StudioSubModel {
    pub name: String,
    pub type_: i32,
    pub bounding_radius: f32,
    pub meshes: Vec<StudioMesh>,
    pub vertices: Vec<StudioModelVertexInfo>,
    pub normals: Vec<StudioModelVertexInfo>,
    pub vertex_weights: Vec<StudioBoneWeight>,
    pub normal_weights: Vec<StudioBoneWeight>,
}

#[derive(Clone, Debug, Default)]
pub struct StudioBodypart {
    pub name: String,
    pub base: i32,
    pub models: Vec<StudioSubModel>,
}

#[derive(Clone, Debug, Default)]
pub struct StudioTextureData {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
    pub palette: RgbPalette,
}

#[derive(Clone, Debug, Default)]
pub struct StudioTexture {
    pub name: String,
    pub flags: i32,
    pub data: StudioTextureData,
}

#[derive(Clone, Debug)]
pub struct EditableStudioModel {
    pub eye_position: Vec3,
    pub bounding_min: Vec3,
    pub bounding_max: Vec3,
    pub clipping_min: Vec3,
    pub clipping_max: Vec3,
    pub flags: i32,
    pub bones: Vec<StudioBone>,
    pub bone_controllers: Vec<StudioBoneController>,
    pub hitboxes: Vec<StudioHitbox>,
    pub sequence_groups: Vec<StudioSequenceGroup>,
    pub sequences: Vec<StudioSequence>,
    pub attachments: Vec<StudioAttachment>,
    pub bodyparts: Vec<StudioBodypart>,
    pub textures: Vec<StudioTexture>,
    pub skin_families: Vec<Vec<i16>>,
    pub transitions: Vec<Vec<u8>>,
    /// In-memory texture handles (unused by the core).
    pub texture_handles: Vec<u32>,
    /// Remap colors, not stored in the model.
    pub top_color: i32,
    pub bottom_color: i32,
    pub has_external_texture_file: bool,
    pub model_type: StudioModelType,
    pub extended_data: ExtendedStudioData,
    pub pose_parameters: Vec<StudioPoseParam>,
    pub can_preserve_extended_data: bool,
}

impl Default for EditableStudioModel {
    fn default() -> Self {
        Self {
            eye_position: Vec3::ZERO,
            bounding_min: Vec3::ZERO,
            bounding_max: Vec3::ZERO,
            clipping_min: Vec3::ZERO,
            clipping_max: Vec3::ZERO,
            flags: 0,
            bones: Vec::new(),
            bone_controllers: Vec::new(),
            hitboxes: Vec::new(),
            sequence_groups: Vec::new(),
            sequences: Vec::new(),
            attachments: Vec::new(),
            bodyparts: Vec::new(),
            textures: Vec::new(),
            skin_families: Vec::new(),
            transitions: Vec::new(),
            texture_handles: Vec::new(),
            top_color: 0,
            bottom_color: 0,
            has_external_texture_file: false,
            model_type: StudioModelType::HalfLife,
            extended_data: ExtendedStudioData::default(),
            pose_parameters: Vec::new(),
            can_preserve_extended_data: true,
        }
    }
}

impl EditableStudioModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bone_id(&self, index: usize) -> Option<BoneId> {
        (index < self.bones.len()).then_some(BoneId(index))
    }

    pub fn controller_id(&self, index: usize) -> Option<BoneControllerId> {
        (index < self.bone_controllers.len()).then_some(BoneControllerId(index))
    }

    pub fn texture_id(&self, index: usize) -> Option<TextureId> {
        (index < self.textures.len()).then_some(TextureId(index))
    }

    pub fn sequence_id(&self, index: usize) -> Option<SequenceId> {
        (index < self.sequences.len()).then_some(SequenceId(index))
    }

    pub fn hitbox_id(&self, index: usize) -> Option<HitboxId> {
        (index < self.hitboxes.len()).then_some(HitboxId(index))
    }

    pub fn attachment_id(&self, index: usize) -> Option<AttachmentId> {
        (index < self.attachments.len()).then_some(AttachmentId(index))
    }
}
