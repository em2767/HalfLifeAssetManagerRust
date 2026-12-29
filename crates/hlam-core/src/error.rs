//! Typed errors for the studio model format layer.

use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error(
        "unexpected end of data at offset {offset}: needed {needed} bytes, {remaining} remaining"
    )]
    UnexpectedEof {
        offset: usize,
        needed: usize,
        remaining: usize,
    },

    #[error("invalid header id: expected {expected:?}, got {actual:?}")]
    InvalidHeaderId { expected: [u8; 4], actual: [u8; 4] },

    #[error("unsupported studio version {found} (expected {expected})")]
    UnsupportedVersion { expected: i32, found: i32 },

    #[error("invalid {context}: {value}")]
    InvalidValue { context: &'static str, value: i64 },

    #[error("negative count for {context}: {value}")]
    NegativeCount { context: &'static str, value: i32 },

    #[error("invalid file offset {offset} for {context} (size {size})")]
    InvalidOffset {
        offset: i32,
        size: usize,
        context: &'static str,
    },

    #[error("missing required file: {path}")]
    MissingFile { path: PathBuf },

    #[error("not a studio model file: {path}")]
    NotAStudioModel { path: PathBuf },
}
