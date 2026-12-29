//! Confined filesystem access for the MCP server (Craft-style read/write roots).

use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RootPolicy {
    read_roots: Vec<PathBuf>,
    write_root: Option<PathBuf>,
}

impl RootPolicy {
    /// Builds a policy with one optional read root (convenience wrapper for tests/callers).
    pub fn from_roots(
        read_root: Option<PathBuf>,
        write_root: Option<PathBuf>,
    ) -> Result<Self, String> {
        Self::from_read_roots(read_root.into_iter().collect(), write_root)
    }

    /// Builds a policy with repeatable read roots and a single write root. Relative reads search
    /// `read_roots` in declaration order, then the write root.
    pub fn from_read_roots(
        read_roots: Vec<PathBuf>,
        write_root: Option<PathBuf>,
    ) -> Result<Self, String> {
        let canonical_dir = |label: &str, path: PathBuf| -> Result<PathBuf, String> {
            let canonical = path.canonicalize().map_err(|err| {
                format!(
                    "{label} does not exist or cannot be resolved: {} ({err})",
                    path.display()
                )
            })?;
            if !canonical.is_dir() {
                return Err(format!(
                    "{label} must be a directory: {}",
                    canonical.display()
                ));
            }
            Ok(canonical)
        };
        let mut canonical_read_roots = Vec::with_capacity(read_roots.len());
        for root in read_roots {
            let canonical = canonical_dir("read root", root)?;
            if !canonical_read_roots.contains(&canonical) {
                canonical_read_roots.push(canonical);
            }
        }
        Ok(Self {
            read_roots: canonical_read_roots,
            write_root: write_root
                .map(|path| canonical_dir("write root", path))
                .transpose()?,
        })
    }

    /// First read root, if any (kept for logging/backwards compatibility).
    pub fn read_root(&self) -> Option<&Path> {
        self.read_roots.first().map(PathBuf::as_path)
    }

    pub fn read_roots(&self) -> &[PathBuf] {
        &self.read_roots
    }

    pub fn write_root(&self) -> Option<&Path> {
        self.write_root.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.read_roots.is_empty() && self.write_root.is_none()
    }

    fn check_inside(&self, canonical: &Path, allow_read: bool) -> Result<(), String> {
        let read_ok = allow_read
            && self
                .read_roots
                .iter()
                .any(|root| canonical.starts_with(root));
        let write_ok = self
            .write_root
            .as_deref()
            .is_some_and(|root| canonical.starts_with(root));
        if read_ok || write_ok {
            return Ok(());
        }
        Err(self.outside_message(allow_read, canonical))
    }

