//! Shared offscreen render/export views used by the UI and the headless CLI/MCP layer.

use hlam_assets::texture::indexed_to_rgba;
use hlam_core::bones::{BoneTransformInfo, BoneTransformer};
use hlam_core::editable::StudioBoneController;
use hlam_core::extensions::STUDIO_MAX_POSE_PARAMETERS;
use hlam_core::flags::{STUDIO_XR, STUDIO_YR, STUDIO_ZR};
use hlam_render::{LegacyGpuRenderer, ModelPlacement, RenderImage};

use crate::AssetDocument;

/// Converts a legacy `StudioModelEntity::SetController` display value into the raw byte that
/// `BoneTransformer` expects for a bone controller.
///
/// This mirrors the legacy `SetController` mapping exactly (including rotational wrapping and
/// inverted ranges). The default preview value `0.0` for an `XR -30..30` controller maps to 127
/// (≈ 0 degrees), not to raw byte 0 (which means `start = -30°`).
pub fn legacy_controller_setting(controller: &StudioBoneController, value: f32) -> u8 {
    let mut value = f64::from(value);
    let start = f64::from(controller.start);
    let end = f64::from(controller.end);
    if controller.type_ & (STUDIO_XR | STUDIO_YR | STUDIO_ZR) != 0 {
        // Invert the value if end < start.
        if end < start {
            value = -value;
        }
        // Does the controller not wrap?
        if start + 359.0 >= end {
            let mid = (start + end) / 2.0;
            if value > mid + 180.0 {
                value -= 360.0;
            }
            if value < mid - 180.0 {
                value += 360.0;
            }
        } else {
            if value > 360.0 {
                value -= (value / 360.0).trunc() * 360.0;
            } else if value < 0.0 {
                value += ((value / -360.0) + 1.0).trunc() * 360.0;
            }
        }
    }
    if (end - start).abs() <= f64::EPSILON {
        return 0;
    }
    // C++ `(int)` truncates toward zero, matching `as i32` here.
    let setting = (255.0 * (value - start) / (end - start)) as i32;
    setting.clamp(0, 255) as u8
}

/// Builds the legacy-equivalent bone transform input for an asset, including the bone
/// controller byte mapping, scale, mouth and Xash pose parameters.
pub fn bone_transform_info(asset: &AssetDocument) -> BoneTransformInfo {
    let sequence = if asset.pose_skeleton {
        -1
    } else {
        asset.entity.sequence
    };
    let mut info = BoneTransformInfo::with_sequence(sequence, asset.entity.frame);
    info.scale = asset.entity.scale;
    // Match legacy `SetController(0..3, value)` + `GetRenderInfo()` controller bytes.
    for index in 0..4 {
        if let Some(controller) = asset
            .editable
            .bone_controllers
            .iter()
            .find(|controller| controller.index == index as i32)
        {
            info.controllers[index] =
                legacy_controller_setting(controller, asset.entity.controllers[index]);
        }
    }
    let pose_count = asset
        .editable
        .pose_parameters
        .len()
        .min(STUDIO_MAX_POSE_PARAMETERS);
    info.pose_parameter_count = pose_count as i32;
    for (index, pose) in asset
        .editable
        .pose_parameters
        .iter()
        .enumerate()
        .take(pose_count)
    {
        info.pose_parameters[index] = pose.value;
    }
    info.mouth = asset.entity.mouth.round().clamp(0.0, 255.0) as u8;
    info
}

