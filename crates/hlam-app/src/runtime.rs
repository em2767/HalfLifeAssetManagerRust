//! Runtime helpers: command-line parsing, single-instance forwarding and external program
//! launching (T7.7).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::ExternalProgram;
use crate::config::split_arguments;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedCommandLine {
    pub portable: bool,
    pub files: Vec<PathBuf>,
}

fn is_tooling_flag_with_value(arg: &str) -> bool {
    matches!(
        arg,
        "--snap"
            | "--tree"
            | "--tree-at"
            | "--script"
            | "--window-script"
            | "--at"
            | "--size"
            | "--scale"
            | "--fps"
            | "--theme"
            | "--scene"
            | "--out"
            | "--frames"
            | "--video"
            | "--strip"
            | "--trace"
            | "--doc"
            | "--every"
            | "--cols"
            | "--settle"
            | "--native"
            | "--playground"
            | "--inspect-socket"
            | "--control"
            | "--control-token-file"
            | "--automation-read-root"
            | "--automation-write-root"
            | "--plan"
            | "--cpu-boot-threads"
    )
}

/// Parses application arguments while ignoring Rune tooling flags and their values.
pub fn parse_command_line<I, S>(args: I) -> ParsedCommandLine
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut parsed = ParsedCommandLine::default();
    let mut iter = args.into_iter().map(|s| s.as_ref().to_string());
    let mut skip_next = false;
    for arg in iter.by_ref() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--portable" || arg == "-portable" {
            parsed.portable = true;
            continue;
        }
        if is_tooling_flag_with_value(&arg) {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--") && arg.contains('=') {
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        let path = PathBuf::from(&arg);
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if path.is_file() || matches!(extension.as_str(), "mdl" | "dol" | "qc") {
            parsed.files.push(path);
        }
    }
    parsed
}

pub fn single_instance_port(app_name: &str) -> u16 {
    let mut hash: u32 = 2166136261;
    for byte in app_name.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(16777619);
    }
    38000 + (hash % 2000) as u16
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SingleInstanceError {
    AlreadyRunning,
    Io(String),
}

#[derive(Debug)]
pub struct SingleInstance {
    listener: TcpListener,
    port: u16,
}

impl SingleInstance {
    pub fn acquire(app_name: &str) -> Result<Self, SingleInstanceError> {
        Self::acquire_on(single_instance_port(app_name))
    }

    pub fn acquire_on(port: u16) -> Result<Self, SingleInstanceError> {
        let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|err| {
            if err.kind() == std::io::ErrorKind::AddrInUse {
                SingleInstanceError::AlreadyRunning
            } else {
                SingleInstanceError::Io(err.to_string())
            }
        })?;
        let _ = listener.set_nonblocking(true);
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Sends a file path to the primary instance.
    pub fn send_file(&self, path: &Path) -> bool {
        send_file_to_port(self.port, path)
    }

    /// Drains file paths forwarded by later instances.
    pub fn poll_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        loop {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut text = String::new();
                    let _ = stream.read_to_string(&mut text);
                    for line in text.lines() {
                        let line = line.trim();
                        if !line.is_empty() {
                            out.push(PathBuf::from(line));
                        }
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        out
    }
}

fn send_file_to_port(port: u16, path: &Path) -> bool {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(200)) else {
        return false;
    };
    let line = format!("{}\n", path.display());
    stream.write_all(line.as_bytes()).is_ok()
}