    fn read_roots_list(&self) -> String {
        self.read_roots
            .iter()
            .map(|root| root.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn outside_message(&self, allow_read: bool, canonical: &Path) -> String {
        let display = canonical.display();
        if allow_read {
            if self.read_roots.is_empty() && self.write_root.is_none() {
                return format!(
                    "filesystem access is not granted (start `hlam-cli mcp` with --automation-read-root or --automation-write-root): {display}"
                );
            }
            let read_list = self.read_roots_list();
            match (self.read_roots.is_empty(), self.write_root()) {
                (false, Some(write)) => format!(
                    "path is outside the read roots ({read_list}) and write root ({}): {display}",
                    write.display()
                ),
                (false, None) => {
                    format!("path is outside the read roots ({read_list}): {display}")
                }
                (true, Some(write)) => format!(
                    "path is outside the write root ({}): {display}",
                    write.display()
                ),
                (true, None) => unreachable!("empty roots handled above"),
            }
        } else {
            match self.write_root() {
                Some(write) => format!(
                    "path is outside the write root ({}): {display}",
                    write.display()
                ),
                None => format!(
                    "filesystem write access is not granted (start `hlam-cli mcp` with --automation-write-root): {display}"
                ),
            }
        }
    }

    fn reject_raw(raw: &str) -> Result<(), String> {
        if raw.is_empty() {
            return Err("path must not be empty".to_string());
        }
        if raw.contains('\0') {
            return Err("path must not contain NUL bytes".to_string());
        }
        // UNC and Windows device paths are refused outright; roots must be ordinary drive/folder paths.
        if raw.starts_with("\\\\") || raw.starts_with("//") {
            return Err(format!(
                "UNC/device paths are not accepted by the automation path policy: {raw}"
            ));
        }
        // A Windows drive path is absolute on Windows and cannot resolve inside a Linux/macOS
        // root; refuse it rather than treating it as a single relative file name.
        let bytes = raw.as_bytes();
        let is_windows_drive_path = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/');
        if is_windows_drive_path && !Path::new(raw).is_absolute() {
            return Err(format!(
                "Windows drive paths are outside the automation roots on this platform: {raw}"
            ));
        }
        if Path::new(raw)
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(format!(
                "path traversal (`..`) is not accepted by the automation path policy: {raw}"
            ));
        }
        Ok(())
    }

    fn resolve_existing(&self, path: &Path, allow_read: bool) -> Result<PathBuf, String> {
        let canonical = path.canonicalize().map_err(|err| {
            format!(
                "path does not exist or cannot be resolved: {} ({err})",
                path.display()
            )
        })?;
        self.check_inside(&canonical, allow_read)?;
        Ok(canonical)
    }

    fn resolve_new(&self, path: &Path, allow_read: bool) -> Result<PathBuf, String> {
        if path.exists() {
            let canonical = self.resolve_existing(path, allow_read)?;
            if !allow_read && self.write_root.as_deref() == Some(canonical.as_path()) {
                return Err(format!(
                    "the write root itself cannot be written: {}",
                    canonical.display()
                ));
            }
            return Ok(canonical);
        }
        let mut ancestor = path;
        let mut remainder: Vec<&std::ffi::OsStr> = Vec::new();
        loop {
            if ancestor.as_os_str().is_empty() {
                return Err(format!("cannot resolve path: {}", path.display()));
            }
            if ancestor.exists() {
                break;
            }
            let Some(name) = ancestor.file_name() else {
                return Err(format!("cannot resolve path: {}", path.display()));
            };
            remainder.push(name);
            let Some(parent) = ancestor.parent() else {
                return Err(format!("cannot resolve path: {}", path.display()));
            };
            ancestor = parent;
        }
        let mut resolved = ancestor
            .canonicalize()
            .map_err(|err| format!("cannot resolve parent of {}: {err}", path.display()))?;
        for name in remainder.into_iter().rev() {
            // Names collected from Path::file_name can never be `..`, `.`, root or prefix.
            resolved.push(name);
        }
        self.check_inside(&resolved, allow_read)?;
        if !allow_read && self.write_root.as_deref() == Some(resolved.as_path()) {
            return Err(format!(
                "the write root itself cannot be written: {}",
                resolved.display()
            ));
        }
        Ok(resolved)
    }

    /// Resolves a path for reading. Relative paths search each read root in declaration order,
    /// then the write root; the first existing candidate wins. The path must exist and be inside
    /// a grant.
    pub fn read_path(&self, raw: &str) -> Result<PathBuf, String> {
        Self::reject_raw(raw)?;
        if self.read_roots.is_empty() && self.write_root.is_none() {
            return Err(self.outside_message(true, Path::new(raw)));
        }
        let raw_path = Path::new(raw);
        if raw_path.is_absolute() {
            return self.resolve_existing(raw_path, true);
        }
        // Relative reads look in each read root in declaration order, then in the write root
        // (which also grants reads). The first existing candidate wins.
        let mut first_candidate: Option<PathBuf> = None;
        for root in self.read_roots.iter().chain(self.write_root.iter()) {
            let candidate = root.join(raw_path);
            if candidate.exists() {
                return self.resolve_existing(&candidate, true);
            }
            if first_candidate.is_none() {
                first_candidate = Some(candidate);
            }
        }
        let candidate = first_candidate.unwrap_or_else(|| raw_path.to_path_buf());
        self.resolve_existing(&candidate, true).map_err(|err| {
            let read_list = self.read_roots_list();
            if self.read_roots.is_empty() {
                err
            } else {
                match self.write_root() {
                    Some(write) => format!(
                        "{err} (searched read roots: {read_list}; write root: {})",
                        write.display()
                    ),
                    None => format!("{err} (searched read roots: {read_list})"),
                }
            }
        })
    }

    /// Resolves a path for writing. Relative paths are resolved against the write root. Missing
    /// target files are allowed when their nearest existing ancestor resolves inside the write
    /// root; the write root itself (and traversals/symlinks escaping it) are refused.
    pub fn write_path(&self, raw: &str) -> Result<PathBuf, String> {
        Self::reject_raw(raw)?;
        let Some(write) = &self.write_root else {
            return Err(self.outside_message(false, Path::new(raw)));
        };
        let raw_path = Path::new(raw);
        let candidate = if raw_path.is_absolute() {
            raw_path.to_path_buf()
        } else {
            write.join(raw_path)
        };
        self.resolve_new(&candidate, false)
    }

    /// Checks that an existing path is inside the write root (for saving an opened asset in
    /// place). Returns the canonical path.
    pub fn check_write_existing(&self, path: &Path) -> Result<PathBuf, String> {
        let Some(write) = &self.write_root else {
            return Err(self.outside_message(false, path));
        };
        let canonical = path
            .canonicalize()
            .map_err(|err| format!("cannot resolve save target {}: {err}", path.display()))?;
        if !canonical.starts_with(write) {
            return Err(self.outside_message(false, &canonical));
        }
        if canonical == write.as_path() {
            return Err(format!(
                "the write root itself cannot be written: {}",
                canonical.display()
            ));
        }
        Ok(canonical)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hlam-mcp-paths-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roots_confine_reads_and_writes() {
        let base = temp_dir("basic");
        let read = base.join("read");
        let write = base.join("write");
        let outside = base.join("outside");
        std::fs::create_dir_all(&read).unwrap();
        std::fs::create_dir_all(&write).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(read.join("in.mdl"), b"data").unwrap();
        std::fs::write(outside.join("out.mdl"), b"data").unwrap();
        let policy = RootPolicy::from_roots(Some(read.clone()), Some(write.clone())).unwrap();

        assert_eq!(
            policy.read_path("in.mdl").unwrap(),
            read.join("in.mdl").canonicalize().unwrap()
        );
        assert!(policy.read_path("../outside/out.mdl").is_err());
        assert!(
            policy
                .read_path(outside.join("out.mdl").to_string_lossy().as_ref())
                .is_err()
        );
        assert!(policy.read_path("missing.mdl").is_err());
        assert!(
            policy
                .read_path("in.mdl")
                .unwrap()
                .starts_with(read.canonicalize().unwrap())
        );

        let target = policy.write_path("new.mdl").unwrap();
        assert!(target.starts_with(write.canonicalize().unwrap()));
        assert!(policy.write_path("../outside/new.mdl").is_err());
        assert!(
            policy
                .write_path(outside.join("new.mdl").to_string_lossy().as_ref())
                .is_err()
        );
        assert!(policy.write_path("").is_err());
        assert!(
            policy
                .read_path(write.join("made.mdl").to_string_lossy().as_ref())
                .is_err()
        );
        std::fs::write(write.join("made.mdl"), b"x").unwrap();
        // Write root also grants reads.
        assert!(
            policy
                .read_path(write.join("made.mdl").to_string_lossy().as_ref())
                .is_ok()
        );
        // Read root never grants writes.
        assert!(policy.check_write_existing(&read.join("in.mdl")).is_err());
        let empty = RootPolicy::default();
        assert!(empty.read_path("x").unwrap_err().contains("not granted"));
        assert!(empty.write_path("x").unwrap_err().contains("not granted"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_roots_and_files_are_rejected() {
        let base = temp_dir("missing");
        assert!(RootPolicy::from_roots(Some(base.join("nope")), None).is_err());
        let file = base.join("file.txt");
        std::fs::write(&file, b"x").unwrap();
        assert!(RootPolicy::from_roots(Some(file.clone()), None).is_err());
        let policy = RootPolicy::from_roots(None, Some(base.clone())).unwrap();
        assert!(policy.write_path(".").is_err());
        assert!(policy.write_path("sub/../escape.mdl").is_err());
        assert!(
            policy
                .write_path("sub/new.mdl")
                .unwrap()
                .ends_with("new.mdl")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn multiple_read_roots_search_in_order_and_never_write() {
        let base = temp_dir("multi");
        let first = base.join("first");
        let second = base.join("second");
        let write = base.join("write");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::create_dir_all(&write).unwrap();
        std::fs::write(first.join("shared.mdl"), b"first").unwrap();
        std::fs::write(second.join("shared.mdl"), b"second").unwrap();
        std::fs::write(second.join("only-second.mdl"), b"second-only").unwrap();
        std::fs::write(first.join("only-first.mdl"), b"first-only").unwrap();
        let policy =
            RootPolicy::from_read_roots(vec![first.clone(), second.clone()], Some(write.clone()))
                .unwrap();
        // Relative paths use the first root that contains the file.
        assert_eq!(
            std::fs::read(policy.read_path("shared.mdl").unwrap()).unwrap(),
            b"first"
        );
        assert_eq!(
            std::fs::read(policy.read_path("only-second.mdl").unwrap()).unwrap(),
            b"second-only"
        );
        // Absolute paths are allowed under either read root.
        let absolute = second.join("shared.mdl");
        assert_eq!(
            std::fs::read(
                policy
                    .read_path(absolute.to_string_lossy().as_ref())
                    .unwrap()
            )
            .unwrap(),
            b"second"
        );
        // Neither read root grants writes.
        assert!(
            policy
                .write_path("new.mdl")
                .unwrap()
                .starts_with(write.canonicalize().unwrap())
        );
        assert!(
            policy
                .check_write_existing(&first.join("shared.mdl"))
                .is_err()
        );
        assert!(
            policy
                .check_write_existing(&second.join("shared.mdl"))
                .is_err()
        );
        // A missing relative path reports all read roots in the error.
        let message = policy.read_path("missing.mdl").unwrap_err();
        assert!(message.contains("read roots"), "{message}");
        // The write root is still searched after the read roots for relative reads.
        std::fs::write(write.join("in-write.mdl"), b"write").unwrap();
        assert_eq!(
            std::fs::read(policy.read_path("in-write.mdl").unwrap()).unwrap(),
            b"write"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
