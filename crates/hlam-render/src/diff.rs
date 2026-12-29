//! Image diff metrics: global luminance SSIM, changed pixel percentage and diff image (T4.9).

use crate::image::RenderImage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffStats {
    pub ssim: f64,
    pub changed_pixel_percent: f64,
    pub changed_pixels: usize,
    pub max_channel_diff: u8,
}

fn luminance(px: &[u8]) -> f64 {
    (0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2])) / 255.0
}

/// Compares two same-sized RGBA8 images. A pixel counts as changed when any channel differs by more
/// than `channel_threshold` (default 8 in `compare_images`).
pub fn compare_images_with_threshold(
    reference: &RenderImage,
    actual: &RenderImage,
    channel_threshold: u8,
) -> Result<(DiffStats, RenderImage), String> {
    compare_images_with_tolerance(reference, actual, channel_threshold, 0)
}

/// Compares two same-sized RGBA8 images, allowing each pixel in `actual` to match any pixel in
/// `reference` within `radius` pixels. A small radius absorbs the one-pixel edge differences
/// between hardware rasterizers and software fallbacks (WARP, lavapipe) without hiding geometry
/// or color regressions. `compare_images` uses a radius of 1.
pub fn compare_images_with_tolerance(
    reference: &RenderImage,
    actual: &RenderImage,
    channel_threshold: u8,
    radius: u32,
) -> Result<(DiffStats, RenderImage), String> {
    if reference.width != actual.width || reference.height != actual.height {
        return Err(format!(
            "size mismatch: reference {}x{} vs actual {}x{}",
            reference.width, reference.height, actual.width, actual.height
        ));
    }
    let width = reference.width as usize;
    let height = reference.height as usize;
    let count = width * height;
    if count == 0 {
        return Err("empty images".to_string());
    }
    let luma_ref: Vec<f64> = reference
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| luminance(px))
        .collect();
    let luma_act: Vec<f64> = actual
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| luminance(px))
        .collect();
    let n = count as f64;
    let mean_ref = luma_ref.iter().sum::<f64>() / n;
    let mean_act = luma_act.iter().sum::<f64>() / n;
    let var_ref = luma_ref.iter().map(|v| (v - mean_ref).powi(2)).sum::<f64>() / n;
    let var_act = luma_act.iter().map(|v| (v - mean_act).powi(2)).sum::<f64>() / n;
    let cov = luma_ref
        .iter()
        .zip(luma_act.iter())
        .map(|(a, b)| (a - mean_ref) * (b - mean_act))
        .sum::<f64>()
        / n;
    let c1 = 0.01f64.powi(2);
    let c2 = 0.03f64.powi(2);
    let ssim = ((2.0 * mean_ref * mean_act + c1) * (2.0 * cov + c2))
        / ((mean_ref.powi(2) + mean_act.powi(2) + c1) * (var_ref + var_act + c2));

    let ref_pixels = reference.pixels.as_chunks::<4>().0;
    let act_pixels = actual.pixels.as_chunks::<4>().0;
    let channel_diff =
        |r: &[u8; 4], a: &[u8; 4]| -> u8 { (0..4).map(|c| r[c].abs_diff(a[c])).max().unwrap_or(0) };
    let mut changed_pixels = 0usize;
    let mut max_channel_diff = 0u8;
    let mut diff = RenderImage::new(reference.width, reference.height);
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let r = &ref_pixels[index];
            let a = &act_pixels[index];
            let mut max_diff = channel_diff(r, a);
            let mut changed = max_diff > channel_threshold;
            if changed && radius > 0 {
                let y0 = y.saturating_sub(radius as usize);
                let y1 = (y + radius as usize).min(height - 1);
                let x0 = x.saturating_sub(radius as usize);
                let x1 = (x + radius as usize).min(width - 1);
                let mut best = max_diff;
                'search: for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        best = best.min(channel_diff(&ref_pixels[ny * width + nx], a));
                        if best <= channel_threshold {
                            break 'search;
                        }
                    }
                }
                max_diff = best;
                changed = max_diff > channel_threshold;
            }
            max_channel_diff = max_channel_diff.max(max_diff);
            let px = if changed {
                changed_pixels += 1;
                [255, 0, 0, 255]
            } else {
                let dim = |value: u8| (u16::from(value) / 3) as u8;
                [dim(r[0]), dim(r[1]), dim(r[2]), 255]
            };
            let out = index * 4;
            diff.pixels[out..out + 4].copy_from_slice(&px);
        }
    }
    let stats = DiffStats {
        ssim,
        changed_pixel_percent: changed_pixels as f64 * 100.0 / n,
        changed_pixels,
        max_channel_diff,
    };
    Ok((stats, diff))
}

