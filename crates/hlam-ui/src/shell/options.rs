//! Options overlay (T7.4/T7.5/T7.6) with General, Style, Colors, External Programs, File
//! System, Game Configurations and StudioModel pages, plus the auto-detect wizard.

use hlam_app::config::sync_game_configurations;
use hlam_app::{AppSettings, ColorSettings, MipmapFilter, TextureFilter};
use hlam_assets::validate::{parse_f32_in_range, parse_i32_in_range};
use hlam_fs::GameConfigurations;
use hlam_fs::STEAM_LANGUAGES;
use hlam_fs::autodetect::{DetectedGame, scan_game_directory};
use hlam_fs::gameconfig::GameConfiguration;
use rune::tok::{self, radius, space, type_};
use rune::{Color, El, ScrollSpec, col, el, row, text};

use super::ShellState;
use super::color_picker::color_swatch_button;
use super::panels::{chip, field_row, heading, summary};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsPage {
    General,
    Style,
    Colors,
    ExternalPrograms,
    FileSystem,
    GameConfigurations,
    StudioModel,
}

impl OptionsPage {
    pub const ALL: [OptionsPage; 7] = [
        Self::General,
        Self::Style,
        Self::Colors,
        Self::ExternalPrograms,
        Self::FileSystem,
        Self::GameConfigurations,
        Self::StudioModel,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Style => "Style",
            Self::Colors => "Colors",
            Self::ExternalPrograms => "External Programs",
            Self::FileSystem => "File System",
            Self::GameConfigurations => "Game Configurations",
            Self::StudioModel => "StudioModel",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Style => "style",
            Self::Colors => "colors",
            Self::ExternalPrograms => "external",
            Self::FileSystem => "filesystem",
            Self::GameConfigurations => "gameconfigs",
            Self::StudioModel => "studiomodel",
        }
    }
}

pub struct OptionsState {
    pub page: OptionsPage,
    pub settings: AppSettings,
    pub colors: ColorSettings,
    pub game_configs: GameConfigurations,
    pub selected_color: usize,
    pub selected_program: usize,
    pub selected_gc: usize,
}

impl OptionsState {
    pub fn new(s: &ShellState) -> Self {
        Self {
            page: OptionsPage::General,
            settings: s.app.settings.clone(),
            colors: s.app.colors,
            game_configs: s.app.game_configurations.clone(),
            selected_color: 0,
            selected_program: 0,
            selected_gc: 0,
        }
    }
}

