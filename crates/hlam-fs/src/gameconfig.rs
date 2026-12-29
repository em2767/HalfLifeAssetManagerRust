//! Game configurations (mirrors legacy `GameConfigurationsSettings.cpp`).

use std::path::{Path, PathBuf};

use crate::fs_constants::{
    DEFAULT_STEAM_LANGUAGE, STEAM_LANGUAGES, is_file_in_game_assets_directory,
};
use crate::liblist::read_liblist;
use crate::search::FileSystem;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameConfiguration {
    pub id: String,
    pub name: String,
    pub game_executable: String,
    pub base_game_directory: String,
    pub mod_directory: String,
}

/// Lexically normalizes a path to an absolute path string with forward slashes (mirrors the
/// effect of `QFileInfo::absoluteFilePath` on the legacy string paths).
pub fn sanitize_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    match std::path::absolute(Path::new(path)) {
        Ok(absolute) => absolute.to_string_lossy().replace('\\', "/"),
        Err(_) => path.replace('\\', "/"),
    }
}

fn absolute_path_string(file_name: &str) -> String {
    sanitize_path(file_name)
}

fn directory_of(file_name: &str) -> String {
    let normalized = absolute_path_string(file_name);
    match normalized.rfind('/') {
        Some(index) => normalized[..index].to_string(),
        None => String::new(),
    }
}

fn path_starts_with_ci(path: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return false;
    }
    path.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn parent_directory_string(path: &str) -> String {
    match path.trim_end_matches('/').rfind('/') {
        Some(index) => path[..index].to_string(),
        None => String::new(),
    }
}

/// Reads `HKCU\Software\Valve\Steam\ModInstallPath` on Windows (trimmed); `None` elsewhere or if
/// the value cannot be read.
pub fn detect_steam_mod_install_path() -> Option<String> {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let steam = hkcu.open_subkey("SOFTWARE\\Valve\\Steam").ok()?;
        let value: String = steam.get_value("ModInstallPath").ok()?;
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.replace('\\', "/"))
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[derive(Clone, Debug)]
pub struct GameConfigurations {
    check_hd_directories: bool,
    check_addon_directories: bool,
    check_downloads_directories: bool,
    steam_language: String,
    configurations: Vec<GameConfiguration>,
    default_configuration: Option<String>,
}

impl Default for GameConfigurations {
    fn default() -> Self {
        Self::new()
    }
}

impl GameConfigurations {
    pub fn new() -> Self {
        Self {
            check_hd_directories: false,
            check_addon_directories: false,
            check_downloads_directories: false,
            steam_language: DEFAULT_STEAM_LANGUAGE.to_string(),
            configurations: Vec::new(),
            default_configuration: None,
        }
    }

    pub fn should_check_hd_directories(&self) -> bool {
        self.check_hd_directories
    }

    pub fn set_check_hd_directories(&mut self, value: bool) {
        self.check_hd_directories = value;
    }

    pub fn should_check_addon_directories(&self) -> bool {
        self.check_addon_directories
    }

    pub fn set_check_addon_directories(&mut self, value: bool) {
        self.check_addon_directories = value;
    }

    pub fn should_check_downloads_directories(&self) -> bool {
        self.check_downloads_directories
    }

    pub fn set_check_downloads_directories(&mut self, value: bool) {
        self.check_downloads_directories = value;
    }

    pub fn steam_language(&self) -> &str {
        &self.steam_language
    }

    pub fn set_steam_language(&mut self, value: &str) {
        self.steam_language = value.to_string();
    }

    /// Mirrors `LoadSettings`: falls back to the default language when unknown.
    pub fn normalize_steam_language(&mut self) {
        if !STEAM_LANGUAGES.contains(&self.steam_language.as_str()) {
            self.steam_language = DEFAULT_STEAM_LANGUAGE.to_string();
        }
    }

    pub fn configurations(&self) -> &[GameConfiguration] {
        &self.configurations
    }

    pub fn get_configuration_by_id(&self, id: &str) -> Option<&GameConfiguration> {
        self.configurations.iter().find(|config| config.id == id)
    }

    pub fn find_configuration_by_mod_directory(
        &self,
        mod_directory: &str,
    ) -> Option<&GameConfiguration> {
        self.configurations
            .iter()
            .find(|config| config.mod_directory == mod_directory)
    }

    pub fn add_configuration(&mut self, mut configuration: GameConfiguration) {
        Self::sanitize_configuration(&mut configuration);
        self.configurations.push(configuration);
    }

    pub fn remove_configuration(&mut self, id: &str) {
        if let Some(index) = self
            .configurations
            .iter()
            .position(|config| config.id == id)
        {
            if self.default_configuration.as_deref() == Some(id) {
                self.default_configuration = None;
            }
            self.configurations.remove(index);
        }
    }

    pub fn update_configuration(&mut self, mut configuration: GameConfiguration) -> bool {
        let Some(target) = self
            .configurations
            .iter_mut()
            .find(|existing| existing.id == configuration.id)
        else {
            return false;
        };
        Self::sanitize_configuration(&mut configuration);
        *target = configuration;
        true
    }

