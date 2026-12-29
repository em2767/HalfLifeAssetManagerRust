//! Embeds the Windows icon, manifest and version resource into `hlam.exe`.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    embed_resources();
}

#[cfg(windows)]
fn embed_resources() {
    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by Cargo"),
    );
    let root = manifest_dir.join("..").join("..");
    let icon = root.join("distribution").join("hlam-icon.ico");
    let manifest = root.join("distribution").join("hlam.exe.manifest");
    let version = env!("CARGO_PKG_VERSION");
    if let Err(err) = rune_update::win_install::resources::embed(
        &rune_update::win_install::resources::Resources::new(&icon, &manifest, "hlam.exe", version)
            .names(
                "Half-Life Asset Manager",
                "Half-Life Asset Manager",
                "eme22",
            ),
    ) {
        panic!("failed to embed Windows resources: {err}");
    }
}
