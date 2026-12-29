//! Indexed texture <-> RGBA conversion for preview, import and export (T6.6).

use hlam_core::editable::StudioTextureData;
use hlam_core::format::{Rgb24, RgbPalette};

/// Converts a palette-indexed studio texture into straight-alpha RGBA8 pixels (top-left
/// origin). Palette index 255 is transparent when the texture is masked by the caller; here it
/// keeps its palette color with opaque alpha.
pub fn indexed_to_rgba(data: &StudioTextureData) -> (u32, u32, Vec<u8>) {
    let width = data.width.max(0) as u32;
    let height = data.height.max(0) as u32;
    let count = (width as usize).saturating_mul(height as usize);
    let mut rgba = Vec::with_capacity(count * 4);
    for i in 0..count {
        let index = data.pixels.get(i).copied().unwrap_or(0) as usize;
        let entry = data
            .palette
            .entries
            .get(index)
            .copied()
            .unwrap_or(Rgb24 { r: 0, g: 0, b: 0 });
        rgba.extend_from_slice(&[entry.r, entry.g, entry.b, 255]);
    }
    (width, height, rgba)
}

/// Converts RGBA8 pixels to an indexed palette texture. Unique RGB colors up to 256 form the
/// palette; additional colors map to the nearest existing entry (squared RGB distance).
pub fn rgba_to_indexed(width: u32, height: u32, rgba: &[u8]) -> StudioTextureData {
    let width = width.min(i32::MAX as u32) as i32;
    let height = height.min(i32::MAX as u32) as i32;
    let count = (width as usize).saturating_mul(height as usize);
    let mut palette = RgbPalette::default();
    let mut len = 0usize;
    let mut pixels = Vec::with_capacity(count);
    for i in 0..count {
        let base = i * 4;
        let r = rgba.get(base).copied().unwrap_or(0);
        let g = rgba.get(base + 1).copied().unwrap_or(0);
        let b = rgba.get(base + 2).copied().unwrap_or(0);
        if let Some(index) = (0..len).find(|idx| {
            let e = palette.entries[*idx];
            e.r == r && e.g == g && e.b == b
        }) {
            pixels.push(index as u8);
        } else if len < 255 {
            palette.entries[len] = Rgb24 { r, g, b };
            pixels.push(len as u8);
            len += 1;
        } else {
            let mut best = 0usize;
            let mut best_dist = u32::MAX;
            for idx in 0..len {
                let e = palette.entries[idx];
                let dr = i32::from(e.r) - i32::from(r);
                let dg = i32::from(e.g) - i32::from(g);
                let db = i32::from(e.b) - i32::from(b);
                let dist = (dr * dr + dg * dg + db * db) as u32;
                if dist < best_dist {
                    best_dist = dist;
                    best = idx;
                }
            }
            pixels.push(best as u8);
        }
    }
    StudioTextureData {
        width,
        height,
        pixels,
        palette,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_rgba_roundtrip() {
        let mut palette = RgbPalette::default();
        palette.entries[0] = Rgb24 {
            r: 10,
            g: 20,
            b: 30,
        };
        palette.entries[1] = Rgb24 {
            r: 200,
            g: 100,
            b: 50,
        };
        let data = StudioTextureData {
            width: 2,
            height: 2,
            pixels: vec![0, 1, 1, 0],
            palette,
        };
        let (w, h, rgba) = indexed_to_rgba(&data);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&rgba[0..4], &[10, 20, 30, 255]);
        assert_eq!(&rgba[4..8], &[200, 100, 50, 255]);
        let back = rgba_to_indexed(w, h, &rgba);
        assert_eq!(back.width, 2);
        assert_eq!(back.height, 2);
        assert_eq!(back.pixels.len(), 4);
        let (_, _, rgba2) = indexed_to_rgba(&back);
        assert_eq!(rgba, rgba2);
        let _ = back.palette;
    }

    #[test]
    fn rgba_to_indexed_handles_extra_colors_and_short_input() {
        let mut rgba = Vec::new();
        for i in 0..300u32 {
            rgba.extend_from_slice(&[(i % 256) as u8, (i / 256) as u8, 7, 255]);
        }
        let data = rgba_to_indexed(20, 15, &rgba);
        assert_eq!(data.pixels.len(), 300);
        assert!(data.pixels.iter().all(|p| *p < 255));
        let short = rgba_to_indexed(2, 2, &[1, 2, 3]);
        assert_eq!(short.pixels.len(), 4);
    }
}