    pub fn remove_all(&mut self) {
        self.default_configuration = None;
        self.configurations.clear();
    }

    pub fn default_configuration_id(&self) -> Option<&str> {
        self.default_configuration.as_deref()
    }

    pub fn get_default_configuration(&self) -> Option<&GameConfiguration> {
        let id = self.default_configuration.as_deref()?;
        self.get_configuration_by_id(id)
    }

    pub fn set_default_configuration(&mut self, id: Option<&str>) -> bool {
        match id {
            None => {
                self.default_configuration = None;
                true
            }
            Some(id) => {
                if self.get_configuration_by_id(id).is_none() {
                    return false;
                }
                self.default_configuration = Some(id.to_string());
                true
            }
        }
    }

    fn sanitize_configuration(configuration: &mut GameConfiguration) {
        configuration.game_executable = sanitize_path(&configuration.game_executable);
        configuration.base_game_directory = sanitize_path(&configuration.base_game_directory);
        configuration.mod_directory = sanitize_path(&configuration.mod_directory);
    }

    fn add_configuration_to_file_system(
        &self,
        file_system: &mut FileSystem,
        configuration: &GameConfiguration,
    ) {
        let language = self.steam_language.clone();
        let has_language = language != DEFAULT_STEAM_LANGUAGE;

        let add_game_directory = |file_system: &mut FileSystem, directory: &str| {
            if self.should_check_addon_directories() {
                file_system.add_search_path(format!("{directory}_addon"));
            }
            if has_language {
                file_system.add_search_path(format!("{directory}_{language}"));
            }
            if self.should_check_hd_directories() {
                file_system.add_search_path(format!("{directory}_hd"));
            }
            file_system.add_search_path(directory.to_string());
            if self.should_check_downloads_directories() {
                file_system.add_search_path(format!("{directory}_downloads"));
            }
        };

        let game_dir = configuration.base_game_directory.clone();
        let mod_dir = configuration.mod_directory.clone();

        // Add mod dirs first since they override game dirs.
        if !mod_dir.is_empty() && game_dir != mod_dir {
            add_game_directory(file_system, &mod_dir);
        }
        if !game_dir.is_empty() {
            add_game_directory(file_system, &game_dir);
        }
    }

    /// Mirrors `DetectGameConfiguration`: returns the matched configuration and whether the
    /// default fallback path was taken.
    pub fn detect_game_configuration(
        &self,
        asset_file_name: &str,
    ) -> (Option<&GameConfiguration>, bool) {
        let directory = directory_of(asset_file_name);

        // Search mod directories first in case a mod was added as both a mod and base game.
        for configuration in &self.configurations {
            if !configuration.mod_directory.is_empty()
                && path_starts_with_ci(&directory, &configuration.mod_directory)
            {
                return (Some(configuration), false);
            }
        }

        // Two passes: first configurations without a mod directory, then all.
        for pass in 0..2 {
            for configuration in &self.configurations {
                if pass == 0 && !configuration.mod_directory.is_empty() {
                    continue;
                }
                if !configuration.base_game_directory.is_empty()
                    && path_starts_with_ci(&directory, &configuration.base_game_directory)
                {
                    return (Some(configuration), false);
                }
            }
        }

        (self.get_default_configuration(), true)
    }

    /// Mirrors `InitializeFileSystem`.
    pub fn initialize_file_system(&self, file_system: &mut FileSystem, asset_file_name: &str) {
        file_system.remove_all_search_paths();

        let (configuration, is_default) = self.detect_game_configuration(asset_file_name);
        let configuration = configuration.cloned();

        if is_default {
            let asset_path = Path::new(asset_file_name);
            if let Some(base_game_directory) = is_file_in_game_assets_directory(asset_path) {
                let base = base_game_directory.to_string_lossy().replace('\\', "/");
                let auto_detected = GameConfiguration {
                    base_game_directory: base,
                    ..GameConfiguration::default()
                };
                self.add_configuration_to_file_system(file_system, &auto_detected);
            }
        }

        if let Some(configuration) = configuration {
            self.add_configuration_to_file_system(file_system, &configuration);

            // See if it's a mod with a fallback_dir.
            if !configuration.mod_directory.is_empty() {
                let liblist_file_name = format!("{}/liblist.gam", configuration.mod_directory);
                if let Some(fallback_directory) = read_liblist(Path::new(&liblist_file_name))
                    .and_then(|liblist| liblist.get("fallback_dir").cloned())
                    .filter(|directory| !directory.is_empty())
                {
                    let parent = parent_directory_string(&configuration.mod_directory);
                    let mod_directory = format!("{parent}/{fallback_directory}");
                    if let Some(fallback) = self.find_configuration_by_mod_directory(&mod_directory)
                    {
                        self.add_configuration_to_file_system(file_system, fallback);
                    }
                }
            }
        }
    }
}

