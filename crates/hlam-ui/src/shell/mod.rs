//! Rune shell: AppState wiring, menus, asset tabs, controls bar, docks and viewport.

mod audio;
mod color_picker;
mod control;
mod dialogs;
mod dock_ui;
mod editing;
mod menus;
mod options;
mod panels;
mod timeline;
pub(crate) mod viewport;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use hlam_app::{AppState, AssetDocument, AssetId, CameraKind, LogLevel};
use hlam_dock::{DockState, PanelId};
use hlam_render::camera::StudioCamera;
use hlam_render::scene::RenderMode;
use rune::tok::{self, radius, space, type_};
use rune::{
    App, AppHandle, AppSpec, Color, Cursor, Cx, Drag, El, FileDialogOptions, Key, KeyEvent, Phase,
    TextEdit, Tx, WheelEvent, col, el, row, text,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    CloseUnsaved(AssetId),
    CloseAllUnsaved,
    RefreshUnsaved(AssetId),
    QcData,
    About,
    ExternalPrompt(String, Option<PathBuf>),
}

#[derive(Clone)]
pub struct BoneDragState {
    pub asset: AssetId,
    pub bone: usize,
    pub axis: usize,
    pub use_scale: bool,
    pub old: hlam_core::editable::StudioBone,
}

#[derive(Clone, Copy, Debug)]
pub struct SavedView {
    pub camera: StudioCamera,
    pub target: hlam_render::glam::Vec3,
    pub kind: CameraKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveAction {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
}

/// Free Look WASD/QE keys currently held down (Rust rewrite feature; legacy had mouse/wheel only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveKeys {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub boost: bool,
}

impl MoveKeys {
    pub fn any_movement(&self) -> bool {
        self.forward || self.back || self.left || self.right || self.up || self.down
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn set(&mut self, action: MoveAction, pressed: bool) {
        match action {
            MoveAction::Forward => self.forward = pressed,
            MoveAction::Back => self.back = pressed,
            MoveAction::Left => self.left = pressed,
            MoveAction::Right => self.right = pressed,
            MoveAction::Up => self.up = pressed,
            MoveAction::Down => self.down = pressed,
        }
    }
}

pub struct ShellState {
    pub app: AppState,
    pub audio: audio::ShellAudio,
    pub dock: DockState,
    pub handle: Option<AppHandle<ShellState>>,
    pub dialog: Option<Dialog>,
    pub saved_view: Option<SavedView>,
    pub selected_bone: usize,
    pub bone_drag: Option<BoneDragState>,
    pub show_bone_scale: bool,
    pub selected_texture: usize,
    pub selected_attachment: usize,
    pub selected_hitbox: usize,
    pub last_poll_time: f64,
    pub tick_accumulator: f64,
    pub drag_start_camera: Option<(StudioCamera, hlam_render::glam::Vec3, CameraKind)>,
    pub fields: HashMap<String, TextEdit>,
    pub field_errors: HashMap<String, String>,
    pub selected_event: usize,
    pub selected_controller: usize,
    pub selected_submodel: (usize, usize),
    pub selected_pose: usize,
    pub options: Option<options::OptionsState>,
    pub wizard: Option<options::WizardState>,
    pub export_uv: Option<dialogs::UvExportState>,
    pub file_browser_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    pub single_instance: Option<hlam_app::runtime::SingleInstance>,
    pub controller_value: f32,
    pub last_window_title: String,
    pub flow_mode: bool,
    pub dock_collapsed: bool,
    pub open_select: Option<String>,
    pub texture_scale: f32,
    pub texture_mesh: usize,
    pub texture_show_uv: bool,
    pub texture_antialias: bool,
    pub viewport_stats: Arc<viewport::ViewportStats>,
    pub control: Option<hlam_mcp::ControlServer>,
    pub fps: u32,
    pub fps_last_frames: u64,
    pub fps_last_time: f64,
    pub menus_ready: bool,
    pub move_keys: MoveKeys,
    pub color_picker: Option<color_picker::ColorPickerState>,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            app: AppState::new(),
            audio: audio::ShellAudio::new(),
            dock: DockState::reset(),
            handle: None,
            dialog: None,
            saved_view: None,
            selected_bone: 0,
            bone_drag: None,
            show_bone_scale: false,
            selected_texture: 0,
            selected_attachment: 0,
            selected_hitbox: 0,
            last_poll_time: 0.0,
            tick_accumulator: 0.0,
            drag_start_camera: None,
            fields: editing::empty_fields(),
            field_errors: HashMap::new(),
            selected_event: 0,
            selected_controller: 0,
            selected_submodel: (0, 0),
            selected_pose: 0,
            options: None,
            wizard: None,
            export_uv: None,
            file_browser_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            log_path: None,
            single_instance: None,
            controller_value: 0.0,
            last_window_title: "Half-Life Asset Manager".to_string(),
            flow_mode: false,
            dock_collapsed: false,
            open_select: None,
            texture_scale: 1.0,
            texture_mesh: 0,
            texture_show_uv: false,
            texture_antialias: true,
            viewport_stats: Arc::new(viewport::ViewportStats::default()),
            control: None,
            fps: 0,
            fps_last_frames: 0,
            fps_last_time: -1.0,
            menus_ready: false,
            move_keys: MoveKeys::default(),
            color_picker: None,
        }
    }
}

pub fn panel_slug(panel: PanelId) -> String {
    panel.name().replace(' ', "-")
}

pub fn run() {
    // Rune does not load the executable's icon by itself; set the window/taskbar icon from the
    // packaged PNG before the window is created.
    let _ = rune::set_app_icon(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../distribution/hlam-icon.png"
        ))
        .to_vec(),
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = hlam_app::parse_command_line(&args);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let control_args = match hlam_mcp::parse_control_args(&args) {
        Ok(value) => value,
        Err(err) => {
            eprintln!("hlam: {err}");
            return;
        }
    };
    let mut control_server: Option<hlam_mcp::ControlServer> = None;
    if let Some(port) = control_args.port {
        let token_path = control_args.token_file.clone().unwrap_or_else(|| {
            hlam_app::config_directory(parsed.portable, &exe_dir).join("control-token.txt")
        });
        let setup = hlam_mcp::load_or_create_token(&token_path).and_then(|token| {
            let roots = hlam_mcp::RootPolicy::from_read_roots(
                control_args.read_roots.clone(),
                control_args.write_root.clone(),
            )?;
            hlam_mcp::ControlServer::bind(port, token, roots)
        });
        match setup {
            Ok(server) => {
                if let Ok(addr) = server.local_addr() {
                    eprintln!(
                        "hlam: control server listening on {addr} (token file {})",
                        token_path.display()
                    );
                }
                control_server = Some(server);
            }
            Err(err) => eprintln!("hlam: failed to start control server: {err}"),
        }
    }
    let headless = rune::is_headless()
        || args
            .iter()
            .any(|a| matches!(a.as_str(), "--snap" | "--tree" | "--script"));
    let flow_mode = args.iter().any(|a| a == "--script");
    let single_instance = if headless {
        None
    } else {
        match hlam_app::runtime::acquire_or_forward(
            "Half-Life Asset Manager",
            parsed.files.first().map(PathBuf::as_path),
        ) {
            Ok(Some(instance)) => Some(instance),
            Ok(None) => return,
            Err(_) => None,
        }
    };
    let spec = AppSpec::<ShellState> {
        on_key: Some(on_key),
        poll: Some(poll),
        ..AppSpec::new(
            "Half-Life Asset Manager",
            (1280.0, 800.0),
            ShellState::default,
            view,
        )
    };
    let viewport_stats = Arc::new(viewport::ViewportStats::default());
    let mut app = App::new(spec).compositor(viewport::ViewportCompositor::with_stats(
        viewport_stats.clone(),
    ));
    let initial_app = AppState::new();
    let initial_dock = if flow_mode {
        DockState::reset()
    } else {
        DockState::legacy()
    };
    for item in menus::build_menus(
        &initial_app,
        &initial_dock,
        initial_app.show_controls_bar,
        initial_app.show_timeline,
        !initial_dock.visible_panels().is_empty(),
    ) {
        app = app.menu_item(item);
    }
    let handle = app.handle();
    let init_handle = handle.clone();
    let portable = parsed.portable;
    let initial_files = parsed.files;
    let state_stats = viewport_stats;
    app.init(move || {
        let mut state = ShellState {
            handle: Some(init_handle),
            single_instance,
            flow_mode,
            viewport_stats: state_stats,
            control: control_server,
            ..ShellState::default()
        };
        state.init_from_command_line(portable, &exe_dir, &initial_files);
        state
    })
    .run();
}

fn move_action(text: &str, mods: rune::Mods) -> Option<MoveAction> {
    if mods.cmd || mods.alt || mods.ctrl {
        return None;
    }
    match text.to_ascii_lowercase().as_str() {
        "w" => Some(MoveAction::Forward),
        "s" => Some(MoveAction::Back),
        "a" => Some(MoveAction::Left),
        "d" => Some(MoveAction::Right),
        "e" => Some(MoveAction::Up),
        "q" => Some(MoveAction::Down),
        _ => None,
    }
}

fn camera_movement_allowed(s: &ShellState) -> bool {
    s.color_picker.is_none()
        && s.dialog.is_none()
        && s.options.is_none()
        && s.wizard.is_none()
        && s.export_uv.is_none()
        && s.app
            .active_asset()
            .is_some_and(|asset| asset.camera_kind == CameraKind::FreeLook)
}

