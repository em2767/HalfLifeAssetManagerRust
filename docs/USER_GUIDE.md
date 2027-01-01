# Half-Life Asset Manager (Rust + Rune) - User Guide

Half-Life Asset Manager (HLAM) loads, views, inspects and edits Half-Life 1 StudioModel
assets (`.mdl`). This rewrite keeps the legacy Qt application's behaviour and file-format
handling while using Rust for the core and Rune (`rune-gpu`) for the user interface and
viewport renderer.

Supported formats: Half-Life 1 StudioModel (`.mdl`), Xash models, Sven Co-op models, and
Counter-Strike Nexon models; Quake 1 alias models (`.dol`) are recognised and routed to the
configured external viewer. Source 1 models are recognised only for redirecting to external
programs.

## Installing

### Windows

The release artifacts are produced by `distribution/build-windows.ps1` into `dist/windows/`:

- `hlam-windows-x86_64-setup.exe` - self-extracting per-user installer (`RNWINSETUP_V1`).
  Double-click to install under `%LOCALAPPDATA%\Programs\Half-Life Asset Manager`; it creates
  a Start menu shortcut (pass `--desktop-shortcut` for a Desktop shortcut too), registers the
  uninstaller and the `half-life-asset-manager` URL scheme. Run the installed `hlam.exe` with
  `--uninstall` (or use *Apps & features*) to remove it.
- `hlam-windows-x86_64.zip` - portable archive; extract anywhere and run `hlam.exe`.

The installer/archive are self-contained (no Visual C++ redistributable needed). Direct3D 12
is used, with the Windows Advanced Rasterization Platform (WARP) as fallback.

### Linux

The release artifacts are produced by `distribution/build-linux.sh` into `dist/linux/`:

- `hlam_1.0.2_amd64.deb` - Debian package (FHS layout, desktop entry and icon).
- `hlam-linux-x86_64.tar.gz` - portable archive.
- `hlam-linux-x86_64.AppImage` - optional single-file bundle (requires `appimagetool` at
  packaging time).

Install the `.deb` with your package manager (`sudo apt install ./hlam_1.0.2_amd64.deb`).
The binary uses Vulkan (lavapipe/llvmpipe is used when no hardware Vulkan driver is present).
Runtime libraries loaded dynamically are the standard desktop set (`libvulkan1`,
`libxkbcommon0`, `libwayland-client0`, `libX11-6`).

## Running

    hlam [--portable] [MODEL_FILE]

- `MODEL_FILE` opens the asset at startup (`.mdl` or `.dol`; `.qc` is also accepted).
- `--portable` stores settings and logs next to the executable instead of the user
  configuration directory.
- A second launch forwards the file to the already running instance (single-instance).
- `--snap OUT.png [--size WxH] [--at SECONDS]` renders an offscreen snapshot in development
  builds with Rune tooling enabled (used by automation and CI; release binaries omit the
  headless tooling and open the normal window).

File selection in *Open*, *Save As*, folder pickers and external program pickers uses the
native platform dialog: Win32 `IFileDialog` on Windows and the XDG desktop portal
`FileChooser` on Linux (in headless/scripted runs the dialog is driven by script events). The
*File Browser* panel remains available as an in-app alternative when no desktop portal is
running.

## Configuration and logs

Settings and window layout are stored as RON in:

- Windows: `%APPDATA%\Half-Life Asset Manager\Half-Life Asset Manager.ron`
- Linux: `$XDG_CONFIG_HOME/Half-Life Asset Manager/Half-Life Asset Manager.ron`
  (or `~/.config/Half-Life Asset Manager/...`)
- Portable mode: beside `hlam.exe` (`Half-Life Asset Manager.ron`)

On first launch the legacy `Half-Life Asset Manager.ini` in the same folder (if present) is
imported once. Logs are written to `HLAM-Log.txt` in the same directory and are truncated at
startup. *Options > General > Open Configuration Directory* opens the folder; the *Messages*
panel shows recent messages and can clear them.

## User interface

