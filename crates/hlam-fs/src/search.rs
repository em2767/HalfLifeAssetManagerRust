//! Search-path filesystem with case-insensitive resolution (mirrors legacy `FileSystem.cpp`).

use std::fs::{File, read_dir};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct FileSystem {
    search_paths: Vec<String>,
}

impl FileSystem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn search_paths(&self) -> &[String] {
        &self.search_paths
    }

    pub fn has_search_path(&self, path: &str) -> bool {
        !path.is_empty() && self.search_paths.iter().any(|p| p == path)
    }

    pub fn add_search_path(&mut self, path: impl Into<String>) {
        let path = path.into();
        if path.is_empty() || self.has_search_path(&path) {
            return;
        }
        self.search_paths.push(path);
    }

    pub fn remove_search_path(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        if let Some(index) = self.search_paths.iter().position(|p| p == path) {
            self.search_paths.remove(index);
        }
    }

    pub fn remove_all_search_paths(&mut self) {
        self.search_paths.clear();
    }

    /// Legacy `GetAbsolutePath`: joins each search path with `fileName` (using `/`) and resolves
    /// the case-insensitive real file name.
    pub fn get_absolute_path(&mut self, file_name: &str) -> String {
        if file_name.is_empty() {
            return String::new();
        }
        for path in &self.search_paths {
            let candidate = format!("{path}/{file_name}");
            if let Some(real) = self.try_find_file_name(&candidate) {
                return real.to_string_lossy().replace('\\', "/");
            }
        }
        String::new()
    }

    pub fn get_absolute_path_immutable(&self, file_name: &str) -> String {
        if file_name.is_empty() {
            return String::new();
        }
        for path in &self.search_paths {
            let candidate = format!("{path}/{file_name}");
            if let Some(real) = self.try_find_file_name(&candidate) {
                return real.to_string_lossy().replace('\\', "/");
            }
        }
        String::new()
    }

    /// Legacy `FileExists`: opens the file name as given (UTF-8) for reading.
    pub fn file_exists(&self, file_name: &str) -> bool {
        !file_name.is_empty() && File::open(file_name).is_ok()
    }

    /// Legacy `TryOpenAbsolute`: tries the exact path first, then a case-insensitive directory scan.
    pub fn try_open_absolute(&self, file_name: &str) -> Option<File> {
        if let Ok(file) = File::open(file_name) {
            return Some(file);
        }
        let real = self.try_find_file_name(file_name)?;
        File::open(real).ok()
    }

    /// Legacy `TryOpen`: searches configured paths in order.
    pub fn try_open(&self, file_name: &str) -> Option<File> {
        for path in &self.search_paths {
            let candidate = format!("{path}/{file_name}");
            if let Some(file) = self.try_open_absolute(&candidate) {
                return Some(file);
            }
        }
        None
    }

    /// Legacy `TryFindFileName`: scans the parent directory for a file whose name matches
    /// case-insensitively, then returns the real path if it can be opened.
    pub fn try_find_file_name(&self, file_name: &str) -> Option<PathBuf> {
        let path = Path::new(file_name);
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty())?;
        let parent = resolve_case_insensitive_directory(parent)?;
        let base = path.file_name()?.to_str()?;
        let entries = read_dir(&parent).ok()?;
        for entry in entries.flatten() {
            let candidate_path = entry.path();
            let metadata = match std::fs::metadata(&candidate_path) {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if !metadata.is_file() && !is_symlink {
                continue;
            }
            let candidate_name = entry.file_name();
            let candidate_name = candidate_name.to_string_lossy();
            if base.eq_ignore_ascii_case(&candidate_name) && File::open(&candidate_path).is_ok() {
                return Some(candidate_path);
            }
        }
        None
    }
}

/// Resolves a directory path even when some components differ in case, which only matters on
/// case-sensitive filesystems. The spelling of an existing path is preserved.
fn resolve_case_insensitive_directory(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return Some(path.to_path_buf());
    }
    let mut resolved = PathBuf::new();
    for component in path.components() {
        let Component::Normal(part) = component else {
            resolved.push(component.as_os_str());
            continue;
        };
        let direct = resolved.join(part);
        if direct.is_dir() {
            resolved = direct;
            continue;
        }
        let search_dir = if resolved.as_os_str().is_empty() {
            Path::new(".")
        } else {
            resolved.as_path()
        };
        let part = part.to_str()?;
        let mut matched = None;
        for entry in read_dir(search_dir).ok()? {
            let Ok(entry) = entry else { continue };
            if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(part)
                && entry.path().is_dir()
            {
                matched = Some(entry.file_name());
                break;
            }
        }
        resolved.push(matched?);
    }
    Some(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hlam-fs-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn search_paths_are_unique_and_ordered() {
        let mut fs = FileSystem::new();
        fs.add_search_path("");
        fs.add_search_path("a");
        fs.add_search_path("b");
        fs.add_search_path("a");
        assert_eq!(fs.search_paths(), &["a", "b"]);
        assert!(fs.has_search_path("b"));
        fs.remove_search_path("a");
        assert_eq!(fs.search_paths(), &["b"]);
        fs.remove_all_search_paths();
        assert!(fs.search_paths().is_empty());
    }

    #[test]
    fn resolves_files_case_insensitively() {
        let root = temp_dir("resolve");
        let models = root.join("models");
        std::fs::create_dir_all(&models).expect("models dir");
        let file = models.join("TestModel.MDL");
        let mut handle = File::create(&file).expect("create file");
        handle.write_all(b"hello").expect("write");
        drop(handle);

        let root_string = root.to_string_lossy().replace('\\', "/");
        let mut fs = FileSystem::new();
        fs.add_search_path(&root_string);
        // The file name is corrected to the real case. Directory spelling is preserved when the
        // filesystem resolves it itself; on case-sensitive filesystems the directory is resolved
        // to its real spelling so the returned path can be opened.
        let resolved = fs.get_absolute_path("MODELS/testmodel.mdl");
        #[cfg(windows)]
        assert_eq!(resolved, format!("{root_string}/MODELS/TestModel.MDL"));
        #[cfg(not(windows))]
        assert!(resolved.ends_with("/TestModel.MDL"));
        assert!(Path::new(&resolved).is_file());
        assert_eq!(fs.get_absolute_path("models/missing.mdl"), "");
        let mut opened = fs.try_open("Models/TESTMODEL.mdl").expect("found");
        let mut contents = String::new();
        use std::io::Read as _;
        opened.read_to_string(&mut contents).expect("read");
        assert_eq!(contents, "hello");
        assert!(fs.try_open("models/nope.mdl").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