fn camera_movement_active(s: &ShellState) -> bool {
    camera_movement_allowed(s) && s.move_keys.any_movement()
}

fn apply_camera_movement(s: &mut ShellState, dt: f32) -> bool {
    if !camera_movement_allowed(s) {
        if s.move_keys != MoveKeys::default() {
            s.move_keys.clear();
        }
        return false;
    }
    let keys = s.move_keys;
    if !keys.any_movement() || dt <= 0.0 {
        return false;
    }
    let forward = i32::from(keys.forward) - i32::from(keys.back);
    let strafe = i32::from(keys.right) - i32::from(keys.left);
    let up = i32::from(keys.up) - i32::from(keys.down);
    const FREE_LOOK_SPEED: f32 = 120.0;
    const SHIFT_BOOST: f32 = 3.0;
    let speed = FREE_LOOK_SPEED * if keys.boost { SHIFT_BOOST } else { 1.0 };
    let Some(asset) = s.app.active_asset_mut() else {
        return false;
    };
    asset
        .camera
        .apply_free_look_movement(forward as f32, strafe as f32, up as f32, speed, dt);
    true
}

fn on_key(s: &mut ShellState, event: &KeyEvent, tx: &mut Tx) -> bool {
    match &event.key {
        Key::Escape => {
            if s.color_picker.is_some() {
                color_picker::cancel_color_picker(s);
                true
            } else if s.dialog.is_some() {
                s.dialog = None;
                true
            } else {
                false
            }
        }
        Key::Command('o') => {
            open_file_dialog(tx);
            true
        }
        Key::Command('s') => {
            s.save_active();
            true
        }
        Key::Command('w') => {
            s.request_close_active();
            true
        }
        Key::Command('z') => {
            s.undo_active();
            true
        }
        Key::Text(text) => match move_action(text, event.mods) {
            Some(action) if camera_movement_allowed(s) => {
                s.move_keys.set(action, true);
                s.move_keys.boost = event.mods.shift;
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn on_key_up(s: &mut ShellState, event: &KeyEvent, _tx: &mut Tx) -> bool {
    let Key::Text(text) = &event.key else {
        return false;
    };
    let Some(action) = move_action(text, event.mods) else {
        return false;
    };
    let was_active = s.move_keys.any_movement();
    s.move_keys.set(action, false);
    if was_active && !s.move_keys.any_movement() {
        s.move_keys.boost = false;
    }
    true
}

fn poll_control(s: &mut ShellState) -> bool {
    let Some(mut control) = s.control.take() else {
        return false;
    };
    let processed =
        control.poll(|ctx, name, arguments| control::handle_tool(s, ctx, name, arguments));
    s.control = Some(control);
    processed
}

fn poll(s: &mut ShellState, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if poll_control(s) {
        s.bump_frame();
        s.refresh_menus();
        changed = true;
    }
    if !s.menus_ready {
        s.menus_ready = true;
        s.refresh_menus();
    }
    if let Some(instance) = &s.single_instance {
        for path in instance.poll_files() {
            changed |= s.open_path(path);
        }
    }
    let title = s.app.window_title();
    if title != s.last_window_title {
        s.last_window_title = title.clone();
        tx.set_title(title);
    }
    let frames = s.viewport_stats.frames.load(Ordering::Relaxed);
    if s.fps_last_time < 0.0 {
        s.fps_last_time = t;
        s.fps_last_frames = frames;
    } else if t - s.fps_last_time >= 0.5 {
        let elapsed = t - s.fps_last_time;
        let delta = frames.saturating_sub(s.fps_last_frames);
        let fps = (delta as f64 / elapsed).round().max(0.0) as u32;
        if fps != s.fps {
            s.fps = fps;
            changed = true;
        }
        s.fps_last_time = t;
        s.fps_last_frames = frames;
    }
    let dt = (t - s.last_poll_time).clamp(0.0, 0.25);
    s.last_poll_time = t;
    let playing = s
        .app
        .active_asset()
        .is_some_and(|asset| asset.entity.play_sequence);
    eprintln!("DBG poll: before audio dt={dt}");
    s.audio.drive(&s.app);
    eprintln!("DBG poll: after audio");
    if dt > 0.0 {
        let before = s.app.frame_key;
        let animating = s
            .app
            .active_asset()
            .is_some_and(|asset| asset.entity.play_sequence && !asset.pose_skeleton);
        if animating {
            // Advance animation in fixed ticks: `tick_rate` is the simulation frequency in Hz.
            let step = 1.0 / f64::from(s.app.settings.tick_rate.clamp(1, 1000));
            s.tick_accumulator = (s.tick_accumulator + dt).min(0.25);
            while s.tick_accumulator + 1e-9 >= step {
                s.tick_accumulator = (s.tick_accumulator - step).max(0.0);
                s.app.tick(step as f32);
            }
        } else {
            s.tick_accumulator = 0.0;
        }
        changed |= s.app.frame_key != before;
        eprintln!("DBG poll: after ticks");
        if apply_camera_movement(s, dt as f32) {
            s.bump_frame();
            changed = true;
        }
        eprintln!("DBG poll: after camera");
    }
    let moving = camera_movement_active(s);
    if playing || moving {
        // Rune only polls on input/wakes by default; keep the display-rate frame loop alive
        // while a sequence is playing or Free Look movement keys are held, and stop asking when
        // playback pauses or the keys are released.
        tx.wake_after(std::time::Duration::ZERO);
    }
    if s.control.is_some() {
        // Keep the loopback control server responsive even while the UI is otherwise idle.
        tx.wake_after(std::time::Duration::from_millis(50));
    }
    changed
}

impl ShellState {
    pub fn init_from_command_line(
        &mut self,
        portable: bool,
        exe_dir: &std::path::Path,
        files: &[PathBuf],
    ) {
        let source = self.app.init_persisted_config(portable, exe_dir);
        if self.flow_mode {
            // Headless UI flows exercise the full panel contents; keep their dock tall enough
            // for every key while the interactive app uses the compact legacy dock height.
            self.app.settings.dock_height = DOCK_FLOW_HEIGHT;
        } else {
            self.dock = DockState::legacy();
        }
        self.log_path = self.app.log_file.clone();
        self.file_browser_dir = if !self.app.settings.file_list_root_directory.is_empty() {
            PathBuf::from(&self.app.settings.file_list_root_directory)
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        };
        self.app
            .log_message(LogLevel::Info, format!("Configuration source: {source:?}"));
        self.app.log_message(
            LogLevel::Info,
            format!("Audio backend: {}", self.audio.engine.backend_name()),
        );
        self.dialog = None;
        self.options = None;
        self.wizard = None;
        self.export_uv = None;
        self.refresh_menus();
        for path in files {
            self.open_path(path.clone());
        }
    }

    pub fn bump_frame(&mut self) {
        self.app.frame_key = self.app.frame_key.wrapping_add(1);
    }

    /// Appends an informational entry to the Messages panel and log file.
    pub fn notify(&mut self, message: impl Into<String>) {
        self.app.log_message(LogLevel::Info, message);
    }

    /// Appends a warning to the Messages panel and log file.
    pub fn notify_warning(&mut self, message: impl Into<String>) {
        self.app.log_message(LogLevel::Warning, message);
    }

    /// Appends an error to the Messages panel and log file.
    pub fn notify_error(&mut self, message: impl Into<String>) {
        self.app.log_message(LogLevel::Error, message);
    }

    pub fn refresh_menus(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let items = menus::build_menus(
            &self.app,
            &self.dock,
            self.app.show_controls_bar,
            self.app.show_timeline,
            !self.dock_collapsed && !self.dock.visible_panels().is_empty(),
        );
        let _ = handle.set_menu(items);
    }

    pub fn open_path(&mut self, path: PathBuf) -> bool {
        if let Some(key) = dialogs::detect_forwarding_program(&path)
            && let Some(program) = self.app.settings.external_program(key).cloned()
        {
            if program.executable_path.trim().is_empty() {
                self.notify_warning(format!("Forwarding requires {}", program.name));
            } else if self.app.settings.prompt_external_program_launch {
                self.dialog = Some(Dialog::ExternalPrompt(key.to_string(), Some(path.clone())));
            } else {
                dialogs::launch_external_now(self, key, Some(&path));
            }
            self.refresh_menus();
            return false;
        }
        match self.app.open_file(&path) {
            Ok(id) => {
                self.selected_bone = 0;
                self.selected_texture = 0;
                self.selected_attachment = 0;
                self.selected_hitbox = 0;
                self.bump_frame();
                self.refresh_menus();
                self.activate_asset(id);
                true
            }
            Err(err) => {
                let message = format!("Open failed: {err}");
                self.app.log_message(LogLevel::Error, message);
                self.dock.show(PanelId::Messages);
                self.dock.focus(PanelId::Messages);
                self.refresh_menus();
                false
            }
        }
    }

    pub fn activate_asset(&mut self, id: AssetId) {
        self.app.set_active(Some(id));
        self.bone_drag = None;
        self.sync_timeline_speed_field();
        self.sync_bone_fields();
        self.refresh_menus();
    }

    pub fn hide_panel(&mut self, panel: PanelId) {
        self.dock.hide(panel);
        self.refresh_menus();
    }

    pub fn toggle_panel(&mut self, panel: PanelId) {
        if self.dock.is_visible(panel) {
            self.hide_panel(panel);
        } else {
            self.dock.show(panel);
            self.dock.focus(panel);
            self.refresh_menus();
        }
    }

    pub fn reset_layout(&mut self) {
        self.dock = if self.flow_mode {
            DockState::reset()
        } else {
            DockState::legacy()
        };
        self.dock_collapsed = false;
        self.app.settings.dock_height = if self.flow_mode {
            DOCK_FLOW_HEIGHT
        } else {
            hlam_app::DEFAULT_DOCK_HEIGHT
        };
        if !self.flow_mode {
            let _ = self.app.save_settings();
        }
        self.refresh_menus();
    }

    pub fn toggle_dock_panels(&mut self) {
        if self.dock.visible_panels().is_empty() {
            self.dock = if self.flow_mode {
                DockState::reset()
            } else {
                DockState::legacy()
            };
            self.dock_collapsed = false;
        } else {
            self.dock_collapsed = !self.dock_collapsed;
        }
        self.refresh_menus();
    }

    pub fn save_dock_height(&mut self) {
        if self.flow_mode {
            return;
        }
        self.app.settings.dock_height = self
            .app
            .settings
            .dock_height
            .clamp(hlam_app::MIN_DOCK_HEIGHT, hlam_app::MAX_DOCK_HEIGHT);
        let _ = self.app.save_settings();
    }

    pub fn toggle_edit_controls(&mut self) {
        self.app.show_edit_controls = !self.app.show_edit_controls;
        self.app.settings.show_edit_controls = self.app.show_edit_controls;
        self.refresh_menus();
    }

    pub fn toggle_fullscreen(&mut self, tx: &mut Tx) {
        self.app.fullscreen = !self.app.fullscreen;
        tx.set_full_screen(self.app.fullscreen);
        self.refresh_menus();
    }

    pub fn toggle_controls_bar(&mut self) {
        self.app.show_controls_bar = !self.app.show_controls_bar;
        self.refresh_menus();
    }

    pub fn toggle_timeline(&mut self) {
        self.app.show_timeline = !self.app.show_timeline;
        self.refresh_menus();
    }

    pub fn toggle_scene_flag(&mut self, flag: hlam_render::scene::DisplayFlag) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.scene.toggle_flag(flag);
        }
        self.bump_frame();
    }

    pub fn set_render_mode(&mut self, mode: RenderMode) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.scene.render_mode = mode;
        }
        self.bump_frame();
    }

    pub fn reset_display_flags(&mut self) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.scene.reset_display_flags();
        }
        self.bump_frame();
    }

    pub fn adjust_light_ambient(&mut self, delta: i32) {
        if let Some(asset) = self.app.active_asset_mut() {
            let value = i32::from(asset.scene.sky_light.ambient) + delta;
            asset.scene.sky_light.ambient = value.clamp(0, 255) as u8;
        }
        self.bump_frame();
    }

    pub fn adjust_light_shade(&mut self, delta: i32) {
        if let Some(asset) = self.app.active_asset_mut() {
            let value = i32::from(asset.scene.sky_light.shade) + delta;
            asset.scene.sky_light.shade = value.clamp(0, 255) as u8;
        }
        self.bump_frame();
    }

    pub fn set_camera_kind(&mut self, kind: CameraKind) {
        if kind != CameraKind::FreeLook {
            self.move_keys.clear();
        }
        if let Some(asset) = self.app.active_asset_mut()
            && asset.camera_kind != kind
        {
            match asset.camera_kind {
                CameraKind::ArcBall => asset.arcball_camera = asset.camera,
                CameraKind::FreeLook => asset.free_look_camera = asset.camera,
                CameraKind::FirstPerson => asset.first_person_camera = asset.camera,
            }
            asset.camera_kind = kind;
            asset.camera = match kind {
                CameraKind::ArcBall => asset.arcball_camera,
                CameraKind::FreeLook => asset.free_look_camera,
                CameraKind::FirstPerson => asset.first_person_camera,
            };
        }
        self.bump_frame();
    }

    pub fn cycle_camera(&mut self, next: bool) {
        let kind = self
            .app
            .active_asset()
            .map(|asset| {
                if next {
                    asset.camera_kind.next()
                } else {
                    asset.camera_kind.previous()
                }
            })
            .unwrap_or(CameraKind::ArcBall);
        self.set_camera_kind(kind);
    }

    pub fn center_camera(&mut self) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.center_current_camera();
        }
        self.bump_frame();
    }

    pub fn save_view(&mut self) {
        let saved = self.app.active_asset().map(|asset| SavedView {
            camera: asset.camera,
            target: asset.camera_target,
            kind: asset.camera_kind,
        });
        if let Some(saved) = saved {
            self.saved_view = Some(saved);
        }
    }

    pub fn restore_view(&mut self) {
        let Some(saved) = self.saved_view else {
            return;
        };
        if let Some(asset) = self.app.active_asset_mut() {
            asset.camera = saved.camera;
            asset.camera_target = saved.target;
            asset.camera_kind = saved.kind;
            match saved.kind {
                CameraKind::ArcBall => asset.arcball_camera = saved.camera,
                CameraKind::FreeLook => asset.free_look_camera = saved.camera,
                CameraKind::FirstPerson => asset.first_person_camera = saved.camera,
            }
        }
        self.bump_frame();
    }

    pub fn select_sequence(&mut self, index: usize) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.set_sequence(index as i32);
        }
        self.selected_event = 0;
        self.bump_frame();
    }

    pub fn step_sequence(&mut self, id: AssetId, delta: i32) {
        if let Some(asset) = self.app.asset_mut(id) {
            let count = asset.editable.sequences.len() as i32;
            if count == 0 {
                return;
            }
            let current = asset.entity.sequence.max(0);
            let next = (current + delta).rem_euclid(count);
            asset.set_sequence(next);
        }
        self.bump_frame();
    }

    pub fn set_bodygroup(&mut self, index: usize, value: i32) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.set_bodygroup(index, value);
        }
        self.bump_frame();
    }

    pub fn cycle_bodygroup(&mut self, index: usize) {
        if let Some(asset) = self.app.active_asset_mut() {
            let count = asset
                .editable
                .bodyparts
                .get(index)
                .map(|part| part.models.len() as i32)
                .unwrap_or(0);
            if count <= 0 {
                return;
            }
            let current = asset.body_value_for_group(index);
            let next = (current + 1).rem_euclid(count);
            asset.set_bodygroup(index, next);
        }
        self.bump_frame();
    }

    pub fn set_skin(&mut self, value: i32) {
        if let Some(asset) = self.app.active_asset_mut() {
            asset.set_skin(value);
        }
        self.bump_frame();
    }

    pub fn save_active(&mut self) {
        let Some(id) = self.app.active_id() else {
            self.notify_warning("No active asset to save");
            return;
        };
        match self.app.save_asset(id) {
            Ok(()) => {
                self.refresh_menus();
            }
            Err(err) => self.notify_error(format!("Save failed: {err}")),
        }
    }

    pub fn request_close_active(&mut self) {
        if let Some(id) = self.app.active_id() {
            self.request_close_asset(id);
        }
    }

    pub fn request_close_asset(&mut self, id: AssetId) {
        let modified = self
            .app
            .asset(id)
            .map(|asset| asset.modified)
            .unwrap_or(false);
        if modified {
            self.dialog = Some(Dialog::CloseUnsaved(id));
        } else {
            self.close_asset_discard(id);
        }
    }

    pub fn request_close_all(&mut self) {
        let any_modified = self.app.assets().iter().any(|asset| asset.modified);
        if any_modified {
            self.dialog = Some(Dialog::CloseAllUnsaved);
        } else {
            let _ = self.app.close_all(true);
            self.sync_timeline_speed_field();
            self.bump_frame();
            self.refresh_menus();
        }
    }

    pub fn close_asset_discard(&mut self, id: AssetId) {
        let name = self
            .app
            .asset(id)
            .map(|asset| asset.display_name())
            .unwrap_or_default();
        match self.app.close_asset(id, true) {
            Ok(()) => {
                self.dialog = None;
                self.notify(format!("Closed {name}"));
                self.bone_drag = None;
                self.sync_timeline_speed_field();
                self.sync_bone_fields();
                self.bump_frame();
                self.refresh_menus();
            }
            Err(err) => self.notify_error(format!("Close failed: {err}")),
        }
    }

    pub fn confirm_close_discard(&mut self) {
        match self.dialog.take() {
            Some(Dialog::CloseUnsaved(id)) => self.close_asset_discard(id),
            Some(Dialog::CloseAllUnsaved) => {
                let ids: Vec<AssetId> = self.app.assets().iter().map(|asset| asset.id).collect();
                for id in ids {
                    let _ = self.app.close_asset(id, true);
                }
                self.sync_timeline_speed_field();
                self.sync_bone_fields();
                self.bump_frame();
                self.refresh_menus();
            }
            Some(_) | None => {}
        }
    }

    pub fn cancel_dialog(&mut self) {
        self.dialog = None;
    }

    fn viewport_drag(&mut self, id: AssetId, d: &Drag) {
        match d.phase {
            Phase::Down => {
                if let Some(asset) = self.app.asset(id) {
                    self.drag_start_camera =
                        Some((asset.camera, asset.camera_target, asset.camera_kind));
                }
            }
            Phase::Move | Phase::Up => {
                let Some((start, target, kind)) = self.drag_start_camera else {
                    return;
                };
                let Some(current) = self.app.asset(id).map(|asset| asset.camera) else {
                    return;
                };
                let sensitivity =
                    f32::from(self.app.settings.mouse_sensitivity.clamp(1, 20) as u8) / 5.0;
                let dx = d.dx
                    * sensitivity
                    * if self.app.settings.invert_mouse_x {
                        -1.0
                    } else {
                        1.0
                    };
                let dy = d.dy
                    * sensitivity
                    * if self.app.settings.invert_mouse_y {
                        -1.0
                    } else {
                        1.0
                    };
                let desired = match kind {
                    CameraKind::ArcBall => {
                        // Keep the current distance so wheel zoom during a drag is preserved;
                        // drag angles are cumulative since press, so they anchor to the snapshot.
                        let mut camera = StudioCamera::arc_ball(
                            target,
                            start.pitch - dy,
                            start.yaw - dx,
                            current.distance,
                        );
                        camera.fov = start.fov;
                        camera.width = start.width;
                        camera.height = start.height;
                        camera
                    }
                    CameraKind::FreeLook => {
                        // Keep the live origin so WASD/wheel movement during a drag is preserved.
                        let mut camera = current;
                        camera.pitch = start.pitch - dy;
                        camera.yaw = start.yaw - dx;
                        camera
                    }
                    CameraKind::FirstPerson => current,
                };
                if kind != CameraKind::FirstPerson
                    && let Some(asset) = self.app.asset_mut(id)
                {
                    asset.camera = desired;
                }
                self.app.frame_key = self.app.frame_key.wrapping_add(1);
            }
        }
        if d.phase == Phase::Up {
            self.drag_start_camera = None;
        }
    }

    fn viewport_wheel(&mut self, id: AssetId, dy: f32) {
        let wheel = self.app.settings.mouse_wheel_speed.clamp(1, 2048) as f32 / 5.0;
        if let Some(asset) = self.app.asset_mut(id) {
            match asset.camera_kind {
                CameraKind::ArcBall => {
                    let step = -dy * asset.camera.distance.max(0.1) * 0.002 * wheel;
                    asset.zoom_camera(step);
                }
                CameraKind::FreeLook => {
                    let move_amount = -dy * wheel;
                    let forward = asset.camera.forward();
                    asset.camera.origin += forward * move_amount;
                }
                CameraKind::FirstPerson => return,
            }
        }
        self.bump_frame();
    }
}

