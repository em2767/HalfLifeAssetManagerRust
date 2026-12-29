//! MDL v10 on-disk structs with explicit little-endian read/write (layouts match the legacy C++ implementation).

use crate::error::Result;
use crate::flags::*;
use crate::io::{ByteCursor, ByteWriter};

pub const HEADER_SIZE: usize = 244;
pub const SEQ_HEADER_SIZE: usize = 76;
pub const BONE_SIZE: usize = 112;
pub const BONE_CONTROLLER_SIZE: usize = 24;
pub const HITBOX_SIZE: usize = 32;
pub const SEQ_GROUP_SIZE: usize = 104;
pub const SEQ_DESC_SIZE: usize = 176;
pub const EVENT_SIZE: usize = 76;
pub const PIVOT_SIZE: usize = 20;
pub const ATTACHMENT_SIZE: usize = 88;
pub const ANIM_SIZE: usize = 12;
pub const BODYPART_SIZE: usize = 76;
pub const TEXTURE_SIZE: usize = 80;
pub const MODEL_SIZE: usize = 112;
pub const MESH_SIZE: usize = 20;

pub type Vec3f = [f32; 3];

pub fn read_vec3(cursor: &mut ByteCursor<'_>) -> Result<Vec3f> {
    Ok([cursor.read_f32()?, cursor.read_f32()?, cursor.read_f32()?])
}

pub fn write_vec3(writer: &mut ByteWriter, value: &Vec3f) {
    writer.write_f32(value[0]);
    writer.write_f32(value[1]);
    writer.write_f32(value[2]);
}

fn read_i32_array<const N: usize>(cursor: &mut ByteCursor<'_>) -> Result<[i32; N]> {
    let mut out = [0i32; N];
    for slot in &mut out {
        *slot = cursor.read_i32()?;
    }
    Ok(out)
}

fn read_f32_array<const N: usize>(cursor: &mut ByteCursor<'_>) -> Result<[f32; N]> {
    let mut out = [0f32; N];
    for slot in &mut out {
        *slot = cursor.read_f32()?;
    }
    Ok(out)
}

fn read_u16_array<const N: usize>(cursor: &mut ByteCursor<'_>) -> Result<[u16; N]> {
    let mut out = [0u16; N];
    for slot in &mut out {
        *slot = cursor.read_u16()?;
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rgb24 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba32 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// 256-entry RGB palette (768 bytes), mirrors `graphics::RGBPalette`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbPalette {
    pub entries: [Rgb24; 256],
}

impl Default for RgbPalette {
    fn default() -> Self {
        Self {
            entries: [Rgb24::default(); 256],
        }
    }
}

impl RgbPalette {
    pub fn from_bytes(bytes: &[u8; 768]) -> Self {
        let mut entries = [Rgb24::default(); 256];
        for (i, entry) in entries.iter_mut().enumerate() {
            entry.r = bytes[i * 3];
            entry.g = bytes[i * 3 + 1];
            entry.b = bytes[i * 3 + 2];
        }
        Self { entries }
    }

    pub fn to_bytes(&self) -> [u8; 768] {
        let mut bytes = [0u8; 768];
        for (i, entry) in self.entries.iter().enumerate() {
            bytes[i * 3] = entry.r;
            bytes[i * 3 + 1] = entry.g;
            bytes[i * 3 + 2] = entry.b;
        }
        bytes
    }

    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let mut bytes = [0u8; 768];
        bytes.copy_from_slice(cursor.read_bytes(768)?);
        Ok(Self::from_bytes(&bytes))
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_bytes(&self.to_bytes());
    }
}

