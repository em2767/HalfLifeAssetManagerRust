//! Background image support for the legacy GPU renderer (legacy `BackgroundEntity`).
//!
//! The image is decoded once (PNG/BMP/JPEG/WebP via [`RenderImage`]) and carries a content
//! fingerprint so the renderer only re-uploads its GPU texture when the image changes.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

use crate::RenderImage;

/// How the background image is mapped onto the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackgroundFit {
    /// Fill the whole viewport, distorting the image (legacy `DrawBackground` behaviour).
    #[default]
    Stretch,
    /// Keep the image's aspect ratio, centred; remaining bars show the background color.
    Contain,
}

impl BackgroundFit {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stretch => "Stretch",
            Self::Contain => "Keep Aspect",
        }
    }
}

/// Decoded straight-alpha RGBA8 background image (top-left origin).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    id: u64,
}

impl BackgroundImage {
    pub fn from_render_image(image: RenderImage) -> Self {
        let width = image.width.max(1);
        let height = image.height.max(1);
        let pixels = image.pixels;
        let mut hasher = DefaultHasher::new();
        width.hash(&mut hasher);
        height.hash(&mut hasher);
        pixels.hash(&mut hasher);
        let id = hasher.finish();
        Self {
            width,
            height,
            pixels,
            id,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        RenderImage::from_bytes(bytes)
            .map(Self::from_render_image)
            .ok_or_else(|| "unsupported or corrupt image data".to_string())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes =
            std::fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        Self::from_bytes(&bytes).map_err(|err| format!("{}: {err}", path.display()))
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Content fingerprint used by the renderer to cache the uploaded GPU texture.
    pub fn id(&self) -> u64 {
        self.id
    }
}

/// Destination rectangle `[x, y, width, height]` in viewport pixels for a background image.
pub fn fit_background_rect(
    fit: BackgroundFit,
    image_w: u32,
    image_h: u32,
    view_w: f32,
    view_h: f32,
) -> [f32; 4] {
    let view_w = view_w.max(1.0);
    let view_h = view_h.max(1.0);
    let iw = image_w.max(1) as f32;
    let ih = image_h.max(1) as f32;
    match fit {
        BackgroundFit::Stretch => [0.0, 0.0, view_w, view_h],
        BackgroundFit::Contain => {
            let scale = (view_w / iw).min(view_h / ih);
            let w = (iw * scale).max(1.0).min(view_w);
            let h = (ih * scale).max(1.0).min(view_h);
            [(view_w - w) * 0.5, (view_h - h) * 0.5, w, h]
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn fit_rect_stretches_or_keeps_aspect() {
        assert_eq!(
            fit_background_rect(BackgroundFit::Stretch, 200, 100, 800.0, 600.0),
            [0.0, 0.0, 800.0, 600.0]
        );
        let wide = fit_background_rect(BackgroundFit::Contain, 200, 100, 800.0, 600.0);
        assert_eq!(wide, [0.0, 100.0, 800.0, 400.0]);
        let tall = fit_background_rect(BackgroundFit::Contain, 100, 200, 800.0, 600.0);
        assert_eq!(tall, [250.0, 0.0, 300.0, 600.0]);
        let odd = fit_background_rect(BackgroundFit::Contain, 1, 1, 0.0, 0.0);
        assert!(odd.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn background_image_loads_supported_formats_and_fingerprints_content() {
        let mut image = RenderImage::new(2, 2);
        image.set_pixel(0, 0, [255, 0, 0, 255]);
        image.set_pixel(1, 1, [0, 0, 255, 255]);
        let png = image.to_png();
        let decoded = BackgroundImage::from_bytes(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
        assert_eq!(decoded.pixels(), image.pixels.as_slice());
        assert_eq!(
            decoded.id(),
            BackgroundImage::from_render_image(image.clone()).id()
        );
        let mut other = image.clone();
        other.set_pixel(0, 0, [0, 255, 0, 255]);
        assert_ne!(decoded.id(), BackgroundImage::from_render_image(other).id());
        assert!(BackgroundImage::from_bytes(b"not an image").is_err());
        assert!(BackgroundImage::load(Path::new("missing-background.png")).is_err());
    }
}
