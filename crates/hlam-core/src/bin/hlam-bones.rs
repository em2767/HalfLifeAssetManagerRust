//! `hlam-bones <model.mdl> <seq> <frame> <out.csv>`: evaluate bone matrices like the legacy tool.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let model = args
        .next()
        .ok_or("usage: hlam-bones <model.mdl> <seq> <frame> <out.csv>")?;
    let seq = args
        .next()
        .ok_or("usage: hlam-bones <model.mdl> <seq> <frame> <out.csv>")?;
    let frame = args
        .next()
        .ok_or("usage: hlam-bones <model.mdl> <seq> <frame> <out.csv>")?;
    let out = args
        .next()
        .ok_or("usage: hlam-bones <model.mdl> <seq> <frame> <out.csv>")?;
    let seq: i32 = seq
        .to_string_lossy()
        .parse()
        .map_err(|_| "sequence must be an integer".to_string())?;
    let frame: f32 = frame
        .to_string_lossy()
        .parse()
        .map_err(|_| "frame must be a number".to_string())?;

    let model_path = std::path::PathBuf::from(model);
    let studio = hlam_core::load_from_path(&model_path).map_err(|err| err.to_string())?;
    let editable = hlam_core::convert_to_editable(&studio).map_err(|err| err.to_string())?;
    let info = hlam_core::bones::BoneTransformInfo::with_sequence(seq, frame);
    let mut transformer = hlam_core::bones::BoneTransformer::new();
    let matrices = transformer.set_up_bones(&editable, &info);

    let mut text = String::new();
    text.push_str("bone,m00,m01,m02,m03,m10,m11,m12,m13,m20,m21,m22,m23,m30,m31,m32,m33\n");
    for (i, matrix) in matrices.iter().enumerate().take(editable.bones.len()) {
        let cols = matrix.to_cols_array();
        let _ = write!(text, "{i}");
        for value in cols {
            let _ = write!(text, ",{value:.6}");
        }
        text.push('\n');
    }
    std::fs::write(std::path::Path::new(&out), text).map_err(|err| err.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("hlam-bones: {err}");
            ExitCode::FAILURE
        }
    }
}
