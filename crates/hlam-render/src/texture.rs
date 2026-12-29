//! Texture conversion and palette remap helpers (ported from legacy GraphicsUtils/TextureLoader).

use hlam_core::editable::{EditableStudioModel, StudioTexture};
use hlam_core::flags::STUDIO_NF_MASKED;
use hlam_core::format::{Rgb24, RgbPalette};

const DM_BASE_NAME: &str = "DM_Base.bmp";
const REMAP_NAME: &str = "Remap";
const SIMPLE_REMAP_LENGTH: usize = 18;
const FULL_REMAP_LENGTH: usize = 22;
const LOW_OFFSET: usize = 7;
const MID_OFFSET: usize = 11;
const HIGH_OFFSET: usize = 15;
const VALUE_LENGTH: usize = 3;

fn parse_three(slice: &str) -> i32 {
    slice.parse::<i32>().unwrap_or(0)
}

/// Port of legacy `graphics::TryGetRemapColors`.
pub fn try_get_remap_colors(file_name: &str, low: &mut i32, mid: &mut i32, high: &mut i32) -> bool {
    let bytes = file_name.as_bytes();
    if bytes.len() == DM_BASE_NAME.len() && file_name.eq_ignore_ascii_case(DM_BASE_NAME) {
        *low = 160;
        *mid = 191;
        *high = 223;
        return true;
    }
    if (bytes.len() == SIMPLE_REMAP_LENGTH || bytes.len() == FULL_REMAP_LENGTH)
        && bytes
            .get(..REMAP_NAME.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(REMAP_NAME.as_bytes()))
    {
        *low = 0;
        *mid = 0;
        *high = 0;
        if bytes.len() == SIMPLE_REMAP_LENGTH {
            let index = bytes[REMAP_NAME.len()];
            if index != b'c' && index != b'C' {
                return false;
            }
        } else {
            *high = parse_three(&file_name[HIGH_OFFSET..HIGH_OFFSET + VALUE_LENGTH]);
        }
        *low = parse_three(&file_name[LOW_OFFSET..LOW_OFFSET + VALUE_LENGTH]);
        *mid = parse_three(&file_name[MID_OFFSET..MID_OFFSET + VALUE_LENGTH]);
        *low = (*low).clamp(0, 255);
        *mid = (*mid).clamp(if *low == 0 { -1 } else { 0 }, 255);
        *high = (*high).clamp(0, 255);
        return true;
    }
    false
}

