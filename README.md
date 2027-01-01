# Half-Life Asset Manager

**A native viewer and editor for Half-Life 1 StudioModel assets, rebuilt in Rust with a Rune UI.**

Half-Life Asset Manager (HLAM) loads, inspects, renders and edits Half-Life StudioModel (`.mdl`)
files. This 1.0.3 release is a complete Rust + Rune rewrite of the original C++/Qt application,
with the same focus on faithful format handling, live model editing and a full desktop workflow.

![Half-Life Asset Manager main window](docs/screenshots/main-window.png)

## Highlights

- **StudioModel support** - Loads Half-Life 1 `.mdl` v10 models, plus Xash, Sven Co-op and
  Counter-Strike Nexon variants. Quake 1 `.dol` models are recognised and opened with a
  configured external viewer. Models can be inspected, validated, edited and saved while
  preserving unmodified data.
- **Real-time viewport** - Hardware-accelerated rendering through Rune's GPU layer (Direct3D 12
  on Windows, Vulkan on Linux) with textured, flat, smooth and wireframe display modes.
  Arc Ball, Free Look (with WASD flight) and First Person cameras, smooth eased motion, sequence
  playback with a timeline (transport controls, loop toggle and speed control) and a configurable
  tick rate in Options, plus optional ground, axes, bones, hitboxes, attachments, bounding boxes,
  clipping boxes, normals, crosshair and shadow overlays.
- **Complete editor** - Dockable panels for Scene, Model Display, Lighting, Sequences, Body Parts,
  Textures, Model Data, Bones, Bone Controllers, Pose Parameters, Attachments, Hitboxes,
  Transformation, Ground, Background, Cameras and Model. Validated fields, byte-exact undo/redo,
  texture import/export (PNG, BMP, JPEG, WebP), UV mesh export and screenshot capture (F10,
  including transparent screenshots).
- **Desktop workflow** - Native menus and keyboard shortcuts, native file dialogs on Windows and
  Linux, tabbed assets, recent files, split/tabbed docks with hide, restore and reset, single
  instance file forwarding, RON settings with one-time import of the legacy
  `Half-Life Asset Manager.ini`, `--portable` mode, and `HLAM-Log.txt` logging.
- **Game configurations and external tools** - Named game configurations with an auto-detect
  wizard (`liblist.gam`, Steam/VDF, registry) and configured external programs for Crowbar,
  Edit QC, Source 1, Counter-Strike Nexon and Quake 1 viewers.
- **Headless CLI and MCP server** - `hlam-cli` provides direct commands (`info`, `validate`, `qc`,
  `render`, batch rendering) and a Model Context Protocol server over stdio. The same tools can
  inspect, edit, render and validate models without opening a window, or bridge to a live GUI
  session.

## Screenshots

| Model overlays | Textures |
| --- | --- |
| ![Bones, hitboxes and ground overlays](docs/screenshots/overlays.png) | ![Texture panel](docs/screenshots/textures.png) |
| **Sequences and timeline** | **QC Data** |
| ![Sequences panel and timeline](docs/screenshots/sequences.png) | ![QC Data dialog](docs/screenshots/qc-data.png) |

![Options dialog](docs/screenshots/options.png)

*Options dialog with General, Style, Colors, External Programs, File System, Game Configurations
and StudioModel pages.*

Screenshots show classic Half-Life models rendered from a local game installation. No game
assets are redistributed in this repository.

## Downloads and installation

Prebuilt packages are attached to [GitHub Releases](../../releases):

- **Windows x86_64**
  - `hlam-windows-x86_64-setup.exe` - self-extracting per-user installer
    (`%LOCALAPPDATA%\Programs\Half-Life Asset Manager`, Start menu shortcut, uninstaller and
    `half-life-asset-manager` URL scheme).
  - `hlam-windows-x86_64.zip` - portable archive; extract and run `hlam.exe`.
- **Linux x86_64**
  - `hlam_1.0.3_amd64.deb` - Debian package with desktop entry and icon.
  - `hlam-linux-x86_64.tar.gz` - portable archive.
  - `hlam-linux-x86_64.AppImage` - single-file bundle.

Every package ships `hlam` (desktop GUI) and `hlam-cli` (console CLI/MCP server) side by side.
Release binaries are currently unsigned, so Windows SmartScreen may show a first-run warning.
Checksums and bundle receipts (`SHA256SUMS.txt`, `hlam.bundle.json`) are published with each
release.

See the [User Guide](docs/USER_GUIDE.md) for installation details, configuration paths and known
limitations, and [Release Notes](docs/RELEASE_NOTES.md) for the 1.0.3 summary.

## Quick start

```sh
hlam                              # open the empty workspace
hlam path/to/model.mdl            # open a model directly
hlam --portable                   # keep settings and logs beside the executable
```

Use **File > Open** to load a `.mdl` or `.dol` model. The viewport sits above the controls bar and
timeline; model panels are docked below. Drag the viewport to orbit, use the mouse wheel to zoom,
or switch between Arc Ball, Free Look and First Person cameras in the **Cameras** panel. Press
**F11** for a fullscreen viewport without editing chrome, and **F10** to take a screenshot.