/// Convenience helper returning the default game-configuration root path from the registry.
pub fn steam_game_root() -> Option<PathBuf> {
    detect_steam_mod_install_path().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "hlam-gc-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&root).expect("temp root");
        root
    }

    fn config(id: &str, name: &str, base: &str, mod_dir: &str) -> GameConfiguration {
        GameConfiguration {
            id: id.to_string(),
            name: name.to_string(),
            game_executable: String::new(),
            base_game_directory: base.to_string(),
            mod_directory: mod_dir.to_string(),
        }
    }

    #[test]
    fn sanitizes_and_manages_configurations() {
        let root = temp_root("manage");
        let root_s = root.to_string_lossy().replace('\\', "/");
        let mut configs = GameConfigurations::new();
        configs.add_configuration(GameConfiguration {
            id: "a".to_string(),
            name: "Game".to_string(),
            game_executable: format!("{root_s}/hl.exe"),
            base_game_directory: format!("{root_s}/valve"),
            mod_directory: format!("{root_s}/cstrike"),
        });
        let stored = configs.get_configuration_by_id("a").expect("stored");
        assert_eq!(stored.base_game_directory, format!("{root_s}/valve"));
        assert!(configs.set_default_configuration(Some("a")));
        assert!(!configs.set_default_configuration(Some("missing")));
        assert!(configs.update_configuration(config(
            "a",
            "Renamed",
            &format!("{root_s}/valve"),
            ""
        )));
        assert_eq!(
            configs.get_configuration_by_id("a").expect("exists").name,
            "Renamed"
        );
        assert!(configs.find_configuration_by_mod_directory("").is_some());
        configs.set_check_hd_directories(true);
        configs.set_check_addon_directories(true);
        configs.set_check_downloads_directories(true);
        configs.set_steam_language("spanish");
        configs.set_steam_language("not-a-language");
        configs.normalize_steam_language();
        assert_eq!(configs.steam_language(), "english");
        configs.remove_configuration("a");
        assert!(configs.get_configuration_by_id("a").is_none());
        assert!(configs.default_configuration_id().is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn initializes_search_paths_with_flags_and_fallback() {
        let root = temp_root("search");
        let root_s = root.to_string_lossy().replace('\\', "/");
        let valve = format!("{root_s}/valve");
        let cstrike = format!("{root_s}/cstrike");
        let dmc = format!("{root_s}/dmc");
        for dir in [&valve, &cstrike, &dmc] {
            fs::create_dir_all(dir).expect("game dir");
        }
        fs::write(
            format!("{cstrike}/liblist.gam"),
            "game \"Counter-Strike\"\nfallback_dir \"dmc\"\n",
        )
        .expect("liblist");

        let mut configs = GameConfigurations::new();
        configs.add_configuration(config("valve", "Half-Life", &valve, ""));
        configs.add_configuration(config("cstrike", "Counter-Strike", &valve, &cstrike));
        configs.add_configuration(config("dmc", "Deathmatch Classic", &valve, &dmc));
        assert!(configs.set_default_configuration(Some("valve")));

        // Asset in cstrike/models matches the mod configuration by mod directory.
        let (found, is_default) =
            configs.detect_game_configuration(&format!("{cstrike}/models/test.mdl"));
        assert!(!is_default);
        assert_eq!(found.map(|c| c.id.as_str()), Some("cstrike"));
        // Asset in base game matches valve (base game directory), preferring mod-less config.
        let (found, is_default) =
            configs.detect_game_configuration(&format!("{valve}/models/test.mdl"));
        assert!(!is_default);
        assert_eq!(found.map(|c| c.id.as_str()), Some("valve"));
        // Asset elsewhere falls back to the default configuration.
        let (found, is_default) = configs.detect_game_configuration("C:/elsewhere/models/test.mdl");
        assert!(is_default);
        assert_eq!(found.map(|c| c.id.as_str()), Some("valve"));

        let mut file_system = FileSystem::new();
        configs.set_check_addon_directories(true);
        configs.set_check_hd_directories(true);
        configs.set_check_downloads_directories(true);
        configs.set_steam_language("spanish");
        configs.initialize_file_system(&mut file_system, &format!("{cstrike}/models/test.mdl"));
        let expected = vec![
            format!("{cstrike}_addon"),
            format!("{cstrike}_spanish"),
            format!("{cstrike}_hd"),
            cstrike.clone(),
            format!("{cstrike}_downloads"),
            format!("{valve}_addon"),
            format!("{valve}_spanish"),
            format!("{valve}_hd"),
            valve.clone(),
            format!("{valve}_downloads"),
            format!("{dmc}_addon"),
            format!("{dmc}_spanish"),
            format!("{dmc}_hd"),
            dmc.clone(),
            format!("{dmc}_downloads"),
        ];
        assert_eq!(file_system.search_paths(), expected.as_slice());

        // Default fallback with an asset in an unknown game's models dir auto-detects its root.
        let mut fs2 = FileSystem::new();
        configs.set_check_addon_directories(false);
        configs.set_check_hd_directories(false);
        configs.set_check_downloads_directories(false);
        configs.set_steam_language("english");
        let other = format!("{root_s}/other");
        configs.initialize_file_system(&mut fs2, &format!("{other}/models/test.mdl"));
        assert_eq!(fs2.search_paths(), &[other.clone(), valve.clone()]);

        let _ = fs::remove_dir_all(&root);
    }
}
