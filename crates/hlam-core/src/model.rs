//! Studio model container: raw main file, optional T.mdl texture file and sequence group files.
//!
//! Mirrors legacy `StudioModel`/`StudioModelIO` (checked bounds, no `unsafe`).

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::flags::{STUDIO_VERSION, STUDIOMDL_HDR_ID, STUDIOMDL_SEQ_ID};
use crate::format::{HEADER_SIZE, SEQ_HEADER_SIZE, StudioHeader, StudioSeqHeader};
use crate::io::ByteCursor;

#[derive(Clone, Debug)]
pub struct SequenceGroupBuffer {
    pub header: StudioSeqHeader,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct StudioModel {
    pub main_bytes: Vec<u8>,
    pub header: StudioHeader,
    pub texture_bytes: Option<Vec<u8>>,
    pub texture_header: Option<StudioHeader>,
    pub sequence_groups: Vec<SequenceGroupBuffer>,
    pub is_dol: bool,
}

impl StudioModel {
    pub fn main_bytes(&self) -> &[u8] {
        &self.main_bytes
    }

    pub fn header(&self) -> &StudioHeader {
        &self.header
    }

    pub fn has_separate_texture_header(&self) -> bool {
        self.texture_header.is_some()
    }

    pub fn texture_header(&self) -> &StudioHeader {
        self.texture_header.as_ref().unwrap_or(&self.header)
    }

    pub fn texture_bytes(&self) -> &[u8] {
        self.texture_bytes.as_deref().unwrap_or(&self.main_bytes)
    }

    pub fn seq_group_count(&self) -> usize {
        self.sequence_groups.len()
    }

    pub fn seq_group(&self, index: usize) -> Option<&SequenceGroupBuffer> {
        self.sequence_groups.get(index)
    }

    pub fn is_dol(&self) -> bool {
        self.is_dol
    }

    /// Reads a classic `mstudioseqdesc_t` at `header.seqindex`.
    pub fn read_sequences_classic(&self) -> Result<Vec<crate::format::MStudioSeqDesc>> {
        let count = checked_count(self.header.numseq, "numseq")?;
        let cursor = cursor_at(self.main_bytes(), self.header.seqindex, "seqindex")?;
        read_seq_descs(cursor, count)
    }

    /// Reads a raw `studioseqgroup_t` at `index` of the main header's sequence group array.
    pub fn read_sequence_group_raw(&self, index: usize) -> Result<crate::format::MStudioSeqGroup> {
        let offset = offset_of_index(self.header.seqgroupindex, index, 104, "seqgroupindex")?;
        let mut cursor = cursor_at(self.main_bytes(), offset as i32, "seqgroup")?;
        crate::format::MStudioSeqGroup::read(&mut cursor)
    }

    /// Resolves `GetAnim(seqgroup, animindex)` to the owning buffer bytes and offset.
    pub fn anim_location(&self, seqgroup: i32, animindex: i32) -> Result<(&[u8], usize)> {
        if seqgroup == 0 {
            let group0 = self.read_sequence_group_raw(0)?;
            let base = group0.unused2;
            let offset = i64::from(base) + i64::from(animindex);
            if offset < 0 || offset as usize > self.main_bytes().len() {
                return Err(Error::InvalidOffset {
                    offset: animindex,
                    size: self.main_bytes().len(),
                    context: "animation index",
                });
            }
            Ok((self.main_bytes(), offset as usize))
        } else {
            let index = (seqgroup - 1) as usize;
            let group = self
                .sequence_groups
                .get(index)
                .ok_or(Error::InvalidOffset {
                    offset: seqgroup,
                    size: self.sequence_groups.len(),
                    context: "seqgroup",
                })?;
            if animindex < 0 || animindex as usize > group.bytes.len() {
                return Err(Error::InvalidOffset {
                    offset: animindex,
                    size: group.bytes.len(),
                    context: "animation index",
                });
            }
            Ok((&group.bytes, animindex as usize))
        }
    }
}

fn read_seq_descs(
    mut cursor: ByteCursor<'_>,
    count: usize,
) -> Result<Vec<crate::format::MStudioSeqDesc>> {
    let mut out = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        out.push(crate::format::MStudioSeqDesc::read(&mut cursor)?);
    }
    Ok(out)
}

#[inline]
pub fn checked_count(count: i32, context: &'static str) -> Result<usize> {
    if count < 0 {
        return Err(Error::NegativeCount {
            context,
            value: count,
        });
    }
    Ok(count as usize)
}

#[inline]
pub fn cursor_at<'a>(
    bytes: &'a [u8],
    offset: i32,
    context: &'static str,
) -> Result<ByteCursor<'a>> {
    if offset < 0 || offset as usize > bytes.len() {
        return Err(Error::InvalidOffset {
            offset,
            size: bytes.len(),
            context,
        });
    }
    ByteCursor::at(bytes, offset as usize)
}

#[inline]
pub fn offset_of_index(
    offset: i32,
    index: usize,
    stride: usize,
    context: &'static str,
) -> Result<i64> {
    let index = i64::try_from(index).map_err(|_| Error::InvalidValue {
        context,
        value: i64::MAX,
    })?;
    let base = i64::from(offset)
        .checked_add(
            index
                .checked_mul(stride as i64)
                .ok_or(Error::InvalidValue {
                    context,
                    value: i64::MAX,
                })?,
        )
        .ok_or(Error::InvalidValue {
            context,
            value: i64::MAX,
        })?;
    if base < 0 {
        return Err(Error::InvalidOffset {
            offset,
            size: 0,
            context,
        });
    }
    Ok(base)
}