/// Renders the selected texture fitted into the viewport (legacy "Texture" scene).
pub fn render_texture_view(
    asset: &AssetDocument,
    texture_index: usize,
    width: u32,
    height: u32,
) -> RenderImage {
    let width = width.max(1);
    let height = height.max(1);
    let mut out = RenderImage::new(width, height);
    let bg = asset.scene.background_color;
    out.clear([
        (bg[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (bg[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (bg[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        255,
    ]);
    let Some(texture) = asset.editable.textures.get(texture_index) else {
        return out;
    };
    let (tw, th, rgba) = indexed_to_rgba(&texture.data);
    let tw = tw.max(1);
    let th = th.max(1);
    let scale = ((width as f32 / tw as f32).min(height as f32 / th as f32) * 0.92).max(1e-3);
    let dw = (tw as f32 * scale).round().max(1.0) as i32;
    let dh = (th as f32 * scale).round().max(1.0) as i32;
    let x0 = (width as i32 - dw) / 2;
    let y0 = (height as i32 - dh) / 2;
    for dy in 0..dh {
        let sy = (((dy as f32 + 0.5) / scale).floor() as u32).min(th - 1);
        for dx in 0..dw {
            let sx = (((dx as f32 + 0.5) / scale).floor() as u32).min(tw - 1);
            let src = ((sy * tw + sx) * 4) as usize;
            if let Some(px) = rgba.get(src..src + 4) {
                out.set_pixel(x0 + dx, y0 + dy, [px[0], px[1], px[2], 255]);
            }
        }
    }
    out
}

/// Renders the active view (3D scene or texture view) at `width` x `height`.
///
/// `transparent` overrides the scene transparent-background flag when provided (the GUI uses
/// the "transparent screenshots" setting; MCP passes the render override or `None`).
pub fn render_asset_view(
    asset: &AssetDocument,
    texture_index: usize,
    transparent: Option<bool>,
    width: u32,
    height: u32,
) -> Result<RenderImage, String> {
    render_asset_view_with_polygons(asset, texture_index, transparent, width, height)
        .map(|(image, _)| image)
}

/// Same as [`render_asset_view`] and also returns the number of model triangles drawn
/// (`LegacyGpuRenderer::drawn_polygons`).
pub fn render_asset_view_with_polygons(
    asset: &AssetDocument,
    texture_index: usize,
    transparent: Option<bool>,
    width: u32,
    height: u32,
) -> Result<(RenderImage, u32), String> {
    let width = width.max(1);
    let height = height.max(1);
    if asset.view_texture {
        return Ok((render_texture_view(asset, texture_index, width, height), 0));
    }
    let mut renderer =
        LegacyGpuRenderer::new().map_err(|err| format!("GPU renderer unavailable: {err}"))?;
    render_asset_view_with_renderer(
        &mut renderer,
        asset,
        texture_index,
        transparent,
        width,
        height,
    )
}

/// Same as [`render_asset_view_with_polygons`], reusing a caller-owned renderer. Used by
/// persistent sessions (MCP/CLI batch) so GPU resources are initialized once per process.
pub fn render_asset_view_with_renderer(
    renderer: &mut LegacyGpuRenderer,
    asset: &AssetDocument,
    texture_index: usize,
    transparent: Option<bool>,
    width: u32,
    height: u32,
) -> Result<(RenderImage, u32), String> {
    let width = width.max(1);
    let height = height.max(1);
    if asset.view_texture {
        return Ok((render_texture_view(asset, texture_index, width, height), 0));
    }
    let info = bone_transform_info(asset);
    let mut transformer = BoneTransformer::new();
    let bones = transformer.set_up_bones(&asset.editable, &info)[..].to_vec();
    let mut camera = asset.camera;
    camera.set_window_size(width, height);
    let mut origin = asset.entity.origin;
    if asset.camera_kind == crate::CameraKind::FirstPerson {
        origin.z -= 1.0;
    }
    let placement = ModelPlacement {
        origin,
        angles: asset.entity.angles,
        transparency: asset.entity.transparency,
        bodygroup: asset.entity.bodygroup,
        skin: asset.entity.skin,
    };
    let mut scene = asset.scene.clone();
    if let Some(transparent) = transparent {
        scene.transparent_background = transparent;
    }
    renderer.set_background_image(
        asset.background.image.as_ref(),
        asset.background.show_background,
        asset.background.fit,
    );
    let mut out = RenderImage::new(width, height);
    renderer.render_into_with_placement(
        &asset.editable,
        &bones,
        &camera,
        &scene,
        placement,
        width,
        height,
        &mut out,
    )?;
    Ok((out, renderer.drawn_polygons()))
}

/// Persistent GPU renderer cache for headless sessions (MCP server, CLI batch).
#[derive(Default)]
pub struct RenderEngine {
    renderer: Option<LegacyGpuRenderer>,
}

impl RenderEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn render_asset_view_with_polygons(
        &mut self,
        asset: &AssetDocument,
        texture_index: usize,
        transparent: Option<bool>,
        width: u32,
        height: u32,
    ) -> Result<(RenderImage, u32), String> {
        if asset.view_texture {
            return Ok((
                render_texture_view(asset, texture_index, width.max(1), height.max(1)),
                0,
            ));
        }
        if self.renderer.is_none() {
            self.renderer = Some(
                LegacyGpuRenderer::new()
                    .map_err(|err| format!("GPU renderer unavailable: {err}"))?,
            );
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return Err("GPU renderer unavailable".to_string());
        };
        render_asset_view_with_renderer(renderer, asset, texture_index, transparent, width, height)
    }
}

fn sample_indexed(data: &hlam_core::editable::StudioTextureData, u: f32, v: f32) -> [u8; 4] {
    let w = data.width.max(1) as usize;
    let h = data.height.max(1) as usize;
    let x = ((u.clamp(0.0, 0.9999) * w as f32) as usize).min(w - 1);
    let y = ((v.clamp(0.0, 0.9999) * h as f32) as usize).min(h - 1);
    let index = data.pixels.get(y * w + x).copied().unwrap_or(0) as usize;
    let entry = data
        .palette
        .entries
        .get(index)
        .copied()
        .unwrap_or(hlam_core::format::Rgb24 { r: 0, g: 0, b: 0 });
    [entry.r, entry.g, entry.b, 255]
}

fn draw_line(
    image: &mut RenderImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: [u8; 4],
    thick: i32,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut error = dx + dy;
    loop {
        for oy in -thick..=thick {
            for ox in -thick..=thick {
                image.blend_pixel(x0 + ox, y0 + oy, color, false);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * error;
        if e2 >= dy {
            error += dy;
            x0 += sx;
        }
        if e2 <= dx {
            error += dx;
            y0 += sy;
        }
    }
}

/// Builds the UV preview/export image for the selected texture (all meshes mapped to it).
pub fn build_uv_map_image(
    asset: &AssetDocument,
    texture_index: usize,
    image_scale: f32,
    line_width: f32,
) -> Option<RenderImage> {
    let texture = asset.editable.textures.get(texture_index)?;
    let width = texture.data.width.max(1) as u32;
    let height = texture.data.height.max(1) as u32;
    let out_w = ((width as f32 * image_scale).ceil() as u32).clamp(16, 2048);
    let out_h = ((height as f32 * image_scale).ceil() as u32).clamp(16, 2048);
    let mut image = RenderImage::new(out_w, out_h);
    for y in 0..out_h {
        for x in 0..out_w {
            let u = (x as f32 + 0.5) / out_w as f32;
            let v = (y as f32 + 0.5) / out_h as f32;
            let color = sample_indexed(&texture.data, u, v);
            image.set_pixel(x as i32, y as i32, color);
        }
    }
    let thick = ((line_width.max(0.5) * image_scale).round() as i32).clamp(0, 3);
    let line_color = [255, 255, 0, 255];
    let skin_refs: Vec<i16> = asset
        .editable
        .skin_families
        .first()
        .cloned()
        .unwrap_or_default();
    for bodypart in &asset.editable.bodyparts {
        for submodel in &bodypart.models {
            for mesh in &submodel.meshes {
                let mapped = skin_refs
                    .get(usize::try_from(mesh.skin_ref).unwrap_or(usize::MAX))
                    .copied()
                    .unwrap_or(0);
                if mapped as usize != texture_index || mesh.triangles.is_empty() {
                    continue;
                }
                let mut offset = 0usize;
                while offset < mesh.triangles.len() {
                    let count = mesh.triangles[offset] as i32;
                    offset += 1;
                    let vertex_count = count.unsigned_abs() as usize;
                    if vertex_count == 0 || offset + vertex_count * 4 > mesh.triangles.len() {
                        break;
                    }
                    let mut points = Vec::with_capacity(vertex_count);
                    for v in 0..vertex_count {
                        let base = offset + v * 4;
                        let s = mesh.triangles[base + 2] as f32 / texture.data.width.max(1) as f32;
                        let t = mesh.triangles[base + 3] as f32 / texture.data.height.max(1) as f32;
                        points.push((
                            (s.clamp(0.0, 1.0) * out_w as f32) as i32,
                            (t.clamp(0.0, 1.0) * out_h as f32) as i32,
                        ));
                    }
                    offset += vertex_count * 4;
                    if points.len() >= 3 {
                        for i in 1..points.len() - 1 {
                            let (a, b, c) = (points[0], points[i], points[i + 1]);
                            draw_line(&mut image, a.0, a.1, b.0, b.1, line_color, thick);
                            draw_line(&mut image, b.0, b.1, c.0, c.1, line_color, thick);
                            draw_line(&mut image, c.0, c.1, a.0, a.1, line_color, thick);
                        }
                    }
                }
            }
        }
    }
    Some(image)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use glam::{Vec3, Vec4};
    use hlam_assets::UndoStack;
    use hlam_core::editable::{
        EditableStudioModel, StudioBone, StudioBoneAxisData, StudioBoneController, StudioSequence,
    };
    use hlam_core::extensions::StudioPoseParam;
    use hlam_core::ids::BoneControllerId;
    use hlam_render::camera::StudioCamera;
    use hlam_render::scene::SceneState;

    use crate::{AssetId, BackgroundState, CameraKind, EntityState};

    fn controller(kind: i32, start: f32, end: f32) -> StudioBoneController {
        StudioBoneController {
            type_: kind,
            start,
            end,
            rest: 0,
            index: 0,
        }
    }

    #[test]
    fn controller_settings_match_legacy_set_controller_mapping() {
        let c = controller(STUDIO_XR, -30.0, 30.0);
        // The default preview value 0.0 must map to byte 127 (about 0 degrees), not byte 0.
        assert_eq!(legacy_controller_setting(&c, 0.0), 127);
        assert_eq!(legacy_controller_setting(&c, 30.0), 255);
        assert_eq!(legacy_controller_setting(&c, -30.0), 0);
        assert_eq!(legacy_controller_setting(&c, 120.0), 255);
        assert_eq!(legacy_controller_setting(&c, -120.0), 0);
        // Inverted range flips the value before mapping.
        let inverted = controller(STUDIO_XR, 30.0, -30.0);
        assert_eq!(legacy_controller_setting(&inverted, 30.0), 255);
        // A translation controller maps through the same linear range.
        let translation = controller(hlam_core::flags::STUDIO_X, -10.0, 10.0);
        assert_eq!(legacy_controller_setting(&translation, 0.0), 127);
        assert_eq!(legacy_controller_setting(&translation, 10.0), 255);
        // Degenerate range cannot divide by zero.
        let degenerate = controller(hlam_core::flags::STUDIO_X, 5.0, 5.0);
        assert_eq!(legacy_controller_setting(&degenerate, 5.0), 0);
    }

    fn controller_asset() -> AssetDocument {
        let mut editable = EditableStudioModel::new();
        let mut axes = std::array::from_fn(|_| StudioBoneAxisData::default());
        axes[3].controller = Some(BoneControllerId(0));
        editable.bones.push(StudioBone {
            name: "root".to_string(),
            parent: None,
            flags: 0,
            axes,
        });
        editable
            .bone_controllers
            .push(controller(STUDIO_XR, -30.0, 30.0));
        editable.sequences.push(StudioSequence {
            num_frames: 1,
            ..StudioSequence::default()
        });
        editable.pose_parameters.push(StudioPoseParam {
            name: "body".to_string(),
            start: 0.0,
            end: 1.0,
            value: 0.75,
            ..StudioPoseParam::default()
        });
        AssetDocument {
            id: AssetId(0),
            path: PathBuf::from("controller-test.mdl"),
            editable,
            original_bones: Vec::new(),
            entity: EntityState::default(),
            scene: SceneState::default(),
            background: BackgroundState::default(),
            camera: StudioCamera::default(),
            camera_target: Vec3::ZERO,
            camera_kind: CameraKind::ArcBall,
            arcball_camera: StudioCamera::default(),
            free_look_camera: StudioCamera::default(),
            first_person_camera: StudioCamera::default(),
            view_texture: false,
            pose_skeleton: false,
            modified: false,
            selection: 0,
            undo: UndoStack::new(),
        }
    }

    #[test]
    fn bone_transform_info_applies_default_controller_as_neutral_rotation() {
        let asset = controller_asset();
        let info = bone_transform_info(&asset);
        assert_eq!(info.controllers[0], 127);
        assert_eq!(info.pose_parameter_count, 1);
        assert_eq!(info.pose_parameters[0], 0.75);
        let mut transformer = BoneTransformer::new();
        let bones = transformer.set_up_bones(&asset.editable, &info);
        // With the legacy mapping the default controller value yields ~0 degrees, not -30.
        let rotated = bones[0] * Vec4::new(0.0, 1.0, 0.0, 1.0);
        let offset = rotated.truncate().distance(Vec3::Y);
        assert!(
            offset < 0.01,
            "default controller rotated the bone by {offset}"
        );
    }

    #[test]
    fn bone_transform_info_keeps_explicit_controller_rotation() {
        let mut asset = controller_asset();
        asset.entity.controllers[0] = 30.0;
        let info = bone_transform_info(&asset);
        assert_eq!(info.controllers[0], 255);
        let mut transformer = BoneTransformer::new();
        let bones = transformer.set_up_bones(&asset.editable, &info);
        let rotated = bones[0] * Vec4::new(0.0, 1.0, 0.0, 1.0);
        // +30 degrees around X: Y rotates away from (0, 1, 0).
        assert!(
            rotated.truncate().distance(Vec3::Y) > 0.4,
            "explicit controller value had no effect"
        );
    }
}