- **Menus**: File (Open, Open Recent, Save, Save As, Close, Close All, Quit), Edit (Undo,
  Redo, Reset Display Flags), View (Panels, Show Panels, Reset Layout, Controls Bar, Timeline,
  Edit Controls, Fullscreen, Take Screenshot..., Transparent Screenshots), Asset
  (Previous/Next Camera, Center View, Save/Restore View, Flip Normals, Show QC Data, Export UV
  Mesh), Tools (Options, Refresh, Launch Crowbar, Edit QC File), Help (Open Manual, About).
- **Docks**: Cameras, Scene, Model Display, Lighting, Sequences, Body Parts, Textures, Model
  Data, Bones, Bone Controllers, Pose Parameters, Attachments, Hitboxes, Transformation,
  Ground, Background and Model. Like the legacy application, all StudioModel panels are
  tabified in one bottom dock area (Model Display active by default) while File Browser and
  Messages stay hidden until opened from *View > Panels*. Drag the splitter above the dock to
  resize it (the viewport keeps a minimum height), click or double-click the splitter (or use
  *View > Show Panels*) to collapse/expand the dock to a slim bar, and hide every panel to
  remove the dock area entirely. The dock height is remembered in the settings; panels can
  still be docked into splits/tabs, hidden, restored and reset (`View > Reset Layout`). The tab
  strip is compact and single-row like the legacy tab bar; the active panel has a small close
  button and every panel can be toggled from *View > Panels*. Repeated items (sequences,
  events, body-part models, skins, bones, bone controllers, pose parameters, attachments and
  hitboxes) are chosen from compact dropdown selects, and fields are arranged in multiple
  columns so most panels fit without scrolling.
- **Viewport**: orbit/pan/zoom with the mouse, camera selection from the Cameras panel
  (Arc Ball orbits; Free Look rotates/moves its eye and also flies with **W/A/S/D**,
  **Q/E** down/up and **Shift** to boost speed while one of those keys is held; First Person is
  fixed at the model eye with
  FOV 74; `v_*` view models open in First Person when *Autodetect view models* is enabled; each
  mode keeps its own camera), mouse sensitivity / invert settings honored, smooth eased camera
  motion, zero-bounding-box models auto-framed from their actual posed vertex bounds,
  textures/wireframe/flat/smooth display
  modes, overlays, ground, entity origin/angles/scale/transparency and background, fullscreen.
  The controls bar sits directly below the 3D view and the dock/panel tabs sit full-width along
  the bottom as in the legacy application; animation playback advances in fixed ticks at the
  *Options > General > Tick rate* frequency (default 60 Hz). The controls
  bar shows FPS and Drawn Polygons, Scene/Texture view tabs (Texture shows the selected texture
  fitted in the viewport), the Pose selector (Sequences/Skeleton, where Skeleton shows the rest
  pose), and the playback/sequence/camera/render-mode/bodygroup/skin controls. F11 fullscreen
  hides the asset tabs, controls bar, timeline and dock so only the viewport remains.
