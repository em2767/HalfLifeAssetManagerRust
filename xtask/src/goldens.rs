//! Golden-output checks against the frozen references under `fixtures/goldens/`.
//!
//! The outputs are produced by the Rust tools in `crates/hlam-core/src/bin/`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Fixture {
    pub name: String,
    pub model: PathBuf,
}

pub fn fixtures(root: &Path) -> Result<Vec<Fixture>, String> {
    let dir = root.join("fixtures").join("models");
    let mut out = Vec::new();
    if dir.is_dir() {
        let entries =
            fs::read_dir(&dir).map_err(|err| format!("cannot read {}: {err}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("cannot read {}: {err}", dir.display()))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let mdl = path.join(format!("{name}.mdl"));
            let dol = path.join(format!("{name}.dol"));
            let model = if mdl.is_file() {
                Some(mdl)
            } else if dol.is_file() {
                Some(dol)
            } else {
                None
            };
            if let Some(model) = model {
                out.push(Fixture { name, model });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn cargo_bin() -> std::ffi::OsString {
    env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

fn run_rust_tool(root: &Path, bin: &str, args: &[&str]) -> Result<(), String> {
    let script = root
        .join("crates")
        .join("hlam-core")
        .join("src")
        .join("bin")
        .join(format!("{bin}.rs"));
    if !script.is_file() {
        return Err(format!("missing Rust tool {}", script.display()));
    }
    let output = Command::new(cargo_bin())
        .args(["run", "-q", "-p", "hlam-core", "--bin", bin, "--"])
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|err| format!("cannot run cargo for {bin}: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "{bin} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn normalize_text(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn first_diff_line(expected: &[u8], actual: &[u8]) -> String {
    let expected = normalize_text(expected);
    let actual = normalize_text(actual);
    let expected_lines: Vec<&[u8]> = expected.split(|b| *b == b'\n').collect();
    let actual_lines: Vec<&[u8]> = actual.split(|b| *b == b'\n').collect();
    for (i, (e, a)) in expected_lines.iter().zip(actual_lines.iter()).enumerate() {
        if e != a {
            return format!(
                "line {} differs:\n  expected: {}\n  actual:   {}",
                i + 1,
                String::from_utf8_lossy(e),
                String::from_utf8_lossy(a)
            );
        }
    }
    format!(
        "line count differs: expected {}, actual {}",
        expected_lines.len(),
        actual_lines.len()
    )
}

fn golden_path(root: &Path, set: &str, name: &str, ext: &str) -> PathBuf {
    root.join("fixtures")
        .join("goldens")
        .join(set)
        .join(format!("{name}.{ext}"))
}

fn target_dir(root: &Path) -> Result<PathBuf, String> {
    let dir = root.join("target").join("xtask");
    fs::create_dir_all(&dir).map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    Ok(dir)
}

pub fn check(root: &Path, set: &str) -> Result<(), String> {
    match set {
        "dump" => check_text(root, "dump", "hlam-dump", "txt"),
        "qc" => check_text(root, "qc", "hlam-qc", "txt"),
        "roundtrip" => check_roundtrip(root),
        "bones" => check_bones(root),
        "all" => {
            check_text(root, "dump", "hlam-dump", "txt")?;
            check_text(root, "qc", "hlam-qc", "txt")?;
            check_bones(root)?;
            check_roundtrip(root)
        }
        other => Err(format!(
            "unknown golden set '{other}' (known: dump, roundtrip, qc, bones, all)"
        )),
    }
}

fn check_text(root: &Path, set: &str, bin: &str, ext: &str) -> Result<(), String> {
    let fixtures = fixtures(root)?;
    if fixtures.is_empty() {
        return Err("no fixtures under fixtures/models".to_string());
    }
    let scratch = target_dir(root)?;
    let mut checked = 0usize;
    for fixture in &fixtures {
        let golden = golden_path(root, set, &fixture.name, ext);
        if !golden.is_file() {
            return Err(format!("missing golden {}", golden.display()));
        }
        let expected =
            fs::read(&golden).map_err(|err| format!("cannot read {}: {err}", golden.display()))?;
        let actual_path = scratch.join(format!("{set}-{}-actual.{ext}", fixture.name));
        let model = fixture.model.to_string_lossy().into_owned();
        let actual_path_str = actual_path.to_string_lossy().into_owned();
        run_rust_tool(root, bin, &[model.as_str(), actual_path_str.as_str()])?;
        let actual = fs::read(&actual_path)
            .map_err(|err| format!("cannot read {}: {err}", actual_path.display()))?;
        if normalize_text(&expected) != normalize_text(&actual) {
            let mismatch = scratch.join(format!("{set}-{}-diff.txt", fixture.name));
            let _ = fs::write(&mismatch, &actual);
            return Err(format!(
                "{set} golden mismatch for fixture '{}' (actual saved at {}): {}",
                fixture.name,
                mismatch.display(),
                first_diff_line(&expected, &actual)
            ));
        }
        checked += 1;
    }
    println!("goldens {set}: {checked} fixture(s) match");
    Ok(())
}

fn check_roundtrip(root: &Path) -> Result<(), String> {
    let fixtures = fixtures(root)?;
    if fixtures.is_empty() {
        return Err("no fixtures under fixtures/models".to_string());
    }
    let scratch = target_dir(root)?;
    let mut checked = 0usize;
    for fixture in &fixtures {
        let golden = golden_path(root, "roundtrip", &fixture.name, "mdl");
        if !golden.is_file() {
            return Err(format!("missing golden {}", golden.display()));
        }
        let expected =
            fs::read(&golden).map_err(|err| format!("cannot read {}: {err}", golden.display()))?;
        let out_dir = scratch.join("roundtrip").join(&fixture.name);
        fs::create_dir_all(&out_dir)
            .map_err(|err| format!("cannot create {}: {err}", out_dir.display()))?;
        let out_path = out_dir.join(format!("{}.mdl", fixture.name));
        let model = fixture.model.to_string_lossy().into_owned();
        let out_str = out_path.to_string_lossy().into_owned();
        run_rust_tool(root, "hlam-roundtrip", &[model.as_str(), out_str.as_str()])?;
        let actual = fs::read(&out_path)
            .map_err(|err| format!("cannot read {}: {err}", out_path.display()))?;
        if expected != actual {
            return Err(format!(
                "roundtrip golden mismatch for fixture '{}': saved {} bytes, golden {} bytes",
                fixture.name,
                actual.len(),
                expected.len()
            ));
        }
        checked += 1;
    }
    println!("goldens roundtrip: {checked} fixture(s) match");
    Ok(())
}

fn bone_sequence_arg(model_path: &Path) -> &'static str {
    let has_sequences = hlam_core::load_from_path(model_path)
        .ok()
        .and_then(|model| hlam_core::convert_to_editable(&model).ok())
        .is_some_and(|editable| !editable.sequences.is_empty());
    if has_sequences { "0" } else { "-1" }
}

fn parse_csv_numbers(line: &str) -> Option<Vec<f64>> {
    line.split(',')
        .skip(1)
        .map(|part| part.trim().parse::<f64>().ok())
        .collect()
}

fn check_bones(root: &Path) -> Result<(), String> {
    let fixtures = fixtures(root)?;
    if fixtures.is_empty() {
        return Err("no fixtures under fixtures/models".to_string());
    }
    let scratch = target_dir(root)?;
    let mut checked = 0usize;
    for fixture in &fixtures {
        let golden_path = golden_path(root, "bones", &fixture.name, "csv");
        let golden = fs::read_to_string(&golden_path)
            .map_err(|_| format!("missing golden {}", golden_path.display()))?;
        let actual_path = scratch.join(format!("bones-{}-actual.csv", fixture.name));
        let model = fixture.model.to_string_lossy().into_owned();
        let actual_str = actual_path.to_string_lossy().into_owned();
        let seq = bone_sequence_arg(&fixture.model);
        run_rust_tool(
            root,
            "hlam-bones",
            &[model.as_str(), seq, "0", actual_str.as_str()],
        )?;
        let actual = fs::read_to_string(&actual_path)
            .map_err(|err| format!("cannot read {}: {err}", actual_path.display()))?;
        let mut max_diff = 0.0f64;
        let golden_lines: Vec<&str> = golden.lines().filter(|l| !l.trim().is_empty()).collect();
        let actual_lines: Vec<&str> = actual.lines().filter(|l| !l.trim().is_empty()).collect();
        if golden_lines.len() != actual_lines.len() {
            return Err(format!(
                "bones golden mismatch for fixture '{}': {} lines vs {} lines",
                fixture.name,
                actual_lines.len(),
                golden_lines.len()
            ));
        }
        for (index, (expected_line, actual_line)) in
            golden_lines.iter().zip(actual_lines.iter()).enumerate()
        {
            if index == 0 {
                continue;
            }
            let Some(expected_values) = parse_csv_numbers(expected_line) else {
                return Err(format!("malformed golden CSV line {}", index + 1));
            };
            let Some(actual_values) = parse_csv_numbers(actual_line) else {
                return Err(format!("malformed actual CSV line {}", index + 1));
            };
            if expected_values.len() != 16 || actual_values.len() != 16 {
                return Err(format!("expected 16 values at CSV line {}", index + 1));
            }
            for (e, a) in expected_values.iter().zip(actual_values.iter()) {
                let diff = (e - a).abs();
                if diff > max_diff {
                    max_diff = diff;
                }
                if diff > 1e-4 {
                    return Err(format!(
                        "bones golden mismatch for fixture '{}' line {}: expected {e}, got {a} (max diff {max_diff})",
                        fixture.name,
                        index + 1
                    ));
                }
            }
        }
        println!(
            "goldens bones: fixture '{}' max diff {:.6}",
            fixture.name, max_diff
        );
        checked += 1;
    }
    println!("goldens bones: {checked} fixture(s) match (tolerance 1e-4)");
    Ok(())
}