/// `studiohdr_t` (244 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioHeader {
    pub id: [u8; 4],
    pub version: i32,
    pub name: String,
    pub length: i32,
    pub eyeposition: Vec3f,
    pub min: Vec3f,
    pub max: Vec3f,
    pub bbmin: Vec3f,
    pub bbmax: Vec3f,
    pub flags: i32,
    pub numbones: i32,
    pub boneindex: i32,
    pub numbonecontrollers: i32,
    pub bonecontrollerindex: i32,
    pub numhitboxes: i32,
    pub hitboxindex: i32,
    pub numseq: i32,
    pub seqindex: i32,
    pub numseqgroups: i32,
    pub seqgroupindex: i32,
    pub numtextures: i32,
    pub textureindex: i32,
    pub texturedataindex: i32,
    pub numskinref: i32,
    pub numskinfamilies: i32,
    pub skinindex: i32,
    pub numbodyparts: i32,
    pub bodypartindex: i32,
    pub numattachments: i32,
    pub attachmentindex: i32,
    pub soundtable: i32,
    pub soundindex: i32,
    pub soundgroups: i32,
    pub soundgroupindex: i32,
    pub numtransitions: i32,
    pub transitionindex: i32,
}

impl StudioHeader {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let start = cursor.pos();
        let id = cursor.read_array::<4>()?;
        let version = cursor.read_i32()?;
        let name = cursor.read_cstr_fixed(64)?;
        let length = cursor.read_i32()?;
        let eyeposition = read_vec3(cursor)?;
        let min = read_vec3(cursor)?;
        let max = read_vec3(cursor)?;
        let bbmin = read_vec3(cursor)?;
        let bbmax = read_vec3(cursor)?;
        let flags = cursor.read_i32()?;
        let numbones = cursor.read_i32()?;
        let boneindex = cursor.read_i32()?;
        let numbonecontrollers = cursor.read_i32()?;
        let bonecontrollerindex = cursor.read_i32()?;
        let numhitboxes = cursor.read_i32()?;
        let hitboxindex = cursor.read_i32()?;
        let numseq = cursor.read_i32()?;
        let seqindex = cursor.read_i32()?;
        let numseqgroups = cursor.read_i32()?;
        let seqgroupindex = cursor.read_i32()?;
        let numtextures = cursor.read_i32()?;
        let textureindex = cursor.read_i32()?;
        let texturedataindex = cursor.read_i32()?;
        let numskinref = cursor.read_i32()?;
        let numskinfamilies = cursor.read_i32()?;
        let skinindex = cursor.read_i32()?;
        let numbodyparts = cursor.read_i32()?;
        let bodypartindex = cursor.read_i32()?;
        let numattachments = cursor.read_i32()?;
        let attachmentindex = cursor.read_i32()?;
        let soundtable = cursor.read_i32()?;
        let soundindex = cursor.read_i32()?;
        let soundgroups = cursor.read_i32()?;
        let soundgroupindex = cursor.read_i32()?;
        let numtransitions = cursor.read_i32()?;
        let transitionindex = cursor.read_i32()?;
        debug_assert_eq!(cursor.pos() - start, HEADER_SIZE);
        Ok(Self {
            id,
            version,
            name,
            length,
            eyeposition,
            min,
            max,
            bbmin,
            bbmax,
            flags,
            numbones,
            boneindex,
            numbonecontrollers,
            bonecontrollerindex,
            numhitboxes,
            hitboxindex,
            numseq,
            seqindex,
            numseqgroups,
            seqgroupindex,
            numtextures,
            textureindex,
            texturedataindex,
            numskinref,
            numskinfamilies,
            skinindex,
            numbodyparts,
            bodypartindex,
            numattachments,
            attachmentindex,
            soundtable,
            soundindex,
            soundgroups,
            soundgroupindex,
            numtransitions,
            transitionindex,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_bytes(&self.id);
        writer.write_i32(self.version);
        writer.write_cstr_fixed(&self.name, 64);
        writer.write_i32(self.length);
        write_vec3(writer, &self.eyeposition);
        write_vec3(writer, &self.min);
        write_vec3(writer, &self.max);
        write_vec3(writer, &self.bbmin);
        write_vec3(writer, &self.bbmax);
        writer.write_i32(self.flags);
        writer.write_i32(self.numbones);
        writer.write_i32(self.boneindex);
        writer.write_i32(self.numbonecontrollers);
        writer.write_i32(self.bonecontrollerindex);
        writer.write_i32(self.numhitboxes);
        writer.write_i32(self.hitboxindex);
        writer.write_i32(self.numseq);
        writer.write_i32(self.seqindex);
        writer.write_i32(self.numseqgroups);
        writer.write_i32(self.seqgroupindex);
        writer.write_i32(self.numtextures);
        writer.write_i32(self.textureindex);
        writer.write_i32(self.texturedataindex);
        writer.write_i32(self.numskinref);
        writer.write_i32(self.numskinfamilies);
        writer.write_i32(self.skinindex);
        writer.write_i32(self.numbodyparts);
        writer.write_i32(self.bodypartindex);
        writer.write_i32(self.numattachments);
        writer.write_i32(self.attachmentindex);
        writer.write_i32(self.soundtable);
        writer.write_i32(self.soundindex);
        writer.write_i32(self.soundgroups);
        writer.write_i32(self.soundgroupindex);
        writer.write_i32(self.numtransitions);
        writer.write_i32(self.transitionindex);
    }
}

/// `studioseqhdr_t` (76 bytes) for `IDSQ` sequence group files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioSeqHeader {
    pub id: [u8; 4],
    pub version: i32,
    pub name: String,
    pub length: i32,
}