/// Compares two same-sized RGBA8 images with a one-pixel neighborhood tolerance for rasterizer
/// edge differences.
pub fn compare_images(
    reference: &RenderImage,
    actual: &RenderImage,
) -> Result<(DiffStats, RenderImage), String> {
    compare_images_with_tolerance(reference, actual, 8, 1)
}

/// Visual-regression pass criteria. References are rendered on a hardware GPU while CI may run on
/// WARP (Windows) or lavapipe (Linux), whose edge rasterization differs by a handful of pixels.
/// The one-pixel neighborhood in `compare_images` absorbs those differences; the limits below
/// still catch real geometry, texture, overlay and color regressions.
pub fn passes(stats: &DiffStats) -> bool {
    stats.ssim >= 0.95 && stats.changed_pixel_percent <= 0.1 && stats.max_channel_diff <= 64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_images_score_perfect_ssim() {
        let mut img = RenderImage::new(8, 8);
        img.clear([10, 20, 30, 255]);
        let (stats, diff) = compare_images(&img, &img).expect("compare");
        assert!((stats.ssim - 1.0).abs() < 1e-9);
        assert_eq!(stats.changed_pixel_percent, 0.0);
        assert_eq!(stats.max_channel_diff, 0);
        assert!(passes(&stats));
        assert_eq!(diff.width, 8);
        assert_eq!(diff.get_pixel(0, 0), [3, 6, 10, 255]);
    }

    #[test]
    fn differing_pixels_are_measured_and_marked_red() {
        let mut a = RenderImage::new(4, 4);
        a.clear([0, 0, 0, 255]);
        let mut b = a.clone();
        b.set_pixel(1, 1, [255, 255, 255, 255]);
        let (stats, diff) = compare_images(&a, &b).expect("compare");
        assert_eq!(stats.changed_pixels, 1);
        assert!((stats.changed_pixel_percent - 100.0 / 16.0).abs() < 1e-6);
        assert!(stats.ssim < 1.0);
        assert_eq!(stats.max_channel_diff, 255);
        assert_eq!(diff.get_pixel(1, 1), [255, 0, 0, 255]);
        assert!(compare_images(&a, &RenderImage::new(2, 2)).is_err());
    }

    #[test]
    fn one_pixel_edge_shifts_are_tolerated() {
        let mut reference = RenderImage::new(8, 8);
        reference.clear([0, 0, 0, 255]);
        reference.set_pixel(2, 2, [255, 255, 255, 255]);
        let mut shifted = RenderImage::new(8, 8);
        shifted.clear([0, 0, 0, 255]);
        shifted.set_pixel(3, 2, [255, 255, 255, 255]);
        let (stats, _) = compare_images(&reference, &shifted).expect("compare");
        assert_eq!(stats.changed_pixels, 0);
        assert_eq!(stats.max_channel_diff, 0);

        let mut far = RenderImage::new(8, 8);
        far.clear([0, 0, 0, 255]);
        far.set_pixel(5, 5, [255, 255, 255, 255]);
        let (stats, _) = compare_images(&reference, &far).expect("compare");
        assert!(stats.changed_pixels > 0);
        assert!(!passes(&stats));
    }
}
