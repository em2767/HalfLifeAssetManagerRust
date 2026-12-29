//! `hlam-qc <model.mdl> <out.qc>`: generate QC-like text from the editable model.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let model = args.next().ok_or("usage: hlam-qc <model.mdl> <out.qc>")?;
    let out = args.next().ok_or("usage: hlam-qc <model.mdl> <out.qc>")?;
    let model_path = std::path::PathBuf::from(model);
    let studio = hlam_core::load_from_path(&model_path).map_err(|err| err.to_string())?;
    let editable = hlam_core::convert_to_editable(&studio).map_err(|err| err.to_string())?;
    hlam_core::qc::write_qc_data_file(&editable, std::path::Path::new(&out))
        .map_err(|err| err.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("hlam-qc: {err}");
            ExitCode::FAILURE
        }
    }
}