pub fn open_file_dialog(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Open StudioModel".into(),
        ..Default::default()
    }
    .filter("Half-Life StudioModel", &["mdl", "dol"]);
    tx.open_file(options, |s: &mut ShellState, result, _tx| match result {
        Ok(Some(path)) => {
            s.open_path(path);
        }
        Ok(None) => {}
        Err(err) => {
            s.notify_error(format!("Open dialog error: {err}"));
        }
    });
}

pub fn browse_background_image_dialog(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Background Image".into(),
        ..Default::default()
    }
    .filter("Images", &["png", "bmp", "jpg", "jpeg", "webp"]);
    tx.open_file(options, |s: &mut ShellState, result, _tx| match result {
        Ok(Some(path)) => {
            let _ = s.set_background_image_from_path(&path);
        }
        Ok(None) => {}
        Err(err) => s.notify_error(format!("Background image dialog error: {err}")),
    });
}

pub fn save_as_dialog(s: &mut ShellState, tx: &mut Tx) {
    let Some(id) = s.app.active_id() else {
        s.notify_warning("No active asset to save");
        return;
    };
    let file_name = s
        .app
        .asset(id)
        .map(|asset| asset.display_name())
        .unwrap_or_else(|| "model.mdl".to_string());
    let options = FileDialogOptions {
        title: "Save StudioModel As".into(),
        file_name: Some(file_name),
        ..Default::default()
    }
    .filter("Half-Life StudioModel", &["mdl", "dol"]);
    tx.save_file(
        options,
        move |s: &mut ShellState, result, _tx| match result {
            Ok(Some(path)) => match s.app.save_asset_as(id, &path) {
                Ok(()) => {
                    s.refresh_menus();
                }
                Err(err) => s.notify_error(format!("Save As failed: {err}")),
            },
            Ok(None) => {}
            Err(err) => s.notify_error(format!("Save dialog error: {err}")),
        },
    );
}

