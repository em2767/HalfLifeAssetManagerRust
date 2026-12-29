//! Logical scene state (T3.6): colors, sky light, ground/background and display flags.

use glam::Vec3;

pub use hlam_core::flags::{
    STUDIO_NF_ADDITIVE, STUDIO_NF_CHROME, STUDIO_NF_FLATSHADE, STUDIO_NF_FULLBRIGHT,
    STUDIO_NF_MASKED,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub direction: Vec3,
    pub color: Vec3,
    pub ambient: u8,
    pub shade: u8,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            direction: Vec3::new(0.0, 0.0, -1.0),
            color: Vec3::ONE,
            ambient: 32,
            shade: 192,
        }
    }
}

impl Light {
    pub fn normalized_direction(&self) -> Vec3 {
        let length = self.direction.length();
        if length > 0.0 {
            self.direction / length
        } else {
            Vec3::new(0.0, 0.0, -1.0)
        }
    }

    pub fn ambient_factor(&self) -> f32 {
        f32::from(self.ambient) / 255.0
    }

    pub fn shade_factor(&self) -> f32 {
        f32::from(self.shade) / 255.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderMode {
    Wireframe,
    FlatShaded,
    SmoothShaded,
    #[default]
    TextureShaded,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneState {
    pub sky_light: Light,
    /// RGBA background color (alpha < 1 enables transparent captures when enabled).
    pub background_color: [f32; 4],
    pub transparent_background: bool,
    pub render_mode: RenderMode,
    pub show_ground: bool,
    pub ground_origin: [f32; 3],
    pub ground_color: [u8; 3],
    pub ground_alpha: f32,
    pub ground_length: f32,
    pub ground_texture_repeat: f32,
    pub show_origin: bool,
    pub show_axes: bool,
    pub show_bones: bool,
    pub show_hitboxes: bool,
    pub show_attachments: bool,
    pub show_eye_position: bool,
    pub show_bbox: bool,
    pub show_cbox: bool,
    pub show_normals: bool,
    pub show_wireframe_overlay: bool,
    pub show_crosshair: bool,
    pub show_shadow: bool,
    pub fix_shadow_z_fighting: bool,
    pub show_player_hitbox: bool,
    pub show_guidelines: bool,
    pub show_offscreen_areas: bool,
    pub enable_backface_culling: bool,
    pub wireframe_color: [f32; 3],
    pub aspect_ratio: [f32; 2],
    pub wireframe_overlay: bool,
    pub chromify_textures: bool,
    pub colors_by_attachment: bool,
    pub sequence_auto_advance: bool,
}

impl Default for SceneState {
    fn default() -> Self {
        Self {
            sky_light: Light::default(),
            background_color: [63.0 / 255.0, 127.0 / 255.0, 127.0 / 255.0, 1.0],
            transparent_background: false,
            render_mode: RenderMode::TextureShaded,
            show_ground: true,
            ground_origin: [0.0, 0.0, 0.0],
            ground_color: [216, 216, 175],
            ground_alpha: 178.0 / 255.0,
            ground_length: 100.0,
            ground_texture_repeat: 16.0,
            show_origin: false,
            show_axes: false,
            show_bones: false,
            show_hitboxes: false,
            show_attachments: false,
            show_eye_position: false,
            show_bbox: false,
            show_cbox: false,
            show_normals: false,
            show_wireframe_overlay: false,
            show_crosshair: false,
            show_shadow: false,
            fix_shadow_z_fighting: false,
            show_player_hitbox: false,
            show_guidelines: false,
            show_offscreen_areas: true,
            enable_backface_culling: true,
            wireframe_color: [1.0, 0.0, 0.0],
            aspect_ratio: [16.0, 9.0],
            wireframe_overlay: false,
            chromify_textures: false,
            colors_by_attachment: false,
            sequence_auto_advance: true,
        }
    }
}

impl SceneState {
    pub fn clear_color(&self) -> [f32; 4] {
        if self.transparent_background {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            self.background_color
        }
    }

    pub fn lighting_for(&self, normal: Vec3, fullbright: bool) -> Vec3 {
        if fullbright {
            return Vec3::ONE;
        }
        let ambient = self.sky_light.ambient_factor();
        let shade = self.sky_light.shade_factor();
        let light_dir = self.sky_light.normalized_direction();
        let n = normal.normalize_or_zero();
        let dot = (-n.dot(light_dir)).max(0.0);
        let value = ambient + shade * dot;
        self.sky_light.color * value
    }

    pub fn toggle_flag(&mut self, flag: DisplayFlag) {
        match flag {
            DisplayFlag::Ground => self.show_ground = !self.show_ground,
            DisplayFlag::Bones => self.show_bones = !self.show_bones,
            DisplayFlag::Hitboxes => self.show_hitboxes = !self.show_hitboxes,
            DisplayFlag::Attachments => self.show_attachments = !self.show_attachments,
            DisplayFlag::Bbox => self.show_bbox = !self.show_bbox,
            DisplayFlag::Cbox => self.show_cbox = !self.show_cbox,
            DisplayFlag::Normals => self.show_normals = !self.show_normals,
            DisplayFlag::Axes => self.show_axes = !self.show_axes,
            DisplayFlag::Origin => self.show_origin = !self.show_origin,
            DisplayFlag::Crosshair => self.show_crosshair = !self.show_crosshair,
            DisplayFlag::WireframeOverlay => {
                self.show_wireframe_overlay = !self.show_wireframe_overlay
            }
            DisplayFlag::EyePosition => self.show_eye_position = !self.show_eye_position,
            DisplayFlag::Shadow => self.show_shadow = !self.show_shadow,
        }
    }

    pub fn reset_display_flags(&mut self) {
        let defaults = Self::default();
        self.show_ground = defaults.show_ground;
        self.show_origin = defaults.show_origin;
        self.show_axes = defaults.show_axes;
        self.show_bones = defaults.show_bones;
        self.show_hitboxes = defaults.show_hitboxes;
        self.show_attachments = defaults.show_attachments;
        self.show_eye_position = defaults.show_eye_position;
        self.show_bbox = defaults.show_bbox;
        self.show_cbox = defaults.show_cbox;
        self.show_normals = defaults.show_normals;
        self.show_wireframe_overlay = defaults.show_wireframe_overlay;
        self.show_crosshair = defaults.show_crosshair;
        self.show_shadow = defaults.show_shadow;
        self.fix_shadow_z_fighting = defaults.fix_shadow_z_fighting;
        self.show_player_hitbox = defaults.show_player_hitbox;
        self.show_guidelines = defaults.show_guidelines;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayFlag {
    Ground,
    Bones,
    Hitboxes,
    Attachments,
    Bbox,
    Cbox,
    Normals,
    Axes,
    Origin,
    Crosshair,
    WireframeOverlay,
    EyePosition,
    Shadow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_scene_defaults_are_stable() {
        let light = Light::default();
        assert_eq!((light.ambient, light.shade), (32, 192));
        assert!((light.ambient_factor() - 32.0 / 255.0).abs() < 1e-6);
        let scene = SceneState::default();
        assert_eq!(scene.render_mode, RenderMode::TextureShaded);
        assert!(scene.show_ground);
        assert!(!scene.show_bones);
        assert_eq!(scene.clear_color(), scene.background_color);
        let mut transparent = scene.clone();
        transparent.transparent_background = true;
        assert_eq!(transparent.clear_color(), [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn lighting_is_fullbright_or_ambient_plus_lambert() {
        let mut scene = SceneState::default();
        scene.sky_light.ambient = 0;
        scene.sky_light.shade = 255;
        scene.sky_light.direction = Vec3::new(0.0, 0.0, -1.0);
        let lit = scene.lighting_for(Vec3::new(0.0, 0.0, 1.0), false);
        assert!((lit.x - 1.0).abs() < 1e-5, "facing the light: {lit:?}");
        let dark = scene.lighting_for(Vec3::new(0.0, 0.0, -1.0), false);
        assert!(dark.x.abs() < 1e-5);
        assert_eq!(
            scene.lighting_for(Vec3::new(0.0, 0.0, -1.0), true),
            Vec3::ONE
        );
        scene.sky_light.ambient = 255;
        let ambient = scene.lighting_for(Vec3::new(0.0, 0.0, -1.0), false);
        assert!((ambient.x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn display_flags_toggle_and_reset() {
        let mut scene = SceneState::default();
        scene.toggle_flag(DisplayFlag::Bones);
        assert!(scene.show_bones);
        scene.toggle_flag(DisplayFlag::Ground);
        assert!(!scene.show_ground);
        scene.show_hitboxes = true;
        scene.reset_display_flags();
        assert!(!scene.show_bones);
        assert!(scene.show_ground);
        assert!(!scene.show_hitboxes);
    }
}
