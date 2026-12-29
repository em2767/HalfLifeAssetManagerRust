//! Property tests: roundtrip idempotence and no-panic parsing on arbitrary/mutated bytes (T2.11).

use std::path::{Path, PathBuf};

use proptest::prelude::*;

fn fixtures() -> Vec<(&'static str, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("models");
    [
        "basic",
        "multi",
        "exttex",
        "seqgroups",
        "sven",
        "dol",
        "xash",
    ]
    .into_iter()
    .map(|name| {
        let dir = root.join(name);
        let mdl = dir.join(format!("{name}.mdl"));
        let path = if mdl.is_file() {
            mdl
        } else {
            dir.join(format!("{name}.dol"))
        };
        (name, path)
    })
    .collect()
}

proptest! {
    #[test]
    fn save_is_idempotent_for_every_fixture(index in 0usize..7) {
        let fixtures = fixtures();
        let (_, path) = &fixtures[index];
        let model = hlam_core::load_from_path(path).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let editable = hlam_core::convert_to_editable(&model).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let out = Path::new("roundtrip-proptest.mdl");
        let first = hlam_core::convert_from_editable(out, &editable).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let reparsed = hlam_core::parse_model_bytes(first.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let editable2 = hlam_core::convert_to_editable(&reparsed).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let second = hlam_core::convert_from_editable(out, &editable2).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(first, second);
    }

    #[test]
    fn arbitrary_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..1024)) {
        if let Ok(model) = hlam_core::parse_model_bytes(bytes) {
            let _ = hlam_core::convert_to_editable(&model);
        }
    }

    #[test]
    fn mutated_fixtures_never_panic(
        index in 0usize..7,
        edits in prop::collection::vec((any::<usize>(), any::<u8>()), 0..24),
    ) {
        let fixtures = fixtures();
        let mut bytes = std::fs::read(&fixtures[index].1).expect("fixture readable");
        if !bytes.is_empty() {
            for (position, value) in edits {
                let at = position % bytes.len();
                bytes[at] = value;
            }
        }
        if let Ok(model) = hlam_core::parse_model_bytes(bytes) {
            let _ = hlam_core::convert_to_editable(&model);
        }
    }
}
