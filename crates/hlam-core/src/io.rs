//! Bounds-checked little-endian byte reader/writer (no `unsafe`, no raw casts).

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug)]
pub struct ByteCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteCursor<'a> {
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    pub fn at(data: &'a [u8], offset: usize) -> Result<Self> {
        if offset > data.len() {
            return Err(Error::InvalidOffset {
                offset: i32::try_from(offset).unwrap_or(i32::MAX),
                size: data.len(),
                context: "cursor start",
            });
        }
        Ok(Self { data, pos: offset })
    }

    #[inline]
    pub const fn pos(&self) -> usize {
        self.pos
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.data.len()
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    #[inline]
    pub const fn data(&self) -> &'a [u8] {
        self.data
    }

    #[inline]
    pub fn seek(&mut self, offset: usize) -> Result<()> {
        if offset > self.data.len() {
            return Err(Error::UnexpectedEof {
                offset: self.pos,
                needed: offset.saturating_sub(self.pos),
                remaining: self.remaining(),
            });
        }
        self.pos = offset;
        Ok(())
    }

    #[inline]
    pub fn skip(&mut self, count: usize) -> Result<()> {
        let end = self.pos.checked_add(count).ok_or(Error::UnexpectedEof {
            offset: self.pos,
            needed: count,
            remaining: self.remaining(),
        })?;
        if end > self.data.len() {
            return Err(Error::UnexpectedEof {
                offset: self.pos,
                needed: count,
                remaining: self.remaining(),
            });
        }
        self.pos = end;
        Ok(())
    }

    #[inline]
    pub fn read_bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(count).ok_or(Error::UnexpectedEof {
            offset: self.pos,
            needed: count,
            remaining: self.remaining(),
        })?;
        if end > self.data.len() {
            return Err(Error::UnexpectedEof {
                offset: self.pos,
                needed: count,
                remaining: self.remaining(),
            });
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    #[inline]
    pub fn read_array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let bytes = self.read_bytes(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    #[inline]
    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_array::<1>()?[0])
    }

    #[inline]
    pub fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_u8()? as i8)
    }

    #[inline]
    pub fn read_u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    #[inline]
    pub fn read_i16(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.read_array::<2>()?))
    }

    #[inline]
    pub fn read_u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    #[inline]
    pub fn read_i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.read_array::<4>()?))
    }

    #[inline]
    pub fn read_f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.read_array::<4>()?))
    }

    /// Reads a fixed-size NUL-terminated field (at most `size` bytes), returning lossy UTF-8
    /// without the terminator, like `std::string(&char[N])`.
    pub fn read_cstr_fixed(&mut self, size: usize) -> Result<String> {
        let bytes = self.read_bytes(size)?;
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    #[inline]
    pub fn sub_cursor(&self, offset: usize, len: usize) -> Result<ByteCursor<'a>> {
        if offset > self.data.len() || len > self.data.len() - offset {
            return Err(Error::InvalidOffset {
                offset: i32::try_from(offset).unwrap_or(i32::MAX),
                size: self.data.len(),
                context: "sub-cursor",
            });
        }
        Ok(ByteCursor {
            data: &self.data[offset..offset + len],
            pos: 0,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ByteWriter {
    buffer: Vec<u8>,
}

impl ByteWriter {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(capacity),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.buffer
    }

    #[inline]
    pub fn into_vec(self) -> Vec<u8> {
        self.buffer
    }

    #[inline]
    pub fn align4(&mut self) {
        let remainder = self.buffer.len() % 4;
        if remainder != 0 {
            self.buffer.resize(self.buffer.len() + (4 - remainder), 0);
        }
    }

    #[inline]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    #[inline]
    pub fn write_zeros(&mut self, count: usize) -> usize {
        let offset = self.buffer.len();
        self.buffer.resize(offset + count, 0);
        offset
    }

    #[inline]
    pub fn reserve(&mut self, size: usize) -> usize {
        self.align4();
        self.write_zeros(size)
    }

    /// Appends `bytes` at a 4-byte aligned offset and returns that offset.
    #[inline]
    pub fn add_section(&mut self, bytes: &[u8]) -> usize {
        self.align4();
        let offset = self.buffer.len();
        self.buffer.extend_from_slice(bytes);
        offset
    }

    #[inline]
    pub fn write_u8(&mut self, value: u8) {
        self.buffer.push(value);
    }

    #[inline]
    pub fn write_i32(&mut self, value: i32) {
        self.buffer.extend_from_slice(&value.to_le_bytes());
    }

    #[inline]
    pub fn write_u32(&mut self, value: u32) {
        self.buffer.extend_from_slice(&value.to_le_bytes());
    }

    #[inline]
    pub fn write_i16(&mut self, value: i16) {
        self.buffer.extend_from_slice(&value.to_le_bytes());
    }

    #[inline]
    pub fn write_u16(&mut self, value: u16) {
        self.buffer.extend_from_slice(&value.to_le_bytes());
    }

    #[inline]
    pub fn write_f32(&mut self, value: f32) {
        self.buffer.extend_from_slice(&value.to_le_bytes());
    }

    /// Writes a fixed-size NUL-terminated string field, zero-padding (like `UTIL_CopyString`).
    pub fn write_cstr_fixed(&mut self, text: &str, size: usize) {
        let bytes = text.as_bytes();
        let max = size.saturating_sub(1);
        let len = bytes.len().min(max);
        self.buffer.extend_from_slice(&bytes[..len]);
        self.buffer.resize(self.buffer.len() + (size - len), 0);
    }

    /// Patches bytes at `offset`; the writer must already contain that range.
    pub fn patch(&mut self, offset: usize, bytes: &[u8]) -> Result<()> {
        if offset > self.buffer.len() || bytes.len() > self.buffer.len() - offset {
            return Err(Error::InvalidOffset {
                offset: i32::try_from(offset).unwrap_or(i32::MAX),
                size: self.buffer.len(),
                context: "write patch",
            });
        }
        self.buffer[offset..offset + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    pub fn patch_i32(&mut self, offset: usize, value: i32) -> Result<()> {
        self.patch(offset, &value.to_le_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_reads_little_endian_and_checks_bounds() {
        let mut cursor = ByteCursor::new(&[1, 0x34, 0x12, 0, 0, 0x80, 0x3f]);
        assert_eq!(cursor.read_u8().expect("u8"), 1);
        assert_eq!(cursor.read_u16().expect("u16"), 0x1234);
        assert_eq!(cursor.read_f32().expect("f32"), 1.0);
        assert!(matches!(
            cursor.read_u8(),
            Err(Error::UnexpectedEof {
                needed: 1,
                remaining: 0,
                ..
            })
        ));
        assert_eq!(cursor.remaining(), 0);
        assert!(matches!(
            ByteCursor::at(&[0; 4], 9),
            Err(Error::InvalidOffset { .. })
        ));
    }

    #[test]
    fn writer_aligns_and_patches() {
        let mut writer = ByteWriter::new();
        let section = writer.add_section(&[1, 2, 3]);
        assert_eq!(section, 0);
        assert_eq!(writer.len(), 3);
        writer.align4();
        assert_eq!(writer.len(), 4);
        let reserved = writer.reserve(8);
        assert_eq!(reserved, 4);
        writer.patch_i32(reserved, 42).expect("patch in range");
        assert!(writer.patch(8, &[1]).is_ok());
        assert!(writer.patch(12, &[1]).is_err());
        assert_eq!(&writer.as_slice()[4..8], &42i32.to_le_bytes());
    }

    #[test]
    fn cstr_fields_stop_at_nul() {
        let mut writer = ByteWriter::new();
        writer.write_cstr_fixed("hello", 8);
        assert_eq!(writer.as_slice(), b"hello\0\0\0");
        let mut cursor = ByteCursor::new(writer.as_slice());
        assert_eq!(cursor.read_cstr_fixed(8).expect("cstr"), "hello");
    }
}
