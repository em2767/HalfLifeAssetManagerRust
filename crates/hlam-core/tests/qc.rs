//! QC data golden test (T2.10).

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .to_path_buf()
}

#[test]
fn qc_data_matches_all_goldens() {
    let root = root();
    let models = root.join("fixtures").join("models");
    let mut checked = 0usize;
    let mut entries: Vec<_> = std::fs::read_dir(&models)
        .expect("fixtures/models readable")
        .map(|entry| entry.expect("directory entry"))
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let mdl = path.join(format!("{name}.mdl"));
        let dol = path.join(format!("{name}.dol"));
        let model_path = if mdl.is_file() {
            mdl
        } else if dol.is_file() {
            dol
        } else {
            continue;
        };
        let golden_path = root
            .join("fixtures")
            .join("goldens")
            .join("qc")
            .join(format!("{name}.txt"));
        let golden = std::fs::read_to_string(&golden_path).expect("qc golden exists");
        let model = hlam_core::load_from_path(&model_path).expect("fixture loads");
        let editable = hlam_core::convert_to_editable(&model).expect("editable");
        let actual = hlam_core::qc::generate_qc_data(&editable);
        assert_eq!(
            actual.replace("\r\n", "\n"),
            golden.replace("\r\n", "\n"),
            "qc mismatch for fixture {name}"
        );
        checked += 1;
    }
    assert_eq!(checked, 7, "all fixtures checked");
}