/// Port of legacy `graphics::PaletteHueReplace`.
pub fn palette_hue_replace(palette: &mut RgbPalette, new_hue: i32, start: i32, end: i32) {
    let hue = new_hue as f32 * (360.0 / 255.0);
    let start = start.max(0);
    let end = end.min(255);
    for i in start..=end {
        let entry: Rgb24 = palette.entries[i as usize];
        let mut r = f32::from(entry.r);
        let mut g = f32::from(entry.g);
        let mut b = f32::from(entry.b);
        let maxcol = r.max(g).max(b) / 255.0;
        let mut mincol = r.min(g).min(b) / 255.0;
        let val = maxcol;
        let sat = if maxcol != 0.0 {
            (maxcol - mincol) / maxcol
        } else {
            0.0
        };
        mincol = val * (1.0 - sat);
        if hue <= 120.0 {
            b = mincol;
            if hue < 60.0 {
                r = val;
                g = mincol + hue * (val - mincol) / (120.0 - hue);
            } else {
                g = val;
                r = mincol + (120.0 - hue) * (val - mincol) / hue;
            }
        } else if hue <= 240.0 {
            r = mincol;
            if hue < 180.0 {
                g = val;
                b = mincol + (hue - 120.0) * (val - mincol) / (240.0 - hue);
            } else {
                b = val;
                g = mincol + (240.0 - hue) * (val - mincol) / (hue - 120.0);
            }
        } else {
            g = mincol;
            if hue < 300.0 {
                b = val;
                r = mincol + (hue - 240.0) * (val - mincol) / (360.0 - hue);
            } else {
                r = val;
                b = mincol + (360.0 - hue) * (val - mincol) / (hue - 240.0);
            }
        }
        palette.entries[i as usize] = Rgb24 {
            r: (r * 255.0) as u8,
            g: (g * 255.0) as u8,
            b: (b * 255.0) as u8,
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureImage {
    pub width: u32,
    pub height: u32,
    pub flags: i32,
    pub rgba: Vec<u8>,
}

impl TextureImage {
    pub fn sample_nearest(&self, u: f32, v: f32) -> [u8; 4] {
        if self.width == 0 || self.height == 0 || self.rgba.is_empty() {
            return [255, 255, 255, 255];
        }
        let wrap = |value: f32, size: u32| -> u32 {
            let frac = value.rem_euclid(1.0);
            ((frac * size as f32) as u32).min(size - 1)
        };
        let x = wrap(u, self.width);
        let y = wrap(v, self.height);
        let index = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.rgba[index],
            self.rgba[index + 1],
            self.rgba[index + 2],
            self.rgba[index + 3],
        ]
    }

    pub fn sample_bilinear(&self, u: f32, v: f32) -> [u8; 4] {
        if self.width <= 1 || self.height <= 1 {
            return self.sample_nearest(u, v);
        }
        let x = u.rem_euclid(1.0) * self.width as f32 - 0.5;
        let y = v.rem_euclid(1.0) * self.height as f32 - 0.5;
        let x0 = x.floor() as i32;
        let y0 = y.floor() as i32;
        let fx = x - x.floor();
        let fy = y - y.floor();
        let texel = |ix: i32, iy: i32| -> [f32; 4] {
            let wx = ix.rem_euclid(self.width as i32) as usize;
            let wy = iy.rem_euclid(self.height as i32) as usize;
            let i = (wy * self.width as usize + wx) * 4;
            [
                f32::from(self.rgba[i]),
                f32::from(self.rgba[i + 1]),
                f32::from(self.rgba[i + 2]),
                f32::from(self.rgba[i + 3]),
            ]
        };
        let c00 = texel(x0, y0);
        let c10 = texel(x0 + 1, y0);
        let c01 = texel(x0, y0 + 1);
        let c11 = texel(x0 + 1, y0 + 1);
        let mut out = [0u8; 4];
        for c in 0..4 {
            let top = c00[c] * (1.0 - fx) + c10[c] * fx;
            let bottom = c01[c] * (1.0 - fx) + c11[c] * fx;
            out[c] = (top * (1.0 - fy) + bottom * fy).clamp(0.0, 255.0) as u8;
        }
        out
    }

    /// Port of legacy `TextureLoader::UploadRGBA8888` power-of-two resize (4 sampled texels,
    /// integer average, masked pixels cleared to alpha 0 when any sample was not opaque).
    pub fn resize_pot_4tap(&self) -> TextureImage {
        if self.width.is_power_of_two() && self.height.is_power_of_two() {
            return self.clone();
        }
        let pot_w = self.width.next_power_of_two().clamp(1, 4096);
        let pot_h = self.height.next_power_of_two().clamp(1, 4096);
        let mut col1 = vec![0i32; pot_w as usize];
        let mut col2 = vec![0i32; pot_w as usize];
        for i in 0..pot_w as usize {
            col1[i] = ((i as f32 + 0.25) * (self.width as f32 / pot_w as f32)) as i32;
            col2[i] = ((i as f32 + 0.75) * (self.width as f32 / pot_w as f32)) as i32;
        }
        let mut row1 = vec![0usize; pot_h as usize];
        let mut row2 = vec![0usize; pot_h as usize];
        for i in 0..pot_h as usize {
            row1[i] = (((i as f32 + 0.25) * (self.height as f32 / pot_h as f32)) as i32) as usize
                * self.width as usize;
            row2[i] = (((i as f32 + 0.75) * (self.height as f32 / pot_h as f32)) as i32) as usize
                * self.width as usize;
        }
        let masked = self.flags & STUDIO_NF_MASKED != 0;
        let mut rgba = vec![0u8; pot_w as usize * pot_h as usize * 4];
        for y in 0..pot_h as usize {
            for x in 0..pot_w as usize {
                let c1 = col1[x].max(0) as usize;
                let c2 = col2[x].max(0) as usize;
                let r1 = row1[y];
                let r2 = row2[y];
                let i1 = (r1 + c1) * 4;
                let i2 = (r1 + c2) * 4;
                let i3 = (r2 + c1) * 4;
                let i4 = (r2 + c2) * 4;
                let out = ((y * pot_w as usize) + x) * 4;
                for c in 0..4 {
                    let a = self.rgba.get(i1 + c).copied().unwrap_or(0);
                    let b = self.rgba.get(i2 + c).copied().unwrap_or(0);
                    let cval = self.rgba.get(i3 + c).copied().unwrap_or(0);
                    let d = self.rgba.get(i4 + c).copied().unwrap_or(0);
                    rgba[out + c] =
                        ((u16::from(a) + u16::from(b) + u16::from(cval) + u16::from(d)) / 4) as u8;
                }
                if masked && rgba[out + 3] != 0xFF {
                    rgba[out + 3] = 0;
                }
            }
        }
        TextureImage {
            width: pot_w,
            height: pot_h,
            flags: self.flags,
            rgba,
        }
    }
}

pub fn convert_texture(texture: &StudioTexture, top_color: i32, bottom_color: i32) -> TextureImage {
    let mut palette = texture.data.palette;
    let mut low = 0;
    let mut mid = 0;
    let mut high = 0;
    if try_get_remap_colors(&texture.name, &mut low, &mut mid, &mut high) {
        palette_hue_replace(&mut palette, top_color, low, mid);
        if high != 0 {
            palette_hue_replace(&mut palette, bottom_color, mid + 1, high);
        }
    }
    let width = texture.data.width.max(1) as u32;
    let height = texture.data.height.max(1) as u32;
    let masked = texture.flags & STUDIO_NF_MASKED != 0;
    if masked {
        // Legacy `TextureLoader::UploadIndexed8` sets the mask palette entry to black before
        // uploading, which removes colour bleed from the transparent texel under linear filtering.
        palette.entries[255] = Rgb24 { r: 0, g: 0, b: 0 };
    }
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    for (i, &index) in texture.data.pixels.iter().enumerate() {
        if i * 4 + 4 > rgba.len() {
            break;
        }
        let entry = palette.entries[usize::from(index)];
        rgba[i * 4] = entry.r;
        rgba[i * 4 + 1] = entry.g;
        rgba[i * 4 + 2] = entry.b;
        rgba[i * 4 + 3] = if masked && index == 255 { 0 } else { 255 };
    }
    TextureImage {
        width,
        height,
        flags: texture.flags,
        rgba,
    }
}

pub fn convert_all_textures(model: &EditableStudioModel) -> Vec<TextureImage> {
    model
        .textures
        .iter()
        .map(|texture| convert_texture(texture, model.top_color, model.bottom_color))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_color_names_match_legacy_rules() {
        let (mut low, mut mid, mut high) = (0, 0, 0);
        assert!(try_get_remap_colors(
            "dm_base.bmp",
            &mut low,
            &mut mid,
            &mut high
        ));
        assert_eq!((low, mid, high), (160, 191, 223));
        let (mut low, mut mid, mut high) = (0, 0, 0);
        assert!(try_get_remap_colors(
            "Remapc01000150.bmp",
            &mut low,
            &mut mid,
            &mut high
        ));
        assert_eq!((low, mid, high), (100, 150, 0));
        assert!(!try_get_remap_colors(
            "Remapx01000150.bmp",
            &mut low,
            &mut mid,
            &mut high
        ));
        assert!(!try_get_remap_colors(
            "normal.bmp",
            &mut low,
            &mut mid,
            &mut high
        ));
    }

    #[test]
    fn palette_hue_replace_and_resize_pot() {
        let mut palette = RgbPalette {
            entries: [Rgb24 {
                r: 200,
                g: 50,
                b: 50,
            }; 256],
        };
        palette_hue_replace(&mut palette, 128, 0, 255);
        assert_eq!(palette.entries[0].r, 50);
        assert!(palette.entries[0].g > 150 && palette.entries[0].g <= 200);
        assert_eq!(palette.entries[0].b, 200);

        let image = TextureImage {
            width: 3,
            height: 2,
            flags: 0,
            rgba: vec![255; 3 * 2 * 4],
        };
        let resized = image.resize_pot_4tap();
        assert_eq!((resized.width, resized.height), (4, 2));
        assert_eq!(resized.rgba.len(), 4 * 2 * 4);
        assert_eq!(image.sample_nearest(0.5, 0.5), [255, 255, 255, 255]);
    }
}