/// Tries to become the primary instance; if another instance is running, forwards `initial_file`.
/// Returns `Ok(None)` when this process should exit because another instance owns the lock.
pub fn acquire_or_forward(
    app_name: &str,
    initial_file: Option<&Path>,
) -> Result<Option<SingleInstance>, SingleInstanceError> {
    match SingleInstance::acquire(app_name) {
        Ok(instance) => Ok(Some(instance)),
        Err(SingleInstanceError::AlreadyRunning) => {
            if let Some(path) = initial_file {
                let _ = send_file_to_port(single_instance_port(app_name), path);
            }
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

/// Spawns a configured external program with optional file argument and additional arguments.
pub fn launch_external_program(
    program: &ExternalProgram,
    file: Option<&Path>,
) -> Result<std::process::Child, String> {
    let executable = program.executable_path.trim();
    if executable.is_empty() {
        return Err(format!("{} is not configured", program.name));
    }
    let executable_path = Path::new(executable);
    let mut command = Command::new(executable_path);
    command.args(split_arguments(&program.additional_arguments));
    if let Some(file) = file {
        command.arg(file);
    }
    if let Some(directory) = executable_path.parent()
        && directory.is_dir()
    {
        command.current_dir(directory);
    }
    command
        .spawn()
        .map_err(|err| format!("failed to launch {}: {err}", program.name))
}

/// Opens a file or URL with the system default program.
pub fn open_with_default_program(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let status = Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .status()
            .map_err(|err| format!("failed to open {}: {err}", path.display()))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("failed to open {}", path.display()))
        }
    }
    #[cfg(not(windows))]
    {
        for program in ["xdg-open", "open"] {
            if let Ok(status) = Command::new(program).arg(path).status()
                && status.success()
            {
                return Ok(());
            }
        }
        Err(format!("failed to open {}", path.display()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn runtime_parses_portable_and_initial_file_ignoring_rune_flags() {
        let dir = std::env::temp_dir().join(format!(
            "hlam-argv-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.mdl");
        std::fs::write(&model, b"IDST").unwrap();
        let parsed = parse_command_line([
            "hlam".to_string(),
            "--portable".to_string(),
            "--snap".to_string(),
            "out.png".to_string(),
            "--size".to_string(),
            "1280x800".to_string(),
            model.to_string_lossy().into_owned(),
        ]);
        assert!(parsed.portable);
        assert_eq!(parsed.files, vec![model.clone()]);
        let parsed = parse_command_line(["--scene".to_string(), "dark".to_string()]);
        assert!(!parsed.portable);
        assert!(parsed.files.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn runtime_ignores_control_and_mcp_flags_with_their_values() {
        let parsed = parse_command_line([
            "hlam".to_string(),
            "--control".to_string(),
            "7979".to_string(),
            "--control-token-file".to_string(),
            "token.txt".to_string(),
            "--automation-read-root".to_string(),
            "in".to_string(),
            "--automation-write-root=out".to_string(),
            "model.mdl".to_string(),
        ]);
        assert!(!parsed.portable);
        assert_eq!(parsed.files, vec![PathBuf::from("model.mdl")]);
    }

    #[test]
    fn runtime_single_instance_forwards_files_and_detects_running_primary() {
        let port = 39753u16;
        let primary = SingleInstance::acquire_on(port).unwrap();
        assert_eq!(primary.port(), port);
        assert_eq!(
            SingleInstance::acquire_on(port).unwrap_err(),
            SingleInstanceError::AlreadyRunning
        );
        let path = PathBuf::from("C:/models/forwarded.mdl");
        assert!(primary.send_file(&path));
        std::thread::sleep(Duration::from_millis(80));
        let received = primary.poll_files();
        assert_eq!(received, vec![path]);
    }

    #[test]
    fn runtime_external_program_launches_and_reports_unconfigured() {
        let unconfigured = ExternalProgram::new("Missing", "Missing Tool");
        assert!(launch_external_program(&unconfigured, None).is_err());
        #[cfg(windows)]
        let program = ExternalProgram {
            key: "Test".to_string(),
            name: "Test".to_string(),
            executable_path: "cmd.exe".to_string(),
            additional_arguments: "/C exit 0".to_string(),
        };
        #[cfg(not(windows))]
        let program = ExternalProgram {
            key: "Test".to_string(),
            name: "Test".to_string(),
            executable_path: "true".to_string(),
            additional_arguments: String::new(),
        };
        let mut child = launch_external_program(&program, None).unwrap();
        let _ = child.wait();
        let missing = ExternalProgram {
            key: "Missing".to_string(),
            name: "Missing".to_string(),
            executable_path: "definitely-not-a-real-program-xyz".to_string(),
            additional_arguments: String::new(),
        };
        assert!(launch_external_program(&missing, None).is_err());
    }
}
