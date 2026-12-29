//! Filesystem constants ported from legacy `FileSystemConstants.cpp`.

use std::path::{Path, PathBuf};

pub const GAME_ASSET_DIRECTORIES: [&str; 5] = ["maps", "models", "resource", "sprites", "sound"];

pub const STEAM_PIPE_DIRECTORY_EXTENSIONS: [&str; 4] = ["", "_downloads", "_addon", "_hd"];

pub const DEFAULT_STEAM_LANGUAGE: &str = "english";

pub const STEAM_LANGUAGES: [&str; 29] = [
    "arabic",
    "bulgarian",
    "schinese",
    "tchinese",
    "czech",
    "danish",
    "dutch",
    "english",
    "finnish",
    "french",
    "german",
    "greek",
    "hungarian",
    "italian",
    "japanese",
    "koreana",
    "norwegian",
    "polish",
    "portuguese",
    "brazilian",
    "romanian",
    "russian",
    "spanish",
    "latam",
    "swedish",
    "thai",
    "turkish",
    "ukrainian",
    "vietnamese",
];

/// Legacy `IsFileInGameAssetsDirectory`: if a parent directory component equals one of the game
/// asset directory names (case-insensitive), returns the directory that contains it.
pub fn is_file_in_game_assets_directory(file_name: &Path) -> Option<PathBuf> {
    let directory = file_name.parent()?;
    let components: Vec<_> = directory.components().collect();
    for test in GAME_ASSET_DIRECTORIES {
        for (i, component) in components.iter().enumerate().rev() {
            let name = component.as_os_str().to_string_lossy();
            if name.eq_ignore_ascii_case(test) {
                let mut result = PathBuf::new();
                for part in &components[..i] {
                    result.push(part.as_os_str());
                }
                return Some(result);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_asset_directory_from_path() {
        let path = Path::new("C:/Games/Half-Life/valve/models/sub/model.mdl");
        assert_eq!(
            is_file_in_game_assets_directory(path),
            Some(PathBuf::from("C:/Games/Half-Life/valve"))
        );
        let path = Path::new("/games/hl/cstrike/SOUND/x.wav");
        assert_eq!(
            is_file_in_game_assets_directory(path),
            Some(PathBuf::from("/games/hl/cstrike"))
        );
        assert_eq!(
            is_file_in_game_assets_directory(Path::new("C:/Games/Half-Life/valve/readme.txt")),
            None
        );
    }
}
