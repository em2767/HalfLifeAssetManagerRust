//! Xash3D / Sven Co-op extensions and preserved extended data (mirrors `StudioModelExtensions.hpp`).

use crate::error::Result;
use crate::io::{ByteCursor, ByteWriter};

pub const STUDIO_PROC_AXIS_INTERP: i32 = 1;
pub const STUDIO_PROC_QUAT_INTERP: i32 = 2;
pub const STUDIO_PROC_AIM_AT_BONE: i32 = 3;
pub const STUDIO_PROC_AIM_AT_ATTACHMENT: i32 = 4;
pub const STUDIO_PROC_JIGGLE: i32 = 5;

pub const STUDIO_BONE_ALWAYS_PROCEDURAL: u32 = 0x0001;
pub const STUDIO_BONE_JIGGLE_PROCEDURAL: u32 = 0x0008;

pub const JIGGLE_IS_FLEXIBLE: i32 = 0x01;
pub const JIGGLE_IS_RIGID: i32 = 0x02;
pub const JIGGLE_HAS_YAW_CONSTRAINT: i32 = 0x04;
pub const JIGGLE_HAS_PITCH_CONSTRAINT: i32 = 0x08;
pub const JIGGLE_HAS_ANGLE_CONSTRAINT: i32 = 0x10;
pub const JIGGLE_HAS_LENGTH_CONSTRAINT: i32 = 0x20;
pub const JIGGLE_HAS_BASE_SPRING: i32 = 0x40;
pub const JIGGLE_IS_BOING: i32 = 0x80;

pub const STUDIO_IK_SELF: i32 = 1;
pub const STUDIO_IK_WORLD: i32 = 2;
pub const STUDIO_IK_GROUND: i32 = 3;
pub const STUDIO_IK_RELEASE: i32 = 4;
pub const STUDIO_IK_ATTACHMENT: i32 = 5;
pub const STUDIO_IK_UNLATCH: i32 = 6;

pub const STUDIO_SEQUENCE_BLEND_POSE: i32 = 0x0040;
pub const STUDIO_SEQUENCE_CYCLE_POSE: i32 = 0x0080;
pub const STUDIO_SEQUENCE_REALTIME: i32 = 0x0100;

pub const STUDIO_MAX_POSE_PARAMETERS: usize = 24;

pub const HEADER2_SIZE: usize = 64;
pub const POSE_PARAM_DESC_SIZE: usize = 48;
pub const IK_LOCK_SIZE: usize = 32;
pub const IK_LINK_SIZE: usize = 28;
pub const IK_CHAIN_SIZE: usize = 44;
pub const HITBOX_SET_SIZE: usize = 40;
pub const BONE_INFO_SIZE: usize = 128;
pub const BONE_WEIGHT_SIZE: usize = 8;
pub const EXTENDED_SEQ_DESC_SIZE: usize = 176;
pub const ANIM_DESC_SIZE: usize = 92;
pub const MOVEMENT_SIZE: usize = 44;
pub const AUTO_LAYER_SIZE: usize = 24;
pub const IK_RULE_SIZE: usize = 116;
pub const QUAT_INTERP_BONE_SIZE: usize = 12;
pub const QUAT_INTERP_INFO_SIZE: usize = 48;
pub const AXIS_INTERP_BONE_SIZE: usize = 176;
pub const AIM_AT_BONE_SIZE: usize = 44;
pub const JIGGLE_BONE_SIZE: usize = 140;

/// `StudioHeader2` (64 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StudioHeader2 {
    pub numposeparameters: i32,
    pub poseparamindex: i32,
    pub numikautoplaylocks: i32,
    pub ikautoplaylockindex: i32,
    pub numikchains: i32,
    pub ikchainindex: i32,
    pub keyvalueindex: i32,
    pub keyvaluesize: i32,
    pub numhitboxsets: i32,
    pub hitboxsetindex: i32,
    pub unused: [i32; 6],
}

