//! `hlam-roundtrip <in.mdl> <out.mdl>`: load, convert to editable, convert back and save.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let input = args
        .next()
        .ok_or("usage: hlam-roundtrip <in.mdl> <out.mdl>")?;
    let output = args
        .next()
        .ok_or("usage: hlam-roundtrip <in.mdl> <out.mdl>")?;
    let input_path = std::path::PathBuf::from(input);
    let output_path = std::path::PathBuf::from(output);
    let studio = hlam_core::load_from_path(&input_path).map_err(|err| err.to_string())?;
    let editable = hlam_core::convert_to_editable(&studio).map_err(|err| err.to_string())?;
    let bytes =
        hlam_core::convert_from_editable(&output_path, &editable).map_err(|err| err.to_string())?;
    hlam_core::save_studio_model(&output_path, &bytes).map_err(|err| err.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("hlam-roundtrip: {err}");
            ExitCode::FAILURE
        }
    }
}
