//! Offscreen RGBA8 image, PNG capture (with or without alpha, T4.7) and multi-format
//! import/export (PNG/BMP/JPEG/WebP) for textures, UV maps and screenshots.

use std::path::Path;

use crate::png::encode_rgba8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderImage {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha RGBA8 pixels, top-left origin.
    pub pixels: Vec<u8>,
}

impl RenderImage {
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            width,
            height,
            pixels: vec![0u8; width as usize * height as usize * 4],
        }
    }

    pub fn clear(&mut self, rgba: [u8; 4]) {
        for px in self.pixels.as_chunks_mut::<4>().0 {
            *px = rgba;
        }
    }

    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels[index..index + 4].copy_from_slice(&rgba);
    }

    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.pixels[index],
            self.pixels[index + 1],
            self.pixels[index + 2],
            self.pixels[index + 3],
        ]
    }

    pub fn blend_pixel(&mut self, x: i32, y: i32, rgba: [u8; 4], additive: bool) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        let dst = &mut self.pixels[index..index + 4];
        if additive {
            for c in 0..3 {
                dst[c] = dst[c].saturating_add(((rgba[c] as u16 * rgba[3] as u16) / 255) as u8);
            }
        } else {
            let a = u16::from(rgba[3]);
            for c in 0..3 {
                let blended = (u16::from(rgba[c]) * a + u16::from(dst[c]) * (255 - a)) / 255;
                dst[c] = blended as u8;
            }
            if rgba[3] > dst[3] {
                dst[3] = rgba[3];
            }
        }
    }

    pub fn to_png(&self) -> Vec<u8> {
        encode_rgba8(self.width, self.height, &self.pixels)
    }

    pub fn save_png(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_png())
    }

    pub fn from_png(bytes: &[u8]) -> Option<Self> {
        let (width, height, pixels) = crate::png::decode_rgba8(bytes)?;
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Decodes PNG, BMP, JPEG or WebP bytes into straight-alpha RGBA8 pixels.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let image = image::load_from_memory(bytes).ok()?.to_rgba8();
        let (width, height) = image.dimensions();
        Some(Self {
            width,
            height,
            pixels: image.into_raw(),
        })
    }

    /// Encodes the image to bytes in the requested format (png, bmp, jpg/jpeg, webp).
    /// WebP export is lossless; JPEG drops the alpha channel.
    pub fn encode(&self, format: &str) -> Result<Vec<u8>, String> {
        let format = format.to_ascii_lowercase();
        let width = self.width.max(1);
        let height = self.height.max(1);
        let expected = width as usize * height as usize * 4;
        if self.pixels.len() != expected {
            return Err(format!(
                "invalid image buffer: expected {expected} bytes, got {}",
                self.pixels.len()
            ));
        }
        let rgba = image::RgbaImage::from_raw(width, height, self.pixels.clone())
            .ok_or_else(|| "invalid image buffer".to_string())?;
        let mut bytes = std::io::Cursor::new(Vec::new());
        let result = match format.as_str() {
            "png" => {
                image::DynamicImage::ImageRgba8(rgba).write_to(&mut bytes, image::ImageFormat::Png)
            }
            "bmp" => {
                image::DynamicImage::ImageRgba8(rgba).write_to(&mut bytes, image::ImageFormat::Bmp)
            }
            "jpg" | "jpeg" => {
                let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
                image::DynamicImage::ImageRgb8(rgb).write_to(&mut bytes, image::ImageFormat::Jpeg)
            }
            "webp" => {
                let encoder = image::codecs::webp::WebPEncoder::new_lossless(
                    std::io::BufWriter::new(&mut bytes),
                );
                encoder.encode(
                    rgba.as_raw(),
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )
            }
            other => {
                return Err(format!(
                    "unsupported image format: {}",
                    if other.is_empty() { "(none)" } else { other }
                ));
            }
        };
        result.map_err(|err| err.to_string())?;
        Ok(bytes.into_inner())
    }

    /// Saves the image using the format implied by the path extension (png, bmp, jpg/jpeg,
    /// webp). WebP export is lossless; JPEG drops the alpha channel.
    pub fn save_image(&self, path: &Path) -> Result<(), String> {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let bytes = self.encode(&ext)?;
        std::fs::write(path, bytes).map_err(|err| err.to_string())
    }

    /// Whether every pixel is fully transparent (used for alpha capture checks).
    pub fn is_fully_transparent(&self) -> bool {
        self.pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 0)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn sample() -> RenderImage {
        let mut image = RenderImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                image.set_pixel(x, y, [(x * 60) as u8, (y * 60) as u8, 128, 255]);
            }
        }
        image
    }

    #[test]
    fn image_formats_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "hlam-image-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let image = sample();
        for (ext, lossless) in [("png", true), ("bmp", true), ("webp", true), ("jpg", false)] {
            let path = dir.join(format!("sample.{ext}"));
            image.save_image(&path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let decoded = RenderImage::from_bytes(&bytes).unwrap();
            assert_eq!((decoded.width, decoded.height), (4, 4), "{ext}");
            if lossless {
                assert_eq!(decoded.pixels, image.pixels, "{ext}");
            }
        }
        assert!(RenderImage::from_bytes(b"not an image").is_none());
        assert!(image.save_image(&dir.join("sample.xyz")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