impl StudioHeader2 {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let numposeparameters = cursor.read_i32()?;
        let poseparamindex = cursor.read_i32()?;
        let numikautoplaylocks = cursor.read_i32()?;
        let ikautoplaylockindex = cursor.read_i32()?;
        let numikchains = cursor.read_i32()?;
        let ikchainindex = cursor.read_i32()?;
        let keyvalueindex = cursor.read_i32()?;
        let keyvaluesize = cursor.read_i32()?;
        let numhitboxsets = cursor.read_i32()?;
        let hitboxsetindex = cursor.read_i32()?;
        let mut unused = [0i32; 6];
        for slot in &mut unused {
            *slot = cursor.read_i32()?;
        }
        Ok(Self {
            numposeparameters,
            poseparamindex,
            numikautoplaylocks,
            ikautoplaylockindex,
            numikchains,
            ikchainindex,
            keyvalueindex,
            keyvaluesize,
            numhitboxsets,
            hitboxsetindex,
            unused,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_i32(self.numposeparameters);
        writer.write_i32(self.poseparamindex);
        writer.write_i32(self.numikautoplaylocks);
        writer.write_i32(self.ikautoplaylockindex);
        writer.write_i32(self.numikchains);
        writer.write_i32(self.ikchainindex);
        writer.write_i32(self.keyvalueindex);
        writer.write_i32(self.keyvaluesize);
        writer.write_i32(self.numhitboxsets);
        writer.write_i32(self.hitboxsetindex);
        for value in self.unused {
            writer.write_i32(value);
        }
    }
}

/// `StudioPoseParamDesc` (48 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioPoseParamDesc {
    pub name: String,
    pub flags: i32,
    pub start: f32,
    pub end: f32,
    pub loop_: f32,
}

impl StudioPoseParamDesc {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(32)?,
            flags: cursor.read_i32()?,
            start: cursor.read_f32()?,
            end: cursor.read_f32()?,
            loop_: cursor.read_f32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, 32);
        writer.write_i32(self.flags);
        writer.write_f32(self.start);
        writer.write_f32(self.end);
        writer.write_f32(self.loop_);
    }
}

/// `StudioIKChain` (44 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioIkChain {
    pub name: String,
    pub link_type: i32,
    pub num_links: i32,
    pub link_index: i32,
}

impl StudioIkChain {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(32)?,
            link_type: cursor.read_i32()?,
            num_links: cursor.read_i32()?,
            link_index: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, 32);
        writer.write_i32(self.link_type);
        writer.write_i32(self.num_links);
        writer.write_i32(self.link_index);
    }
}

/// `StudioHitboxSet` (40 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioHitboxSet {
    pub name: String,
    pub num_hitboxes: i32,
    pub hitbox_index: i32,
}

impl StudioHitboxSet {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(32)?,
            num_hitboxes: cursor.read_i32()?,
            hitbox_index: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, 32);
        writer.write_i32(self.num_hitboxes);
        writer.write_i32(self.hitbox_index);
    }
}

/// `StudioAnimDesc` (92 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioAnimDesc {
    pub label: String,
    pub fps: f32,
    pub flags: i32,
    pub num_frames: i32,
    pub num_movements: i32,
    pub movement_index: i32,
    pub num_ik_rules: i32,
    pub ik_rule_index: i32,
    pub unused: [i32; 8],
}

impl StudioAnimDesc {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let label = cursor.read_cstr_fixed(32)?;
        let fps = cursor.read_f32()?;
        let flags = cursor.read_i32()?;
        let num_frames = cursor.read_i32()?;
        let num_movements = cursor.read_i32()?;
        let movement_index = cursor.read_i32()?;
        let num_ik_rules = cursor.read_i32()?;
        let ik_rule_index = cursor.read_i32()?;
        let mut unused = [0i32; 8];
        for slot in &mut unused {
            *slot = cursor.read_i32()?;
        }
        Ok(Self {
            label,
            fps,
            flags,
            num_frames,
            num_movements,
            movement_index,
            num_ik_rules,
            ik_rule_index,
            unused,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.label, 32);
        writer.write_f32(self.fps);
        writer.write_i32(self.flags);
        writer.write_i32(self.num_frames);
        writer.write_i32(self.num_movements);
        writer.write_i32(self.movement_index);
        writer.write_i32(self.num_ik_rules);
        writer.write_i32(self.ik_rule_index);
        for value in self.unused {
            writer.write_i32(value);
        }
    }
}