/// Bounds-checked raw i32 read (used by type detection and extended parsing).
pub fn read_i32_at(bytes: &[u8], offset: usize) -> Option<i32> {
    let raw: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(i32::from_le_bytes(raw))
}

pub fn read_i16_at(bytes: &[u8], offset: usize) -> Option<i16> {
    let raw: [u8; 2] = bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(i16::from_le_bytes(raw))
}

pub fn read_short_pair_at(bytes: &[u8], offset: usize) -> Option<(i16, i16)> {
    Some((read_i16_at(bytes, offset)?, read_i16_at(bytes, offset + 2)?))
}

/// Reads `count` fixed-size records via `read_one` from the main bytes at `offset`.
pub fn read_block<T>(
    bytes: &[u8],
    offset: i32,
    count: i32,
    context: &'static str,
    mut read_one: impl FnMut(&mut ByteCursor<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let count = checked_count(count, context)?;
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut cursor = cursor_at(bytes, offset, context)?;
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        out.push(read_one(&mut cursor)?);
    }
    Ok(out)
}

pub fn read_raw_block(
    bytes: &[u8],
    offset: i32,
    count: usize,
    stride: usize,
    context: &'static str,
) -> Result<Vec<u8>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let length = count.checked_mul(stride).ok_or(Error::InvalidValue {
        context,
        value: i64::MAX,
    })?;
    let mut cursor = cursor_at(bytes, offset, context)?;
    Ok(cursor.read_bytes(length)?.to_vec())
}

pub fn parse_studio_header(bytes: &[u8], path_label: &str) -> Result<StudioHeader> {
    if bytes.len() < HEADER_SIZE {
        return Err(Error::UnexpectedEof {
            offset: 0,
            needed: HEADER_SIZE,
            remaining: bytes.len(),
        });
    }
    let mut cursor = ByteCursor::new(bytes);
    let header = StudioHeader::read(&mut cursor)?;
    if header.id != STUDIOMDL_HDR_ID {
        return Err(Error::InvalidHeaderId {
            expected: STUDIOMDL_HDR_ID,
            actual: header.id,
        });
    }
    if header.version != STUDIO_VERSION {
        return Err(Error::UnsupportedVersion {
            expected: STUDIO_VERSION,
            found: header.version,
        });
    }
    let _ = path_label;
    Ok(header)
}

fn load_error(label: &str, err: std::io::Error) -> Error {
    if err.kind() == std::io::ErrorKind::NotFound {
        Error::MissingFile {
            path: PathBuf::from(label),
        }
    } else {
        Error::Io(err)
    }
}

/// Loads a studio model from disk, including `<stem>T.mdl` (when `textureindex == 0`) and
/// sequence groups `<stem>01.mdl`, `<stem>02.mdl`, ... (when `numseqgroups > 1`).
pub fn load_from_path(path: &Path) -> Result<StudioModel> {
    let main_bytes = std::fs::read(path).map_err(|err| load_error(&path.to_string_lossy(), err))?;
    let header = parse_studio_header(&main_bytes, &path.to_string_lossy())?;
    if header.name.is_empty() {
        return Err(Error::NotAStudioModel {
            path: path.to_path_buf(),
        });
    }

    let mut texture_bytes = None;
    let mut texture_header = None;
    if header.textureindex == 0 {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let texture_name = format!("{stem}T{ext}");
        let texture_path = path.with_file_name(texture_name);
        let bytes = std::fs::read(&texture_path)
            .map_err(|err| load_error(&texture_path.to_string_lossy(), err))?;
        let tex_header = parse_studio_header(&bytes, &texture_path.to_string_lossy())?;
        texture_bytes = Some(bytes);
        texture_header = Some(tex_header);
    }

    let mut sequence_groups = Vec::new();
    if header.numseqgroups > 1 {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        for i in 1..header.numseqgroups {
            let group_name = format!("{stem}{i:02}{ext}");
            let group_path = path.with_file_name(&group_name);
            let bytes = std::fs::read(&group_path)
                .map_err(|err| load_error(&group_path.to_string_lossy(), err))?;
            if bytes.len() < SEQ_HEADER_SIZE {
                return Err(Error::UnexpectedEof {
                    offset: 0,
                    needed: SEQ_HEADER_SIZE,
                    remaining: bytes.len(),
                });
            }
            let mut cursor = ByteCursor::new(&bytes);
            let group_header = StudioSeqHeader::read(&mut cursor)?;
            if group_header.id != STUDIOMDL_SEQ_ID {
                return Err(Error::InvalidHeaderId {
                    expected: STUDIOMDL_SEQ_ID,
                    actual: group_header.id,
                });
            }
            if group_header.version != STUDIO_VERSION {
                return Err(Error::UnsupportedVersion {
                    expected: STUDIO_VERSION,
                    found: group_header.version,
                });
            }
            sequence_groups.push(SequenceGroupBuffer {
                header: group_header,
                bytes,
            });
        }
    }

    let is_dol = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dol"));

    Ok(StudioModel {
        main_bytes,
        header,
        texture_bytes,
        texture_header,
        sequence_groups,
        is_dol,
    })
}

/// Parses a self-contained model (no T.mdl/sequence groups) from bytes.
pub fn parse_model_bytes(bytes: Vec<u8>) -> Result<StudioModel> {
    let header = parse_studio_header(&bytes, "<memory>")?;
    if header.name.is_empty() {
        return Err(Error::NotAStudioModel {
            path: PathBuf::from("<memory>"),
        });
    }
    Ok(StudioModel {
        main_bytes: bytes,
        header,
        texture_bytes: None,
        texture_header: None,
        sequence_groups: Vec::new(),
        is_dol: false,
    })
}