fn bar_button(t: &tok::Theme, key: &str, label: &str, checked: bool) -> El {
    let accent = tok::accent(0, false);
    el().key(key)
        .role("button")
        .label(label)
        .checked(checked)
        .focusable(true)
        .h(24.0)
        .px(space::S2)
        .center()
        .radius(radius::SM)
        .fill(if checked {
            accent.alpha(0.22)
        } else {
            t.control_track
        })
        .hover(t.hover)
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if checked { accent } else { t.text }),
        )
}

fn asset_tabs(s: &ShellState, t: &tok::Theme) -> El {
    let accent = tok::accent(0, false);
    let mut tabs = row()
        .key("asset-tabs")
        .role("tablist")
        .w_full()
        .min_h(32.0)
        .px(space::S2)
        .py(3.0)
        .gap(space::S1)
        .items_center()
        .fill(t.bg);
    for asset in s.app.assets() {
        let id = asset.id;
        let selected = s.app.active_id() == Some(id);
        let label = asset.display_name();
        let modified = if asset.modified { "*" } else { "" };
        let tab = el()
            .key(format!("asset-tab-{}", id.0))
            .role("tab")
            .label(label.clone())
            .checked(selected)
            .focusable(true)
            .h(24.0)
            .px(space::S2)
            .center_y()
            .radius(radius::SM)
            .fill(if selected {
                accent.alpha(0.22)
            } else {
                t.control_track
            })
            .hover(t.hover)
            .on_press(move |st: &mut ShellState| st.activate_asset(id))
            .child(
                text(format!("{modified}{label}"))
                    .font(type_::LABEL)
                    .color(if selected { accent } else { t.text }),
            );
        let close = el()
            .key(format!("asset-tab-close-{}", id.0))
            .role("button")
            .label(format!("Close {label}"))
            .focusable(true)
            .size(20.0, 20.0)
            .center()
            .radius(radius::SM)
            .hover(t.hover)
            .on_press(move |st: &mut ShellState| st.request_close_asset(id))
            .child(text("×").color(t.text_secondary));
        tabs = tabs.child(
            row()
                .key(format!("asset-tab-wrap-{}", id.0))
                .center_y()
                .radius(radius::SM)
                .fill(if selected {
                    accent.alpha(0.12)
                } else {
                    t.control_track
                })
                .child(tab)
                .child(close),
        );
    }
    tabs = tabs.child(bar_button(t, "asset-tab-open", "+", false).on_press(
        |_: &mut ShellState, tx: &mut Tx| {
            open_file_dialog(tx);
        },
    ));
    tabs
}

fn controls_bar(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let id = asset.id;
    let accent = tok::accent(0, false);
    let playing = asset.entity.play_sequence;
    let sequence = asset.entity.sequence;
    let seq_label = asset
        .editable
        .sequences
        .get(usize::try_from(sequence).unwrap_or(usize::MAX))
        .map(|seq| format!("{sequence}: {}", seq.label))
        .unwrap_or_else(|| "none".to_string());
    let drawn_polygons = s.viewport_stats.drawn_polygons.load(Ordering::Relaxed);
    let separator = || el().w(1.0).h(16.0).fill(t.card_border);
    let mut bar = row()
        .key("controls-bar")
        .role("toolbar")
        .label("Model controls")
        .w_full()
        .min_h(34.0)
        .px(space::S2)
        .py(3.0)
        .gap(space::S1)
        .items_center()
        .flex_wrap()
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text("FPS:")
                .key("info-fps-label")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            row().w(36.0).justify_end().child(
                text(format!("{}", s.fps))
                    .key("info-fps")
                    .font(type_::LABEL)
                    .color(t.text),
            ),
        )
        .child(separator())
        .child(
            text("Drawn Polygons:")
                .key("info-polygons-label")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            row().w(56.0).justify_end().child(
                text(format!("{drawn_polygons}"))
                    .key("info-polygons")
                    .font(type_::LABEL)
                    .color(t.text),
            ),
        )
        .child(separator())
        .child(
            bar_button(t, "ctrl-view-scene", "Scene", !asset.view_texture).on_press(
                move |st: &mut ShellState| {
                    if let Some(asset) = st.app.asset_mut(id) {
                        asset.view_texture = false;
                    }
                    st.bump_frame();
                },
            ),
        )
        .child(
            bar_button(t, "ctrl-view-texture", "Texture", asset.view_texture).on_press(
                move |st: &mut ShellState| {
                    if let Some(asset) = st.app.asset_mut(id) {
                        asset.view_texture = true;
                    }
                    st.bump_frame();
                },
            ),
        )
        .child(text("Pose").font(type_::LABEL).color(t.text_secondary))
        .child(
            bar_button(t, "ctrl-pose-sequences", "Sequences", !asset.pose_skeleton).on_press(
                move |st: &mut ShellState| {
                    if let Some(asset) = st.app.asset_mut(id) {
                        asset.pose_skeleton = false;
                    }
                    st.bump_frame();
                },
            ),
        )
        .child(
            bar_button(t, "ctrl-pose-skeleton", "Skeleton", asset.pose_skeleton).on_press(
                move |st: &mut ShellState| {
                    if let Some(asset) = st.app.asset_mut(id) {
                        asset.pose_skeleton = true;
                    }
                    st.bump_frame();
                },
            ),
        )
        .child(separator())
        .child(
            bar_button(
                t,
                "ctrl-play",
                if playing { "Pause" } else { "Play" },
                playing,
            )
            .on_press(move |st: &mut ShellState| {
                st.activate_asset(id);
                st.app.toggle_play();
                st.bump_frame();
            }),
        )
        .child(
            bar_button(t, "ctrl-seq-prev", "◀", false).on_press(move |st: &mut ShellState| {
                st.step_sequence(id, -1);
            }),
        )
        .child(
            text(format!("Seq {seq_label}"))
                .key("ctrl-sequence")
                .font(type_::LABEL)
                .color(t.text),
        )
        .child(
            bar_button(t, "ctrl-seq-next", "▶", false).on_press(move |st: &mut ShellState| {
                st.step_sequence(id, 1);
            }),
        )
        .child(
            bar_button(
                t,
                "ctrl-camera",
                &format!("Camera: {}", asset.camera_kind.name()),
                false,
            )
            .on_press(move |st: &mut ShellState| {
                let next = st
                    .app
                    .asset(id)
                    .map(|a| a.camera_kind.next())
                    .unwrap_or(CameraKind::ArcBall);
                st.set_camera_kind(next);
            }),
        )
        .child(
            bar_button(
                t,
                "ctrl-render-mode",
                &format!("Mode: {:?}", asset.scene.render_mode),
                false,
            )
            .on_press(move |st: &mut ShellState| {
                let next = match st.app.asset(id).map(|a| a.scene.render_mode) {
                    Some(RenderMode::TextureShaded) => RenderMode::Wireframe,
                    Some(RenderMode::Wireframe) => RenderMode::FlatShaded,
                    Some(RenderMode::FlatShaded) => RenderMode::SmoothShaded,
                    _ => RenderMode::TextureShaded,
                };
                st.set_render_mode(next);
            }),
        );

    for (index, part) in asset.editable.bodyparts.iter().enumerate() {
        let value = asset.body_value_for_group(index);
        if part.models.len() <= 1 && index > 3 {
            continue;
        }
        let label = format!("{}: {value}", part.name);
        bar = bar.child(
            el().key(format!("ctrl-bodygroup-{index}"))
                .role("button")
                .label(label.clone())
                .checked(value != 0)
                .focusable(true)
                .h(24.0)
                .px(space::S2)
                .center()
                .radius(radius::SM)
                .fill(t.control_track)
                .hover(t.hover)
                .on_press(move |st: &mut ShellState| st.cycle_bodygroup(index))
                .child(text(label).font(type_::LABEL).color(if value != 0 {
                    accent
                } else {
                    t.text
                })),
        );
    }
    if asset.editable.skin_families.len() > 1 {
        bar = bar.child(
            bar_button(
                t,
                "ctrl-skin",
                &format!("Skin {}", asset.entity.skin),
                asset.entity.skin != 0,
            )
            .on_press(move |st: &mut ShellState| {
                let next = st.app.asset(id).map(|a| {
                    let count = a.editable.skin_families.len() as i32;
                    (a.entity.skin + 1).rem_euclid(count.max(1))
                });
                if let Some(next) = next {
                    st.set_skin(next);
                }
            }),
        );
    }
    bar
}