pub struct WizardState {
    pub game_dir: String,
    pub exe: String,
    pub base: String,
    pub detected: Vec<DetectedGame>,
    pub chosen: Vec<DetectedGame>,
    pub scanned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptToggle {
    PauseTimeline,
    AllowMiddle,
    OneAsset,
    InvertX,
    InvertY,
    EnableAudio,
    MuteInactive,
    PlaySounds,
    Pitch,
    VSync,
    Pow2,
    TransparentShots,
    AutoViewmodels,
    TextureView,
    FsHd,
    FsAddon,
    FsDownloads,
    PromptExternal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Min,
    Mag,
    Mipmap,
}

/// Whether a color setting stores an alpha channel (per legacy `ColorSettings`).
pub fn color_has_alpha(name: &str) -> bool {
    matches!(
        name,
        "GroundColor"
            | "BackgroundColor"
            | "HitboxEdgeColor"
            | "HitboxFaceColor"
            | "SingleHitboxEdgeColor"
            | "SingleHitboxFaceColor"
    )
}

pub const COLOR_KEYS: [&str; 9] = [
    "GroundColor",
    "BackgroundColor",
    "CrosshairColor",
    "SkyLightColor",
    "WireframeColor",
    "HitboxEdgeColor",
    "HitboxFaceColor",
    "SingleHitboxEdgeColor",
    "SingleHitboxFaceColor",
];

pub fn get_color(colors: &ColorSettings, name: &str) -> [f32; 4] {
    match name {
        "GroundColor" => colors.ground,
        "BackgroundColor" => colors.background,
        "CrosshairColor" => [
            colors.crosshair[0],
            colors.crosshair[1],
            colors.crosshair[2],
            1.0,
        ],
        "SkyLightColor" => [
            colors.skylight[0],
            colors.skylight[1],
            colors.skylight[2],
            1.0,
        ],
        "WireframeColor" => [
            colors.wireframe[0],
            colors.wireframe[1],
            colors.wireframe[2],
            1.0,
        ],
        "HitboxEdgeColor" => colors.hitbox_edge,
        "HitboxFaceColor" => colors.hitbox_face,
        "SingleHitboxEdgeColor" => colors.single_hitbox_edge,
        "SingleHitboxFaceColor" => colors.single_hitbox_face,
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}

pub fn set_color(colors: &mut ColorSettings, name: &str, rgba: [f32; 4]) {
    match name {
        "GroundColor" => colors.ground = rgba,
        "BackgroundColor" => colors.background = rgba,
        "CrosshairColor" => colors.crosshair = [rgba[0], rgba[1], rgba[2]],
        "SkyLightColor" => colors.skylight = [rgba[0], rgba[1], rgba[2]],
        "WireframeColor" => colors.wireframe = [rgba[0], rgba[1], rgba[2]],
        "HitboxEdgeColor" => colors.hitbox_edge = rgba,
        "HitboxFaceColor" => colors.hitbox_face = rgba,
        "SingleHitboxEdgeColor" => colors.single_hitbox_edge = rgba,
        "SingleHitboxFaceColor" => colors.single_hitbox_face = rgba,
        _ => {}
    }
}

pub fn format_rgba(rgba: [f32; 4]) -> String {
    format!(
        "{:.2},{:.2},{:.2},{:.2}",
        rgba[0].clamp(0.0, 1.0),
        rgba[1].clamp(0.0, 1.0),
        rgba[2].clamp(0.0, 1.0),
        rgba[3].clamp(0.0, 1.0)
    )
}

pub fn parse_rgba(text: &str) -> Result<[f32; 4], String> {
    let trimmed = text.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        let parse2 = |range: std::ops::Range<usize>| -> Result<f32, String> {
            u8::from_str_radix(hex.get(range).ok_or("bad hex color")?, 16)
                .map(|v| f32::from(v) / 255.0)
                .map_err(|_| "bad hex color".to_string())
        };
        return match hex.len() {
            6 => Ok([parse2(0..2)?, parse2(2..4)?, parse2(4..6)?, 1.0]),
            8 => Ok([parse2(2..4)?, parse2(4..6)?, parse2(6..8)?, parse2(0..2)?]),
            _ => Err("color must be #RRGGBB or #AARRGGBB".to_string()),
        };
    }
    let parts: Vec<&str> = trimmed
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 4 {
        return Err("color must be r,g,b,a or #RRGGBB".to_string());
    }
    let mut out = [0.0f32; 4];
    for (index, part) in parts.iter().enumerate() {
        out[index] = parse_f32_in_range(part, 0.0, 1.0, "Color channel")?;
    }
    Ok(out)
}

fn selected_gc_index(s: &ShellState) -> Option<usize> {
    let opt = s.options.as_ref()?;
    let count = opt.game_configs.configurations().len();
    (count > 0).then(|| opt.selected_gc.min(count - 1))
}

pub fn open_options(s: &mut ShellState) {
    s.options = Some(OptionsState::new(s));
    s.wizard = None;
    s.status = "Options opened".to_string();
}

pub fn cancel_options(s: &mut ShellState) {
    s.options = None;
    s.wizard = None;
    s.status = "Options cancelled".to_string();
}

pub fn apply_options(s: &mut ShellState, save: bool) {
    let Some(draft) = s.options.take() else {
        return;
    };
    let mut settings = draft.settings;
    settings.normalize();
    sync_game_configurations(&mut settings, &draft.game_configs);
    s.app.set_settings_and_colors(settings, draft.colors);
    s.app.game_configurations = draft.game_configs;
    s.app.commit_settings();
    s.wizard = None;
    s.refresh_menus();
    if save {
        match s.app.save_settings() {
            Ok(path) => {
                s.status = format!("Options saved to {}", path.display());
                s.app.log_message(
                    hlam_app::LogLevel::Info,
                    format!("Saved settings to {}", path.display()),
                );
            }
            Err(err) => s.status = format!("Options save failed: {err}"),
        }
    } else {
        s.status = "Options applied".to_string();
    }
}

pub fn select_page(s: &mut ShellState, page: OptionsPage) {
    if let Some(opt) = s.options.as_mut() {
        opt.page = page;
        s.status = format!("Options page {}", page.title());
    }
}

pub fn toggle_option(s: &mut ShellState, toggle: OptToggle) {
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    let settings = &mut opt.settings;
    let (label, value) = match toggle {
        OptToggle::PauseTimeline => {
            settings.pause_animations_on_timeline_click =
                !settings.pause_animations_on_timeline_click;
            (
                "Pause animations when clicking on the timeline",
                settings.pause_animations_on_timeline_click,
            )
        }
        OptToggle::AllowMiddle => {
            settings.allow_tab_close_with_middle_click =
                !settings.allow_tab_close_with_middle_click;
            (
                "Allow tab close with middle click",
                settings.allow_tab_close_with_middle_click,
            )
        }
        OptToggle::OneAsset => {
            settings.one_asset_at_a_time = !settings.one_asset_at_a_time;
            (
                "Limit to one open asset at a time",
                settings.one_asset_at_a_time,
            )
        }
        OptToggle::InvertX => {
            settings.invert_mouse_x = !settings.invert_mouse_x;
            ("Invert X axis", settings.invert_mouse_x)
        }
        OptToggle::InvertY => {
            settings.invert_mouse_y = !settings.invert_mouse_y;
            ("Invert Y axis", settings.invert_mouse_y)
        }
        OptToggle::EnableAudio => {
            settings.enable_audio_playback = !settings.enable_audio_playback;
            ("Enable audio playback", settings.enable_audio_playback)
        }
        OptToggle::MuteInactive => {
            settings.mute_audio_when_not_active = !settings.mute_audio_when_not_active;
            (
                "Mute application in background",
                settings.mute_audio_when_not_active,
            )
        }
        OptToggle::PlaySounds => {
            settings.play_sounds = !settings.play_sounds;
            ("Play sounds", settings.play_sounds)
        }
        OptToggle::Pitch => {
            settings.framerate_affects_pitch = !settings.framerate_affects_pitch;
            ("Framerate affects pitch", settings.framerate_affects_pitch)
        }
        OptToggle::VSync => {
            settings.enable_vsync = !settings.enable_vsync;
            ("Wait for vertical sync", settings.enable_vsync)
        }
        OptToggle::Pow2 => {
            settings.power_of_2_textures = !settings.power_of_2_textures;
            ("Power of 2 textures", settings.power_of_2_textures)
        }
        OptToggle::TransparentShots => {
            settings.transparent_screenshots = !settings.transparent_screenshots;
            ("Transparent screenshots", settings.transparent_screenshots)
        }
        OptToggle::AutoViewmodels => {
            settings.autodetect_viewmodels = !settings.autodetect_viewmodels;
            (
                "Automatically switch to First Person camera for view models",
                settings.autodetect_viewmodels,
            )
        }
        OptToggle::TextureView => {
            settings.activate_texture_view_when_textures_panel_opened =
                !settings.activate_texture_view_when_textures_panel_opened;
            (
                "Activate the Texture view when Textures panel is opened",
                settings.activate_texture_view_when_textures_panel_opened,
            )
        }
        OptToggle::FsHd => {
            let value = !opt.game_configs.should_check_hd_directories();
            opt.game_configs.set_check_hd_directories(value);
            opt.settings.check_hd_directories = value;
            ("Check HD directories", value)
        }
        OptToggle::FsAddon => {
            let value = !opt.game_configs.should_check_addon_directories();
            opt.game_configs.set_check_addon_directories(value);
            opt.settings.check_addon_directories = value;
            ("Check Addon directories", value)
        }
        OptToggle::FsDownloads => {
            let value = !opt.game_configs.should_check_downloads_directories();
            opt.game_configs.set_check_downloads_directories(value);
            opt.settings.check_downloads_directories = value;
            ("Check Downloads directories", value)
        }
        OptToggle::PromptExternal => {
            settings.prompt_external_program_launch = !settings.prompt_external_program_launch;
            (
                "Prompt before launching external programs",
                settings.prompt_external_program_launch,
            )
        }
    };
    s.status = format!("{}: {}", label, if value { "On" } else { "Off" });
}

pub fn cycle_filter(s: &mut ShellState, kind: FilterKind) {
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    match kind {
        FilterKind::Min => {
            opt.settings.min_filter = if opt.settings.min_filter == TextureFilter::Linear {
                TextureFilter::Point
            } else {
                TextureFilter::Linear
            };
            s.status = format!("Min filter: {:?}", opt.settings.min_filter);
        }
        FilterKind::Mag => {
            opt.settings.mag_filter = if opt.settings.mag_filter == TextureFilter::Linear {
                TextureFilter::Point
            } else {
                TextureFilter::Linear
            };
            s.status = format!("Mag filter: {:?}", opt.settings.mag_filter);
        }
        FilterKind::Mipmap => {
            opt.settings.mipmap_filter = match opt.settings.mipmap_filter {
                MipmapFilter::None => MipmapFilter::Point,
                MipmapFilter::Point => MipmapFilter::Linear,
                MipmapFilter::Linear => MipmapFilter::None,
            };
            s.status = format!("Mipmap filter: {:?}", opt.settings.mipmap_filter);
        }
    }
}

pub fn select_color(s: &mut ShellState, index: usize) {
    if let Some(opt) = s.options.as_mut() {
        opt.selected_color = index.min(COLOR_KEYS.len() - 1);
        s.status = format!("Selected color {}", COLOR_KEYS[opt.selected_color]);
    }
}

pub fn reset_color(s: &mut ShellState) {
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    let name = COLOR_KEYS[opt.selected_color.min(COLOR_KEYS.len() - 1)];
    let default_color = get_color(&ColorSettings::default(), name);
    set_color(&mut opt.colors, name, default_color);
    s.status = format!("Reset color {name}");
}

pub fn select_program(s: &mut ShellState, index: usize) {
    if let Some(opt) = s.options.as_mut()
        && index < opt.settings.external_programs.len()
    {
        opt.selected_program = index;
        s.status = format!(
            "Selected program {}",
            opt.settings.external_programs[index].name
        );
    }
}

pub fn select_gc(s: &mut ShellState, index: usize) {
    if let Some(opt) = s.options.as_mut()
        && index < opt.game_configs.configurations().len()
    {
        opt.selected_gc = index;
        let name = opt.game_configs.configurations()[index].name.clone();
        s.status = format!("Selected game configuration {name}");
    }
}

pub fn add_gc(s: &mut ShellState) {
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    let mut name = "New Game".to_string();
    let mut suffix = 1;
    while opt
        .game_configs
        .configurations()
        .iter()
        .any(|c| c.name == name)
    {
        name = format!("New Game ({suffix})");
        suffix += 1;
    }
    let id = hlam_app::generate_config_id(suffix as u64);
    opt.game_configs.add_configuration(GameConfiguration {
        id,
        name,
        ..GameConfiguration::default()
    });
    opt.selected_gc = opt.game_configs.configurations().len() - 1;
    s.status = "Added game configuration".to_string();
}

pub fn remove_gc(s: &mut ShellState) {
    let Some(index) = selected_gc_index(s) else {
        s.status = "No game configuration selected".to_string();
        return;
    };
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    let id = opt.game_configs.configurations()[index].id.clone();
    opt.game_configs.remove_configuration(&id);
    if index > 0 {
        opt.selected_gc = index - 1;
    }
    s.status = "Removed game configuration".to_string();
}

pub fn set_default_gc(s: &mut ShellState) {
    let Some(index) = selected_gc_index(s) else {
        s.status = "No game configuration selected".to_string();
        return;
    };
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    let id = opt.game_configs.configurations()[index].id.clone();
    opt.game_configs.set_default_configuration(Some(&id));
    s.status = "Set default game configuration".to_string();
}

pub fn open_wizard(s: &mut ShellState) {
    let game_dir = hlam_fs::gameconfig::detect_steam_mod_install_path().unwrap_or_default();
    let exe = if game_dir.is_empty() {
        String::new()
    } else {
        format!("{}/hl.exe", game_dir.trim_end_matches('/'))
    };
    let base = if game_dir.is_empty() {
        String::new()
    } else {
        format!("{}/valve", game_dir.trim_end_matches('/'))
    };
    s.wizard = Some(WizardState {
        game_dir,
        exe,
        base,
        detected: Vec::new(),
        chosen: Vec::new(),
        scanned: false,
    });
    s.status = "Auto-detect Game Configurations wizard opened".to_string();
}

pub fn cancel_wizard(s: &mut ShellState) {
    s.wizard = None;
    s.status = "Auto-detect wizard cancelled".to_string();
}

pub fn wizard_scan(s: &mut ShellState) {
    let Some(wizard) = s.wizard.as_ref() else {
        return;
    };
    let game_dir = wizard.game_dir.clone();
    let found = scan_game_directory(std::path::Path::new(&game_dir));
    let count = found.len();
    if let Some(wizard) = s.wizard.as_mut() {
        wizard.detected = found;
        wizard.chosen.clear();
        wizard.scanned = true;
    }
    s.status = format!("Scan found {count} game(s)");
}

pub fn wizard_add_found(s: &mut ShellState, index: usize) {
    let Some(wizard) = s.wizard.as_mut() else {
        return;
    };
    if index < wizard.detected.len() {
        let game = wizard.detected.remove(index);
        if !wizard
            .chosen
            .iter()
            .any(|g| g.mod_directory == game.mod_directory)
        {
            wizard.chosen.push(game.clone());
            s.status = format!("Added {} to configurations to add", game.name);
        }
    }
}

pub fn wizard_remove_chosen(s: &mut ShellState, index: usize) {
    let Some(wizard) = s.wizard.as_mut() else {
        return;
    };
    if index < wizard.chosen.len() {
        let game = wizard.chosen.remove(index);
        wizard.detected.push(game.clone());
        wizard.detected.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        s.status = format!("Removed {} from configurations to add", game.name);
    }
}

pub fn wizard_finish(s: &mut ShellState) {
    let Some(wizard) = s.wizard.take() else {
        return;
    };
    let Some(opt) = s.options.as_mut() else {
        return;
    };
    let base = hlam_fs::sanitize_path(&wizard.base);
    let exe = hlam_fs::sanitize_path(&wizard.exe);
    let mut added = 0usize;
    for game in &wizard.chosen {
        let mod_dir = game.mod_directory.to_string_lossy().replace('\\', "/");
        let config = GameConfiguration {
            id: hlam_app::generate_config_id(added as u64 + 1),
            name: game.name.clone(),
            game_executable: exe.clone(),
            base_game_directory: base.clone(),
            mod_directory: if mod_dir == base {
                String::new()
            } else {
                mod_dir
            },
        };
        opt.game_configs.add_configuration(config);
        added += 1;
    }
    if added > 0 {
        opt.selected_gc = opt.game_configs.configurations().len() - 1;
    }
    s.status = format!("Added {added} game configuration(s)");
}

pub fn apply_aux_field(
    s: &mut ShellState,
    key: &str,
    text: &str,
) -> Option<Result<String, String>> {
    match key {
        "file_browser_path" => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Some(Err("File browser path is required".to_string()));
            }
            let path = std::path::PathBuf::from(trimmed);
            if !path.is_dir() {
                return Some(Err(format!("Not a directory: {}", path.display())));
            }
            s.file_browser_dir = path.clone();
            s.app.settings.file_list_root_directory = path.display().to_string();
            return Some(Ok(format!("File browser: {}", path.display())));
        }
        "wizard_game_dir" | "wizard_exe" | "wizard_base" => {
            let Some(wizard) = s.wizard.as_mut() else {
                return Some(Err("Wizard is not open".to_string()));
            };
            let value = text.trim().to_string();
            match key {
                "wizard_game_dir" => wizard.game_dir = value,
                "wizard_exe" => wizard.exe = value,
                _ => wizard.base = value,
            }
            return Some(Ok(format!("Wizard field {key} updated")));
        }
        _ if key.starts_with("opt_") => {}
        _ => return None,
    }
    let Some(opt) = s.options.as_mut() else {
        return Some(Err("Options dialog is not open".to_string()));
    };
    let result: Result<String, String> = (|| match key {
        "opt_tick_rate" => {
            let value = parse_i32_in_range(text, 1, 1000, "Tick rate")?;
            opt.settings.tick_rate = value;
            Ok(format!("Tick rate set to {value}"))
        }
        "opt_max_recent" => {
            let value = parse_i32_in_range(text, 0, 100, "Maximum recent files")?;
            opt.settings.max_recent_files = value as usize;
            Ok(format!("Maximum recent files set to {value}"))
        }
        "opt_mouse_sensitivity" => {
            let value = parse_i32_in_range(text, 1, 20, "Mouse sensitivity")?;
            opt.settings.mouse_sensitivity = value;
            Ok(format!("Mouse sensitivity set to {value}"))
        }
        "opt_mouse_wheel_speed" => {
            let value = parse_i32_in_range(text, 1, 2048, "Mouse wheel speed")?;
            opt.settings.mouse_wheel_speed = value;
            Ok(format!("Mouse wheel speed set to {value}"))
        }
        "opt_style_path" => {
            let value = text.trim().to_string();
            opt.settings.style_path = value.clone();
            if value.is_empty() {
                Ok("Style path cleared".to_string())
            } else {
                Ok(format!("Style path set to {value}"))
            }
        }
        "opt_color_value" => {
            let index = opt.selected_color.min(COLOR_KEYS.len() - 1);
            let name = COLOR_KEYS[index];
            let rgba = parse_rgba(text)?;
            set_color(&mut opt.colors, name, rgba);
            Ok(format!("Color {name} set to {}", format_rgba(rgba)))
        }
        "opt_external_exe" | "opt_external_args" => {
            let index = opt
                .selected_program
                .min(opt.settings.external_programs.len().saturating_sub(1));
            let Some(program) = opt.settings.external_programs.get_mut(index) else {
                return Err("No external program selected".to_string());
            };
            let value = text.trim().to_string();
            if key == "opt_external_exe" {
                program.executable_path = value;
                Ok(format!("{} executable updated", program.name))
            } else {
                program.additional_arguments = value;
                Ok(format!("{} arguments updated", program.name))
            }
        }
        "opt_steam_language" => {
            let value = text.trim().to_string();
            if !STEAM_LANGUAGES.contains(&value.as_str()) {
                return Err(format!(
                    "Steam language must be one of: {}",
                    STEAM_LANGUAGES.join(", ")
                ));
            }
            opt.game_configs.set_steam_language(&value);
            opt.settings.steam_language = value.clone();
            Ok(format!("Steam language set to {value}"))
        }
        "opt_ground_length" => {
            let value = parse_i32_in_range(text, 0, 2048, "Ground length")?;
            opt.settings.ground_length = value;
            Ok(format!("Ground length set to {value}"))
        }
        "opt_sound_events" => {
            let mut ids = Vec::new();
            for part in text
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|p| !p.is_empty())
            {
                let id = parse_i32_in_range(part, 1, 1_000_000, "Sound event id")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            opt.settings.sound_event_ids = ids.clone();
            Ok(format!("Sound events: {} id(s)", ids.len()))
        }
        "opt_gc_name" | "opt_gc_exe" | "opt_gc_base" | "opt_gc_mod" => {
            let index = opt
                .selected_gc
                .min(opt.game_configs.configurations().len().saturating_sub(1));
            let Some(existing) = opt.game_configs.configurations().get(index).cloned() else {
                return Err("No game configuration selected".to_string());
            };
            let mut config = existing;
            let value = text.trim().to_string();
            match key {
                "opt_gc_name" => {
                    if value.is_empty() {
                        return Err("Game configuration name is required".to_string());
                    }
                    config.name = value.clone();
                }
                "opt_gc_exe" => config.game_executable = value.clone(),
                "opt_gc_base" => config.base_game_directory = value.clone(),
                _ => config.mod_directory = value.clone(),
            }
            let name = config.name.clone();
            if opt.game_configs.update_configuration(config) {
                Ok(format!("Game configuration {name} updated"))
            } else {
                Err("No game configuration selected".to_string())
            }
        }
        "opt_gc_default" => {
            let index = opt
                .selected_gc
                .min(opt.game_configs.configurations().len().saturating_sub(1));
            let Some((id, name)) = opt
                .game_configs
                .configurations()
                .get(index)
                .map(|config| (config.id.clone(), config.name.clone()))
            else {
                return Err("No game configuration selected".to_string());
            };
            opt.game_configs.set_default_configuration(Some(&id));
            Ok(format!("Default game configuration set to {name}"))
        }
        _ => Err(format!("Unknown options field {key}")),
    })();
    Some(result)
}

