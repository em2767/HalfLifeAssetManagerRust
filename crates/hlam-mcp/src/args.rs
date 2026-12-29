//! Strict command-line parsing for `hlam-cli mcp` and the GUI `--control` flags.

use std::net::SocketAddr;
use std::path::PathBuf;

pub const MCP_HELP: &str = "\
Usage: hlam-cli mcp [options]

Run the HLAM Model Context Protocol (MCP) server on stdio for the active session.
stdout carries newline-delimited JSON-RPC 2.0 only; diagnostics go to stderr or --log.

Options:
  --automation-read-root <dir>   Folder the agent may read; repeatable. Relative paths are
                                 resolved against read roots in declaration order, then the
                                 write root (first match wins).
  --automation-write-root <dir>  Folder the agent may write (single root); also readable. Without
                                 roots no model or image files can be read or written.
  --bridge <host:port>           Connect to a running GUI started with `hlam --control <port>`.
                                 Model and UI tools then operate on the live window.
  --control-token-file <path>    File containing the GUI control token (required with --bridge).
  --lazy                         With --bridge: start even if the GUI is not running; each tool
                                 call fails with instructions until the GUI answers.
  --log <path>                   Append server diagnostics to a file (never stdout).
  -h, --help                     Show this help.
  --version                      Show the hlam-cli version.

Without --bridge the server is fully headless and in-process; roots are optional but without
them file access is refused. Relative reads search the read roots in declaration order, then
the write root (first existing candidate wins). Relative writes always use the write root.";

pub const CONTROL_FLAGS: &[&str] = &[
    "--control",
    "--control-token-file",
    "--automation-read-root",
    "--automation-write-root",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpArgs {
    pub read_roots: Vec<PathBuf>,
    pub write_root: Option<PathBuf>,
    pub log: Option<PathBuf>,
    pub bridge: Option<SocketAddr>,
    pub control_token_file: Option<PathBuf>,
    pub lazy: bool,
    pub help: bool,
    pub version: bool,
}

fn take_value(
    args: &[String],
    index: &mut usize,
    flag: &str,
    inline: Option<&str>,
) -> Result<String, String> {
    let value = if let Some(value) = inline {
        value.to_string()
    } else {
        *index += 1;
        args.get(*index)
            .cloned()
            .ok_or_else(|| format!("{flag} requires a value"))?
    };
    if value.is_empty() {
        return Err(format!("{flag} requires a non-empty value"));
    }
    Ok(value)
}

fn split_flag(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((flag, value)) => (flag, Some(value)),
        None => (arg, None),
    }
}

pub fn parse_mcp_args(args: &[String]) -> Result<McpArgs, String> {
    let mut parsed = McpArgs::default();
    let mut index = 0usize;
    while index < args.len() {
        let arg = &args[index];
        let (flag, inline) = split_flag(arg);
        match flag {
            "-h" | "--help" => {
                if inline.is_some() {
                    return Err(format!("{flag} does not take a value"));
                }
                parsed.help = true;
            }
            "--version" => {
                if inline.is_some() {
                    return Err("--version does not take a value".to_string());
                }
                parsed.version = true;
            }
            "--lazy" => {
                if inline.is_some() {
                    return Err("--lazy does not take a value".to_string());
                }
                if parsed.lazy {
                    return Err("--lazy was given more than once".to_string());
                }
                parsed.lazy = true;
            }
            "--automation-read-root" => {
                let value = take_value(args, &mut index, flag, inline)?;
                parsed.read_roots.push(PathBuf::from(value));
            }
            "--automation-write-root" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.write_root.is_some() {
                    return Err("--automation-write-root was given more than once".to_string());
                }
                parsed.write_root = Some(PathBuf::from(value));
            }
            "--log" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.log.is_some() {
                    return Err("--log was given more than once".to_string());
                }
                parsed.log = Some(PathBuf::from(value));
            }
            "--bridge" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.bridge.is_some() {
                    return Err("--bridge was given more than once".to_string());
                }
                let addr: SocketAddr = value.parse().map_err(|_| {
                    format!("--bridge expects <host:port> with a numeric IP address, got '{value}'")
                })?;
                parsed.bridge = Some(addr);
            }
            "--control-token-file" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.control_token_file.is_some() {
                    return Err("--control-token-file was given more than once".to_string());
                }
                parsed.control_token_file = Some(PathBuf::from(value));
            }
            _ if arg.starts_with('-') => {
                return Err(format!(
                    "unknown option '{arg}' for `hlam-cli mcp` (try --help)"
                ));
            }
            _ => {
                return Err(format!(
                    "unexpected positional argument '{arg}' for `hlam-cli mcp` (try --help)"
                ));
            }
        }
        index += 1;
    }
    if parsed.help || parsed.version {
        return Ok(parsed);
    }
    if parsed.bridge.is_some() {
        if !parsed.read_roots.is_empty() || parsed.write_root.is_some() {
            return Err(
                "--automation-read-root/--automation-write-root cannot be used with --bridge; configure roots on the GUI (`hlam --control ... --automation-read-root ... --automation-write-root ...`)"
                    .to_string(),
            );
        }
        if parsed.control_token_file.is_none() {
            return Err("--bridge requires --control-token-file <path>".to_string());
        }
    } else if parsed.lazy {
        return Err("--lazy is only valid with --bridge".to_string());
    } else if parsed.control_token_file.is_some() {
        return Err("--control-token-file is only valid with --bridge".to_string());
    }
    Ok(parsed)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ControlArgs {
    pub port: Option<u16>,
    pub token_file: Option<PathBuf>,
    pub read_roots: Vec<PathBuf>,
    pub write_root: Option<PathBuf>,
}