impl StudioSeqHeader {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let id = cursor.read_array::<4>()?;
        let version = cursor.read_i32()?;
        let name = cursor.read_cstr_fixed(64)?;
        let length = cursor.read_i32()?;
        Ok(Self {
            id,
            version,
            name,
            length,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_bytes(&self.id);
        writer.write_i32(self.version);
        writer.write_cstr_fixed(&self.name, 64);
        writer.write_i32(self.length);
    }
}

/// `mstudiobone_t` (112 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioBone {
    pub name: String,
    pub parent: i32,
    pub flags: i32,
    pub bonecontroller: [i32; STUDIO_NUM_COORDINATE_AXES],
    pub value: [f32; STUDIO_NUM_COORDINATE_AXES],
    pub scale: [f32; STUDIO_NUM_COORDINATE_AXES],
}

impl MStudioBone {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(MAX_BONE_NAME_BYTES)?,
            parent: cursor.read_i32()?,
            flags: cursor.read_i32()?,
            bonecontroller: read_i32_array::<6>(cursor)?,
            value: read_f32_array::<6>(cursor)?,
            scale: read_f32_array::<6>(cursor)?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, MAX_BONE_NAME_BYTES);
        writer.write_i32(self.parent);
        writer.write_i32(self.flags);
        for v in self.bonecontroller {
            writer.write_i32(v);
        }
        for v in self.value {
            writer.write_f32(v);
        }
        for v in self.scale {
            writer.write_f32(v);
        }
    }
}

/// `mstudiobonecontroller_t` (24 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MStudioBoneController {
    pub bone: i32,
    pub type_: i32,
    pub start: f32,
    pub end: f32,
    pub rest: i32,
    pub index: i32,
}

impl MStudioBoneController {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            bone: cursor.read_i32()?,
            type_: cursor.read_i32()?,
            start: cursor.read_f32()?,
            end: cursor.read_f32()?,
            rest: cursor.read_i32()?,
            index: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_i32(self.bone);
        writer.write_i32(self.type_);
        writer.write_f32(self.start);
        writer.write_f32(self.end);
        writer.write_i32(self.rest);
        writer.write_i32(self.index);
    }
}

/// `mstudiobbox_t` (32 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MStudioBbox {
    pub bone: i32,
    pub group: i32,
    pub bbmin: Vec3f,
    pub bbmax: Vec3f,
}

impl MStudioBbox {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            bone: cursor.read_i32()?,
            group: cursor.read_i32()?,
            bbmin: read_vec3(cursor)?,
            bbmax: read_vec3(cursor)?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_i32(self.bone);
        writer.write_i32(self.group);
        write_vec3(writer, &self.bbmin);
        write_vec3(writer, &self.bbmax);
    }
}

/// `mstudioseqgroup_t` (104 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioSeqGroup {
    pub label: String,
    pub name: String,
    pub unused1: i32,
    pub unused2: i32,
}