fn toggle_row(t: &tok::Theme, key: &str, label: &str, on: bool, toggle: OptToggle) -> El {
    chip(
        t,
        key,
        format!("{label}: {}", if on { "On" } else { "Off" }),
        on,
    )
    .on_press(move |st: &mut ShellState| toggle_option(st, toggle))
}

pub fn render_options(s: &ShellState, t: &tok::Theme) -> Option<El> {
    let opt = s.options.as_ref()?;
    let mut sidebar = col()
        .key("options-sidebar")
        .w(190.0)
        .gap(space::S1)
        .shrink();
    for page in OptionsPage::ALL {
        let active = opt.page == page;
        sidebar = sidebar.child(
            chip(
                t,
                format!("options-page-{}", page.slug()),
                page.title(),
                active,
            )
            .w_full()
            .on_press(move |st: &mut ShellState| select_page(st, page)),
        );
    }
    let content = match opt.page {
        OptionsPage::General => options_general(s, opt, t),
        OptionsPage::Style => options_style(s, opt, t),
        OptionsPage::Colors => options_colors(s, opt, t),
        OptionsPage::ExternalPrograms => options_external(s, opt, t),
        OptionsPage::FileSystem => options_filesystem(s, opt, t),
        OptionsPage::GameConfigurations => options_gameconfigs(s, opt, t),
        OptionsPage::StudioModel => options_studiomodel(s, opt, t),
    };
    let body = row()
        .key("options-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::S3)
        .items_stretch()
        .child(sidebar)
        .child(
            col()
                .key("options-content")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .padding(space::S2)
                .gap(space::S2)
                .child(content),
        );
    Some(
        el().key("options-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK.alpha(0.42))
            .child(
                col()
                    .key("options-dialog")
                    .role("dialog")
                    .label("Options")
                    .modal(true, |st: &mut ShellState| cancel_options(st))
                    .w(980.0)
                    .h(700.0)
                    .padding(space::S6)
                    .gap(space::S3)
                    .fill(t.card)
                    .radius(radius::LG)
                    .border(1.0, t.card_border)
                    .child(
                        row()
                            .key("options-header")
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(text("Options").font(type_::TITLE).color(t.text))
                            .child(
                                row()
                                    .key("options-actions")
                                    .gap(space::S2)
                                    .child(
                                        chip(t, "options-apply", "OK", true).on_press(
                                            |st: &mut ShellState| apply_options(st, true),
                                        ),
                                    )
                                    .child(
                                        chip(t, "options-cancel", "Cancel", false)
                                            .on_press(|st: &mut ShellState| cancel_options(st)),
                                    ),
                            ),
                    )
                    .child(body),
            ),
    )
}

fn options_general(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    let st = &opt.settings;
    let filters = format!(
        "Min: {:?} | Mag: {:?} | Mipmap: {:?}",
        st.min_filter, st.mag_filter, st.mipmap_filter
    );
    col()
        .key("options-page-general-body")
        .gap(space::S1)
        .w_full()
        .child(heading(t, "General"))
        .child(toggle_row(t, "opt-pause-timeline", "Pause animations when clicking on the timeline", st.pause_animations_on_timeline_click, OptToggle::PauseTimeline))
        .child(toggle_row(t, "opt-allow-middle", "Allow tab close with middle click", st.allow_tab_close_with_middle_click, OptToggle::AllowMiddle))
        .child(toggle_row(t, "opt-one-asset", "Limit to one open asset at a time", st.one_asset_at_a_time, OptToggle::OneAsset))
        .child(field_row(s, "opt_max_recent", "Maximum recent files", "10", t))
        .child(field_row(s, "opt_tick_rate", "Tick rate (1-1000)", "60", t))
        .child(heading(t, "Mouse"))
        .child(toggle_row(t, "opt-invert-x", "Invert X axis", st.invert_mouse_x, OptToggle::InvertX))
        .child(toggle_row(t, "opt-invert-y", "Invert Y axis", st.invert_mouse_y, OptToggle::InvertY))
        .child(field_row(s, "opt_mouse_sensitivity", "Mouse sensitivity (1-20)", "5", t))
        .child(field_row(s, "opt_mouse_wheel_speed", "Mouse wheel speed (1-2048)", "5", t))
        .child(heading(t, "Audio"))
        .child(toggle_row(t, "opt-enable-audio", "Enable audio playback", st.enable_audio_playback, OptToggle::EnableAudio))
        .child(toggle_row(t, "opt-mute-inactive", "Mute application when in background", st.mute_audio_when_not_active, OptToggle::MuteInactive))
        .child(toggle_row(t, "opt-play-sounds", "Play sounds", st.play_sounds, OptToggle::PlaySounds))
        .child(toggle_row(t, "opt-pitch", "Framerate affects pitch", st.framerate_affects_pitch, OptToggle::Pitch))
        .child(heading(t, "Video"))
        .child(toggle_row(t, "opt-vsync", "Wait for vertical sync", st.enable_vsync, OptToggle::VSync))
        .child(toggle_row(t, "opt-pow2", "Power of 2 textures", st.power_of_2_textures, OptToggle::Pow2))
        .child(toggle_row(t, "opt-transparent-shots", "Transparent screenshots", st.transparent_screenshots, OptToggle::TransparentShots))
        .child(
            row()
                .key("opt-filters-row")
                .flex_wrap()
                .gap(space::S1)
                .child(chip(t, "opt-min-filter", format!("Min filter: {:?}", st.min_filter), false).on_press(|st: &mut ShellState| cycle_filter(st, FilterKind::Min)))
                .child(chip(t, "opt-mag-filter", format!("Mag filter: {:?}", st.mag_filter), false).on_press(|st: &mut ShellState| cycle_filter(st, FilterKind::Mag)))
                .child(chip(t, "opt-mipmap-filter", format!("Mipmap filter: {:?}", st.mipmap_filter), false).on_press(|st: &mut ShellState| cycle_filter(st, FilterKind::Mipmap))),
        )
        .child(summary(t, "options-summary-general", format!(
            "PauseTimeline: {} | AllowMiddle: {} | OneAsset: {} | TickRate: {} | MaxRecent: {} | Sensitivity: {} | Wheel: {} | Audio: {} | MuteBackground: {} | PlaySounds: {} | Pitch: {} | VSync: {} | Pow2: {} | TransparentShots: {} | {}",
            on_off(st.pause_animations_on_timeline_click),
            on_off(st.allow_tab_close_with_middle_click),
            on_off(st.one_asset_at_a_time),
            st.tick_rate,
            st.max_recent_files,
            st.mouse_sensitivity,
            st.mouse_wheel_speed,
            on_off(st.enable_audio_playback),
            on_off(st.mute_audio_when_not_active),
            on_off(st.play_sounds),
            on_off(st.framerate_affects_pitch),
            on_off(st.enable_vsync),
            on_off(st.power_of_2_textures),
            on_off(st.transparent_screenshots),
            filters
        )))
}

fn options_style(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    col()
        .key("options-page-style-body")
        .gap(space::S2)
        .w_full()
        .child(heading(t, "Style"))
        .child(text("Current Style (clear to reset)").color(t.text_secondary))
        .child(field_row(
            s,
            "opt_style_path",
            "Style sheet path",
            "path/to/style.qss",
            t,
        ))
        .child(summary(
            t,
            "options-summary-style",
            format!(
                "Style: {}",
                if opt.settings.style_path.is_empty() {
                    "(default)".to_string()
                } else {
                    opt.settings.style_path.clone()
                }
            ),
        ))
}

fn options_colors(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    let mut list = row().key("opt-color-list").flex_wrap().gap(space::S1);
    for (index, name) in COLOR_KEYS.iter().enumerate() {
        let color_name: &'static str = name;
        let rgba = get_color(&opt.colors, color_name);
        let selected = opt.selected_color == index;
        list = list.child(
            col()
                .key(format!("opt-color-entry-{color_name}"))
                .gap(2.0)
                .child(
                    chip(t, format!("opt-color-{color_name}"), color_name, selected)
                        .on_press(move |st: &mut ShellState| select_color(st, index)),
                )
                .child(color_swatch_button(
                    &format!("opt-color-swatch-{color_name}"),
                    &format!("Pick {color_name} color"),
                    super::color_picker::rgb_u8([rgba[0], rgba[1], rgba[2]]),
                    80.0,
                    14.0,
                    move |st: &mut ShellState| {
                        select_color(st, index);
                        super::color_picker::open_option_color_picker(st, color_name);
                    },
                )),
        );
    }
    let selected_name = COLOR_KEYS[opt.selected_color.min(COLOR_KEYS.len() - 1)];
    let selected_rgba = get_color(&opt.colors, selected_name);
    col()
        .key("options-page-colors-body")
        .gap(space::S2)
        .w_full()
        .child(heading(t, "Colors"))
        .child(list)
        .child(field_row(
            s,
            "opt_color_value",
            "Selected color (r,g,b,a or #RRGGBB)",
            "0.3,0.5,0.5,1.0",
            t,
        ))
        .child(
            row()
                .key("opt-color-actions")
                .gap(space::S1)
                .flex_wrap()
                .child(
                    chip(t, "opt-color-reset", "Reset to Default", false)
                        .on_press(|st: &mut ShellState| reset_color(st)),
                )
                .child(chip(t, "opt-color-pick", "Pick Color...", false).on_press(
                    move |st: &mut ShellState| {
                        super::color_picker::open_option_color_picker(st, selected_name);
                    },
                )),
        )
        .child(summary(
            t,
            "options-summary-colors",
            format!("{selected_name}: {}", format_rgba(selected_rgba)),
        ))
}

fn options_external(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    let index = opt
        .selected_program
        .min(opt.settings.external_programs.len().saturating_sub(1));
    let mut list = row().key("opt-program-list").flex_wrap().gap(space::S1);
    for (i, program) in opt.settings.external_programs.iter().enumerate() {
        list = list.child(
            chip(
                t,
                format!("opt-program-{i}"),
                program.name.clone(),
                i == index,
            )
            .on_press(move |st: &mut ShellState| select_program(st, i)),
        );
    }
    let selected = opt.settings.external_programs.get(index);
    let summary_text = selected
        .map(|p| {
            format!(
                "Prompt: {} | Program {}: {} | Exe: {} | Args: {}",
                on_off(opt.settings.prompt_external_program_launch),
                p.name,
                p.key,
                if p.executable_path.is_empty() {
                    "(not set)"
                } else {
                    &p.executable_path
                },
                p.additional_arguments
            )
        })
        .unwrap_or_else(|| "No external programs".to_string());
    col()
        .key("options-page-external-body")
        .gap(space::S2)
        .w_full()
        .child(heading(t, "External Programs"))
        .child(toggle_row(
            t,
            "opt-prompt-external",
            "Prompt before launching external programs",
            opt.settings.prompt_external_program_launch,
            OptToggle::PromptExternal,
        ))
        .child(list)
        .child(field_row(
            s,
            "opt_external_exe",
            "Executable path",
            "path/to/program.exe",
            t,
        ))
        .child(field_row(
            s,
            "opt_external_args",
            "Additional arguments",
            "",
            t,
        ))
        .child(summary(t, "options-summary-external", summary_text))
}

fn options_filesystem(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    let gc = &opt.game_configs;
    col()
        .key("options-page-filesystem-body")
        .gap(space::S2)
        .w_full()
        .child(heading(t, "File System"))
        .child(toggle_row(
            t,
            "opt-fs-hd",
            "Check HD directories",
            gc.should_check_hd_directories(),
            OptToggle::FsHd,
        ))
        .child(toggle_row(
            t,
            "opt-fs-addon",
            "Check Addon directories",
            gc.should_check_addon_directories(),
            OptToggle::FsAddon,
        ))
        .child(toggle_row(
            t,
            "opt-fs-downloads",
            "Check Downloads directories",
            gc.should_check_downloads_directories(),
            OptToggle::FsDownloads,
        ))
        .child(field_row(
            s,
            "opt_steam_language",
            "Steam language",
            "english",
            t,
        ))
        .child(summary(
            t,
            "options-summary-filesystem",
            format!(
                "HD: {} | Addon: {} | Downloads: {} | Language: {}",
                on_off(gc.should_check_hd_directories()),
                on_off(gc.should_check_addon_directories()),
                on_off(gc.should_check_downloads_directories()),
                gc.steam_language()
            ),
        ))
}

fn options_gameconfigs(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    let configs = opt.game_configs.configurations();
    let default_id = opt.game_configs.default_configuration_id();
    let selected = if configs.is_empty() {
        usize::MAX
    } else {
        opt.selected_gc.min(configs.len() - 1)
    };
    let mut list = col().key("opt-gc-list").gap(space::S1);
    if configs.is_empty() {
        list = list.child(text("No game configurations").color(t.text_secondary));
    }
    for (index, config) in configs.iter().enumerate() {
        let is_default = default_id == Some(config.id.as_str());
        let label = format!(
            "{}{}",
            config.name,
            if is_default { " (default)" } else { "" }
        );
        list = list.child(
            chip(
                t,
                format!("opt-gc-select-{index}"),
                label,
                index == selected,
            )
            .on_press(move |st: &mut ShellState| select_gc(st, index)),
        );
    }
    let selected_config = configs.get(selected);
    let summary_text = format!(
        "Configurations: {} | Default: {} | Selected: {}",
        configs.len(),
        opt.game_configs
            .get_default_configuration()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "None".to_string()),
        selected_config
            .map(|c| format!("{} @ {}", c.name, c.mod_directory))
            .unwrap_or_else(|| "None".to_string())
    );
    col()
        .key("options-page-gameconfigs-body")
        .gap(space::S2)
        .w_full()
        .child(heading(t, "Game Configurations"))
        .child(list)
        .child(
            row()
                .key("opt-gc-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "opt-gc-add", "Add", false).on_press(|st: &mut ShellState| add_gc(st)),
                )
                .child(
                    chip(t, "opt-gc-remove", "Remove", false)
                        .on_press(|st: &mut ShellState| remove_gc(st)),
                )
                .child(
                    chip(t, "opt-gc-default", "Set Default", false)
                        .on_press(|st: &mut ShellState| set_default_gc(st)),
                )
                .child(
                    chip(t, "opt-gc-autodetect", "Auto-Detect...", false)
                        .on_press(|st: &mut ShellState| open_wizard(st)),
                ),
        )
        .child(field_row(s, "opt_gc_name", "Name", "Half-Life", t))
        .child(field_row(
            s,
            "opt_gc_exe",
            "Game executable",
            "C:/Half-Life/hl.exe",
            t,
        ))
        .child(field_row(
            s,
            "opt_gc_base",
            "Base game directory",
            "C:/Half-Life/valve",
            t,
        ))
        .child(field_row(
            s,
            "opt_gc_mod",
            "Mod directory",
            "C:/Half-Life/cstrike",
            t,
        ))
        .child(summary(t, "options-summary-gameconfigs", summary_text))
}

fn options_studiomodel(s: &ShellState, opt: &OptionsState, t: &tok::Theme) -> El {
    let st = &opt.settings;
    let sound_ids = st
        .sound_event_ids
        .iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    col()
        .key("options-page-studiomodel-body")
        .gap(space::S2)
        .w_full()
        .child(heading(t, "Half-Life 1 StudioModel"))
        .child(toggle_row(t, "opt-auto-viewmodels", "Automatically switch to First Person camera for view models", st.autodetect_viewmodels, OptToggle::AutoViewmodels))
        .child(toggle_row(t, "opt-texture-view", "Activate the Texture view when Textures panel is opened", st.activate_texture_view_when_textures_panel_opened, OptToggle::TextureView))
        .child(field_row(s, "opt_ground_length", "Ground length (0-2048)", "100", t))
        .child(field_row(s, "opt_sound_events", "Sound event ids (comma separated)", "1004, 1008, 5004", t))
        .child(summary(
            t,
            "options-summary-studiomodel",
            format!(
                "AutodetectViewmodels: {} | ActivateTextureView: {} | GroundLength: {} | SoundEvents: {}",
                on_off(st.autodetect_viewmodels),
                on_off(st.activate_texture_view_when_textures_panel_opened),
                st.ground_length,
                sound_ids
            ),
        ))
}

pub fn render_wizard(s: &ShellState, t: &tok::Theme) -> Option<El> {
    let wizard = s.wizard.as_ref()?;
    let mut found = col().key("wizard-found-list").gap(space::S1);
    if wizard.detected.is_empty() {
        found = found.child(
            text(if wizard.scanned {
                "No games found".to_string()
            } else {
                "Press Scan to detect games".to_string()
            })
            .color(t.text_secondary),
        );
    }
    for (index, game) in wizard.detected.iter().enumerate() {
        found = found.child(
            chip(
                t,
                format!("wizard-add-{index}"),
                format!("{} ({})", game.name, game.mod_directory.display()),
                false,
            )
            .on_press(move |st: &mut ShellState| wizard_add_found(st, index)),
        );
    }
    let mut chosen = col().key("wizard-chosen-list").gap(space::S1);
    if wizard.chosen.is_empty() {
        chosen = chosen.child(text("No configurations selected").color(t.text_secondary));
    }
    for (index, game) in wizard.chosen.iter().enumerate() {
        chosen = chosen.child(
            chip(
                t,
                format!("wizard-remove-{index}"),
                format!("{} ({})", game.name, game.mod_directory.display()),
                true,
            )
            .on_press(move |st: &mut ShellState| wizard_remove_chosen(st, index)),
        );
    }
    let summary_text = format!(
        "Scan: {} | Found: {} | To add: {} | Dir: {} | Exe: {} | Base: {}",
        if wizard.scanned { "done" } else { "pending" },
        wizard.detected.len(),
        wizard.chosen.len(),
        wizard.game_dir,
        wizard.exe,
        wizard.base
    );
    Some(
        el().key("wizard-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK.alpha(0.48))
            .child(
                col()
                    .key("gameconfig-wizard")
                    .role("dialog")
                    .label("Auto-detect Game Configurations")
                    .modal(true, |st: &mut ShellState| cancel_wizard(st))
                    .w(760.0)
                    .h(620.0)
                    .padding(space::S6)
                    .gap(space::S2)
                    .fill(t.card)
                    .radius(radius::LG)
                    .border(1.0, t.card_border)
                    .child(
                        text("Auto-detect Game Configurations")
                            .font(type_::TITLE)
                            .color(t.text),
                    )
                    .child(
                        col()
                            .key("wizard-content")
                            .grow(1.0)
                            .min_h(0.0)
                            .scroll(ScrollSpec::default())
                            .gap(space::S2)
                            .child(field_row(
                                s,
                                "wizard_game_dir",
                                "Game directory",
                                "C:/Half-Life",
                                t,
                            ))
                            .child(field_row(
                                s,
                                "wizard_exe",
                                "Game executable",
                                "C:/Half-Life/hl.exe",
                                t,
                            ))
                            .child(field_row(
                                s,
                                "wizard_base",
                                "Base game directory",
                                "C:/Half-Life/valve",
                                t,
                            ))
                            .child(
                                row()
                                    .key("wizard-actions")
                                    .flex_wrap()
                                    .gap(space::S1)
                                    .child(
                                        chip(t, "wizard-scan", "Scan", false)
                                            .on_press(|st: &mut ShellState| wizard_scan(st)),
                                    )
                                    .child(
                                        chip(t, "wizard-finish", "Add Configurations", true)
                                            .on_press(|st: &mut ShellState| wizard_finish(st)),
                                    )
                                    .child(
                                        chip(t, "wizard-cancel", "Cancel", false)
                                            .on_press(|st: &mut ShellState| cancel_wizard(st)),
                                    ),
                            )
                            .child(heading(t, "Configurations found"))
                            .child(found)
                            .child(heading(t, "Configurations to add"))
                            .child(chosen)
                            .child(summary(t, "wizard-summary", summary_text)),
                    ),
            ),
    )
}

fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}
