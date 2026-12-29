//! Minimal dependency-free PNG codec: stored-block encoder and a full 8-bit
//! non-interlaced decoder (zlib inflate + PNG scanline filters) so real C++/Qt
//! reference captures can be loaded without external crates.

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + raw.len() / 65535 * 5 + 16);
    out.push(0x78);
    out.push(0x01);
    let mut chunks = raw.chunks(65535).peekable();
    if chunks.peek().is_none() {
        out.extend_from_slice(&[1, 0, 0, 255, 255]);
        out.extend_from_slice(&[0, 0, 0, 0]);
    }
    while let Some(chunk) = chunks.next() {
        let last = u8::from(chunks.peek().is_none());
        out.push(last);
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

/// Encodes RGBA8 pixels into a PNG byte stream.
pub fn encode_rgba8(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let width = width.max(1);
    let height = height.max(1);
    let expected = width as usize * height as usize * 4;
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter: None
        let row_start = y * width as usize * 4;
        if row_start < pixels.len() {
            let end = (row_start + width as usize * 4).min(pixels.len());
            raw.extend_from_slice(&pixels[row_start..end]);
            let missing = row_start + width as usize * 4 - end;
            raw.resize(raw.len() + missing, 0);
        } else {
            raw.resize(raw.len() + width as usize * 4, 0);
        }
    }
    debug_assert_eq!(pixels.len(), expected);
    let mut png = Vec::new();
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, standard filters, no interlace
    write_chunk(&mut png, b"IHDR", &ihdr);
    write_chunk(&mut png, b"IDAT", &zlib_stored(&raw));
    write_chunk(&mut png, b"IEND", &[]);
    png
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn ensure(&mut self, n: u32) {
        while self.bit_count < n {
            let byte = self.data.get(self.pos).copied().unwrap_or(0);
            self.pos += 1;
            self.bit_buf |= u32::from(byte) << self.bit_count;
            self.bit_count += 8;
        }
    }

    fn peek(&mut self, n: u32) -> u32 {
        self.ensure(n);
        self.bit_buf & ((1u32 << n) - 1)
    }

    fn drop_bits(&mut self, n: u32) {
        if n >= self.bit_count {
            self.bit_count = 0;
            self.bit_buf = 0;
        } else {
            self.bit_buf >>= n;
            self.bit_count -= n;
        }
    }

    fn bits(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let value = self.peek(n);
        self.drop_bits(n);
        value
    }

    fn align_byte(&mut self) {
        let rem = self.bit_count & 7;
        if rem != 0 {
            self.drop_bits(rem);
        }
    }

    fn read_u16_aligned(&mut self) -> Option<u16> {
        self.align_byte();
        if self.bit_count >= 16 {
            let value = (self.bit_buf & 0xFFFF) as u16;
            self.drop_bits(16);
            return Some(value);
        }
        let lo = self.bits(8) as u8;
        let hi = self.bits(8) as u8;
        Some(u16::from_le_bytes([lo, hi]))
    }

    fn read_byte_aligned(&mut self) -> u8 {
        self.bits(8) as u8
    }
}

struct Huffman {
    // (symbol, length) indexed by 15-bit peek (LSB-first bit pattern).
    table: Vec<(u16, u8)>,
    max_bits: u32,
}