fn viewport_area(s: &ShellState, t: &tok::Theme) -> El {
    match s.app.active_asset() {
        Some(asset) => {
            let id = asset.id;
            let mut area = el()
                .key("viewport")
                .role("img")
                .label("StudioModel viewport")
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0)
                .min_h(0.0)
                .w_full()
                .h_full()
                .fill(Color::srgb_u8(63, 127, 127))
                .hit()
                .on_drag(move |st: &mut ShellState, d: &mut Drag, _: &mut Tx| {
                    st.viewport_drag(id, d);
                })
                .on_wheel(move |st: &mut ShellState, e: WheelEvent, _: &mut Tx| {
                    st.viewport_wheel(id, e.dy);
                    true
                });
            area = area.child(
                rune::effect(viewport::SLOT)
                    .key("viewport-slot")
                    .grow(1.0)
                    .min_h(0.0)
                    .w_full()
                    .h_full()
                    .effect_data([1.0, 0.0, 0.0, 0.0]),
            );
            col()
                .key("viewport-area")
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0)
                .min_h(VIEWPORT_MIN_HEIGHT)
                .items_stretch()
                .child(area)
        }
        None => col()
            .key("viewport-area")
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .min_h(VIEWPORT_MIN_HEIGHT)
            .center()
            .gap(space::S2)
            .fill(t.bg)
            .child(
                col()
                    .key("viewport-empty")
                    .role("group")
                    .label("No asset loaded")
                    .center()
                    .gap(space::S2)
                    .child(
                        text("Half-Life Asset Manager")
                            .key("window-title")
                            .font(type_::TITLE)
                            .color(t.text),
                    )
                    .child(
                        text("No asset loaded")
                            .key("viewport-empty-title")
                            .font(type_::BODY)
                            .color(t.text_secondary),
                    )
                    .child(
                        text("Use File > Open to load a .mdl or .dol model")
                            .font(type_::LABEL)
                            .color(t.text_secondary),
                    ),
            ),
    }
}

const DOCK_FLOW_HEIGHT: f32 = 380.0;
const DOCK_COLLAPSED_HEIGHT: f32 = 22.0;
const VIEWPORT_MIN_HEIGHT: f32 = 140.0;

fn dock_height(s: &ShellState) -> f32 {
    s.app
        .settings
        .dock_height
        .clamp(hlam_app::MIN_DOCK_HEIGHT, hlam_app::MAX_DOCK_HEIGHT)
}

fn dock_max_height(s: &ShellState, window_height: f32) -> f32 {
    let mut chrome = 10.0 + 8.0; // splitter + dock padding
    if !s.app.assets().is_empty() {
        chrome += 32.0;
    }
    if s.app.show_edit_controls && s.app.show_controls_bar {
        chrome += 36.0;
    }
    if s.app.show_edit_controls && s.app.show_timeline {
        chrome += 40.0;
    }
    (window_height - chrome - VIEWPORT_MIN_HEIGHT).max(hlam_app::MIN_DOCK_HEIGHT)
}

fn dock_splitter(t: &tok::Theme, window_h: f32) -> El {
    el().key("dock-splitter")
        .role("separator")
        .label("Resize panels")
        .w_full()
        .h(10.0)
        .center()
        .fill(t.control_track)
        .hover(t.hover)
        .cursor(Cursor::ResizeNs)
        .on_drag(
            move |s: &mut ShellState, d: &mut Drag, _: &mut Tx| match d.phase {
                Phase::Down => {
                    d.data = dock_height(s);
                    d.set_data_xy([0.0, 0.0]);
                    if d.clicks >= 2 {
                        s.toggle_dock_panels();
                    }
                }
                Phase::Move => {
                    if d.clicks < 2 {
                        if d.dy.abs() > 2.0 {
                            let mut xy = d.data_xy();
                            xy[0] = 1.0;
                            d.set_data_xy(xy);
                        }
                        if d.data_xy()[0] > 0.5 {
                            let max = dock_max_height(s, window_h);
                            let new_h = (d.data - d.dy).clamp(hlam_app::MIN_DOCK_HEIGHT, max);
                            s.app.settings.dock_height = new_h;
                        }
                    }
                }
                Phase::Up => {
                    if d.clicks < 2 {
                        if d.data_xy()[0] > 0.5 {
                            s.save_dock_height();
                        } else {
                            s.toggle_dock_panels();
                        }
                    }
                }
            },
        )
        .child(el().w(44.0).h(3.0).radius(2.0).fill(t.card_border))
}

fn collapsed_dock_bar(t: &tok::Theme) -> El {
    row()
        .key("dock-collapsed")
        .w_full()
        .h(DOCK_COLLAPSED_HEIGHT)
        .items_center()
        .justify_center()
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .child(
            el().key("dock-expand")
                .role("button")
                .label("Show panels")
                .focusable(true)
                .h(18.0)
                .px(10.0)
                .center()
                .radius(radius::SM)
                .fill(t.card)
                .hover(t.hover)
                .on_press(|s: &mut ShellState, _: &mut Tx| {
                    s.toggle_dock_panels();
                })
                .child(text("▴ Panels").font(type_::LABEL).color(t.text)),
        )
}

fn dock_pane(s: &ShellState, t: &tok::Theme, dark: bool) -> El {
    col()
        .key("dock-pane")
        .w_full()
        .h(dock_height(s))
        .min_h(0.0)
        .shrink_by(1.0)
        .fill(t.bg)
        .child(dock_ui::render_dock(s, t, dark))
}

fn view(s: &ShellState, cx: &mut Cx<ShellState>) -> El {
    eprintln!("DBG view: start");
    // The legacy Qt application follows its light Fusion palette; keep the shell on the light
    // Rune tokens so panels and tabs match the original layout's contrast.
    let dark = false;
    let t = tok::theme(dark);
    let window_h = cx.window_height();
    let mut root = col()
        .key("window")
        .role("window")
        .w_full()
        .h_full()
        .fill(t.bg);

    if !s.app.fullscreen && !s.app.assets().is_empty() {
        root = root.child(asset_tabs(s, &t));
    }

    root = root.child(viewport_area(s, &t));

    if !s.app.fullscreen
        && s.app.show_edit_controls
        && s.app.show_controls_bar
        && let Some(asset) = s.app.active_asset()
    {
        root = root.child(controls_bar(s, asset, &t));
    }

    if !s.app.fullscreen && s.app.show_edit_controls {
        if s.dock.visible_panels().is_empty() {
            // Like Qt's dock area: hiding every panel removes the pane and gives the viewport
            // the full height.
        } else if s.dock_collapsed {
            root = root.child(collapsed_dock_bar(&t));
        } else {
            root = root.child(dock_splitter(&t, window_h));
            root = root.child(dock_pane(s, &t, dark));
        }
    }

    if !s.app.fullscreen
        && s.app.show_edit_controls
        && s.app.show_timeline
        && let Some(asset) = s.app.active_asset()
    {
        let id = asset.id;
        root = root.child(timeline::render_timeline(s, id, asset, &t));
    }

    root = root
        .children(dialogs::render_dialog(s, &t))
        .children(dialogs::render_uv_dialog(s, &t))
        .children(options::render_options(s, &t))
        .children(options::render_wizard(s, &t))
        .children(color_picker::render_color_picker(s, &t))
        .on_key_up(on_key_up);
    root
}