Model edits are applied in memory and can be undone or redone until you save with **File > Save**
or **File > Save As**. Use **Asset > Show QC Data** to generate QC output for the loaded model
and **Asset > Export UV Mesh** to export its UV layout.

## Headless CLI and MCP

`hlam-cli` is a fully headless executable that does not link Rune or open a window:

```sh
hlam-cli info model.mdl --json           # model summary or structured overview
hlam-cli validate model.mdl              # structural checks + in-memory roundtrip
hlam-cli qc model.mdl -o model.qc        # generate QC data
hlam-cli render model.mdl -o preview.png --width 1280 --height 720
hlam-cli render --batch jobs.json        # many renders in one process
```

Run the MCP server over stdio with explicit filesystem roots:

```sh
hlam-cli mcp \
  --automation-read-root ./models \
  --automation-write-root ./out
```

MCP tools cover model reading and overview, undoable validated edits, saving, texture and UV
export, offscreen rendering (`render_view` and compact batch `render_views`) and, when bridged to
a live GUI (`hlam --control <port>`), UI inspection and screenshots. Configuration examples for
Claude Code, Codex and OpenCode, the complete tool reference and security limits are in
[docs/MCP.md](docs/MCP.md).

## Building from source

Requirements:

- Rust 1.99.1 (pinned by `rust-toolchain.toml`) with `clippy` and `rustfmt`.
- A C/C++ toolchain for native dependencies (MSVC on Windows, GCC/Clang on Linux).
- Linux build packages: `pkg-config` and `libasound2-dev`. Runtime packages:
  `libvulkan1`, `libxkbcommon0`, `libwayland-client0`, `libX11-6` (plus a Vulkan driver or
  `mesa-vulkan-drivers` for software fallback).
- Git access to fetch the pinned Rune revision recorded in `Cargo.toml`.

Build and test:

```sh
cargo build --release -p hlam -p hlam-cli
cargo xtask verify                       # fmt + clippy + workspace tests
cargo xtask ui-headless --flow all       # headless Rune UI flow tests
cargo xtask goldens --check all          # dump/qc/bones/roundtrip golden checks
cargo xtask diff-visual --set all        # visual reference comparisons
```

The regression fixtures under `fixtures/` are small original test files created for this project.
They are not extracted from the original application or from commercial games.

## Packaging

Packaging uses the pinned Rune CLI (`rune bundle`) and produces the Windows installer, portable
zip, Linux `.deb`, tar.gz and optional AppImage. See
[distribution/README.md](distribution/README.md) for the scripts and artifact layout; the
[Release workflow](.github/workflows/release.yml) builds and attaches them to GitHub Releases.

```sh
./distribution/build-windows.ps1
./distribution/build-linux.sh
```

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/hlam-core` | MDL/DOL parsing, editable model, dump, QC generation, bone evaluation. |
| `crates/hlam-fs` | Search paths, `liblist.gam`, VDF, registry and game configuration discovery. |
| `crates/hlam-render` | Scene state, cameras, renderer preparation and CPU reference rasterizer. |
| `crates/hlam-assets` | Undo/redo editing commands, validators, texture helpers and audio. |
| `crates/hlam-app` | UI-agnostic application state, commands, settings and runtime helpers. |
| `crates/hlam-dock` | Dock layout model (splits, tabs, visibility, serialization). |
| `crates/hlam-mcp` | MCP tool core, headless session, path confinement and loopback bridge. |
| `crates/hlam-ui` | Rune desktop UI, panels, dialogs and GPU viewport integration. |
| `crates/hlam` | GUI binary (`hlam`). |
| `crates/hlam-cli` | Console binary (`hlam-cli`): direct commands and MCP server. |
| `xtask` | Workspace task runner (`verify`, `goldens`, `diff-visual`, `ui-headless`, `bench`, `fuzz`). |
| `fixtures` | Original test models, golden outputs and visual reference baselines. |
| `docs` | User guide, MCP/CLI reference, release notes and screenshots. |
| `distribution` | Packaging scripts, application icons and Windows manifest. |
| `licenses` | Third-party license texts. |
| `.github/workflows` | CI and release workflows. |

## Documentation

- [User Guide](docs/USER_GUIDE.md) - installation, interface, editing, configuration and limits.
- [MCP and CLI Reference](docs/MCP.md) - direct commands, MCP setup, tools, resources and
  security model.
- [Release Notes](docs/RELEASE_NOTES.md) - what is included in version 1.0.3.
- [Distribution Guide](distribution/README.md) - packaging scripts and artifacts.

## License and credits

This project is a derivative work of
[Half-Life Asset Manager](https://github.com/SamVanheer/HalfLifeAssetManager) by Sam Vanheer.
See [LICENSE.md](LICENSE.md) for the project license and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for original project credits and third-party
components. The license permits use, modification and distribution under its conditions and does
not permit sublicensing or selling copies of the software. Rust crates, Rune and other
dependencies keep their own licenses.

The original application builds on the Half-Life 1 SDK by Valve and on work from its contributors.
Rune is Copyright (c) 2026 Anomaly and is used under the MIT License. This project does not
include or redistribute any Half-Life game assets.
