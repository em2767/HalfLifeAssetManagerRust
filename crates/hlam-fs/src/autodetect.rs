//! Game directory scanning used by the auto-detect wizard (mirrors `AutodetectScanResultsPage`).

use std::path::{Path, PathBuf};

use crate::liblist::read_liblist;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedGame {
    pub name: String,
    pub mod_directory: PathBuf,
}

/// Scans subdirectories of `game_directory` for `liblist.gam`, sorted by directory name
/// (matching `QDir::entryInfoList(QDir::Dirs, QDir::SortFlag::Name)`). The display name comes
/// from the `game` key (trimmed), falling back to `"Unknown game"`.
pub fn scan_game_directory(game_directory: &Path) -> Vec<DetectedGame> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(game_directory) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            }
        }
    }
    dirs.sort_by(|a, b| {
        let a_name = a
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase());
        let b_name = b
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase());
        a_name.cmp(&b_name)
    });

    let mut found = Vec::new();
    for directory in dirs {
        let liblist_path = directory.join("liblist.gam");
        if !liblist_path.exists() {
            continue;
        }
        let name = read_liblist(&liblist_path)
            .and_then(|map| map.get("game").cloned())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Unknown game".to_string());
        found.push(DetectedGame {
            name,
            mod_directory: directory.to_string_lossy().replace('\\', "/").into(),
        });
    }
    found
}

/// Filters out detected directories that already match an existing configuration's mod or base
/// game directory (`AutodetectScanResultsPage` disables those rows).
pub fn filter_unconfigured<'a>(
    detected: &'a [DetectedGame],
    configured_directories: &[String],
) -> Vec<&'a DetectedGame> {
    detected
        .iter()
        .filter(|game| {
            let dir = game.mod_directory.to_string_lossy().replace('\\', "/");
            !configured_directories
                .iter()
                .any(|existing| existing == &dir)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn scans_game_directories_for_liblist_gam() {
        let root = std::env::temp_dir().join(format!(
            "hlam-autodetect-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let hl = root.join("Half-Life");
        let cs = root.join("cstrike");
        let empty = root.join("empty");
        fs::create_dir_all(&hl).expect("hl dir");
        fs::create_dir_all(&cs).expect("cs dir");
        fs::create_dir_all(&empty).expect("empty dir");
        fs::write(hl.join("liblist.gam"), "game \"Half-Life\"\n").expect("write");
        fs::write(cs.join("liblist.gam"), "game \"Counter-Strike\"\n").expect("write");

        let found = scan_game_directory(&root);
        let names: Vec<&str> = found.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["Counter-Strike", "Half-Life"]);
        assert_eq!(
            found[0].mod_directory.file_name().and_then(|n| n.to_str()),
            Some("cstrike")
        );
        let configured = vec![cs.to_string_lossy().replace('\\', "/")];
        let unconfigured = filter_unconfigured(&found, &configured);
        assert_eq!(unconfigured.len(), 1);
        assert_eq!(unconfigured[0].name, "Half-Life");
        let _ = fs::remove_dir_all(&root);
    }
}