fn reverse_bits(mut code: u32, len: u32) -> u32 {
    let mut out = 0u32;
    for _ in 0..len {
        out = (out << 1) | (code & 1);
        code >>= 1;
    }
    out
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let max_bits = lengths.iter().copied().max().unwrap_or(0) as u32;
        if max_bits == 0 || max_bits > 15 {
            return Some(Self {
                table: vec![(0, 0); 1 << 15],
                max_bits: 0,
            });
        }
        let mut count = [0u32; 16];
        for &len in lengths {
            if len as usize >= count.len() {
                return None;
            }
            count[len as usize] += 1;
        }
        if count[0] as usize == lengths.len() {
            return Some(Self {
                table: vec![(0, 0); 1 << 15],
                max_bits: 0,
            });
        }
        // Canonical Huffman code assignment.
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15usize {
            code = (code + count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let mut table = vec![(0u16, 0u8); 1 << 15];
        for (symbol, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let len_u = u32::from(len);
            let c = next_code[len as usize];
            next_code[len as usize] += 1;
            let rev = reverse_bits(c, len_u) as usize;
            let step = 1usize << len_u;
            let mut index = rev;
            while index < table.len() {
                table[index] = (symbol as u16, len);
                index += step;
            }
        }
        Some(Self { table, max_bits })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Option<u16> {
        if self.max_bits == 0 {
            return None;
        }
        let index = reader.peek(15) as usize;
        let (symbol, len) = self.table[index];
        if len == 0 {
            return None;
        }
        reader.drop_bits(u32::from(len));
        Some(symbol)
    }
}

#[allow(clippy::too_many_arguments)]
fn decode_deflate_block(
    reader: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    lit: &Huffman,
    dist: &Huffman,
    length_base: &[usize; 29],
    length_extra: &[u32; 29],
    dist_base: &[usize; 30],
    dist_extra: &[u32; 30],
) -> Option<()> {
    loop {
        let symbol = lit.decode(reader)?;
        match symbol {
            0..=255 => out.push(symbol as u8),
            256 => return Some(()),
            257..=285 => {
                let index = (symbol - 257) as usize;
                let length = length_base.get(index).copied()?
                    + reader.bits(length_extra.get(index).copied()?) as usize;
                let dist_symbol = dist.decode(reader)? as usize;
                if dist_symbol >= 30 {
                    return None;
                }
                let distance = dist_base.get(dist_symbol).copied()?
                    + reader.bits(dist_extra.get(dist_symbol).copied()?) as usize;
                if distance == 0 || distance > out.len() {
                    return None;
                }
                let start = out.len() - distance;
                for i in 0..length {
                    let byte = out[start + i];
                    out.push(byte);
                }
            }
            _ => return None,
        }
    }
}

// Replace the stub above with the real block decoder in inflate_zlib via a free
// function so both fixed and dynamic trees share it.
fn inflate_zlib_inner(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 6 {
        return None;
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || (((u16::from(cmf) << 8) | u16::from(flg)) % 31) != 0 {
        return None;
    }
    if (flg & 0x20) != 0 {
        return None;
    }
    let mut reader = BitReader::new(&data[2..]);
    let mut out = Vec::new();
    let length_base: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    let length_extra: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    let dist_base: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    let dist_extra: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    // Fixed trees built once.
    let mut fixed_lit_lengths = vec![0u8; 288];
    for (i, item) in fixed_lit_lengths.iter_mut().enumerate() {
        *item = if i <= 143 {
            8
        } else if i <= 255 {
            9
        } else if i <= 279 {
            7
        } else {
            8
        };
    }
    let fixed_lit = Huffman::from_lengths(&fixed_lit_lengths)?;
    let fixed_dist = Huffman::from_lengths(&[5u8; 32])?;
    loop {
        let last = reader.bits(1) != 0;
        let btype = reader.bits(2);
        match btype {
            0 => {
                reader.align_byte();
                let len = reader.read_u16_aligned()?;
                let nlen = reader.read_u16_aligned()?;
                if len != !nlen {
                    return None;
                }
                for _ in 0..len {
                    out.push(reader.read_byte_aligned());
                }
            }
            1 => {
                decode_deflate_block(
                    &mut reader,
                    &mut out,
                    &fixed_lit,
                    &fixed_dist,
                    &length_base,
                    &length_extra,
                    &dist_base,
                    &dist_extra,
                )?;
            }
            2 => {
                let hlit = reader.bits(5) as usize + 257;
                let hdist = reader.bits(5) as usize + 1;
                let hclen = reader.bits(4) as usize + 4;
                let order = [
                    16usize, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut cl_lengths = [0u8; 19];
                for &slot in order.iter().take(hclen) {
                    cl_lengths[slot] = reader.bits(3) as u8;
                }
                let cl_huff = Huffman::from_lengths(&cl_lengths)?;
                let mut lengths = Vec::with_capacity(hlit + hdist);
                while lengths.len() < hlit + hdist {
                    let sym = cl_huff.decode(&mut reader)?;
                    match sym {
                        0..=15 => lengths.push(sym as u8),
                        16 => {
                            let prev = *lengths.last()?;
                            let repeat = reader.bits(2) as usize + 3;
                            for _ in 0..repeat {
                                lengths.push(prev);
                            }
                        }
                        17 => {
                            let repeat = reader.bits(3) as usize + 3;
                            lengths.resize(lengths.len() + repeat, 0);
                        }
                        18 => {
                            let repeat = reader.bits(7) as usize + 11;
                            lengths.resize(lengths.len() + repeat, 0);
                        }
                        _ => return None,
                    }
                }
                if lengths.len() != hlit + hdist {
                    return None;
                }
                let lit = Huffman::from_lengths(&lengths[..hlit])?;
                let dist = Huffman::from_lengths(&lengths[hlit..])?;
                decode_deflate_block(
                    &mut reader,
                    &mut out,
                    &lit,
                    &dist,
                    &length_base,
                    &length_extra,
                    &dist_base,
                    &dist_extra,
                )?;
            }
            _ => return None,
        }
        if last {
            break;
        }
    }
    Some(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

/// Decodes standard 8-bit non-interlaced PNGs (RGB/RGBA/gray/gray-alpha), including
/// compressed zlib streams and all five PNG scanline filters. Returns RGBA8 pixels.
pub fn decode_rgba8(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return None;
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut idat = Vec::new();
    let mut seen_ihdr = false;
    loop {
        let len = u32::from_be_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) as usize;
        let kind = bytes.get(pos + 4..pos + 8)?;
        let data = bytes.get(pos + 8..pos + 8 + len)?;
        pos += 12 + len;
        if kind == b"IHDR" {
            if data.len() < 13 || data[8] != 8 || data[10] != 0 || data[11] != 0 || data[12] != 0 {
                return None;
            }
            width = u32::from_be_bytes(data[0..4].try_into().ok()?);
            height = u32::from_be_bytes(data[4..8].try_into().ok()?);
            color_type = data[9];
            if !matches!(color_type, 0 | 2 | 4 | 6) {
                return None;
            }
            seen_ihdr = true;
        } else if kind == b"IDAT" {
            idat.extend_from_slice(data);
        } else if kind == b"IEND" {
            break;
        }
    }
    if !seen_ihdr || width == 0 || height == 0 || idat.len() < 6 {
        return None;
    }
    let channels = match color_type {
        0 => 1usize,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let raw = inflate_zlib_inner(&idat)?;
    let stride = width as usize * channels;
    let expected = (stride + 1).checked_mul(height as usize)?;
    if raw.len() < expected {
        return None;
    }
    let mut rows = vec![0u8; stride * height as usize];
    let mut prev = vec![0u8; stride];
    let bpp = channels;
    for y in 0..height as usize {
        let row_in = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let filter = row_in[0];
        let src = &row_in[1..];
        let dst = &mut rows[y * stride..(y + 1) * stride];
        for x in 0..stride {
            let a = if x >= bpp { dst[x - bpp] } else { 0 };
            let b = prev[x];
            let c = if x >= bpp { prev[x - bpp] } else { 0 };
            dst[x] = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[x].wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
        }
        prev.copy_from_slice(dst);
    }
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    match color_type {
        6 => pixels.extend_from_slice(&rows),
        2 => {
            for px in rows.as_chunks::<3>().0 {
                pixels.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        0 => {
            for &g in &rows {
                pixels.extend_from_slice(&[g, g, g, 255]);
            }
        }
        4 => {
            for px in rows.as_chunks::<2>().0 {
                pixels.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        _ => return None,
    }
    Some((width, height, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produces_valid_png_signature_and_chunks() {
        let pixels = vec![
            255u8, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 255, 255, 255, 0,
        ];
        let png = encode_rgba8(2, 2, &pixels);
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..20], &[0, 0, 0, 2]);
        assert_eq!(&png[20..24], &[0, 0, 0, 2]);
        assert!(png.windows(4).any(|window| window == b"IDAT"));
        assert!(png.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]));
    }

    #[test]
    fn decodes_compressed_rgb_png_with_all_scanline_filters() {
        let png: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4,
            8, 2, 0, 0, 0, 38, 147, 9, 41, 0, 0, 0, 41, 73, 68, 65, 84, 120, 218, 99, 96, 96, 96,
            208, 224, 114, 11, 16, 233, 169, 144, 187, 196, 40, 98, 195, 10, 228, 64, 16, 19, 144,
            3, 71, 204, 26, 21, 92, 114, 202, 106, 16, 4, 0, 216, 7, 7, 199, 203, 111, 234, 81, 0,
            0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ];
        let (w, h, pixels) = decode_rgba8(png).expect("compressed PNG decodes");
        assert_eq!((w, h), (4, 4));
        let expected: [[u8; 4]; 16] = [
            [0, 0, 0, 255],
            [40, 10, 70, 255],
            [80, 20, 140, 255],
            [120, 30, 210, 255],
            [20, 60, 5, 255],
            [60, 70, 75, 255],
            [100, 80, 145, 255],
            [140, 90, 215, 255],
            [40, 120, 10, 255],
            [80, 130, 80, 255],
            [120, 140, 150, 255],
            [160, 150, 220, 255],
            [60, 180, 15, 255],
            [100, 190, 85, 255],
            [140, 200, 155, 255],
            [180, 210, 225, 255],
        ];
        for (px, exp) in pixels.as_chunks::<4>().0.iter().zip(expected) {
            assert_eq!(*px, exp);
        }
    }

    #[test]
    fn handles_large_images_with_multiple_deflate_blocks() {
        let width = 300u32;
        let height = 100u32;
        let pixels = vec![7u8; width as usize * height as usize * 4];
        let png = encode_rgba8(width, height, &pixels);
        assert!(png.len() > 120_000);
        assert!(png.windows(4).any(|window| window == b"IDAT"));
        let (w, h, decoded) = decode_rgba8(&png).expect("decodes");
        assert_eq!((w, h), (width, height));
        assert_eq!(decoded, pixels);
    }
}
