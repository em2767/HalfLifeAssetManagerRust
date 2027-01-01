//! UI-agnostic application state, asset list, events and commands.
//!
//! Mirrors the legacy `AssetManager`/`AssetList`/`MainWindow` interactions without Qt or GPU
//! types: opening/saving/closing StudioModel assets, tabs, controls-bar state, recent files,
//! messages and settings.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use glam::Vec3;
use hlam_assets::{ModelCommand, UndoStack};
use hlam_core::bones::MAXSTUDIOBONES;
use hlam_core::editable::{EditableStudioModel, StudioBone};
use hlam_render::camera::StudioCamera;
use hlam_render::scene::{RenderMode, SceneState};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod config;
pub mod render_views;
pub mod runtime;

pub use config::{
    ConfigSource, ExternalProgram, GameConfigEntry, LoadedConfig, config_directory,
    generate_config_id, load_persisted, save_persisted, sync_game_configurations,
};
pub use runtime::{ParsedCommandLine, parse_command_line};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraKind {
    ArcBall,
    FreeLook,
    FirstPerson,
}

impl CameraKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::ArcBall => "Arc Ball",
            Self::FreeLook => "Free Look",
            Self::FirstPerson => "First Person",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::ArcBall => Self::FreeLook,
            Self::FreeLook => Self::FirstPerson,
            Self::FirstPerson => Self::ArcBall,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            Self::ArcBall => Self::FirstPerson,
            Self::FreeLook => Self::ArcBall,
            Self::FirstPerson => Self::FreeLook,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum TextureFilter {
    Point,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum MipmapFilter {
    None,
    Point,
    Linear,
}

/// Default height of the bottom dock pane in points (matches the legacy dock size hints).
pub const DEFAULT_DOCK_HEIGHT: f32 = 190.0;
/// Smallest expanded dock pane height in points (tab strip plus a usable content row).
pub const MIN_DOCK_HEIGHT: f32 = 96.0;
/// Largest dock pane height accepted from drags or persisted settings.
pub const MAX_DOCK_HEIGHT: f32 = 600.0;

fn default_dock_height() -> f32 {
    DEFAULT_DOCK_HEIGHT
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub pause_animations_on_timeline_click: bool,
    pub allow_tab_close_with_middle_click: bool,
    pub one_asset_at_a_time: bool,
    pub max_recent_files: usize,
    pub tick_rate: i32,
    pub invert_mouse_x: bool,
    pub invert_mouse_y: bool,
    pub mouse_sensitivity: i32,
    pub mouse_wheel_speed: i32,
    pub enable_audio_playback: bool,
    pub mute_audio_when_not_active: bool,
    pub play_sounds: bool,
    pub framerate_affects_pitch: bool,
    pub enable_vsync: bool,
    pub power_of_2_textures: bool,
    pub min_filter: TextureFilter,
    pub mag_filter: TextureFilter,
    pub mipmap_filter: MipmapFilter,
    pub msaa_level: i32,
    pub transparent_screenshots: bool,
    pub aspect_ratio: [i32; 2],
    pub ground_length: i32,
    pub autodetect_viewmodels: bool,
    pub activate_texture_view_when_textures_panel_opened: bool,
    pub sound_event_ids: Vec<i32>,
    pub show_controls_bar: bool,
    pub show_timeline: bool,
    pub show_edit_controls: bool,
    #[serde(default = "default_dock_height")]
    pub dock_height: f32,
    pub style_path: String,
    pub file_list_filter: String,
    pub file_list_root_directory: String,
    pub prompt_external_program_launch: bool,
    pub external_programs: Vec<ExternalProgram>,
    pub check_hd_directories: bool,
    pub check_addon_directories: bool,
    pub check_downloads_directories: bool,
    pub steam_language: String,
    pub game_configs: Vec<GameConfigEntry>,
    pub default_game_config_id: Option<String>,
    pub settings_imported: bool,
    pub recent_files: Vec<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            pause_animations_on_timeline_click: true,
            allow_tab_close_with_middle_click: false,
            one_asset_at_a_time: false,
            max_recent_files: 10,
            tick_rate: 60,
            invert_mouse_x: false,
            invert_mouse_y: false,
            mouse_sensitivity: 5,
            mouse_wheel_speed: 5,
            enable_audio_playback: true,
            mute_audio_when_not_active: false,
            play_sounds: true,
            framerate_affects_pitch: false,
            enable_vsync: true,
            power_of_2_textures: false,
            min_filter: TextureFilter::Linear,
            mag_filter: TextureFilter::Linear,
            mipmap_filter: MipmapFilter::None,
            msaa_level: 0,
            transparent_screenshots: false,
            aspect_ratio: [16, 9],
            ground_length: 100,
            autodetect_viewmodels: true,
            activate_texture_view_when_textures_panel_opened: true,
            sound_event_ids: config::default_sound_event_ids(),
            show_controls_bar: true,
            show_timeline: true,
            show_edit_controls: true,
            dock_height: DEFAULT_DOCK_HEIGHT,
            style_path: String::new(),
            file_list_filter: String::new(),
            file_list_root_directory: String::new(),
            prompt_external_program_launch: true,
            external_programs: config::default_external_programs(),
            check_hd_directories: false,
            check_addon_directories: false,
            check_downloads_directories: false,
            steam_language: "english".to_string(),
            game_configs: Vec::new(),
            default_game_config_id: None,
            settings_imported: false,
            recent_files: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn normalized_mouse_sensitivity(&self) -> f32 {
        self.mouse_sensitivity as f32 / 5.0
    }

    pub fn normalize(&mut self) {
        self.tick_rate = self.tick_rate.clamp(1, 1000);
        self.mouse_sensitivity = self.mouse_sensitivity.clamp(1, 20);
        self.mouse_wheel_speed = self.mouse_wheel_speed.clamp(1, 2048);
        self.aspect_ratio[0] = self.aspect_ratio[0].clamp(1, 100);
        self.aspect_ratio[1] = self.aspect_ratio[1].clamp(1, 100);
        self.ground_length = self.ground_length.clamp(0, 2048);
        if !self.dock_height.is_finite() {
            self.dock_height = DEFAULT_DOCK_HEIGHT;
        }
        self.dock_height = self.dock_height.clamp(MIN_DOCK_HEIGHT, MAX_DOCK_HEIGHT);
        self.recent_files.truncate(self.max_recent_files);
        if !hlam_fs::STEAM_LANGUAGES.contains(&self.steam_language.as_str()) {
            self.steam_language = hlam_fs::DEFAULT_STEAM_LANGUAGE.to_string();
        }
    }

    pub fn external_program(&self, key: &str) -> Option<&ExternalProgram> {
        self.external_programs.iter().find(|p| p.key == key)
    }

    pub fn external_program_mut(&mut self, key: &str) -> Option<&mut ExternalProgram> {
        self.external_programs.iter_mut().find(|p| p.key == key)
    }

    pub fn add_recent_file(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(self.max_recent_files);
    }

    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorSettings {
    pub ground: [f32; 4],
    pub background: [f32; 4],
    pub crosshair: [f32; 3],
    pub skylight: [f32; 3],
    pub wireframe: [f32; 3],
    pub hitbox_edge: [f32; 4],
    pub hitbox_face: [f32; 4],
    pub single_hitbox_edge: [f32; 4],
    pub single_hitbox_face: [f32; 4],
}

impl Default for ColorSettings {
    fn default() -> Self {
        let c = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
        Self {
            ground: [216.0 / 255.0, 216.0 / 255.0, 175.0 / 255.0, 178.0 / 255.0],
            background: [63.0 / 255.0, 127.0 / 255.0, 127.0 / 255.0, 1.0],
            crosshair: c(255, 0, 0),
            skylight: c(255, 255, 255),
            wireframe: c(255, 0, 0),
            hitbox_edge: [1.0, 0.0, 0.0, 128.0 / 255.0],
            hitbox_face: [128.0 / 255.0, 0.0, 0.0, 0.0],
            single_hitbox_edge: [0.0, 1.0, 0.0, 128.0 / 255.0],
            single_hitbox_face: [0.0, 128.0 / 255.0, 0.0, 128.0 / 255.0],
        }
    }
}

/// Lowest playback speed multiplier accepted by the timeline speed control.
pub const MIN_FRAME_RATE: f32 = 0.0;
/// Highest playback speed multiplier accepted by the timeline speed control.
pub const MAX_FRAME_RATE: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
pub struct EntityState {
    pub sequence: i32,
    pub frame: f32,
    pub bodygroup: i32,
    pub skin: i32,
    pub controllers: [f32; 4],
    pub blending: [f32; 2],
    pub mouth: f32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub scale: Vec3,
    pub transparency: f32,
    pub play_sequence: bool,
    pub frame_rate: f32,
    pub looping: bool,
}

impl Default for EntityState {
    fn default() -> Self {
        Self {
            sequence: 0,
            frame: 0.0,
            bodygroup: 0,
            skin: 0,
            controllers: [0.0; 4],
            blending: [0.0; 2],
            mouth: 0.0,
            origin: Vec3::ZERO,
            angles: Vec3::ZERO,
            scale: Vec3::ONE,
            transparency: 1.0,
            play_sequence: true,
            frame_rate: 1.0,
            looping: true,
        }
    }
}

/// Per-asset background image state (legacy `BackgroundEntity`), not saved into the MDL.
#[derive(Clone, Debug)]
pub struct BackgroundState {
    pub show_background: bool,
    pub fit: hlam_render::BackgroundFit,
    pub path: String,
    pub image: Option<hlam_render::BackgroundImage>,
    pub error: Option<String>,
}

impl Default for BackgroundState {
    fn default() -> Self {
        Self {
            show_background: true,
            fit: hlam_render::BackgroundFit::Stretch,
            path: String::new(),
            image: None,
            error: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AssetDocument {
    pub id: AssetId,
    pub path: PathBuf,
    pub editable: EditableStudioModel,
    /// Bone values as stored in the file (updated on load, refresh and successful save), used by
    /// the Bones panel's per-axis Reset buttons.
    pub original_bones: Vec<StudioBone>,
    pub entity: EntityState,
    pub scene: SceneState,
    pub background: BackgroundState,
    pub camera: StudioCamera,
    pub camera_target: Vec3,
    pub camera_kind: CameraKind,
    pub arcball_camera: StudioCamera,
    pub free_look_camera: StudioCamera,
    pub first_person_camera: StudioCamera,
    pub view_texture: bool,
    pub pose_skeleton: bool,
    pub modified: bool,
    pub selection: usize,
    pub undo: UndoStack,
}

impl AssetDocument {
    pub fn display_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn type_display_name(&self) -> String {
        self.editable
            .model_type
            .display_name()
            .unwrap_or("Half-Life")
            .to_string()
    }

    pub fn num_frames(&self) -> i32 {
        self.editable
            .sequences
            .get(usize::try_from(self.entity.sequence).unwrap_or(usize::MAX))
            .map(|s| s.num_frames)
            .unwrap_or(0)
    }

    /// Frame span (last frame index) of the active sequence.
    pub fn frame_span(&self) -> f32 {
        (self.num_frames().max(1) - 1) as f32
    }

    /// Sets the playback speed multiplier, clamped to the timeline control range.
    pub fn set_frame_rate(&mut self, rate: f32) {
        self.entity.frame_rate = if rate.is_finite() {
            rate.clamp(MIN_FRAME_RATE, MAX_FRAME_RATE)
        } else {
            1.0
        };
    }

    /// Steps the paused animation by whole frames, pausing playback.
    pub fn step_frame(&mut self, delta: i32) {
        self.entity.play_sequence = false;
        let Some(sequence) = self
            .editable
            .sequences
            .get(usize::try_from(self.entity.sequence).unwrap_or(usize::MAX))
        else {
            self.entity.frame = 0.0;
            return;
        };
        if sequence.num_frames <= 1 {
            self.entity.frame = 0.0;
            return;
        }
        let last = sequence.num_frames - 1;
        let frame = self.entity.frame.clamp(0.0, last as f32);
        let target = if delta < 0 {
            frame.ceil() as i32 + delta
        } else {
            frame.floor() as i32 + delta
        };
        let next = if self.entity.looping {
            target.rem_euclid(last + 1)
        } else {
            target.clamp(0, last)
        };
        self.entity.frame = next as f32;
    }

    /// Computes model-space bounds from the actual submodel vertices at the current pose.
    /// Used as a framing fallback when a compiled model has no valid $bbox/$sequence bbox.
    fn vertex_bounds(&self) -> Option<(Vec3, Vec3)> {
        let info = crate::render_views::bone_transform_info(self);
        let mut transformer = hlam_core::bones::BoneTransformer::new();
        let bone_matrices = transformer.set_up_bones(&self.editable, &info);
        let bone_count = self.editable.bones.len().min(MAXSTUDIOBONES);
        let has_weights =
            (self.editable.flags as u32 & hlam_core::flags::STUDIO_HEADER_HAS_BONE_WEIGHTS) != 0;
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut any = false;
        for bodypart in &self.editable.bodyparts {
            for submodel in &bodypart.models {
                let use_weights = has_weights
                    && submodel.vertex_weights.len() == submodel.vertices.len()
                    && !submodel.vertex_weights.is_empty()
                    && submodel.normal_weights.len() == submodel.normals.len();
                for (index, vertex) in submodel.vertices.iter().enumerate() {
                    let point = if use_weights {
                        let skin = hlam_core::bones::compute_skin_matrix(
                            &submodel.vertex_weights[index],
                            bone_count,
                            &bone_matrices[..bone_count],
                        );
                        skin.transform_point3(vertex.vertex)
                    } else {
                        let matrix = bone_matrices
                            .get(vertex.bone.index())
                            .copied()
                            .unwrap_or(glam::Mat4::IDENTITY);
                        matrix.transform_point3(vertex.vertex)
                    };
                    if point.is_finite() {
                        min = min.min(point);
                        max = max.max(point);
                        any = true;
                    }
                }
            }
        }
        any.then_some((min, max))
    }

    fn centered_geometry(&self) -> (Vec3, Vec3, f32) {
        let (mut min, mut max) = self
            .editable
            .sequences
            .get(usize::try_from(self.entity.sequence).unwrap_or(usize::MAX))
            .map(|seq| (seq.bb_min, seq.bb_max))
            .unwrap_or((Vec3::ZERO, Vec3::ZERO));
        if (max - min).length_squared() < 1e-8 {
            min = self.editable.bounding_min;
            max = self.editable.bounding_max;
        }
        if (max - min).length_squared() < 1e-8 {
            min = self.editable.clipping_min;
            max = self.editable.clipping_max;
        }
        let mut from_vertices = false;
        if (max - min).length_squared() < 1e-8
            && let Some((vertex_min, vertex_max)) = self.vertex_bounds()
        {
            min = vertex_min;
            max = vertex_max;
            from_vertices = true;
        }
        let size = max - min;
        let target = if from_vertices {
            (min + max) * 0.5
        } else {
            Vec3::new(0.0, 0.0, min.z + size.z * 0.5)
        };
        let distance = size.x.max(size.y).max(size.z).clamp(1.0, 1000.0);
        let camera_origin = target + Vec3::new(distance, 0.0, 0.0);
        (target, camera_origin, distance)
    }

    /// Initializes the three legacy camera operators (ArcBall, FreeLook, FirstPerson).
    pub fn reset_camera_modes(&mut self) {
        let (target, camera_origin, distance) = self.centered_geometry();
        self.camera_target = target;
        let mut arcball = StudioCamera::arc_ball(target, 0.0, 180.0, distance);
        arcball.fov = 65.0;
        self.arcball_camera = arcball;
        self.free_look_camera = StudioCamera {
            origin: camera_origin,
            pitch: 0.0,
            yaw: 180.0,
            fov: 65.0,
            distance: 0.0,
            ..StudioCamera::default()
        };
        self.first_person_camera = StudioCamera {
            origin: Vec3::ZERO,
            pitch: 0.0,
            yaw: 0.0,
            fov: 74.0,
            distance: 0.0,
            ..StudioCamera::default()
        };
    }

    pub fn center_camera_from_sequence(&mut self) {
        let (target, _camera_origin, distance) = self.centered_geometry();
        self.camera_target = target;
        let fov = self.camera.fov;
        self.camera = StudioCamera::arc_ball(target, 0.0, 180.0, distance);
        self.camera.fov = fov;
        self.camera_kind = CameraKind::ArcBall;
        self.arcball_camera = self.camera;
    }

    /// Legacy `SceneCameraOperator::CenterView` for the current camera kind.
    pub fn center_current_camera(&mut self) {
        let (target, camera_origin, distance) = self.centered_geometry();
        match self.camera_kind {
            CameraKind::ArcBall => {
                self.camera_target = target;
                let fov = self.camera.fov;
                self.camera = StudioCamera::arc_ball(target, 0.0, 180.0, distance);
                self.camera.fov = fov;
                self.arcball_camera = self.camera;
            }
            CameraKind::FreeLook => {
                let fov = self.camera.fov;
                let camera = StudioCamera {
                    origin: camera_origin,
                    pitch: 0.0,
                    yaw: 180.0,
                    fov,
                    distance: 0.0,
                    ..StudioCamera::default()
                };
                self.free_look_camera = camera;
                self.camera = camera;
            }
            CameraKind::FirstPerson => {}
        }
    }

    pub fn orbit_camera(&mut self, dx: f32, dy: f32) {
        let pitch = self.camera.pitch - dy;
        let yaw = self.camera.yaw - dx;
        let fov = self.camera.fov;
        self.camera = StudioCamera::arc_ball(self.camera_target, pitch, yaw, self.camera.distance);
        self.camera.fov = fov;
    }

    pub fn zoom_camera(&mut self, delta: f32) {
        let distance = (self.camera.distance - delta).clamp(0.01, 100_000.0);
        let fov = self.camera.fov;
        self.camera = StudioCamera::arc_ball(
            self.camera_target,
            self.camera.pitch,
            self.camera.yaw,
            distance,
        );
        self.camera.fov = fov;
    }

    pub fn set_sequence(&mut self, sequence: i32) {
        let len = self.editable.sequences.len() as i32;
        if len == 0 {
            self.entity.sequence = -1;
            self.entity.frame = 0.0;
            return;
        }
        if sequence < -1 || sequence >= len {
            return;
        }
        self.entity.sequence = sequence;
        self.entity.frame = 0.0;
    }

    pub fn set_frame(&mut self, frame: f32) {
        if self.entity.sequence < 0
            || self.entity.sequence as usize >= self.editable.sequences.len()
        {
            self.entity.frame = 0.0;
            return;
        }
        let seq = &self.editable.sequences[self.entity.sequence as usize];
        if seq.num_frames <= 1 {
            self.entity.frame = 0.0;
            return;
        }
        let span = (seq.num_frames - 1) as f32;
        let wrapped = frame - (frame / span).floor() * span;
        self.entity.frame = wrapped.clamp(0.0, span);
    }

    pub fn advance_frame(&mut self, dt: f32) -> f32 {
        if self.entity.sequence < 0
            || self.entity.sequence as usize >= self.editable.sequences.len()
        {
            return 0.0;
        }
        let seq = &self.editable.sequences[self.entity.sequence as usize];
        if seq.num_frames <= 1 {
            self.entity.frame = 0.0;
            return 0.0;
        }
        let increment = dt.max(0.0) * seq.fps * self.entity.frame_rate.max(0.0);
        let span = (seq.num_frames - 1) as f32;
        if self.entity.looping {
            self.entity.frame -= (self.entity.frame / span).floor() * span;
            self.entity.frame += increment;
            self.entity.frame -= (self.entity.frame / span).floor() * span;
        } else {
            self.entity.frame = (self.entity.frame + increment).min(span);
            if self.entity.frame >= span && increment > 0.0 {
                self.entity.play_sequence = false;
            }
        }
        increment
    }

    pub fn set_bodygroup(&mut self, index: usize, value: i32) {
        if index >= self.editable.bodyparts.len() {
            return;
        }
        let bodypart = &self.editable.bodyparts[index];
        let base = bodypart.base.max(1);
        let count = bodypart.models.len() as i32;
        if count == 0 || value < 0 || value >= count {
            return;
        }
        let current = (self.entity.bodygroup / base) % count;
        self.entity.bodygroup = self.entity.bodygroup - current * base + value * base;
    }

    pub fn body_value_for_group(&self, index: usize) -> i32 {
        if index >= self.editable.bodyparts.len() {
            return 0;
        }
        let bodypart = &self.editable.bodyparts[index];
        let base = bodypart.base.max(1);
        let count = bodypart.models.len() as i32;
        if count == 0 {
            return 0;
        }
        (self.entity.bodygroup / base) % count
    }

    pub fn set_skin(&mut self, skin: i32) {
        if skin >= 0 && (skin as usize) < self.editable.skin_families.len() {
            self.entity.skin = skin;
        }
    }

    pub fn bone_count(&self) -> usize {
        self.editable.bones.len().min(MAXSTUDIOBONES)
    }
}

#[derive(Clone, Debug)]
pub enum AppEvent {
    AssetAdded(AssetId),
    AboutToRemoveAsset(AssetId),
    AssetRemoved(AssetId),
    ActiveAssetChanged(Option<AssetId>),
    AssetModified(AssetId),
    AssetSaved(AssetId),
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogMessage {
    pub level: LogLevel,
    pub text: String,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("asset filename is empty")]
    EmptyFileName,
    #[error("asset does not exist: {0}")]
    NotFound(PathBuf),
    #[error("unsupported asset type: {0}")]
    Unsupported(PathBuf),
    #[error("failed to load model: {0}")]
    Load(String),
    #[error("asset not found: {0:?}")]
    UnknownAsset(AssetId),
    #[error("failed to save model: {0}")]
    Save(String),
    #[error("asset has unsaved changes")]
    UnsavedChanges,
}

pub struct AppState {
    pub settings: AppSettings,
    pub colors: ColorSettings,
    assets: Vec<AssetDocument>,
    active: Option<AssetId>,
    next_id: usize,
    events: Vec<AppEvent>,
    messages: Vec<LogMessage>,
    pub show_controls_bar: bool,
    pub show_timeline: bool,
    pub show_edit_controls: bool,
    pub fullscreen: bool,
    pub frame_key: u64,
    pub config_dir: Option<PathBuf>,
    pub portable_mode: bool,
    pub log_file: Option<PathBuf>,
    pub game_configurations: hlam_fs::GameConfigurations,
    pub interrupted_error: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            settings: AppSettings::default(),
            colors: ColorSettings::default(),
            assets: Vec::new(),
            active: None,
            next_id: 0,
            events: Vec::new(),
            messages: Vec::new(),
            show_controls_bar: true,
            show_timeline: true,
            show_edit_controls: true,
            fullscreen: false,
            frame_key: 1,
            config_dir: None,
            portable_mode: false,
            log_file: None,
            game_configurations: hlam_fs::GameConfigurations::new(),
            interrupted_error: None,
        }
    }

    pub fn assets(&self) -> &[AssetDocument] {
        &self.assets
    }

    pub fn asset(&self, id: AssetId) -> Option<&AssetDocument> {
        self.assets.iter().find(|asset| asset.id == id)
    }

    pub fn asset_mut(&mut self, id: AssetId) -> Option<&mut AssetDocument> {
        self.assets.iter_mut().find(|asset| asset.id == id)
    }

    pub fn active_id(&self) -> Option<AssetId> {
        self.active
    }

    pub fn active_asset(&self) -> Option<&AssetDocument> {
        self.active.and_then(|id| self.asset(id))
    }

    pub fn active_asset_mut(&mut self) -> Option<&mut AssetDocument> {
        self.active.and_then(|id| self.asset_mut(id))
    }

    pub fn active_index(&self) -> Option<usize> {
        self.active
            .and_then(|id| self.assets.iter().position(|asset| asset.id == id))
    }

    pub fn events(&self) -> &[AppEvent] {
        &self.events
    }

    pub fn drain_events(&mut self) -> Vec<AppEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn messages(&self) -> &[LogMessage] {
        &self.messages
    }

    fn push_event(&mut self, event: AppEvent) {
        self.events.push(event);
    }

    fn log(&mut self, level: LogLevel, text: impl Into<String>) {
        let text = text.into();
        if level == LogLevel::Error {
            self.events.push(AppEvent::Error(text.clone()));
            self.interrupted_error = Some(text.clone());
        }
        let label = match level {
            LogLevel::Info => "INFO",
            LogLevel::Warning => "WARN",
            LogLevel::Error => "ERROR",
        };
        if let Some(path) = &self.log_file
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        {
            use std::io::Write as _;
            let _ = writeln!(file, "[{label}] {text}");
        }
        self.messages.push(LogMessage { level, text });
        if self.messages.len() > 500 {
            let drain = self.messages.len() - 500;
            self.messages.drain(0..drain);
        }
    }

    pub fn clear_messages(&mut self) {
        self.messages.clear();
        self.interrupted_error = None;
    }

    /// Applies a loaded/in-memory settings object and synchronizes derived state.
    pub fn set_settings_and_colors(&mut self, settings: AppSettings, colors: ColorSettings) {
        self.settings = settings;
        self.settings.normalize();
        self.colors = colors;
        self.game_configurations = config::game_configurations_from_settings(&self.settings);
        self.show_controls_bar = self.settings.show_controls_bar;
        self.show_timeline = self.settings.show_timeline;
        self.show_edit_controls = self.settings.show_edit_controls;
    }

    pub fn commit_settings(&mut self) {
        self.settings.normalize();
        self.show_controls_bar = self.settings.show_controls_bar;
        self.show_timeline = self.settings.show_timeline;
        self.show_edit_controls = self.settings.show_edit_controls;
        config::sync_game_configurations(&mut self.settings, &self.game_configurations);
    }

    /// Initializes configuration directory, loads persisted settings (or imports legacy INI)
    /// and creates/truncates the `HLAM-Log.txt` file.
    pub fn init_persisted_config(
        &mut self,
        portable: bool,
        exe_dir: &Path,
    ) -> config::ConfigSource {
        let dir = config::config_directory(portable, exe_dir);
        self.portable_mode = portable;
        self.config_dir = Some(dir.clone());
        let loaded = config::load_persisted(&dir);
        self.set_settings_and_colors(loaded.settings, loaded.colors);
        let _ = std::fs::create_dir_all(&dir);
        let log = config::log_path(&dir);
        let _ = std::fs::write(&log, "");
        self.log_file = Some(log);
        self.log(
            LogLevel::Info,
            format!(
                "Half-Life Asset Manager starting ({} mode)",
                if portable { "portable" } else { "standard" }
            ),
        );
        if loaded.source == config::ConfigSource::LegacyIniImported {
            self.log(LogLevel::Info, "Imported legacy HLAM.ini settings");
            self.settings.settings_imported = true;
            let _ = config::save_persisted(&dir, &self.settings, &self.colors);
        }
        loaded.source
    }

    pub fn save_settings(&mut self) -> Result<PathBuf, String> {
        self.commit_settings();
        let dir = self
            .config_dir
            .clone()
            .ok_or_else(|| "no configuration directory initialized".to_string())?;
        config::save_persisted(&dir, &self.settings, &self.colors)
    }

    pub fn open_file(&mut self, path: impl AsRef<Path>) -> Result<AssetId, AppError> {
        let raw = path.as_ref();
        if raw.as_os_str().is_empty() {
            return Err(AppError::EmptyFileName);
        }
        let path = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(raw))
                .unwrap_or_else(|_| raw.to_path_buf())
        };
        let path = path.canonicalize().unwrap_or(path);
        if !path.is_file() {
            self.settings.remove_recent_file(&path);
            return Err(AppError::NotFound(path));
        }
        if let Some(existing) = self.assets.iter().find(|asset| asset.path == path) {
            let id = existing.id;
            self.set_active(Some(id));
            return Ok(id);
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "mdl" && ext != "dol" {
            return Err(AppError::Unsupported(path));
        }
        if self.settings.one_asset_at_a_time && !self.assets.is_empty() {
            while let Some(id) = self.assets.last().map(|a| a.id) {
                self.close_asset(id, false)?;
            }
        }
        let model = hlam_core::load_from_path(&path)
            .map_err(|err| AppError::Load(format!("{}: {err}", path.display())))?;
        let editable = hlam_core::convert_to_editable(&model)
            .map_err(|err| AppError::Load(format!("{}: {err}", path.display())))?;
        self.log(
            LogLevel::Info,
            format!("Loaded asset \"{}\"", path.display()),
        );
        let id = AssetId(self.next_id);
        self.next_id += 1;
        let original_bones = editable.bones.clone();
        let mut doc = AssetDocument {
            id,
            path: path.clone(),
            editable,
            original_bones,
            entity: EntityState::default(),
            scene: SceneState {
                show_ground: false,
                show_shadow: false,
                ..SceneState::default()
            },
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
        };
        if doc.editable.sequences.is_empty() {
            doc.entity.sequence = -1;
        } else {
            doc.entity.sequence = 0;
        }
        doc.camera.fov = 65.0;
        doc.reset_camera_modes();
        if self.settings.autodetect_viewmodels
            && doc.display_name().to_ascii_lowercase().starts_with("v_")
        {
            doc.camera_kind = CameraKind::FirstPerson;
            doc.camera = doc.first_person_camera;
        } else {
            doc.camera_kind = CameraKind::ArcBall;
            doc.camera = doc.arcball_camera;
        }
        self.assets.push(doc);
        self.settings.add_recent_file(&path);
        self.push_event(AppEvent::AssetAdded(id));
        self.set_active(Some(id));
        self.frame_key = self.frame_key.wrapping_add(1);
        Ok(id)
    }

    pub fn open_files<I, P>(&mut self, paths: I) -> Vec<Result<AssetId, AppError>>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        paths.into_iter().map(|p| self.open_file(p)).collect()
    }

    /// Reloads an open asset from its file on disk, replacing the editable model, resetting the
    /// undo history and clamping the playback state to the reloaded sequences. Keeps the tab,
    /// camera, scene and display settings.
    pub fn reload_asset(&mut self, id: AssetId) -> Result<(), AppError> {
        let path = self
            .asset(id)
            .ok_or(AppError::UnknownAsset(id))?
            .path
            .clone();
        if !path.is_file() {
            return Err(AppError::NotFound(path));
        }
        let model = hlam_core::load_from_path(&path)
            .map_err(|err| AppError::Load(format!("{}: {err}", path.display())))?;
        let editable = hlam_core::convert_to_editable(&model)
            .map_err(|err| AppError::Load(format!("{}: {err}", path.display())))?;
        let asset = self.asset_mut(id).ok_or(AppError::UnknownAsset(id))?;
        asset.editable = editable;
        asset.original_bones = asset.editable.bones.clone();
        asset.undo = UndoStack::new();
        asset.modified = false;
        asset.pose_skeleton = false;
        if asset.editable.sequences.is_empty() {
            asset.entity.sequence = -1;
            asset.entity.frame = 0.0;
        } else if asset.entity.sequence < 0
            || asset.entity.sequence as usize >= asset.editable.sequences.len()
        {
            asset.entity.sequence = 0;
            asset.entity.frame = 0.0;
        } else {
            let span = asset.frame_span();
            asset.entity.frame = asset.entity.frame.clamp(0.0, span);
        }
        self.log(
            LogLevel::Info,
            format!("Reloaded asset \"{}\"", path.display()),
        );
        self.frame_key = self.frame_key.wrapping_add(1);
        Ok(())
    }

    pub fn set_active(&mut self, id: Option<AssetId>) {
        if id.is_some_and(|id| self.asset(id).is_none()) {
            return;
        }
        if self.active != id {
            self.active = id;
            self.push_event(AppEvent::ActiveAssetChanged(id));
            self.frame_key = self.frame_key.wrapping_add(1);
        }
    }

    pub fn next_tab(&mut self) {
        if self.assets.is_empty() {
            return;
        }
        let next = self
            .active_index()
            .map(|i| (i + 1) % self.assets.len())
            .unwrap_or(0);
        self.set_active(Some(self.assets[next].id));
    }

    pub fn previous_tab(&mut self) {
        if self.assets.is_empty() {
            return;
        }
        let prev = self
            .active_index()
            .map(|i| (i + self.assets.len() - 1) % self.assets.len())
            .unwrap_or(0);
        self.set_active(Some(self.assets[prev].id));
    }

    pub fn save_asset(&mut self, id: AssetId) -> Result<(), AppError> {
        let (path, bytes) = {
            let asset = self.asset(id).ok_or(AppError::UnknownAsset(id))?;
            let bytes = hlam_core::convert_from_editable(&asset.path, &asset.editable)
                .map_err(|err| AppError::Save(err.to_string()))?;
            (asset.path.clone(), bytes)
        };
        hlam_core::save_studio_model(&path, &bytes)
            .map_err(|err| AppError::Save(err.to_string()))?;
        if let Some(asset) = self.asset_mut(id) {
            asset.modified = false;
            asset.original_bones = asset.editable.bones.clone();
        }
        self.log(
            LogLevel::Info,
            format!("Saved asset \"{}\"", path.display()),
        );
        self.push_event(AppEvent::AssetSaved(id));
        Ok(())
    }

    pub fn save_asset_as(
        &mut self,
        id: AssetId,
        new_path: impl AsRef<Path>,
    ) -> Result<(), AppError> {
        let new_path = new_path.as_ref().to_path_buf();
        let bytes = {
            let asset = self.asset(id).ok_or(AppError::UnknownAsset(id))?;
            hlam_core::convert_from_editable(&new_path, &asset.editable)
                .map_err(|err| AppError::Save(err.to_string()))?
        };
        hlam_core::save_studio_model(&new_path, &bytes)
            .map_err(|err| AppError::Save(err.to_string()))?;
        if let Some(asset) = self.asset_mut(id) {
            asset.path = new_path.clone();
            asset.modified = false;
            asset.original_bones = asset.editable.bones.clone();
        }
        self.log(
            LogLevel::Info,
            format!("Saved asset \"{}\"", new_path.display()),
        );
        self.settings.add_recent_file(&new_path);
        self.push_event(AppEvent::AssetSaved(id));
        Ok(())
    }

    pub fn mark_modified(&mut self, id: AssetId) {
        if let Some(asset) = self.asset_mut(id) {
            asset.modified = true;
        }
        self.push_event(AppEvent::AssetModified(id));
        self.frame_key = self.frame_key.wrapping_add(1);
    }

    pub fn close_asset(&mut self, id: AssetId, allow_discard: bool) -> Result<(), AppError> {
        let index = self
            .assets
            .iter()
            .position(|asset| asset.id == id)
            .ok_or(AppError::UnknownAsset(id))?;
        if self.assets[index].modified && !allow_discard {
            return Err(AppError::UnsavedChanges);
        }
        self.push_event(AppEvent::AboutToRemoveAsset(id));
        self.assets.remove(index);
        self.push_event(AppEvent::AssetRemoved(id));
        if self.active == Some(id) {
            let next = self
                .assets
                .get(index.min(self.assets.len().saturating_sub(1)))
                .map(|a| a.id);
            self.active = None;
            self.set_active(next);
        }
        self.frame_key = self.frame_key.wrapping_add(1);
        Ok(())
    }

    pub fn close_active(&mut self, allow_discard: bool) -> Result<(), AppError> {
        if let Some(id) = self.active {
            self.close_asset(id, allow_discard)
        } else {
            Ok(())
        }
    }

    pub fn close_all(&mut self, allow_discard: bool) -> Result<(), AppError> {
        let ids: Vec<AssetId> = self.assets.iter().map(|a| a.id).collect();
        for id in ids {
            self.close_asset(id, allow_discard)?;
        }
        Ok(())
    }

    pub fn window_title(&self) -> String {
        match self.active_asset() {
            Some(asset) => {
                let mut title = format!("{} - Half-Life Asset Manager", asset.path.display());
                if asset.modified {
                    title.insert(0, '*');
                }
                title
            }
            None => "Half-Life Asset Manager".to_string(),
        }
    }

    pub fn tick(&mut self, dt: f32) {
        let Some(asset) = self.active_asset_mut() else {
            return;
        };
        if asset.entity.play_sequence && !asset.pose_skeleton {
            let changed = asset.advance_frame(dt);
            if changed != 0.0 {
                self.frame_key = self.frame_key.wrapping_add(1);
            }
        }
    }

    /// High-level command dispatch used by UI menus and headless flows.
    pub fn toggle_play(&mut self) {
        if let Some(asset) = self.active_asset_mut() {
            let playing = !asset.entity.play_sequence;
            if playing && !asset.entity.looping {
                let span = asset.frame_span();
                if span > 0.0 && asset.entity.frame >= span {
                    asset.entity.frame = 0.0;
                }
            }
            asset.entity.play_sequence = playing;
        }
        self.frame_key = self.frame_key.wrapping_add(1);
    }

    pub fn set_render_mode(&mut self, mode: RenderMode) {
        if let Some(asset) = self.active_asset_mut() {
            asset.scene.render_mode = mode;
        }
        self.frame_key = self.frame_key.wrapping_add(1);
    }

    pub fn toggle_display_flag(&mut self, flag: hlam_render::scene::DisplayFlag) {
        if let Some(asset) = self.active_asset_mut() {
            asset.scene.toggle_flag(flag);
        }
        self.frame_key = self.frame_key.wrapping_add(1);
    }

    pub fn cycle_camera(&mut self, next: bool) {
        if let Some(asset) = self.active_asset_mut() {
            asset.camera_kind = if next {
                asset.camera_kind.next()
            } else {
                asset.camera_kind.previous()
            };
        }
        self.frame_key = self.frame_key.wrapping_add(1);
    }

    pub fn log_message(&mut self, level: LogLevel, text: impl Into<String>) {
        self.log(level, text);
    }

    pub fn apply_command(&mut self, id: AssetId, command: ModelCommand) -> bool {
        let Some(asset) = self.asset_mut(id) else {
            return false;
        };
        let label = command.label();
        asset.undo.execute(&mut asset.editable, command);
        asset.modified = true;
        self.log(LogLevel::Info, format!("Edited: {label}"));
        self.push_event(AppEvent::AssetModified(id));
        self.frame_key = self.frame_key.wrapping_add(1);
        true
    }

    pub fn undo(&mut self, id: AssetId) -> Option<&'static str> {
        let asset = self.asset_mut(id)?;
        let label = asset.undo.undo(&mut asset.editable)?;
        asset.modified = true;
        self.log(LogLevel::Info, format!("Undo: {label}"));
        self.push_event(AppEvent::AssetModified(id));
        self.frame_key = self.frame_key.wrapping_add(1);
        Some(label)
    }

    pub fn redo(&mut self, id: AssetId) -> Option<&'static str> {
        let asset = self.asset_mut(id)?;
        let label = asset.undo.redo(&mut asset.editable)?;
        asset.modified = true;
        self.log(LogLevel::Info, format!("Redo: {label}"));
        self.push_event(AppEvent::AssetModified(id));
        self.frame_key = self.frame_key.wrapping_add(1);
        Some(label)
    }

    pub fn can_undo(&self, id: AssetId) -> bool {
        self.asset(id).is_some_and(|asset| asset.undo.can_undo())
    }

    pub fn can_redo(&self, id: AssetId) -> bool {
        self.asset(id).is_some_and(|asset| asset.undo.can_redo())
    }

    pub fn recent_files_menu(&self) -> &[PathBuf] {
        &self.settings.recent_files
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use hlam_render::scene::DisplayFlag;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("models")
            .join(name)
            .join(format!("{name}.mdl"))
    }

    #[test]
    fn opens_assets_and_manages_tabs_and_events() {
        let mut app = AppState::new();
        let basic = app.open_file(fixture("basic")).expect("basic opens");
        let multi = app.open_file(fixture("multi")).expect("multi opens");
        assert_eq!(app.assets().len(), 2);
        assert_eq!(app.active_id(), Some(multi));
        assert!(app.window_title().contains("multi.mdl"));
        let events = app.drain_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AppEvent::AssetAdded(id) if *id == basic))
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AppEvent::ActiveAssetChanged(Some(id)) if *id == multi))
        );
        app.previous_tab();
        assert_eq!(app.active_id(), Some(basic));
        app.next_tab();
        assert_eq!(app.active_id(), Some(multi));
        // Opening the same path selects the existing tab instead of duplicating it.
        assert_eq!(app.open_file(fixture("multi")).unwrap(), multi);
        assert_eq!(app.assets().len(), 2);
        assert_eq!(app.settings.recent_files.len(), 2);
        app.close_asset(multi, true).unwrap();
        assert_eq!(app.assets().len(), 1);
        assert_eq!(app.active_id(), Some(basic));
    }

    #[test]
    fn rejects_missing_empty_and_unsupported_assets() {
        let mut app = AppState::new();
        assert!(matches!(app.open_file(""), Err(AppError::EmptyFileName)));
        assert!(matches!(
            app.open_file("does-not-exist.mdl"),
            Err(AppError::NotFound(_))
        ));
        let txt = std::env::temp_dir().join("hlam-app-not-a-model.txt");
        std::fs::write(&txt, b"not a model").unwrap();
        assert!(matches!(app.open_file(&txt), Err(AppError::Unsupported(_))));
        let _ = std::fs::remove_file(txt);
    }

    #[test]
    fn edits_and_saves_roundtrip_with_temp_copy() {
        let mut app = AppState::new();
        let dir = std::env::temp_dir().join(format!("hlam-app-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("basic.mdl");
        std::fs::copy(fixture("basic"), &copy).unwrap();
        let id = app.open_file(&copy).unwrap();
        {
            let asset = app.asset_mut(id).unwrap();
            asset.editable.eye_position = Vec3::new(4.0, 5.0, 6.0);
            asset.editable.flags = 0x20;
        }
        app.mark_modified(id);
        assert!(matches!(
            app.close_asset(id, false),
            Err(AppError::UnsavedChanges)
        ));
        app.save_asset(id).unwrap();
        assert!(!app.asset(id).unwrap().modified);
        app.close_asset(id, true).unwrap();
        let reopened = app.open_file(&copy).unwrap();
        let asset = app.asset(reopened).unwrap();
        assert_eq!(asset.editable.eye_position, Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(asset.editable.flags, 0x20);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn controls_camera_and_animation_commands() {
        let mut app = AppState::new();
        let id = app.open_file(fixture("basic")).unwrap();
        {
            let asset = app.asset_mut(id).unwrap();
            let yaw = asset.camera.yaw;
            asset.orbit_camera(30.0, 10.0);
            assert!((asset.camera.yaw - (yaw - 30.0)).abs() < 1e-3);
            let dist = asset.camera.distance;
            asset.zoom_camera(0.5);
            assert!((asset.camera.distance - (dist - 0.5)).abs() < 1e-3);
            asset.center_camera_from_sequence();
            assert_eq!(asset.camera_kind, CameraKind::ArcBall);
            asset.set_sequence(0);
            let seq = asset.editable.sequences[0].clone();
            asset.set_frame(seq.num_frames as f32 + 0.5);
            assert!(asset.entity.frame <= (seq.num_frames - 1) as f32);
            asset.entity.frame = 0.0;
            asset.entity.play_sequence = false;
            let before = asset.entity.frame;
            assert_eq!(asset.advance_frame(0.0), 0.0);
            asset.entity.play_sequence = true;
            asset.advance_frame(0.1);
            assert!(asset.entity.frame >= before);
        }
        app.toggle_play();
        assert!(!app.asset(id).unwrap().entity.play_sequence);
        app.set_render_mode(RenderMode::Wireframe);
        assert_eq!(
            app.asset(id).unwrap().scene.render_mode,
            RenderMode::Wireframe
        );
        app.toggle_display_flag(DisplayFlag::Ground);
        assert!(app.asset(id).unwrap().scene.show_ground);
        app.cycle_camera(true);
        assert_eq!(app.asset(id).unwrap().camera_kind, CameraKind::FreeLook);
        app.tick(1.0 / 60.0);
    }

    #[test]
    fn steps_frames_clamps_speed_and_defaults_to_looping() {
        let mut app = AppState::new();
        let id = app.open_file(fixture("multi")).unwrap();
        let asset = app.asset_mut(id).unwrap();
        assert!(asset.entity.looping, "loop defaults to On");
        asset.set_sequence(0);
        let frames = asset.editable.sequences[0].num_frames;
        assert!(frames >= 2, "fixture sequence needs multiple frames");
        let last = (frames - 1) as f32;

        asset.set_frame_rate(99.0);
        assert_eq!(asset.entity.frame_rate, MAX_FRAME_RATE);
        assert_eq!(MAX_FRAME_RATE, 10.0);
        asset.set_frame_rate(f32::NAN);
        assert_eq!(asset.entity.frame_rate, 1.0);
        asset.set_frame_rate(-4.0);
        assert_eq!(asset.entity.frame_rate, MIN_FRAME_RATE);
        assert_eq!(MIN_FRAME_RATE, 0.0);
        asset.set_frame_rate(0.0);
        assert_eq!(asset.entity.frame_rate, 0.0);
        asset.set_frame_rate(9.5);
        assert_eq!(asset.entity.frame_rate, 9.5);
        asset.set_frame_rate(2.5);
        assert_eq!(asset.entity.frame_rate, 2.5);

        asset.entity.looping = true;
        asset.entity.frame = 0.0;
        asset.entity.play_sequence = true;
        asset.step_frame(1);
        assert_eq!(asset.entity.frame, 1.0);
        assert!(!asset.entity.play_sequence, "stepping pauses playback");
        asset.step_frame(1);
        assert_eq!(
            asset.entity.frame,
            2.0_f32 % (last + 1.0),
            "looping wraps past the last frame"
        );

        // Skip-6 stepping works on a longer sequence and clamps/wraps without jumping to ends.
        asset.editable.sequences[0].num_frames = 20;
        let last = 19.0_f32;
        asset.entity.looping = false;
        asset.entity.frame = 10.0;
        asset.step_frame(6);
        assert_eq!(asset.entity.frame, 16.0);
        assert!(!asset.entity.play_sequence);
        asset.step_frame(-6);
        assert_eq!(asset.entity.frame, 10.0);
        asset.entity.frame = 16.0;
        asset.step_frame(6);
        assert_eq!(
            asset.entity.frame, last,
            "non-looping clamps at the last frame"
        );
        asset.step_frame(-40);
        assert_eq!(asset.entity.frame, 0.0, "non-looping clamps at frame 0");
        asset.entity.looping = true;
        asset.entity.frame = 0.0;
        asset.step_frame(-6);
        assert_eq!(asset.entity.frame, 14.0, "looping wraps backwards");
        asset.step_frame(6);
        assert_eq!(asset.entity.frame, 0.0, "looping wraps forwards");

        asset.entity.looping = false;
        asset.entity.frame = (last - 0.5).max(0.0);
        asset.entity.play_sequence = true;
        asset.advance_frame(10.0);
        assert_eq!(asset.entity.frame, last);
        assert!(!asset.entity.play_sequence, "non-looping stops at the end");

        app.toggle_play();
        let asset = app.asset(id).unwrap();
        assert!(asset.entity.play_sequence);
        assert_eq!(asset.entity.frame, 0.0, "play restarts from the end");

        let asset = app.asset_mut(id).unwrap();
        asset.entity.looping = true;
        asset.editable.sequences[0].flags &= !hlam_core::flags::STUDIO_LOOPING;
        asset.set_sequence(0);
        assert!(
            asset.entity.looping,
            "loop stays on by default and is independent from the sequence flag"
        );
    }

    #[test]
    fn reload_asset_rereads_disk_and_preserves_tab_state() {
        let dir = std::env::temp_dir().join(format!("hlam-app-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("basic.mdl");
        std::fs::copy(fixture("basic"), &copy).unwrap();
        let mut app = AppState::new();
        let id = app.open_file(&copy).unwrap();
        {
            let asset = app.asset_mut(id).unwrap();
            asset.editable.eye_position = Vec3::new(9.0, 8.0, 7.0);
            asset.modified = true;
            asset.entity.frame = 99.0;
            asset.camera.fov = 42.0;
        }
        app.reload_asset(id).unwrap();
        let asset = app.asset(id).unwrap();
        assert_ne!(asset.editable.eye_position, Vec3::new(9.0, 8.0, 7.0));
        assert!(!asset.modified);
        assert_eq!(asset.undo.undo_depth(), 0);
        assert!(asset.entity.frame <= asset.frame_span());
        assert!((asset.camera.fov - 42.0).abs() < 1e-4);
        assert_eq!(app.assets().len(), 1);

        // A missing file leaves the open asset untouched.
        std::fs::remove_file(&copy).unwrap();
        assert!(matches!(app.reload_asset(id), Err(AppError::NotFound(_))));
        assert!(app.asset(id).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bodygroups_and_skins_and_title() {
        let mut app = AppState::new();
        let id = app.open_file(fixture("multi")).unwrap();
        let asset = app.asset_mut(id).unwrap();
        assert_eq!(asset.body_value_for_group(0), 0);
        asset.set_bodygroup(0, 1);
        assert_eq!(asset.body_value_for_group(0), 1);
        assert_eq!(asset.entity.bodygroup, 1);
        asset.set_skin(1);
        assert_eq!(asset.entity.skin, 1);
        asset.set_skin(99);
        assert_eq!(asset.entity.skin, 1);
        assert!(app.window_title().contains("multi.mdl"));
        assert!(matches!(
            app.open_file("nope.mdl"),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn zero_bbox_models_frame_using_real_vertices() {
        use hlam_core::editable::{
            StudioBodypart, StudioBone, StudioModelVertexInfo, StudioSubModel,
        };
        use hlam_core::ids::BoneId;

        let mut editable = EditableStudioModel::new();
        editable.bones.push(StudioBone {
            name: "root".to_string(),
            ..StudioBone::default()
        });
        editable.bodyparts.push(StudioBodypart {
            name: "body".to_string(),
            base: 1,
            models: vec![StudioSubModel {
                name: "body".to_string(),
                vertices: vec![
                    StudioModelVertexInfo {
                        vertex: Vec3::new(10.0, 20.0, 30.0),
                        bone: BoneId(0),
                    },
                    StudioModelVertexInfo {
                        vertex: Vec3::new(14.0, 24.0, 36.0),
                        bone: BoneId(0),
                    },
                ],
                ..StudioSubModel::default()
            }],
        });
        let mut asset = AssetDocument {
            id: AssetId(0),
            path: PathBuf::from("zero-bbox.mdl"),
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
        };
        assert_eq!(asset.editable.bounding_min, Vec3::ZERO);
        assert_eq!(asset.editable.bounding_max, Vec3::ZERO);
        asset.reset_camera_modes();
        let center = Vec3::new(12.0, 22.0, 33.0);
        assert!(
            asset.camera_target.distance(center) < 1e-4,
            "target {:?} should be vertex center {center:?}",
            asset.camera_target
        );
        assert!(
            (asset.arcball_camera.distance - 6.0).abs() < 1e-4,
            "distance {} should cover the 6-unit vertex extent",
            asset.arcball_camera.distance
        );
        assert!(
            asset
                .arcball_camera
                .origin
                .distance(Vec3::new(18.0, 22.0, 33.0))
                < 1e-3
        );
    }
}