impl MStudioSeqGroup {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            label: cursor.read_cstr_fixed(32)?,
            name: cursor.read_cstr_fixed(64)?,
            unused1: cursor.read_i32()?,
            unused2: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.label, 32);
        writer.write_cstr_fixed(&self.name, 64);
        writer.write_i32(self.unused1);
        writer.write_i32(self.unused2);
    }
}

/// `mstudioseqdesc_t` (176 bytes, classic GoldSrc layout).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioSeqDesc {
    pub label: String,
    pub fps: f32,
    pub flags: i32,
    pub activity: i32,
    pub actweight: i32,
    pub numevents: i32,
    pub eventindex: i32,
    pub numframes: i32,
    pub numpivots: i32,
    pub pivotindex: i32,
    pub motiontype: i32,
    pub motionbone: i32,
    pub linearmovement: Vec3f,
    pub automoveposindex: i32,
    pub automoveangleindex: i32,
    pub bbmin: Vec3f,
    pub bbmax: Vec3f,
    pub numblends: i32,
    pub animindex: i32,
    pub blendtype: [i32; SEQUENCE_BLEND_COUNT],
    pub blendstart: [f32; SEQUENCE_BLEND_COUNT],
    pub blendend: [f32; SEQUENCE_BLEND_COUNT],
    pub blendparent: i32,
    pub seqgroup: i32,
    pub entrynode: i32,
    pub exitnode: i32,
    pub nodeflags: i32,
    pub nextseq: i32,
}

impl MStudioSeqDesc {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            label: cursor.read_cstr_fixed(32)?,
            fps: cursor.read_f32()?,
            flags: cursor.read_i32()?,
            activity: cursor.read_i32()?,
            actweight: cursor.read_i32()?,
            numevents: cursor.read_i32()?,
            eventindex: cursor.read_i32()?,
            numframes: cursor.read_i32()?,
            numpivots: cursor.read_i32()?,
            pivotindex: cursor.read_i32()?,
            motiontype: cursor.read_i32()?,
            motionbone: cursor.read_i32()?,
            linearmovement: read_vec3(cursor)?,
            automoveposindex: cursor.read_i32()?,
            automoveangleindex: cursor.read_i32()?,
            bbmin: read_vec3(cursor)?,
            bbmax: read_vec3(cursor)?,
            numblends: cursor.read_i32()?,
            animindex: cursor.read_i32()?,
            blendtype: read_i32_array::<2>(cursor)?,
            blendstart: read_f32_array::<2>(cursor)?,
            blendend: read_f32_array::<2>(cursor)?,
            blendparent: cursor.read_i32()?,
            seqgroup: cursor.read_i32()?,
            entrynode: cursor.read_i32()?,
            exitnode: cursor.read_i32()?,
            nodeflags: cursor.read_i32()?,
            nextseq: cursor.read_i32()?,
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
        writer.write_i32(self.numpivots);
        writer.write_i32(self.pivotindex);
        writer.write_i32(self.motiontype);
        writer.write_i32(self.motionbone);
        write_vec3(writer, &self.linearmovement);
        writer.write_i32(self.automoveposindex);
        writer.write_i32(self.automoveangleindex);
        write_vec3(writer, &self.bbmin);
        write_vec3(writer, &self.bbmax);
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
        writer.write_i32(self.blendparent);
        writer.write_i32(self.seqgroup);
        writer.write_i32(self.entrynode);
        writer.write_i32(self.exitnode);
        writer.write_i32(self.nodeflags);
        writer.write_i32(self.nextseq);
    }
}

/// `mstudioevent_t` (76 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioEvent {
    pub frame: i32,
    pub event: i32,
    pub type_: i32,
    pub options: String,
}

impl MStudioEvent {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            frame: cursor.read_i32()?,
            event: cursor.read_i32()?,
            type_: cursor.read_i32()?,
            options: cursor.read_cstr_fixed(STUDIO_MAX_EVENT_OPTIONS_LENGTH)?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_i32(self.frame);
        writer.write_i32(self.event);
        writer.write_i32(self.type_);
        writer.write_cstr_fixed(&self.options, STUDIO_MAX_EVENT_OPTIONS_LENGTH);
    }
}