- **Timeline**: sequence selection, scrub, play/pause, previous/next frame stepping and
  skip-back/skip-forward buttons that move 6 frames at a time,
  runtime loop toggle (On by default; the Sequence panel edits the sequence's saved Looping flag),
  playback speed slider and numeric field (0x-10x), pause-on-click preference and event markers.
  The simulation tick rate is configured in *Options > General*.
- **File Browser and Messages**: both are part of the legacy HLAM interface (*View > Panels*
  toggles them). The File Browser browses game/model directories and can be hidden with its
  close button or the View menu; Messages shows the log output mirrored to `HLAM-Log.txt`.
- **In-place editing**: numeric spin boxes, text fields, add/remove of attachments and
  hitboxes, bone controllers, pose parameters and lighting/transform values. Every edit is
  undoable/redoable; Save/Save As writes the model back preserving unmodified data. Closing a
  modified asset prompts to save.
- **Bones**: the panel pre-fills the selected bone's name, flags (with decoded bits) and parent
  name (also chooseable from a dropdown); Position, Rotation and Rotation Scale each have a
  per-axis slider with live preview, numeric field and a per-slider **Reset** that restores the
  value loaded from/saved to the file. Position Scale is available from the advanced toggle.
- **Colors and background image**: color swatches in the Background, Ground and Lighting
  panels and in *Options > Colors* open an interactive color picker (saturation/value area,
  hue bar, optional alpha bar, hex/RGB inputs, original/new preview, Reset/Cancel/OK); the text
  fields remain available. The Background panel can load a background image (PNG/BMP/JPEG/WebP)
  with Browse/Clear, *Show Background*, and *Stretch* or *Keep Aspect* fit; the image is
  per-asset (not saved into the MDL), and transparent backgrounds skip the image.
- **Dialogs**: Options (General, Style, Colors, External Programs, File System, Game
  Configurations, StudioModel), Game Configuration auto-detect wizard, Show QC Data, Export
  UV Mesh (preview and image export), About, external-program prompts.
- **Images**: texture import/export, Export UV Mesh and Take Screenshot (F10) support PNG, BMP,
  JPEG and WebP. WebP export is lossless; JPEG has no alpha channel. Import accepts any of the
  four formats and converts the image to an indexed StudioModel texture.
- **File Browser / Messages**: navigate directories, open models, inspect recent log output.

## StudioModel editing notes

- Numeric values are validated against the format's ranges; duplicate or empty names are
  rejected with an inline error and a warning in the Messages panel/log.
- `Tools > Refresh` (**F5**) reloads the active model from disk, keeping the tab, camera and
  display settings while resetting the undo history. If the asset has unsaved edits it prompts to
  Save, Discard or Cancel first.
- `Edit > Undo` / `Redo` revert and re-apply exact byte-level command payloads.
- `Asset > Show QC Data` generates QC output for the loaded model; `Export UV Mesh` writes the
  UV layout as an image.
- `Tools > Edit QC File` opens the model's `.qc` source in a text dialog when present.
- `Tools > Launch Crowbar` starts the Crowbar decompiler/compiler configured in
  *Options > External Programs* (with a confirmation prompt by default).

## Game configurations and external programs

*Options > Game Configurations* stores named game configurations (game executable, base game
directory, mod directory) used by the file browser and external tool lookup. The auto-detect
wizard scans known Steam/library/VDF locations and `liblist.gam` folders and lets you choose
which configurations to add.

*Options > External Programs* configures executable paths and extra arguments for Crowbar,
the Source 1 model viewer, the Quake 1 model viewer and the Counter-Strike Nexon model
viewer. When a model format is recognised as belonging to one of these external viewers the
application offers to open it there.

## Portable mode

Run `hlam --portable` to keep `Half-Life Asset Manager.ron` and `HLAM-Log.txt` in the same
directory as the executable. This is useful for removable media or isolated test runs; no
registry or user-profile data is written by the application.

## Known limitations

Known gaps:

- Sequence sound events play during timeline playback for events whose id is in the configured
  sound event ids and whose options name a sound file under the game's `sound/` directory. The
  cpal backend requires an F32 output format; without a usable output device audio is silent.
- Procedural IK/jiggle solvers are ported only for the data present in current fixtures
  (empty IK rules, zero jiggle).
- Dock panels are docked splits/tabs; native floating OS windows are not provided in v1.
- Linux builds are verified headless with lavapipe in WSL.

## Building from source

Requirements: Rust 1.99.1 (see `rust-toolchain.toml`). On Ubuntu/Debian install
`libasound2-dev` (audio) plus the runtime libraries above.

    cargo build --release -p hlam -p hlam-cli
    cargo test --workspace
    cargo xtask verify

`cargo xtask ui-headless --flow all` runs the Rune UI flow tests; `cargo xtask goldens
--check all` and `cargo xtask diff-visual --set all` compare against the frozen golden and
visual reference outputs.

See `distribution/README.md` for packaging commands and `docs/RELEASE_NOTES.md` for the
release summary.