/// One animation description of an extended (Xash) sequence, with raw movement/rule/error blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SequenceAnimDescription {
    pub desc: StudioAnimDesc,
    /// Raw `StudioMovement` array (`num_movements * 44` bytes).
    pub movements: Vec<u8>,
    /// Raw `StudioIKRule` array (`num_ik_rules * 116` bytes).
    pub ik_rules: Vec<u8>,
    /// Raw compressed IK error blocks, indexed like the IK rule array.
    pub ik_errors: Vec<Vec<u8>>,
}

/// Per-sequence extended data (only used by the `Xash` Source-like layout).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SequenceData {
    pub group_size: [u8; 2],
    pub cycle_pose_index: u8,
    pub fade_in_time: u8,
    pub fade_out_time: u8,
    /// Per-bone animation weights (`numbones` floats).
    pub weight_list: Vec<u8>,
    /// NUL-terminated local key-value string.
    pub key_values: Vec<u8>,
    pub auto_layers: Vec<u8>,
    pub ik_locks: Vec<u8>,
    pub anim_descriptions: Vec<SequenceAnimDescription>,
}

/// Xash3D-specific data preserved across save operations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtendedStudioData {
    pub has_header2: bool,
    pub header2: StudioHeader2,
    pub pose_params: Vec<u8>,
    pub ik_autoplay_locks: Vec<u8>,
    pub ik_chains: Vec<StudioIkChain>,
    pub ik_chain_links: Vec<Vec<u8>>,
    pub key_values: Vec<u8>,
    pub hitbox_sets: Vec<StudioHitboxSet>,
    pub hitbox_set_hitboxes: Vec<Vec<u8>>,
    /// Raw 128-byte `StudioBoneInfo` records.
    pub bone_info: Vec<[u8; BONE_INFO_SIZE]>,
    /// Raw procedure rule blocks indexed like `bone_info`.
    pub bone_proc_rules: Vec<Vec<u8>>,
    pub sequences: Vec<SequenceData>,
}

/// `StudioExtendedSequenceDesc` (176 bytes, Source-like Xash sequence description).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtendedSequenceDesc {
    pub label: String,
    pub fps: f32,
    pub flags: i32,
    pub activity: i32,
    pub actweight: i32,
    pub numevents: i32,
    pub eventindex: i32,
    pub numframes: i32,
    pub weightlistindex: i32,
    pub iklockindex: i32,
    pub motiontype: i32,
    pub motionbone: i32,
    pub linearmovement: [f32; 3],
    pub autolayerindex: i32,
    pub keyvalueindex: i32,
    pub bbmin: [f32; 3],
    pub bbmax: [f32; 3],
    pub numblends: i32,
    pub animindex: i32,
    pub blendtype: [i32; 2],
    pub blendstart: [f32; 2],
    pub blendend: [f32; 2],
    pub groupsize: [u8; 2],
    pub numautolayers: u8,
    pub numiklocks: u8,
    pub seqgroup: i32,
    pub entrynode: i32,
    pub exitnode: i32,
    pub nodeflags: u8,
    pub cycleposeindex: u8,
    pub fadeintime: u8,
    pub fadeouttime: u8,
    pub animdescindex: i32,
}