/// `mstudiopivot_t` (20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MStudioPivot {
    pub org: Vec3f,
    pub start: i32,
    pub end: i32,
}

impl MStudioPivot {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            org: read_vec3(cursor)?,
            start: cursor.read_i32()?,
            end: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        write_vec3(writer, &self.org);
        writer.write_i32(self.start);
        writer.write_i32(self.end);
    }
}

/// `mstudioattachment_t` (88 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioAttachment {
    pub name: String,
    pub type_: i32,
    pub bone: i32,
    pub org: Vec3f,
    pub vectors: [Vec3f; STUDIO_ATTACH_NUM_VECTORS],
}

impl MStudioAttachment {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        let name = cursor.read_cstr_fixed(MAX_ATTACHMENT_NAME_BYTES)?;
        let type_ = cursor.read_i32()?;
        let bone = cursor.read_i32()?;
        let org = read_vec3(cursor)?;
        let vectors = [read_vec3(cursor)?, read_vec3(cursor)?, read_vec3(cursor)?];
        Ok(Self {
            name,
            type_,
            bone,
            org,
            vectors,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, MAX_ATTACHMENT_NAME_BYTES);
        writer.write_i32(self.type_);
        writer.write_i32(self.bone);
        write_vec3(writer, &self.org);
        for vector in &self.vectors {
            write_vec3(writer, vector);
        }
    }
}

/// `mstudioanim_t` (12 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MStudioAnim {
    pub offset: [u16; STUDIO_NUM_COORDINATE_AXES],
}

impl MStudioAnim {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            offset: read_u16_array::<6>(cursor)?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        for offset in self.offset {
            writer.write_u16(offset);
        }
    }
}

/// `mstudioanimvalue_t` union (2 bytes): low byte = valid, high byte = total, or a little-endian i16.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MStudioAnimValue(pub [u8; 2]);

impl MStudioAnimValue {
    pub const fn from_parts(valid: u8, total: u8) -> Self {
        Self([valid, total])
    }

    #[inline]
    pub const fn valid(self) -> u8 {
        self.0[0]
    }

    #[inline]
    pub const fn total(self) -> u8 {
        self.0[1]
    }

    #[inline]
    pub const fn value(self) -> i16 {
        i16::from_le_bytes(self.0)
    }

    #[inline]
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self(cursor.read_array::<2>()?))
    }

    #[inline]
    pub fn write(self, writer: &mut ByteWriter) {
        writer.write_bytes(&self.0);
    }
}

/// `mstudiobodyparts_t` (76 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioBodypart {
    pub name: String,
    pub nummodels: i32,
    pub base: i32,
    pub modelindex: i32,
}

impl MStudioBodypart {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(64)?,
            nummodels: cursor.read_i32()?,
            base: cursor.read_i32()?,
            modelindex: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, 64);
        writer.write_i32(self.nummodels);
        writer.write_i32(self.base);
        writer.write_i32(self.modelindex);
    }
}

/// `mstudiotexture_t` (80 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioTexture {
    pub name: String,
    pub flags: i32,
    pub width: i32,
    pub height: i32,
    pub index: i32,
}

impl MStudioTexture {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(MAX_TEXTURE_NAME_BYTES)?,
            flags: cursor.read_i32()?,
            width: cursor.read_i32()?,
            height: cursor.read_i32()?,
            index: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, MAX_TEXTURE_NAME_BYTES);
        writer.write_i32(self.flags);
        writer.write_i32(self.width);
        writer.write_i32(self.height);
        writer.write_i32(self.index);
    }
}

/// `mstudiomodel_t` (112 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MStudioModel {
    pub name: String,
    pub type_: i32,
    pub boundingradius: f32,
    pub nummesh: i32,
    pub meshindex: i32,
    pub numverts: i32,
    pub vertinfoindex: i32,
    pub vertindex: i32,
    pub numnorms: i32,
    pub norminfoindex: i32,
    pub normindex: i32,
    pub numgroups: i32,
    pub groupindex: i32,
}