/// Parses only the GUI control-related flags out of a mixed application argv. Other flags and
/// positional files are left to `hlam_app::parse_command_line`.
pub fn parse_control_args(args: &[String]) -> Result<ControlArgs, String> {
    let mut parsed = ControlArgs::default();
    let mut index = 0usize;
    while index < args.len() {
        let arg = &args[index];
        let (flag, inline) = split_flag(arg);
        match flag {
            "--control" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.port.is_some() {
                    return Err("--control was given more than once".to_string());
                }
                let port: u16 = value.parse().map_err(|_| {
                    format!("--control expects a TCP port (1-65535), got '{value}'")
                })?;
                if port == 0 {
                    return Err("--control port must be between 1 and 65535".to_string());
                }
                parsed.port = Some(port);
            }
            "--control-token-file" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.token_file.is_some() {
                    return Err("--control-token-file was given more than once".to_string());
                }
                parsed.token_file = Some(PathBuf::from(value));
            }
            "--automation-read-root" => {
                let value = take_value(args, &mut index, flag, inline)?;
                parsed.read_roots.push(PathBuf::from(value));
            }
            "--automation-write-root" => {
                let value = take_value(args, &mut index, flag, inline)?;
                if parsed.write_root.is_some() {
                    return Err("--automation-write-root was given more than once".to_string());
                }
                parsed.write_root = Some(PathBuf::from(value));
            }
            _ => {}
        }
        index += 1;
    }
    if parsed.port.is_none()
        && (parsed.token_file.is_some()
            || !parsed.read_roots.is_empty()
            || parsed.write_root.is_some())
    {
        return Err(
            "--control-token-file/--automation-*-root require --control <port> on `hlam`"
                .to_string(),
        );
    }
    Ok(parsed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn mcp_args_parse_roots_bridge_and_strict_errors() {
        let parsed = parse_mcp_args(&strings(&[
            "--automation-read-root",
            "in",
            "--automation-write-root=out",
            "--log",
            "server.log",
        ]))
        .unwrap();
        assert_eq!(parsed.read_roots, vec![PathBuf::from("in")]);
        assert_eq!(parsed.write_root, Some(PathBuf::from("out")));
        assert_eq!(parsed.log, Some(PathBuf::from("server.log")));
        assert!(parsed.bridge.is_none());

        let multiple = parse_mcp_args(&strings(&[
            "--automation-read-root",
            "a",
            "--automation-read-root=b",
            "--automation-read-root",
            "c",
        ]))
        .unwrap();
        assert_eq!(
            multiple.read_roots,
            vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")]
        );
        assert!(parse_mcp_args(&strings(&["--bogus"])).is_err());
        assert!(parse_mcp_args(&strings(&["positional"])).is_err());
        assert!(parse_mcp_args(&strings(&["--log"])).is_err());
        assert!(parse_mcp_args(&strings(&["--log", ""])).is_err());
        assert!(parse_mcp_args(&strings(&["--log=a", "--log", "b"])).is_err());
        assert!(
            parse_mcp_args(&strings(&[
                "--automation-write-root",
                "a",
                "--automation-write-root",
                "b"
            ]))
            .is_err()
        );
        assert!(parse_mcp_args(&strings(&["--bridge", "127.0.0.1:7979"])).is_err());
        assert!(
            parse_mcp_args(&strings(&[
                "--bridge",
                "127.0.0.1:7979",
                "--control-token-file",
                "token.txt",
                "--automation-read-root",
                "in"
            ]))
            .is_err()
        );
        let bridged = parse_mcp_args(&strings(&[
            "--bridge",
            "127.0.0.1:7979",
            "--control-token-file=token.txt",
            "--lazy",
        ]))
        .unwrap();
        assert_eq!(bridged.bridge.unwrap().port(), 7979);
        assert!(bridged.lazy);
        assert!(parse_mcp_args(&strings(&["--lazy"])).is_err());
        assert!(parse_mcp_args(&strings(&["--control-token-file", "t"])).is_err());
        assert!(parse_mcp_args(&strings(&["--help"])).unwrap().help);
    }

    #[test]
    fn control_args_extract_only_control_flags() {
        let parsed = parse_control_args(&strings(&[
            "model.mdl",
            "--control",
            "7979",
            "--automation-read-root",
            "in",
            "--automation-read-root",
            "in2",
            "--automation-write-root=out",
            "--snap",
            "x.png",
        ]))
        .unwrap();
        assert_eq!(parsed.port, Some(7979));
        assert_eq!(
            parsed.read_roots,
            vec![PathBuf::from("in"), PathBuf::from("in2")]
        );
        assert_eq!(parsed.write_root, Some(PathBuf::from("out")));
        assert!(parse_control_args(&strings(&["--control", "0"])).is_err());
        assert!(parse_control_args(&strings(&["--control", "abc"])).is_err());
        assert!(parse_control_args(&strings(&["--control-token-file", "t"])).is_err());
        assert!(
            parse_control_args(&strings(&["model.mdl"]))
                .unwrap()
                .port
                .is_none()
        );
    }
}
