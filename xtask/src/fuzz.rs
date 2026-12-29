//! Deterministic mutation fuzz loop for the parsers (`cargo xtask fuzz --target mdl|dol --secs N`).

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn collect_corpus(root: &Path, target: &str) -> Result<Vec<Vec<u8>>, String> {
    let models = root.join("fixtures").join("models");
    let mut corpus = Vec::new();
    if target == "dol" {
        let path = models.join("dol").join("dol.dol");
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        corpus.push(bytes);
        return Ok(corpus);
    }
    let entries =
        fs::read_dir(&models).map_err(|err| format!("cannot read {}: {err}", models.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("cannot read directory entry: {err}"))?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        for candidate in [
            path.join(format!("{name}.mdl")),
            path.join(format!("{name}T.mdl")),
        ] {
            if candidate.is_file() {
                let bytes = fs::read(&candidate)
                    .map_err(|err| format!("cannot read {}: {err}", candidate.display()))?;
                corpus.push(bytes);
            }
        }
    }
    if corpus.is_empty() {
        return Err("no .mdl corpora found under fixtures/models".to_string());
    }
    Ok(corpus)
}

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn mutate(data: &mut Vec<u8>, seed: &mut u64) {
    if data.is_empty() {
        data.push(0);
    }
    let mutations = 1 + (xorshift(seed) % 16) as usize;
    for _ in 0..mutations {
        let choice = xorshift(seed) % 10;
        match choice {
            0..=4 => {
                // Flip bits in an existing byte.
                let index = (xorshift(seed) as usize) % data.len();
                data[index] ^= 1u8 << (xorshift(seed) % 8);
            }
            5..=7 => {
                // Replace an existing byte.
                let index = (xorshift(seed) as usize) % data.len();
                data[index] = xorshift(seed) as u8;
            }
            8 => {
                // Truncate.
                let max = data.len();
                let new_len = (xorshift(seed) as usize) % max;
                data.truncate(new_len);
            }
            _ => {
                // Append a few random bytes.
                let count = 1 + (xorshift(seed) % 8) as usize;
                for _ in 0..count {
                    data.push(xorshift(seed) as u8);
                }
            }
        }
        if data.is_empty() {
            data.push(0);
        }
    }
}

pub fn run(root: &Path, target: &str, secs: u64) -> Result<(), String> {
    let corpus = collect_corpus(root, target)?;
    let secs = secs.max(1);
    let duration = Duration::from_secs(secs);
    let start = Instant::now();
    let deadline = start + duration;
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        ^ (std::process::id() as u64) << 32
        | 1;

    let mut iterations: u64 = 0;
    let mut parsed_ok: u64 = 0;
    while Instant::now() < deadline {
        for _ in 0..256 {
            let base_index = (xorshift(&mut seed) as usize) % corpus.len();
            let mut data = corpus[base_index].clone();
            mutate(&mut data, &mut seed);
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                if let Ok(model) = hlam_core::parse_model_bytes(data) {
                    let _ = hlam_core::convert_to_editable(&model);
                    true
                } else {
                    false
                }
            }));
            match outcome {
                Ok(ok) => {
                    if ok {
                        parsed_ok += 1;
                    }
                }
                Err(_) => {
                    return Err(format!(
                        "panic in fuzz target '{target}' at iteration {iterations} (seed {seed})"
                    ));
                }
            }
            iterations += 1;
        }
    }
    println!(
        "fuzz {target}: {iterations} mutations in {:.2}s ({parsed_ok} parsed), no panics",
        start.elapsed().as_secs_f64()
    );
    Ok(())
}