impl ExtendedSequenceDesc {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let label = cursor.read_cstr_fixed(32)?;
        let fps = cursor.read_f32()?;
        let flags = cursor.read_i32()?;
        let activity = cursor.read_i32()?;
        let actweight = cursor.read_i32()?;
        let numevents = cursor.read_i32()?;
        let eventindex = cursor.read_i32()?;
        let numframes = cursor.read_i32()?;
        let weightlistindex = cursor.read_i32()?;
        let iklockindex = cursor.read_i32()?;
        let motiontype = cursor.read_i32()?;
        let motionbone = cursor.read_i32()?;
        let linearmovement = [cursor.read_f32()?, cursor.read_f32()?, cursor.read_f32()?];
        let autolayerindex = cursor.read_i32()?;
        let keyvalueindex = cursor.read_i32()?;
        let bbmin = [cursor.read_f32()?, cursor.read_f32()?, cursor.read_f32()?];
        let bbmax = [cursor.read_f32()?, cursor.read_f32()?, cursor.read_f32()?];
        let numblends = cursor.read_i32()?;
        let animindex = cursor.read_i32()?;
        let blendtype = [cursor.read_i32()?, cursor.read_i32()?];
        let blendstart = [cursor.read_f32()?, cursor.read_f32()?];
        let blendend = [cursor.read_f32()?, cursor.read_f32()?];
        let groupsize = [cursor.read_u8()?, cursor.read_u8()?];
        let numautolayers = cursor.read_u8()?;
        let numiklocks = cursor.read_u8()?;
        let seqgroup = cursor.read_i32()?;
        let entrynode = cursor.read_i32()?;
        let exitnode = cursor.read_i32()?;
        let nodeflags = cursor.read_u8()?;
        let cycleposeindex = cursor.read_u8()?;
        let fadeintime = cursor.read_u8()?;
        let fadeouttime = cursor.read_u8()?;
        let animdescindex = cursor.read_i32()?;
        Ok(Self {
            label,
            fps,
            flags,
            activity,
            actweight,
            numevents,
            eventindex,
            numframes,
            weightlistindex,
            iklockindex,
            motiontype,
            motionbone,
            linearmovement,
            autolayerindex,
            keyvalueindex,
            bbmin,
            bbmax,
            numblends,
            animindex,
            blendtype,
            blendstart,
            blendend,
            groupsize,
            numautolayers,
            numiklocks,
            seqgroup,
            entrynode,
            exitnode,
            nodeflags,
            cycleposeindex,
            fadeintime,
            fadeouttime,
            animdescindex,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.label, 32);
        writer.write_f32(self.fps);
        writer.write_i32(self.flags);
        writer.write_i32(self.activity);
        writer.write_i32(self.actweight);
        writer.write_i32(self.numevents);
        writer.write_i32(self.eventindex);
        writer.write_i32(self.numframes);
        writer.write_i32(self.weightlistindex);
        writer.write_i32(self.iklockindex);
        writer.write_i32(self.motiontype);
        writer.write_i32(self.motionbone);
        for v in self.linearmovement {
            writer.write_f32(v);
        }
        writer.write_i32(self.autolayerindex);
        writer.write_i32(self.keyvalueindex);
        for v in self.bbmin {
            writer.write_f32(v);
        }
        for v in self.bbmax {
            writer.write_f32(v);
        }
        writer.write_i32(self.numblends);
        writer.write_i32(self.animindex);
        for v in self.blendtype {
            writer.write_i32(v);
        }
        for v in self.blendstart {
            writer.write_f32(v);
        }
        for v in self.blendend {
            writer.write_f32(v);
        }
        writer.write_bytes(&self.groupsize);
        writer.write_u8(self.numautolayers);
        writer.write_u8(self.numiklocks);
        writer.write_i32(self.seqgroup);
        writer.write_i32(self.entrynode);
        writer.write_i32(self.exitnode);
        writer.write_u8(self.nodeflags);
        writer.write_u8(self.cycleposeindex);
        writer.write_u8(self.fadeintime);
        writer.write_u8(self.fadeouttime);
        writer.write_i32(self.animdescindex);
    }
}

/// `StudioBoneWeight` (8 bytes): 4 weights and 4 signed bone indices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StudioBoneWeight {
    pub weight: [u8; 4],
    pub bone: [i8; 4],
}

impl StudioBoneWeight {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let weight = cursor.read_array::<4>()?;
        let raw_bone = cursor.read_array::<4>()?;
        let mut bone = [0i8; 4];
        for (dst, src) in bone.iter_mut().zip(raw_bone) {
            *dst = src as i8;
        }
        Ok(Self { weight, bone })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_bytes(&self.weight);
        for b in self.bone {
            writer.write_u8(b as u8);
        }
    }

    pub fn read_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 8 {
            return None;
        }
        let mut weight = [0u8; 4];
        let mut bone = [0i8; 4];
        weight.copy_from_slice(&bytes[..4]);
        for (dst, src) in bone.iter_mut().zip(&bytes[4..8]) {
            *dst = *src as i8;
        }
        Some(Self { weight, bone })
    }
}

/// `StudioPoseParam` (editable pose parameter).
#[derive(Clone, Debug, PartialEq)]
pub struct StudioPoseParam {
    pub name: String,
    pub flags: i32,
    pub start: f32,
    pub end: f32,
    pub loop_: f32,
    pub value: f32,
}

impl Default for StudioPoseParam {
    fn default() -> Self {
        Self {
            name: String::new(),
            flags: 0,
            start: 0.0,
            end: 1.0,
            loop_: 0.0,
            value: 0.5,
        }
    }
}
