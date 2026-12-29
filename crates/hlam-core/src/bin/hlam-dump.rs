//! `hlam-dump <model.mdl> <out.txt>`: dump model info like the legacy `DumpModelInfo` output.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let model = args
        .next()
        .ok_or("usage: hlam-dump <model.mdl> <out.txt>")?;
    let out = args
        .next()
        .ok_or("usage: hlam-dump <model.mdl> <out.txt>")?;
    let model_path = std::path::PathBuf::from(model);
    let studio = hlam_core::load_from_path(&model_path).map_err(|err| err.to_string())?;
    let editable = hlam_core::convert_to_editable(&studio).map_err(|err| err.to_string())?;
    hlam_core::dump::dump_model_info_to_file(&model_path, &editable, std::path::Path::new(&out))
        .map_err(|err| err.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("hlam-dump: {err}");
            ExitCode::FAILURE
        }
    }
}
