//! HLAM - Half-Life Asset Manager, Rust + Rune rewrite.
//!
//! Thin entry point: the Rune application lives in `hlam-ui`.

#![forbid(unsafe_code)]
// Release builds are GUI-subsystem apps (no console window); debug builds keep the console for
// development logs and headless tooling.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Handles the `RNWINSETUP_V1` self-extracting installer (`setup.exe` overlay),
/// `--install-windows` and `--uninstall` before the UI starts.
#[cfg(windows)]
fn handle_windows_installer() {
    rune_update::win_install::run_if_asked_with_product(
        || {
            Some(
                rune_update::win_install::ProductSpec::new(
                    "Half-Life Asset Manager",
                    "com.eme22.hlam",
                    "hlam.exe",
                    env!("CARGO_PKG_VERSION"),
                )
                .with_folder("Half-Life Asset Manager")
                .with_shortcut_basename("Half-Life Asset Manager")
                .with_publisher("eme22")
                .with_file_types(vec![
                    rune_update::win_install::WinFileAssoc::new("mdl", "com.eme22.hlam.mdl")
                        .with_description("Half-Life StudioModel file")
                        .with_role("Editor"),
                    rune_update::win_install::WinFileAssoc::new("dol", "com.eme22.hlam.dol")
                        .with_description("Half-Life StudioModel file")
                        .with_role("Editor"),
                ]),
            )
        },
        || None,
    );
}

fn main() {
    #[cfg(windows)]
    handle_windows_installer();
    hlam_ui::run();
}
