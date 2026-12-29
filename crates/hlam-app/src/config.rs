//! Settings persistence (RON), legacy QSettings `HLAM.ini` importer, portable mode paths and
//! game-configuration/external-program helpers (T7.4-T7.6).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hlam_fs::GameConfigurations;
use hlam_fs::gameconfig::GameConfiguration;
use serde::{Deserialize, Serialize};

use crate::{AppSettings, ColorSettings, TextureFilter};

pub const APP_DIR_NAME: &str = "Half-Life Asset Manager";
pub const SETTINGS_RON_FILE: &str = "Half-Life Asset Manager.ron";
pub const LEGACY_INI_FILE: &str = "Half-Life Asset Manager.ini";
pub const LOG_FILE_NAME: &str = "HLAM-Log.txt";

pub const CROWBAR_KEY: &str = "CrowbarFileName";
pub const SOURCE1_VIEWER_KEY: &str = "Source1ModelViewerFileName";
pub const QUAKE1_VIEWER_KEY: &str = "Quake1ModelViewerFileName";
pub const NEXON_VIEWER_KEY: &str = "NexonModelViewerFileName";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalProgram {
    pub key: String,
    pub name: String,
    pub executable_path: String,
    pub additional_arguments: String,
}

impl ExternalProgram {
    pub fn new(key: &str, name: &str) -> Self {
        Self {
            key: key.to_string(),
            name: name.to_string(),
            executable_path: String::new(),
            additional_arguments: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfigEntry {
    pub id: String,
    pub name: String,
    pub game_executable: String,
    pub base_game_directory: String,
    pub mod_directory: String,
}

impl From<&GameConfiguration> for GameConfigEntry {
    fn from(config: &GameConfiguration) -> Self {
        Self {
            id: config.id.clone(),
            name: config.name.clone(),
            game_executable: config.game_executable.clone(),
            base_game_directory: config.base_game_directory.clone(),
            mod_directory: config.mod_directory.clone(),
        }
    }
}

impl From<&GameConfigEntry> for GameConfiguration {
    fn from(entry: &GameConfigEntry) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            game_executable: entry.game_executable.clone(),
            base_game_directory: entry.base_game_directory.clone(),
            mod_directory: entry.mod_directory.clone(),
        }
    }
}

pub fn default_external_programs() -> Vec<ExternalProgram> {
    vec![
        ExternalProgram::new(CROWBAR_KEY, "Crowbar (De)compiler"),
        ExternalProgram::new(SOURCE1_VIEWER_KEY, "Source 1 Model Viewer"),
        ExternalProgram::new(QUAKE1_VIEWER_KEY, "Quake 1 Model Viewer"),
        ExternalProgram::new(NEXON_VIEWER_KEY, "Counter-Strike Nexon Model Viewer"),
    ]
}

pub fn default_sound_event_ids() -> Vec<i32> {
    vec![1004, 1008, 5004, 1011, 1012, 1013]
}

pub fn config_directory(portable: bool, exe_dir: &Path) -> PathBuf {
    if portable {
        return exe_dir.to_path_buf();
    }
    if cfg!(windows)
        && let Some(appdata) = std::env::var_os("APPDATA")
    {
        return PathBuf::from(appdata).join(APP_DIR_NAME);
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join(APP_DIR_NAME);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join(APP_DIR_NAME);
    }
    exe_dir.join("config")
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConfigSource {
    Default,
    Ron,
    LegacyIniImported,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadedConfig {
    pub settings: AppSettings,
    pub colors: ColorSettings,
    pub source: ConfigSource,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedConfig {
    pub settings: AppSettings,
    pub colors: ColorSettings,
}

pub fn to_ron(settings: &AppSettings, colors: &ColorSettings) -> Result<String, String> {
    let config = PersistedConfig {
        settings: settings.clone(),
        colors: *colors,
    };
    ron::ser::to_string_pretty(&config, ron::ser::PrettyConfig::default())
        .map_err(|err| format!("cannot serialize settings: {err}"))
}

pub fn from_ron(text: &str) -> Result<PersistedConfig, String> {
    let mut config: PersistedConfig =
        ron::from_str(text).map_err(|err| format!("cannot parse settings RON: {err}"))?;
    config.settings.normalize();
    Ok(config)
}

pub fn save_persisted(
    config_dir: &Path,
    settings: &AppSettings,
    colors: &ColorSettings,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(config_dir).map_err(|err| {
        format!(
            "cannot create config directory {}: {err}",
            config_dir.display()
        )
    })?;
    let path = config_dir.join(SETTINGS_RON_FILE);
    let text = to_ron(settings, colors)?;
    std::fs::write(&path, text).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(path)
}

pub fn load_persisted(config_dir: &Path) -> LoadedConfig {
    let ron_path = config_dir.join(SETTINGS_RON_FILE);
    if let Ok(text) = std::fs::read_to_string(&ron_path)
        && let Ok(config) = from_ron(&text)
    {
        return LoadedConfig {
            settings: config.settings,
            colors: config.colors,
            source: ConfigSource::Ron,
        };
    }
    let mut settings = AppSettings::default();
    let mut colors = ColorSettings::default();
    for name in [LEGACY_INI_FILE, "HLAM.ini"] {
        let ini_path = config_dir.join(name);
        if let Ok(text) = std::fs::read_to_string(&ini_path)
            && import_legacy_ini(&text, &mut settings, &mut colors)
        {
            settings.settings_imported = true;
            return LoadedConfig {
                settings,
                colors,
                source: ConfigSource::LegacyIniImported,
            };
        }
    }
    LoadedConfig {
        settings,
        colors,
        source: ConfigSource::Default,
    }
}

/// Parses a QSettings-style INI file into normalized `section/key` -> value pairs.
pub fn parse_ini(text: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1]
                .trim()
                .replace('\\', "/")
                .trim_matches('/')
                .to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().replace('\\', "/");
        let full = if section.is_empty() {
            key
        } else {
            format!("{section}/{key}")
        };
        let mut value = value.trim().to_string();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = value[1..value.len() - 1].to_string();
        }
        values.insert(full, value);
    }
    values
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_color(value: &str) -> Option<[f32; 4]> {
    let hex = value.trim().trim_start_matches('#');
    let (r, g, b, a) = match hex.len() {
        6 => (
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            255,
        ),
        8 => (
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
            u8::from_str_radix(&hex[0..2], 16).ok()?,
        ),
        _ => return None,
    };
    Some([
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(a) / 255.0,
    ])
}

fn array_entries(
    values: &BTreeMap<String, String>,
    prefix: &str,
    suffix: &str,
) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (key, value) in values {
        let Some(rest) = key.strip_prefix(prefix) else {
            continue;
        };
        let Some((index_text, tail)) = rest.split_once('/') else {
            continue;
        };
        if tail == suffix
            && let Ok(index) = index_text.parse::<usize>()
        {
            out.push((index, value.clone()));
        }
    }
    out.sort_by_key(|(index, _)| *index);
    out
}

/// Imports legacy QSettings values into settings/colors. Returns true when at least one known
/// key was recognized.
pub fn import_legacy_ini(
    text: &str,
    settings: &mut AppSettings,
    colors: &mut ColorSettings,
) -> bool {
    let values = parse_ini(text);
    let mut recognized = false;
    let get = |key: &str| values.get(key).map(String::as_str);
    macro_rules! set_bool {
        ($key:expr, $target:expr $(,)?) => {
            if let Some(value) = get($key).and_then(parse_bool) {
                *$target = value;
                recognized = true;
            }
        };
    }
    macro_rules! set_i32 {
        ($key:expr, $target:expr $(,)?) => {
            if let Some(value) = get($key).and_then(|v| v.trim().parse::<i32>().ok()) {
                *$target = value;
                recognized = true;
            }
        };
    }

    set_bool!(
        "General/PauseAnimationsOnTimelineClick",
        &mut settings.pause_animations_on_timeline_click
    );
    set_bool!(
        "General/AllowTabCloseWithMiddleClick",
        &mut settings.allow_tab_close_with_middle_click
    );
    set_bool!("General/OneAssetAtATime", &mut settings.one_asset_at_a_time);
    set_i32!("General/TickRate", &mut settings.tick_rate);
    set_bool!("Mouse/InvertMouseX", &mut settings.invert_mouse_x);
    set_bool!("Mouse/InvertMouseY", &mut settings.invert_mouse_y);
    set_i32!("Mouse/MouseSensitivity", &mut settings.mouse_sensitivity);
    set_i32!("Mouse/MouseWheelSpeed", &mut settings.mouse_wheel_speed);
    set_bool!(
        "Audio/EnableAudioPlayback",
        &mut settings.enable_audio_playback
    );
    set_bool!(
        "Audio/MuteAudioWhenNotActive",
        &mut settings.mute_audio_when_not_active
    );
    set_bool!("Audio/PlaySounds", &mut settings.play_sounds);
    set_bool!(
        "Audio/FramerateAffectsPitch",
        &mut settings.framerate_affects_pitch
    );
    set_bool!("Video/PowerOf2Textures", &mut settings.power_of_2_textures);
    set_bool!("Video/EnableVSync", &mut settings.enable_vsync);
    set_bool!(
        "Video/TransparentScreenshots",
        &mut settings.transparent_screenshots
    );
    set_i32!("Video/MSAALevel", &mut settings.msaa_level);
    set_i32!("Video/AspectRatio/X", &mut settings.aspect_ratio[0]);
    set_i32!("Video/AspectRatio/Y", &mut settings.aspect_ratio[1]);
    set_i32!(
        "Assets/StudioModel/GroundLength",
        &mut settings.ground_length
    );
    set_bool!(
        "Assets/StudioModel/AutodetectViewmodels",
        &mut settings.autodetect_viewmodels
    );
    set_bool!(
        "Assets/StudioModel/ActivateTextureViewWhenTexturesPanelOpened",
        &mut settings.activate_texture_view_when_textures_panel_opened,
    );
    set_bool!(
        "Assets/StudioModel/UI/IsControlsBarVisible",
        &mut settings.show_controls_bar
    );
    set_bool!(
        "Assets/StudioModel/UI/IsTimelineVisible",
        &mut settings.show_timeline
    );
    set_bool!(
        "Assets/StudioModel/UI/AreEditControlsVisible",
        &mut settings.show_edit_controls
    );
    set_bool!(
        "ExternalPrograms/PromptExternalProgramLaunch",
        &mut settings.prompt_external_program_launch,
    );
    set_bool!(
        "GameConfigurations/CheckHDDirectories",
        &mut settings.check_hd_directories
    );
    set_bool!(
        "GameConfigurations/CheckAddonDirectories",
        &mut settings.check_addon_directories
    );
    set_bool!(
        "GameConfigurations/CheckDownloadsDirectories",
        &mut settings.check_downloads_directories,
    );

    if let Some(value) = get("Video/TextureFilters/Min").and_then(|v| v.parse::<i32>().ok()) {
        settings.min_filter = if value == 0 {
            TextureFilter::Point
        } else {
            TextureFilter::Linear
        };
        recognized = true;
    }
    if let Some(value) = get("Video/TextureFilters/Mag")
        && let Ok(value) = value.parse::<i32>()
    {
        settings.mag_filter = if value == 0 {
            TextureFilter::Point
        } else {
            TextureFilter::Linear
        };
        recognized = true;
    }
    if let Some(value) = get("Video/TextureFilters/Mipmap").and_then(|v| v.parse::<i32>().ok()) {
        settings.mipmap_filter = match value {
            1 => crate::MipmapFilter::Point,
            2 => crate::MipmapFilter::Linear,
            _ => crate::MipmapFilter::None,
        };
        recognized = true;
    }
    if let Some(value) = get("Style/CurrentStyle") {
        settings.style_path = value.to_string();
        recognized = true;
    }
    if let Some(value) = get("FileList/Filter") {
        settings.file_list_filter = value.to_string();
        recognized = true;
    }
    if let Some(value) = get("FileList/RootDirectory") {
        settings.file_list_root_directory = value.to_string();
        recognized = true;
    }
    if let Some(value) = get("GameConfigurations/SteamLanguage") {
        settings.steam_language = value.to_string();
        recognized = true;
    }
    if let Some(value) = get("GameConfigurations/DefaultConfigurationId") {
        settings.default_game_config_id = Some(value.to_string());
        recognized = true;
    }
    if let Some(value) =
        get("RecentFiles/MaxRecentFiles").and_then(|v| v.trim().parse::<usize>().ok())
    {
        settings.max_recent_files = value;
        recognized = true;
    }

    let recent = array_entries(&values, "RecentFiles/List/", "FileName");
    if !recent.is_empty() {
        settings.recent_files = recent
            .into_iter()
            .map(|(_, path)| PathBuf::from(path))
            .collect();
        settings.recent_files.truncate(settings.max_recent_files);
        recognized = true;
    }

    // Also accept flat keys written without the Programs group.
    let mut external_changed = false;
    for entry in &mut settings.external_programs {
        let path_key = format!("ExternalPrograms/Programs/{}/ExecutablePath", entry.key);
        let args_key = format!(
            "ExternalPrograms/Programs/{}/AdditionalArguments",
            entry.key
        );
        if let Some(value) = values.get(&path_key) {
            entry.executable_path = value.trim().to_string();
            external_changed = true;
        }
        if let Some(value) = values.get(&args_key) {
            entry.additional_arguments = value.trim().to_string();
            external_changed = true;
        }
    }
    recognized |= external_changed;

    let config_indices: Vec<usize> = values
        .keys()
        .filter_map(|key| {
            let rest = key.strip_prefix("GameConfigurations/List/")?;
            let (index, tail) = rest.split_once('/')?;
            (tail == "Name")
                .then(|| index.parse::<usize>().ok())
                .flatten()
        })
        .collect();
    if !config_indices.is_empty() {
        let mut configs = Vec::new();
        for index in config_indices {
            let prefix = format!("GameConfigurations/List/{index}/");
            let value = |name: &str| {
                values
                    .get(&format!("{prefix}{name}"))
                    .cloned()
                    .unwrap_or_default()
            };
            let id = value("Id");
            if id.is_empty() {
                continue;
            }
            configs.push(GameConfigEntry {
                id,
                name: value("Name"),
                game_executable: value("GameExecutable"),
                base_game_directory: value("BaseGameDirectory"),
                mod_directory: value("ModDirectory"),
            });
        }
        if !configs.is_empty() {
            settings.game_configs = configs;
            recognized = true;
        }
    }

    for (index, color) in array_entries(&values, "Colors/List/", "Color") {
        let name_key = format!("Colors/List/{index}/Name");
        let Some(name) = values.get(&name_key) else {
            continue;
        };
        let Some(rgba) = parse_color(&color) else {
            continue;
        };
        match name.as_str() {
            "GroundColor" => colors.ground = rgba,
            "BackgroundColor" => colors.background = rgba,
            "CrosshairColor" => colors.crosshair = [rgba[0], rgba[1], rgba[2]],
            "SkyLightColor" => colors.skylight = [rgba[0], rgba[1], rgba[2]],
            "WireframeColor" => colors.wireframe = [rgba[0], rgba[1], rgba[2]],
            "HitboxEdgeColor" => colors.hitbox_edge = rgba,
            "HitboxFaceColor" => colors.hitbox_face = rgba,
            "SingleHitboxEdgeColor" => colors.single_hitbox_edge = rgba,
            "SingleHitboxFaceColor" => colors.single_hitbox_face = rgba,
            _ => continue,
        }
        recognized = true;
    }

    if recognized {
        settings.normalize();
    }
    recognized
}

pub fn game_configurations_from_settings(settings: &AppSettings) -> GameConfigurations {
    let mut configs = GameConfigurations::new();
    configs.set_check_hd_directories(settings.check_hd_directories);
    configs.set_check_addon_directories(settings.check_addon_directories);
    configs.set_check_downloads_directories(settings.check_downloads_directories);
    configs.set_steam_language(&settings.steam_language);
    for entry in &settings.game_configs {
        configs.add_configuration(entry.into());
    }
    configs.set_default_configuration(settings.default_game_config_id.as_deref());
    configs.normalize_steam_language();
    configs
}

pub fn sync_game_configurations(settings: &mut AppSettings, configs: &GameConfigurations) {
    settings.check_hd_directories = configs.should_check_hd_directories();
    settings.check_addon_directories = configs.should_check_addon_directories();
    settings.check_downloads_directories = configs.should_check_downloads_directories();
    settings.steam_language = configs.steam_language().to_string();
    settings.game_configs = configs
        .configurations()
        .iter()
        .map(GameConfigEntry::from)
        .collect();
    settings.default_game_config_id = configs.default_configuration_id().map(str::to_string);
}

/// Picks a unique key for a newly added game configuration (UUID-like text without extra deps).
pub fn generate_config_id(sequence: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        (now >> 32) as u32,
        (now >> 16) as u16,
        now as u16 & 0x0fff,
        (sequence as u16) & 0x0fff,
        (now ^ sequence.wrapping_mul(0x9e37_79b9)) & 0xffff_ffff_ffff
    )
}

