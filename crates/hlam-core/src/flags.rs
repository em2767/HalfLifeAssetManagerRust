//! MDL v10 / Xash / Sven constants and flags (mirrors `StudioModelFileFormat.hpp`).

pub const MAXSTUDIOTRIANGLES: usize = 20_000;
pub const MAXSTUDIOVERTS: usize = 2_048;
pub const MAXSTUDIOSEQUENCES: usize = 2_048;
pub const MAXSTUDIOSKINS: usize = 100;
pub const MAXSTUDIOSRCBONES: usize = 512;
pub const MAXSTUDIOBONES: usize = 128;
pub const MAXSTUDIOMODELS: usize = 32;
pub const MAXSTUDIOBODYPARTS: usize = 32;
pub const MAXSTUDIOGROUPS: usize = 16;
pub const MAXSTUDIOANIMATIONS: usize = 2_048;
pub const MAXSTUDIOMESHES: usize = 256;
pub const MAXSTUDIOEVENTS: usize = 1_024;
pub const MAXSTUDIOPIVOTS: usize = 256;
pub const MAXSTUDIOCONTROLLERS: usize = 8;
pub const STUDIO_VERSION: i32 = 10;

pub const STUDIO_MAX_EVENT_OPTIONS_LENGTH: usize = 64;
pub const STUDIO_NUM_COORDINATE_AXES: usize = 6;
pub const STUDIO_ATTACH_NUM_VECTORS: usize = 3;

pub const SEQUENCE_BLEND_COUNT: usize = 2;
pub const CONTROLLER_COUNT: usize = 4;
pub const SEQUENCE_BLEND_X_INDEX: usize = 0;
pub const SEQUENCE_BLEND_Y_INDEX: usize = 1;

pub const MAX_BONE_NAME_BYTES: usize = 32;
pub const MAX_ATTACHMENT_NAME_BYTES: usize = 32;
pub const MAX_TEXTURE_NAME_BYTES: usize = 64;
pub const MAX_MODEL_NAME_BYTES: usize = 64;

// Header flags (EF_*).
pub const EF_ROCKET: i32 = 1;
pub const EF_GRENADE: i32 = 2;
pub const EF_GIB: i32 = 4;
pub const EF_ROTATE: i32 = 8;
pub const EF_TRACER: i32 = 16;
pub const EF_ZOMGIB: i32 = 32;
pub const EF_TRACER2: i32 = 64;
pub const EF_TRACER3: i32 = 128;
pub const EF_NOSHADELIGHT: i32 = 256;
pub const EF_HITBOXCOLLISIONS: i32 = 512;
pub const EF_FORCESKYLIGHT: i32 = 1024;

/// Extended header flags used by Xash3D.
pub const STUDIO_HEADER_HAS_BONE_INFO: u32 = 1 << 30;
pub const STUDIO_HEADER_HAS_BONE_WEIGHTS: u32 = 1 << 31;

/// Extended texture flags used by Xash3D and Svengine.
pub const STUDIO_NF_NORMAL_MAP: u32 = 0x0080;
pub const STUDIO_NF_COLOR_MAP: u32 = 1 << 30;
pub const STUDIO_NF_UV_COORDS: u32 = 1 << 31;
pub const STUDIO_MAX_BONE_WEIGHTS: usize = 4;

// Lighting / texture flags.
pub const STUDIO_NF_FLATSHADE: i32 = 0x0001;
pub const STUDIO_NF_CHROME: i32 = 0x0002;
pub const STUDIO_NF_FULLBRIGHT: i32 = 0x0004;
pub const STUDIO_NF_MIPMAPS: i32 = 0x0008;
pub const STUDIO_NF_ALPHA: i32 = 0x0010;
pub const STUDIO_NF_ADDITIVE: i32 = 0x0020;
pub const STUDIO_NF_MASKED: i32 = 0x0040;
pub const STUDIO_NF_RENDER_FLAGS: i32 =
    STUDIO_NF_CHROME | STUDIO_NF_ADDITIVE | STUDIO_NF_MASKED | STUDIO_NF_FULLBRIGHT;

// Motion flags.
pub const STUDIO_X: i32 = 0x0001;
pub const STUDIO_Y: i32 = 0x0002;
pub const STUDIO_Z: i32 = 0x0004;
pub const STUDIO_XR: i32 = 0x0008;
pub const STUDIO_YR: i32 = 0x0010;
pub const STUDIO_ZR: i32 = 0x0020;
pub const STUDIO_LX: i32 = 0x0040;
pub const STUDIO_LY: i32 = 0x0080;
pub const STUDIO_LZ: i32 = 0x0100;
pub const STUDIO_AX: i32 = 0x0200;
pub const STUDIO_AY: i32 = 0x0400;
pub const STUDIO_AZ: i32 = 0x0800;
pub const STUDIO_AXR: i32 = 0x1000;
pub const STUDIO_AYR: i32 = 0x2000;
pub const STUDIO_AZR: i32 = 0x4000;
pub const STUDIO_BONECONTROLLER_TYPES: i32 =
    STUDIO_X | STUDIO_Y | STUDIO_Z | STUDIO_XR | STUDIO_YR | STUDIO_ZR;
pub const STUDIO_TYPES: i32 = 0x7FFF;
pub const STUDIO_CONTROL_FIRST: i32 = STUDIO_X;
pub const STUDIO_CONTROL_LAST: i32 = STUDIO_AZR;
pub const STUDIO_RLOOP: i32 = 0x8000;

// Sequence flags.
pub const STUDIO_LOOPING: i32 = 0x0001;

// Bone flags.
pub const STUDIO_HAS_NORMALS: i32 = 0x0001;
pub const STUDIO_HAS_VERTICES: i32 = 0x0002;
pub const STUDIO_HAS_BBOX: i32 = 0x0004;
pub const STUDIO_HAS_CHROME: i32 = 0x0008;

pub const STUDIO_MAX_CONTROLLERS: usize = 4;
pub const STUDIO_MOUTH_CONTROLLER: usize = 4;
pub const STUDIO_MAX_BLENDERS: usize = 2;

pub const RAD_TO_STUDIO: f64 = 32768.0 / std::f64::consts::PI;
pub const STUDIO_TO_RAD: f64 = std::f64::consts::PI / 32768.0;

pub const STUDIOMDL_HDR_ID: [u8; 4] = *b"IDST";
pub const STUDIOMDL_SEQ_ID: [u8; 4] = *b"IDSQ";