impl MStudioModel {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            name: cursor.read_cstr_fixed(MAX_MODEL_NAME_BYTES)?,
            type_: cursor.read_i32()?,
            boundingradius: cursor.read_f32()?,
            nummesh: cursor.read_i32()?,
            meshindex: cursor.read_i32()?,
            numverts: cursor.read_i32()?,
            vertinfoindex: cursor.read_i32()?,
            vertindex: cursor.read_i32()?,
            numnorms: cursor.read_i32()?,
            norminfoindex: cursor.read_i32()?,
            normindex: cursor.read_i32()?,
            numgroups: cursor.read_i32()?,
            groupindex: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_cstr_fixed(&self.name, MAX_MODEL_NAME_BYTES);
        writer.write_i32(self.type_);
        writer.write_f32(self.boundingradius);
        writer.write_i32(self.nummesh);
        writer.write_i32(self.meshindex);
        writer.write_i32(self.numverts);
        writer.write_i32(self.vertinfoindex);
        writer.write_i32(self.vertindex);
        writer.write_i32(self.numnorms);
        writer.write_i32(self.norminfoindex);
        writer.write_i32(self.normindex);
        writer.write_i32(self.numgroups);
        writer.write_i32(self.groupindex);
    }
}

/// `mstudiomesh_t` (20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MStudioMesh {
    pub numtris: i32,
    pub triindex: i32,
    pub skinref: i32,
    pub numnorms: i32,
    pub normindex: i32,
}

impl MStudioMesh {
    pub fn read(cursor: &mut ByteCursor<'_>) -> Result<Self> {
        Ok(Self {
            numtris: cursor.read_i32()?,
            triindex: cursor.read_i32()?,
            skinref: cursor.read_i32()?,
            numnorms: cursor.read_i32()?,
            normindex: cursor.read_i32()?,
        })
    }

