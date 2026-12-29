//! HLAM core: Half-Life 1 StudioModel (`.mdl` v10 + Xash/Sven extensions) library.
//!
//! T2.1 foundation: typed errors, bounds-checked little-endian cursor/writer, math re-exports and
//! typed ids. Format structs/parsers arrive in T2.2+.

#![forbid(unsafe_code)]

pub mod bones;
pub mod control;
pub mod convert;
pub mod dump;
pub mod editable;
pub mod error;
pub mod extensions;
pub mod flags;
pub mod format;
pub mod half;
pub mod ids;
pub mod io;
pub mod kind;
pub mod math;
pub mod model;
pub mod qc;
pub mod save;
pub mod validators;

pub use convert::{convert_to_editable, determine_studio_model_type};
pub use dump::dump_model_info;
pub use editable::EditableStudioModel;
pub use error::{Error, Result};
pub use ids::*;
pub use io::{ByteCursor, ByteWriter};
pub use kind::StudioModelType;
pub use model::{StudioModel, load_from_path, parse_model_bytes};
pub use save::{convert_from_editable, save_studio_model};