/// Splits an additional-arguments string respecting simple double quotes and backslash escapes.
pub fn split_arguments(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

pub fn log_path(config_dir: &Path) -> PathBuf {
    config_dir.join(LOG_FILE_NAME)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hlam-config-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn settings_ron_roundtrip_preserves_every_field() {
        let dir = temp_dir("ron");
        let mut settings = AppSettings {
            tick_rate: 120,
            one_asset_at_a_time: true,
            allow_tab_close_with_middle_click: true,
            max_recent_files: 4,
            style_path: "style.qss".to_string(),
            min_filter: TextureFilter::Point,
            mag_filter: TextureFilter::Point,
            mipmap_filter: crate::MipmapFilter::Linear,
            recent_files: vec![PathBuf::from("a/basic.mdl"), PathBuf::from("b/multi.mdl")],
            ..AppSettings::default()
        };
        settings.external_programs[0].executable_path = "C:/Tools/Crowbar.exe".to_string();
        settings.external_programs[0].additional_arguments = "-a \"b c\"".to_string();
        settings.game_configs.push(GameConfigEntry {
            id: "cfg-1".to_string(),
            name: "Half-Life".to_string(),
            game_executable: "C:/Half-Life/hl.exe".to_string(),
            base_game_directory: "C:/Half-Life/valve".to_string(),
            mod_directory: "C:/Half-Life/cstrike".to_string(),
        });
        settings.default_game_config_id = Some("cfg-1".to_string());
        settings.sound_event_ids = vec![1004, 5004];
        let colors = ColorSettings {
            background: [0.1, 0.2, 0.3, 1.0],
            ..ColorSettings::default()
        };

        let path = save_persisted(&dir, &settings, &colors).unwrap();
        assert!(path.exists());
        let loaded = load_persisted(&dir);
        assert_eq!(loaded.source, ConfigSource::Ron);
        assert_eq!(loaded.settings, settings);
        assert_eq!(loaded.colors.background, colors.background);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_legacy_hlam_ini_import_maps_groups_arrays_and_colors() {
        let dir = temp_dir("ini");
        let ini = r#"
[General]
PauseAnimationsOnTimelineClick=false
AllowTabCloseWithMiddleClick=true
OneAssetAtATime=true
TickRate=144

[Mouse]
InvertMouseX=true
MouseSensitivity=12
MouseWheelSpeed=42

[Audio]
EnableAudioPlayback=false
MuteAudioWhenNotActive=true
PlaySounds=false
FramerateAffectsPitch=true

[Video]
PowerOf2Textures=true
MSAALevel=4
TransparentScreenshots=true
AspectRatio/X=4
AspectRatio/Y=3
TextureFilters\Min=0
TextureFilters\Mag=1
TextureFilters\Mipmap=2

[Style]
CurrentStyle=alt.qss

[FileList]
Filter=StudioModel
RootDirectory=C:/models

[RecentFiles]
MaxRecentFiles=3
List\1\FileName=C:/models/newest.mdl
List\2\FileName=C:/models/older.mdl
List\3\FileName=C:/models/oldest.mdl

[ExternalPrograms]
PromptExternalProgramLaunch=false
Programs\CrowbarFileName\ExecutablePath=C:/Tools/Crowbar.exe
Programs\CrowbarFileName\AdditionalArguments=--fast

[GameConfigurations]
CheckHDDirectories=true
CheckAddonDirectories=true
CheckDownloadsDirectories=true
SteamLanguage=spanish
List\1\Id=11111111-1111-4111-8111-111111111111
List\1\Name=Half-Life
List\1\GameExecutable=C:/Half-Life/hl.exe
List\1\BaseGameDirectory=C:/Half-Life/valve
List\1\ModDirectory=C:/Half-Life/cstrike
DefaultConfigurationId=11111111-1111-4111-8111-111111111111

[Assets/StudioModel]
AutodetectViewmodels=false
GroundLength=175
ActivateTextureViewWhenTexturesPanelOpened=false
UI\IsControlsBarVisible=false
UI\IsTimelineVisible=false

[Colors]
List\1\Name=BackgroundColor
List\1\Color=#ff3377
List\2\Name=HitboxEdgeColor
List\2\Color=#80ff0000
"#;
        std::fs::write(dir.join(LEGACY_INI_FILE), ini).unwrap();
        let loaded = load_persisted(&dir);
        assert_eq!(loaded.source, ConfigSource::LegacyIniImported);
        let s = loaded.settings;
        assert!(s.settings_imported);
        assert!(!s.pause_animations_on_timeline_click);
        assert!(s.allow_tab_close_with_middle_click);
        assert!(s.one_asset_at_a_time);
        assert_eq!(s.tick_rate, 144);
        assert!(s.invert_mouse_x);
        assert_eq!(s.mouse_sensitivity, 12);
        assert_eq!(s.mouse_wheel_speed, 42);
        assert!(!s.enable_audio_playback);
        assert!(s.mute_audio_when_not_active);
        assert!(!s.play_sounds);
        assert!(s.framerate_affects_pitch);
        assert!(s.power_of_2_textures);
        assert_eq!(s.msaa_level, 4);
        assert!(s.transparent_screenshots);
        assert_eq!(s.aspect_ratio, [4, 3]);
        assert_eq!(s.min_filter, TextureFilter::Point);
        assert_eq!(s.mag_filter, TextureFilter::Linear);
        assert_eq!(s.mipmap_filter, crate::MipmapFilter::Linear);
        assert_eq!(s.style_path, "alt.qss");
        assert_eq!(s.file_list_filter, "StudioModel");
        assert_eq!(s.file_list_root_directory, "C:/models");
        assert_eq!(s.max_recent_files, 3);
        assert_eq!(s.recent_files.len(), 3);
        assert_eq!(s.recent_files[0], PathBuf::from("C:/models/newest.mdl"));
        assert_eq!(s.recent_files[2], PathBuf::from("C:/models/oldest.mdl"));
        assert!(!s.prompt_external_program_launch);
        let crowbar = s
            .external_programs
            .iter()
            .find(|p| p.key == CROWBAR_KEY)
            .unwrap();
        assert_eq!(crowbar.executable_path, "C:/Tools/Crowbar.exe");
        assert_eq!(crowbar.additional_arguments, "--fast");
        assert!(s.check_hd_directories);
        assert_eq!(s.steam_language, "spanish");
        assert_eq!(s.game_configs.len(), 1);
        assert_eq!(s.game_configs[0].name, "Half-Life");
        assert_eq!(
            s.default_game_config_id.as_deref(),
            Some("11111111-1111-4111-8111-111111111111")
        );
        assert!(!s.autodetect_viewmodels);
        assert_eq!(s.ground_length, 175);
        assert!(!s.activate_texture_view_when_textures_panel_opened);
        assert!(!s.show_controls_bar);
        assert!(!s.show_timeline);
        assert!((loaded.colors.background[0] - 1.0).abs() < 1e-6);
        assert!((loaded.colors.background[1] - 0x33 as f32 / 255.0).abs() < 1e-5);
        assert!((loaded.colors.hitbox_edge[3] - 128.0 / 255.0).abs() < 1e-5);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_imported_flag_and_corrupt_ron_falls_back_to_default() {
        let dir = temp_dir("fallback");
        std::fs::write(dir.join(SETTINGS_RON_FILE), "not valid ron {").unwrap();
        let loaded = load_persisted(&dir);
        assert_eq!(loaded.source, ConfigSource::Default);
        assert_eq!(loaded.settings, AppSettings::default());

        // Once RON exists it takes priority over legacy INI.
        let settings = AppSettings {
            settings_imported: true,
            tick_rate: 77,
            ..AppSettings::default()
        };
        save_persisted(&dir, &settings, &ColorSettings::default()).unwrap();
        std::fs::write(dir.join(LEGACY_INI_FILE), "[General]\nTickRate=33\n").unwrap();
        let loaded = load_persisted(&dir);
        assert_eq!(loaded.source, ConfigSource::Ron);
        assert_eq!(loaded.settings.tick_rate, 77);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_game_configs_and_external_program_helpers() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.external_programs.len(), 4);
        assert_eq!(
            settings.sound_event_ids,
            vec![1004, 1008, 5004, 1011, 1012, 1013]
        );
        let mut configs = GameConfigurations::new();
        configs.add_configuration(GameConfiguration {
            id: "cfg-a".into(),
            name: "Game".into(),
            game_executable: "exe".into(),
            base_game_directory: "base".into(),
            mod_directory: "mod".into(),
        });
        assert!(configs.set_default_configuration(Some("cfg-a")));
        configs.set_check_hd_directories(true);
        configs.set_steam_language("french");
        sync_game_configurations(&mut settings, &configs);
        assert_eq!(settings.game_configs.len(), 1);
        assert_eq!(settings.default_game_config_id.as_deref(), Some("cfg-a"));
        assert!(settings.check_hd_directories);
        assert_eq!(settings.steam_language, "french");
        let roundtrip = game_configurations_from_settings(&settings);
        assert_eq!(roundtrip.configurations().len(), 1);
        assert!(
            roundtrip
                .get_configuration_by_id("cfg-a")
                .unwrap()
                .mod_directory
                .ends_with("/mod")
        );
        assert!(roundtrip.should_check_hd_directories());
        assert_eq!(
            split_arguments("--fast \"two words\" plain"),
            vec!["--fast", "two words", "plain"]
        );
        let id1 = generate_config_id(1);
        let id2 = generate_config_id(2);
        assert_ne!(id1, id2);
        assert!(config_directory(true, Path::new("E:/app")).ends_with("app"));
        assert!(
            !config_directory(false, Path::new("E:/app"))
                .to_string_lossy()
                .is_empty()
        );
    }
}