    pub fn write(&self, writer: &mut ByteWriter) {
        writer.write_i32(self.numtris);
        writer.write_i32(self.triindex);
        writer.write_i32(self.skinref);
        writer.write_i32(self.numnorms);
        writer.write_i32(self.normindex);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip<T>(
        value: T,
        read: fn(&mut ByteCursor<'_>) -> Result<T>,
        write: fn(&T, &mut ByteWriter),
    ) -> T
    where
        T: PartialEq + std::fmt::Debug,
    {
        let mut writer = ByteWriter::new();
        write(&value, &mut writer);
        let mut cursor = ByteCursor::new(writer.as_slice());
        let decoded = read(&mut cursor).expect("decode");
        assert_eq!(cursor.remaining(), 0);
        assert_eq!(decoded, value);
        decoded
    }

    #[test]
    fn struct_sizes_match_legacy_offsets() {
        assert_eq!(HEADER_SIZE, 244);
        assert_eq!(SEQ_HEADER_SIZE, 76);
        assert_eq!(BONE_SIZE, 112);
        assert_eq!(BONE_CONTROLLER_SIZE, 24);
        assert_eq!(HITBOX_SIZE, 32);
        assert_eq!(SEQ_GROUP_SIZE, 104);
        assert_eq!(SEQ_DESC_SIZE, 176);
        assert_eq!(EVENT_SIZE, 76);
        assert_eq!(PIVOT_SIZE, 20);
        assert_eq!(ATTACHMENT_SIZE, 88);
        assert_eq!(ANIM_SIZE, 12);
        assert_eq!(BODYPART_SIZE, 76);
        assert_eq!(TEXTURE_SIZE, 80);
        assert_eq!(MODEL_SIZE, 112);
        assert_eq!(MESH_SIZE, 20);

        let mut w = ByteWriter::new();
        StudioHeader::default().write(&mut w);
        assert_eq!(w.len(), HEADER_SIZE);
        let mut w = ByteWriter::new();
        MStudioBone::default().write(&mut w);
        assert_eq!(w.len(), BONE_SIZE);
        let mut w = ByteWriter::new();
        MStudioBoneController::default().write(&mut w);
        assert_eq!(w.len(), BONE_CONTROLLER_SIZE);
        let mut w = ByteWriter::new();
        MStudioBbox::default().write(&mut w);
        assert_eq!(w.len(), HITBOX_SIZE);
        let mut w = ByteWriter::new();
        MStudioSeqGroup::default().write(&mut w);
        assert_eq!(w.len(), SEQ_GROUP_SIZE);
        let mut w = ByteWriter::new();
        MStudioSeqDesc::default().write(&mut w);
        assert_eq!(w.len(), SEQ_DESC_SIZE);
        let mut w = ByteWriter::new();
        MStudioEvent::default().write(&mut w);
        assert_eq!(w.len(), EVENT_SIZE);
        let mut w = ByteWriter::new();
        MStudioPivot::default().write(&mut w);
        assert_eq!(w.len(), PIVOT_SIZE);
        let mut w = ByteWriter::new();
        MStudioAttachment::default().write(&mut w);
        assert_eq!(w.len(), ATTACHMENT_SIZE);
        let mut w = ByteWriter::new();
        MStudioAnim::default().write(&mut w);
        assert_eq!(w.len(), ANIM_SIZE);
        let mut w = ByteWriter::new();
        MStudioBodypart::default().write(&mut w);
        assert_eq!(w.len(), BODYPART_SIZE);
        let mut w = ByteWriter::new();
        MStudioTexture::default().write(&mut w);
        assert_eq!(w.len(), TEXTURE_SIZE);
        let mut w = ByteWriter::new();
        MStudioModel::default().write(&mut w);
        assert_eq!(w.len(), MODEL_SIZE);
        let mut w = ByteWriter::new();
        MStudioMesh::default().write(&mut w);
        assert_eq!(w.len(), MESH_SIZE);
    }

    #[test]
    fn header_and_sequence_roundtrip() {
        let header = StudioHeader {
            id: STUDIOMDL_HDR_ID,
            version: STUDIO_VERSION,
            name: "test.mdl".to_string(),
            length: 1234,
            eyeposition: [1.0, 2.0, 3.0],
            min: [-1.0, -2.0, -3.0],
            max: [4.0, 5.0, 6.0],
            bbmin: [-7.0, -8.0, -9.0],
            bbmax: [10.0, 11.0, 12.0],
            flags: EF_ROCKET | EF_ROTATE,
            numbones: 1,
            boneindex: 244,
            numseq: 1,
            seqindex: 400,
            soundtable: 77,
            transitionindex: 512,
            ..StudioHeader::default()
        };
        let decoded = roundtrip(header, StudioHeader::read, StudioHeader::write);
        assert_eq!(decoded.name, "test.mdl");
        assert_eq!(decoded.flags, EF_ROCKET | EF_ROTATE);
        assert_eq!((decoded.soundtable, decoded.transitionindex), (77, 512));

        let seq = MStudioSeqDesc {
            label: "idle".to_string(),
            fps: 30.0,
            flags: STUDIO_LOOPING,
            numevents: 2,
            numframes: 4,
            numblends: 1,
            animindex: 1000,
            blendtype: [1, 2],
            blendstart: [-0.5, 0.25],
            blendend: [0.5, 0.75],
            seqgroup: 0,
            nextseq: -1,
            ..MStudioSeqDesc::default()
        };
        let decoded = roundtrip(seq, MStudioSeqDesc::read, MStudioSeqDesc::write);
        assert_eq!(decoded.label, "idle");
        assert_eq!(decoded.blendtype, [1, 2]);
        assert_eq!(decoded.nextseq, -1);

        let seq_header = StudioSeqHeader {
            id: STUDIOMDL_SEQ_ID,
            version: STUDIO_VERSION,
            name: "01".to_string(),
            length: 76,
        };
        roundtrip(seq_header, StudioSeqHeader::read, StudioSeqHeader::write);
    }
}