fn cancel_dialog(s: &mut ShellState) {
    s.cancel_dialog();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::Path;

    use rune::Runtime;
    use rune::render::OFFSCREEN_FORMAT;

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
    fn shell_view_builds_headless_and_opens_assets() {
        let mut state = ShellState::default();
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.frame(0.0);
        assert!(rt.find("viewport-empty").is_some());
        assert!(rt.find("dock-tab-Scene").is_some());
        assert!(rt.find("panel-body-Scene").is_some());

        rt.update(|s, _| {
            assert!(s.open_path(fixture("basic")));
        });
        rt.frame(1.0);
        assert!(rt.find("viewport-slot").is_some());
        assert!(rt.find("asset-tab-0").is_some());
        assert!(rt.find("ctrl-play").is_some());
        assert!(rt.find("timeline-track").is_some());

        state = rt.state;
        assert_eq!(state.app.assets().len(), 1);
        let _ = OFFSCREEN_FORMAT;
    }

    fn tap_key(rt: &mut Runtime<ShellState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    #[test]
    fn timeline_transport_loop_and_speed_controls_drive_playback() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("multi")));
        if let Some(asset) = state.app.active_asset_mut() {
            asset.entity.play_sequence = false;
            asset.entity.frame = 0.0;
        }
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.poll = Some(poll);
        rt.frame(0.0);
        for key in [
            "timeline-skip-back",
            "timeline-prev",
            "timeline-play",
            "timeline-next",
            "timeline-skip-forward",
            "timeline-loop",
            "timeline-speed",
            "timeline-speed-down",
            "timeline-speed-up",
            "input-timeline_speed",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert!(rt.find("timeline-zoom").is_none());
        assert!(rt.find("timeline-tickrate").is_none());
        assert!(rt.find("status-bar").is_none());

        tap_key(&mut rt, "timeline-next");
        assert_eq!(rt.state.app.active_asset().unwrap().entity.frame, 1.0);
        tap_key(&mut rt, "timeline-prev");
        assert_eq!(rt.state.app.active_asset().unwrap().entity.frame, 0.0);
        assert!(!rt.state.app.active_asset().unwrap().entity.play_sequence);

        let before = rt.state.app.active_asset().unwrap().entity.looping;
        let flags_before = rt.state.app.active_asset().unwrap().editable.sequences[0].flags;
        assert!(before, "loop defaults to On");
        tap_key(&mut rt, "timeline-loop");
        let asset = rt.state.app.active_asset().unwrap();
        assert_eq!(asset.entity.looping, !before);
        assert_eq!(
            asset.editable.sequences[0].flags, flags_before,
            "timeline loop is runtime playback state, not a sequence edit"
        );
        assert!(!asset.modified);

        // Skip buttons move 6 frames at a time instead of jumping to the sequence ends.
        rt.update(|s, _| {
            if let Some(asset) = s.app.active_asset_mut() {
                asset.editable.sequences[0].num_frames = 20;
                asset.entity.frame = 10.0;
                asset.entity.play_sequence = true;
            }
        });
        tap_key(&mut rt, "timeline-skip-forward");
        assert_eq!(rt.state.app.active_asset().unwrap().entity.frame, 16.0);
        assert!(!rt.state.app.active_asset().unwrap().entity.play_sequence);
        tap_key(&mut rt, "timeline-skip-back");
        assert_eq!(rt.state.app.active_asset().unwrap().entity.frame, 10.0);

        tap_key(&mut rt, "timeline-speed-up");
        assert!((rt.state.app.active_asset().unwrap().entity.frame_rate - 1.05).abs() < 1e-6);
        assert_eq!(rt.state.fields.get("timeline_speed").unwrap().text, "1.05");
        tap_key(&mut rt, "timeline-speed-down");
        tap_key(&mut rt, "timeline-speed-down");
        assert!((rt.state.app.active_asset().unwrap().entity.frame_rate - 0.95).abs() < 1e-6);

        rt.update(|s, _| {
            s.fields.get_mut("timeline_speed").unwrap().text = "2.5".to_string();
            s.apply_field("timeline_speed");
        });
        assert!((rt.state.app.active_asset().unwrap().entity.frame_rate - 2.5).abs() < 1e-6);
        rt.update(|s, _| {
            s.fields.get_mut("timeline_speed").unwrap().text = "11".to_string();
            s.apply_field("timeline_speed");
        });
        assert!(rt.state.field_errors.contains_key("timeline_speed"));
        assert!((rt.state.app.active_asset().unwrap().entity.frame_rate - 2.5).abs() < 1e-6);
        rt.update(|s, _| {
            s.fields.get_mut("timeline_speed").unwrap().text = "0".to_string();
            s.apply_field("timeline_speed");
        });
        assert!(rt.state.app.active_asset().unwrap().entity.frame_rate.abs() < 1e-6);
        rt.update(|s, _| {
            s.fields.get_mut("timeline_speed").unwrap().text = "10".to_string();
            s.apply_field("timeline_speed");
        });
        assert!((rt.state.app.active_asset().unwrap().entity.frame_rate - 10.0).abs() < 1e-6);

        // Fixed-step animation: tick_rate 10 Hz advances only after a full 0.1 s step.
        rt.update(|s, _| {
            if let Some(asset) = s.app.active_asset_mut() {
                asset.editable.sequences[0].num_frames = 2;
                asset.editable.sequences[0].fps = 10.0;
                asset.entity.frame_rate = 1.0;
                asset.entity.frame = 0.0;
                asset.entity.looping = false;
                asset.entity.play_sequence = true;
            }
            s.app.settings.tick_rate = 10;
            s.tick_accumulator = 0.0;
        });
        rt.frame(0.05);
        assert!(rt.state.app.active_asset().unwrap().entity.frame.abs() < 1e-4);
        rt.frame(0.05);
        let after = rt.state.app.active_asset().unwrap().entity.frame;
        assert!(
            (after - 1.0).abs() < 1e-4,
            "frame after tick: {after} (accumulator {})",
            rt.state.tick_accumulator
        );
        assert!(!rt.state.app.active_asset().unwrap().entity.play_sequence);
    }

    #[test]
    fn refresh_prompts_for_unsaved_edits_and_reloads_from_disk() {
        let dir = std::env::temp_dir().join(format!("hlam-ui-refresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("multi.mdl");
        std::fs::copy(fixture("multi"), &copy).unwrap();

        let mut state = ShellState::default();
        assert!(state.open_path(copy.clone()));
        let id = state.app.active_id().unwrap();
        let original_eye = state.app.asset(id).unwrap().editable.eye_position;

        state.app.asset_mut(id).unwrap().editable.eye_position =
            hlam_render::glam::Vec3::new(9.0, 8.0, 7.0);
        state.app.mark_modified(id);

        // Unsaved edits open the prompt instead of reloading immediately.
        state.refresh_active();
        assert!(matches!(state.dialog, Some(Dialog::RefreshUnsaved(d)) if d == id));
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.frame(0.0);
        for key in [
            "refresh-dialog",
            "dialog-save",
            "dialog-discard",
            "dialog-cancel",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        state = rt.state;

        // Cancel keeps the in-memory edit.
        state.cancel_dialog();
        assert_eq!(
            state.app.asset(id).unwrap().editable.eye_position,
            hlam_render::glam::Vec3::new(9.0, 8.0, 7.0)
        );
        assert!(state.app.asset(id).unwrap().modified);

        // Discard reloads the disk version.
        state.refresh_active();
        state.confirm_refresh_discard(id);
        assert!(state.dialog.is_none());
        assert_eq!(
            state.app.asset(id).unwrap().editable.eye_position,
            original_eye
        );
        assert!(!state.app.asset(id).unwrap().modified);
        assert_eq!(state.app.assets().len(), 1);

        // Save writes the in-memory edit to disk before reloading.
        state.app.asset_mut(id).unwrap().editable.eye_position =
            hlam_render::glam::Vec3::new(4.0, 5.0, 6.0);
        state.app.mark_modified(id);
        state.refresh_active();
        state.confirm_refresh_save(id);
        let mut check = hlam_app::AppState::new();
        let check_id = check.open_file(&copy).unwrap();
        assert_eq!(
            check.asset(check_id).unwrap().editable.eye_position,
            hlam_render::glam::Vec3::new(4.0, 5.0, 6.0)
        );
        assert!(!state.app.asset(id).unwrap().modified);
        let messages: Vec<&str> = state
            .app
            .messages()
            .iter()
            .map(|m| m.text.as_str())
            .collect();
        assert!(messages.iter().any(|m| m.contains("Reloaded asset")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bones_panel_prefills_fields_edits_axes_and_resets_per_slider() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("multi")));
        let id = state.app.active_id().unwrap();
        assert!(state.app.asset(id).unwrap().editable.bones.len() >= 2);
        state.select_bone(1);
        let bone = state.app.asset(id).unwrap().editable.bones[1].clone();
        let original = state.app.asset(id).unwrap().original_bones[1].clone();
        assert_eq!(state.fields["bone_name"].text, bone.name);
        assert_eq!(
            state.fields["bone_flags"].text,
            format!("0x{:X}", bone.flags)
        );
        assert_eq!(
            state.fields["bone_pos_x"].text,
            super::editing::format_bone_value(bone.axes[0].value)
        );
        assert_eq!(
            state.fields["bone_rot_scale_z"].text,
            super::editing::format_bone_value(bone.axes[5].scale)
        );

        state.fields.get_mut("bone_pos_x").unwrap().text = "12.5".to_string();
        state.apply_field("bone_pos_x");
        let asset = state.app.asset(id).unwrap();
        assert_eq!(asset.editable.bones[1].axes[0].value, 12.5);
        assert_eq!(asset.editable.bones[1].name, bone.name);
        assert!(asset.modified);
        assert_eq!(asset.undo.undo_depth(), 1);
        state.undo_active();
        let asset = state.app.asset(id).unwrap();
        assert_eq!(
            asset.editable.bones[1].axes[0].value,
            original.axes[0].value
        );
        assert_eq!(
            state.fields["bone_pos_x"].text,
            super::editing::format_bone_value(original.axes[0].value)
        );

        // A slider drag previews live and commits a single undo command on release.
        state.drag_bone_axis(id, 1, 0, false, 25.0, Phase::Down);
        state.drag_bone_axis(id, 1, 0, false, 30.0, Phase::Move);
        assert_eq!(state.fields["bone_pos_x"].text, "30");
        state.drag_bone_axis(id, 1, 0, false, 30.0, Phase::Up);
        let asset = state.app.asset(id).unwrap();
        assert_eq!(asset.editable.bones[1].axes[0].value, 30.0);
        assert_eq!(asset.undo.undo_depth(), 1);
        assert_eq!(state.fields["bone_pos_x"].text, "30");

        // Reset restores only that axis to the loaded value and is undoable.
        state.reset_bone_axis(0, false);
        let asset = state.app.asset(id).unwrap();
        assert_eq!(
            asset.editable.bones[1].axes[0].value,
            original.axes[0].value
        );
        assert_eq!(asset.undo.undo_depth(), 2);
        state.reset_bone_axis(0, false);
        assert_eq!(state.app.asset(id).unwrap().undo.undo_depth(), 2);

        // Parent choices resolve names and reject self/cyclic parents.
        state.select_bone(1);
        state.apply_bone_parent_choice(Some(0));
        let parent_name = state.app.asset(id).unwrap().editable.bones[0].name.clone();
        assert_eq!(
            state.app.asset(id).unwrap().editable.bones[1]
                .parent
                .map(|parent| parent.index()),
            Some(0)
        );
        assert_eq!(state.fields["bone_parent"].text, parent_name);
        state.select_bone(0);
        state.apply_bone_parent_choice(Some(0));
        assert!(state.field_errors.contains_key("bone_parent"));
        state.apply_bone_parent_choice(Some(1));
        assert!(state.field_errors.contains_key("bone_parent"));
        state.select_bone(1);
        state.fields.get_mut("bone_parent").unwrap().text = "None".to_string();
        state.apply_field("bone_parent");
        assert_eq!(state.app.asset(id).unwrap().editable.bones[1].parent, None);
    }

    #[test]
    fn bones_panel_renders_sliders_and_live_drag() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("multi")));
        state.select_bone(1);
        let id = state.app.active_id().unwrap();
        let before = state.app.asset(id).unwrap().editable.bones[1].axes[0].value;
        state.dock.focus(PanelId::Bones);
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.frame(0.0);
        for key in [
            "bone-parent-select",
            "bone-pos-scale-toggle",
            "input-bone_pos_x",
            "bone_pos_x-slider",
            "bone_pos_x-reset",
            "bone_rot_x-slider",
            "bone_rot_scale_z-slider",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        let (x, y) = rt.find("bone_pos_x-slider").expect("slider");
        rt.pointer_down(x, y);
        rt.pointer_move(x + 40.0, y);
        rt.pointer_up(x + 40.0, y);
        rt.frame(0.016);
        let asset = rt.state.app.active_asset().unwrap();
        assert_ne!(asset.editable.bones[1].axes[0].value, before);
        assert_eq!(asset.undo.undo_depth(), 1);

        let (rx, ry) = rt.find("bone_pos_x-reset").expect("reset button");
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(0.016);
        let asset = rt.state.app.active_asset().unwrap();
        assert_eq!(asset.editable.bones[1].axes[0].value, before);
        assert_eq!(asset.undo.undo_depth(), 2);
    }

    #[test]
    fn compact_panels_use_selects_in_interactive_mode() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("multi")));
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.frame(0.0);
        for (panel, key) in [
            (PanelId::Sequences, "seq-select"),
            (PanelId::BodyParts, "bodypart-0-select"),
            (PanelId::Bones, "bone-select"),
            (PanelId::BoneControllers, "controller-select"),
            (PanelId::PoseParameters, "pose-select"),
            (PanelId::Attachments, "attachment-select"),
            (PanelId::Hitboxes, "hitbox-select"),
        ] {
            rt.update(|s, _| {
                s.dock.focus(panel);
            });
            rt.frame(0.1);
            assert!(rt.find(key).is_some(), "missing select {key}");
        }
        rt.update(|s, _| {
            s.dock.focus(PanelId::Bones);
            s.open_select = Some("bone-select".into());
        });
        rt.frame(0.2);
        assert!(rt.find("bone-select-option-1").is_some());
    }

    #[test]
    fn dock_panels_collapse_expand_and_reset() {
        let mut state = ShellState::default();
        assert!(!state.dock_collapsed);
        state.toggle_dock_panels();
        assert!(state.dock_collapsed);
        state.toggle_dock_panels();
        assert!(!state.dock_collapsed);
        state.toggle_dock_panels();
        state.reset_layout();
        assert!(!state.dock_collapsed);
        for panel in state.dock.visible_panels() {
            state.hide_panel(panel);
        }
        assert!(state.dock.visible_panels().is_empty());
        state.toggle_dock_panels();
        assert!(!state.dock.visible_panels().is_empty());
        assert!(!state.dock_collapsed);
    }

    #[test]
    fn shell_dock_hide_show_reset_and_camera_timeline_actions() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("basic")));
        state.hide_panel(PanelId::Scene);
        assert!(!state.dock.is_visible(PanelId::Scene));
        state.toggle_panel(PanelId::Scene);
        assert!(state.dock.is_visible(PanelId::Scene));
        state.toggle_panel(PanelId::Lighting);
        state.reset_layout();
        assert!(state.dock.is_visible(PanelId::Lighting));

        state.set_camera_kind(CameraKind::FreeLook);
        assert_eq!(
            state.app.active_asset().map(|a| a.camera_kind),
            Some(CameraKind::FreeLook)
        );
        state.save_view();
        state.set_camera_kind(CameraKind::FirstPerson);
        state.restore_view();
        assert_eq!(
            state.app.active_asset().map(|a| a.camera_kind),
            Some(CameraKind::FreeLook)
        );
        let id = state.app.active_id().expect("active");
        state.set_bodygroup(0, 1);
        state.step_sequence(id, 1);
        state.select_sequence(0);
        state.adjust_light_ambient(8);
        state.adjust_light_shade(-8);
        state.set_render_mode(RenderMode::Wireframe);
        state.toggle_scene_flag(hlam_render::scene::DisplayFlag::Bones);
        state.reset_display_flags();
        let before = state.app.active_asset().map(|a| a.entity.frame);
        state.app.tick(0.1);
        assert!(state.app.active_asset().unwrap().entity.frame >= before.unwrap_or(0.0));
    }

    fn key_event(text: &str) -> KeyEvent {
        KeyEvent {
            key: Key::Text(text.to_string()),
            mods: rune::Mods::default(),
        }
    }

    #[test]
    fn free_look_wasd_moves_camera_and_stops_on_release() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("basic")));
        state.set_camera_kind(CameraKind::FreeLook);
        let env = rune::Env::new(true, 1.0);
        eprintln!("DBG free_look: created runtime");
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        eprintln!("DBG free_look: frame 0 ok");

        let start = rt.state.app.active_asset().unwrap().camera.origin;
        let w = key_event("w");
        rt.key(w.clone());
        eprintln!("DBG free_look: key w ok");
        rt.frame(0.1);
        eprintln!("DBG free_look: frame 0.1a ok");
        assert!(rt.state.move_keys.forward, "W press should be captured");
        rt.frame(0.1);
        eprintln!("DBG free_look: frame 0.1b ok");
        let after_press = rt.state.app.active_asset().unwrap().camera.origin;
        assert!(
            after_press.distance(start) > 0.5,
            "W should move the Free Look camera: {start:?} -> {after_press:?}"
        );
        rt.frame(0.1);
        eprintln!("DBG free_look: frame 0.1c ok");
        let after_hold = rt.state.app.active_asset().unwrap().camera.origin;
        assert!(
            after_hold.distance(after_press) > 0.5,
            "held W should keep moving"
        );

        rt.key_up(w.clone());
        rt.frame(0.05);
        eprintln!("DBG free_look: frame 0.05 ok");
        let after_release = rt.state.app.active_asset().unwrap().camera.origin;
        assert!(!rt.state.move_keys.forward);
        rt.frame(0.1);
        eprintln!("DBG free_look: frame 0.1d ok");
        assert_eq!(
            rt.state.app.active_asset().unwrap().camera.origin,
            after_release
        );

        // Other camera modes ignore WASD.
        rt.update(|s, _| s.set_camera_kind(CameraKind::ArcBall));
        rt.frame(0.01);
        eprintln!("DBG free_look: arcball frame ok");
        rt.key(w.clone());
        rt.frame(0.05);
        eprintln!("DBG free_look: arcball frame 2 ok");
        assert!(!rt.state.move_keys.any_movement());
        rt.key_up(w);

        // Modals (color picker) block camera movement.
        rt.update(|s, _| s.set_camera_kind(CameraKind::FreeLook));
        rt.frame(0.01);
        eprintln!("DBG free_look: freelook frame ok");
        rt.update(|s, _| super::color_picker::open_ground_color_picker(s));
        rt.frame(0.01);
        eprintln!("DBG free_look: picker open frame ok");
        let before = rt.state.app.active_asset().unwrap().camera.origin;
        let w_modal = key_event("w");
        rt.key(w_modal.clone());
        rt.frame(0.1);
        eprintln!("DBG free_look: picker frame 0.1 ok");
        assert_eq!(rt.state.app.active_asset().unwrap().camera.origin, before);
        assert!(!rt.state.move_keys.any_movement());
        rt.key_up(w_modal);
        rt.update(|s, _| super::color_picker::cancel_color_picker(s));
        rt.frame(0.01);
        eprintln!("DBG free_look: done");
    }

    #[test]
    fn free_look_wasd_during_viewport_drag_keeps_movement() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("basic")));
        state.set_camera_kind(CameraKind::FreeLook);
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        let (vx, vy) = rt.find("viewport").expect("viewport");
        rt.pointer_down(vx, vy);
        rt.frame(0.01);
        let start = rt.state.app.active_asset().unwrap().camera;

        let w = key_event("w");
        rt.key(w.clone());
        rt.frame(0.1);
        rt.pointer_move(vx + 30.0, vy + 10.0);
        rt.frame(0.1);
        let dragged = rt.state.app.active_asset().unwrap().camera;
        assert!(
            dragged.origin.distance(start.origin) > 0.5,
            "drag must keep WASD movement instead of snapping back: {:?} -> {:?}",
            start.origin,
            dragged.origin
        );
        assert!(
            (dragged.pitch - start.pitch).abs() > 0.5 || (dragged.yaw - start.yaw).abs() > 0.5,
            "drag should still rotate the camera: {:?} -> {:?}",
            (start.pitch, start.yaw),
            (dragged.pitch, dragged.yaw)
        );

        rt.pointer_up(vx + 30.0, vy + 10.0);
        rt.frame(0.01);
        let released = rt.state.app.active_asset().unwrap().camera;
        assert!(
            released.origin.distance(start.origin) > 0.5,
            "releasing the drag must not snap the camera back: {:?}",
            released.origin
        );
        rt.key_up(w);
        rt.frame(0.01);
    }

    #[test]
    fn background_image_panel_state_and_color_picker_modal_render() {
        let mut state = ShellState::default();
        assert!(state.open_path(fixture("basic")));
        let dir = std::env::temp_dir().join(format!(
            "hlam-bg-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bg.png");
        let mut image = hlam_render::RenderImage::new(4, 2);
        image.clear([10, 20, 30, 255]);
        image.save_png(&path).unwrap();

        state.set_background_image_from_path(&path).unwrap();
        {
            let asset = state.app.active_asset().unwrap();
            assert!(asset.background.show_background);
            let loaded = asset.background.image.as_ref().unwrap();
            assert_eq!((loaded.width(), loaded.height()), (4, 2));
            assert!(asset.background.error.is_none());
        }
        state.set_background_fit(hlam_render::BackgroundFit::Contain);
        assert_eq!(
            state.app.active_asset().unwrap().background.fit,
            hlam_render::BackgroundFit::Contain
        );
        state.toggle_background_show();
        assert!(!state.app.active_asset().unwrap().background.show_background);

        state.dock.focus(PanelId::Background);
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.frame(0.0);
        for key in [
            "background-swatch",
            "background-image-browse",
            "background-image-clear",
            "background-show",
            "background-fit-stretch",
            "background-fit-contain",
            "field-background_image_path",
        ] {
            assert!(rt.find(key).is_some(), "missing background control {key}");
        }

        rt.update(|s, _| super::color_picker::open_background_color_picker(s));
        rt.frame(0.1);
        for key in [
            "color-picker-dialog",
            "color-picker-sv",
            "color-picker-hue",
            "color-picker-original",
            "color-picker-new",
            "field-color_picker_hex",
            "field-color_picker_r",
            "color-picker-reset",
            "color-picker-cancel",
            "color-picker-ok",
        ] {
            assert!(rt.find(key).is_some(), "missing picker control {key}");
        }
        assert!(rt.find("color-picker-alpha").is_none());
        rt.update(|s, _| super::color_picker::cancel_color_picker(s));
        rt.frame(0.1);
        assert!(rt.find("color-picker-dialog").is_none());

        rt.update(|s, _| {
            super::options::open_options(s);
            super::color_picker::open_option_color_picker(s, "BackgroundColor");
        });
        rt.frame(0.1);
        assert!(rt.find("color-picker-dialog").is_some());
        assert!(rt.find("color-picker-alpha").is_some());
        rt.update(|s, _| {
            super::color_picker::cancel_color_picker(s);
            super::options::cancel_options(s);
        });
        rt.frame(0.1);
        assert!(rt.find("color-picker-dialog").is_none());

        let missing = std::path::Path::new("definitely-missing-background.png");
        assert!(rt.state.set_background_image_from_path(missing).is_err());
        assert!(
            rt.state
                .app
                .active_asset()
                .unwrap()
                .background
                .error
                .is_some()
        );
        rt.state.clear_background_image();
        let asset = rt.state.app.active_asset().unwrap();
        assert!(asset.background.image.is_none());
        assert!(asset.background.error.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_loop_sends_sequence_events_to_audio_backend() {
        use std::sync::Mutex;

        use hlam_assets::audio::{AudioBackend, AudioEngine, DummyBackend, SoundRequest};

        struct SharedBackend(Arc<Mutex<DummyBackend>>);
        impl AudioBackend for SharedBackend {
            fn play(&mut self, request: SoundRequest) {
                self.0.lock().unwrap().play(request);
            }
            fn stop_all(&mut self) {
                self.0.lock().unwrap().stop_all();
            }
            fn set_volume(&mut self, volume: f32) {
                self.0.lock().unwrap().set_volume(volume);
            }
            fn set_muted(&mut self, muted: bool) {
                self.0.lock().unwrap().set_muted(muted);
            }
            fn backend_name(&self) -> &'static str {
                "shared-dummy"
            }
        }

        let backend = Arc::new(Mutex::new(DummyBackend::default()));
        let mut state = ShellState {
            audio: super::audio::ShellAudio::with_engine(AudioEngine::new(SharedBackend(
                Arc::clone(&backend),
            ))),
            ..ShellState::default()
        };
        assert!(state.open_path(fixture("multi")));
        {
            let asset = state.app.active_asset_mut().unwrap();
            asset.entity.sequence = 0;
            asset.entity.frame = 0.0;
            asset.entity.play_sequence = true;
            // The fixture sequence is one frame long, so disable looping to avoid firing its
            // frame-0 events again on every wrap.
            asset.entity.looping = false;
        }
        let env = rune::Env::new(true, 1.0);
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.poll = Some(poll);
        rt.frame(0.0);
        rt.frame(0.1);

        // Sequence "one" of the multi fixture has events 1000 "a" and 1001 "b" at frame 0.
        let played = backend.lock().unwrap().played.clone();
        assert_eq!(
            played
                .iter()
                .map(|request| (request.event_id, request.options.as_str()))
                .collect::<Vec<_>>(),
            vec![(1000, "a"), (1001, "b")]
        );

        // Advancing through the same frames must not send the events again.
        rt.frame(0.2);
        rt.frame(0.3);
        assert_eq!(backend.lock().unwrap().played.len(), 2);

        // With audio playback disabled in Options, the loop sends nothing even though the
        // sequence restarts and the looping wrap re-crosses the frame-0 events.
        rt.update(|s, _| {
            s.app.settings.enable_audio_playback = false;
            if let Some(asset) = s.app.active_asset_mut() {
                asset.set_sequence(0);
                asset.entity.looping = true;
                asset.entity.play_sequence = true;
            }
        });
        rt.frame(0.4);
        // Muting the dummy backend clears its history; no new events may arrive.
        assert!(backend.lock().unwrap().played.is_empty());

        // Re-enabling playback in Options sends the events again when the animation resumes.
        rt.update(|s, _| {
            s.app.settings.enable_audio_playback = true;
            if let Some(asset) = s.app.active_asset_mut() {
                asset.set_sequence(0);
                asset.entity.looping = false;
                asset.entity.play_sequence = false;
            }
        });
        rt.frame(0.5);
        rt.update(|s, _| {
            if let Some(asset) = s.app.active_asset_mut() {
                asset.entity.play_sequence = true;
            }
        });
        rt.frame(0.6);
        let resumed = backend.lock().unwrap().played.clone();
        assert_eq!(
            resumed
                .iter()
                .map(|request| (request.event_id, request.options.as_str()))
                .collect::<Vec<_>>(),
            vec![(1000, "a"), (1001, "b")]
        );
    }
}
