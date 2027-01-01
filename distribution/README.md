# Distribution and packaging

Packaging uses the pinned Rune CLI (`rune bundle`). The `rune` executable can be installed
from the same Rune revision pinned in `Cargo.toml`:

    cargo install rune-cli --git https://github.com/anomalyco/rune \
      --rev fe9b5cfd5409a32d66958d3ecad4645197ae2c75 --root target/rune-cli --locked

Then point `RUNE_BIN` at `target/rune-cli/bin/rune.exe` (Windows) or
`target/rune-cli/bin/rune` (Linux). Metadata (name, id, version, icon, category, copyright)
lives in `rune.toml`.

The GitHub Release workflow refuses a `v*` tag if a GitHub Release already exists for it,
or if the tag version does not exactly match `Cargo.toml` and `rune.toml`. To publish again,
bump the version in all three places and push a new tag.

## Windows (`distribution/build-windows.ps1`)

    $env:RUNE_BIN = "<repo>/target/rune-cli/bin/rune.exe"
    ./distribution/build-windows.ps1

Outputs in `dist/windows/`:

- `hlam-windows-x86_64/` - portable directory (`hlam.exe`, `hlam-cli.exe`, `Assets/hlam-icon.png`)
- `hlam-windows-x86_64.zip` - portable zip archive (includes both executables)
- `hlam-windows-x86_64-setup.exe` - self-extracting per-user installer
  (`RNWINSETUP_V1` overlay handled by `rune-update::win_install`; installs both executables)
- `hlam.bundle.json` - `rune bundle` receipt with SHA-256/BLAKE3 hashes
- `SHA256SUMS.txt` - checksums for the artifacts above

`hlam-cli.exe` is packaged beside `hlam.exe` via `rune bundle --resource`; the GUI keeps its
GUI subsystem and the CLI is a console binary.

`hlam.exe` embeds the application icon, manifest and version info through `build.rs`
(`distribution/hlam-icon.ico`, `distribution/hlam.exe.manifest`).

## Linux (`distribution/build-linux.sh`)

    ./distribution/build-linux.sh
    # optional AppImage:
    APPIMAGETOOL=/path/to/appimagetool FORMATS=deb,appimage ./distribution/build-linux.sh

Outputs in `dist/linux/`:

- `hlam_1.0.3_amd64.deb` - Debian package (FHS layout, `.desktop`, icon, `/usr/bin/hlam` and `/usr/bin/hlam-cli`)
- `hlam-linux-x86_64.tar.gz` - portable archive (includes `hlam-cli`)
- `hlam-linux-x86_64.AppImage` - optional AppImage (needs `appimagetool`; includes `hlam-cli`)
- `hlam.bundle.json` - bundle receipt (SHA-256/byte size for the repacked artifacts)
- `SHA256SUMS.txt` - checksums

The Debian package name is derived from the workspace version in `Cargo.toml` (`-` becomes `~`).
The script runs `rune bundle --format linux-dir` to assemble the FHS tree, injects the
executable `hlam-cli` into `usr/bin/`, stages a normalized copy with proper Unix permissions,
then builds the tar.gz, `.deb` (`dpkg-deb`) and optional AppImage from that tree. Building on
Ubuntu/WSL needs `dpkg-deb`, `tar` and `libasound2-dev` (cpal links ALSA). AppImage needs
`APPIMAGETOOL` (and optionally `APPIMAGE_RUNTIME_FILE` / `APPIMAGETOOL_ARGS`).

## Notes

- Release binaries are unsigned. Code signing can be added by setting `--sign` plus the
  signing credentials described in `rune bundle --help`; the packaging scripts intentionally
  do not embed credentials.
- If the Linux target directory is separate, point `CARGO_TARGET_DIR` at it.
- `dist/` is ignored by git; artifacts are built by `.github/workflows/release.yml` and
  attached to GitHub Releases.
