# Half-Life Asset Manager 1.0.0 (Rust + Rune rewrite) - Release Notes

Half-Life Asset Manager (HLAM) is a viewer and editor for Half-Life 1 StudioModel (`.mdl`)
files. This is the 1.0.0 release of the Rust + Rune rewrite, offering functional parity with
the legacy C++/Qt 3.0.0 application for the core viewer and editing feature set.

## Downloads

- **Windows x86_64**
  - `hlam-windows-x86_64-setup.exe` - per-user self-extracting installer
  - `hlam-windows-x86_64.zip` - portable archive
- **Linux x86_64**
  - `hlam_1.0.0_amd64.deb` - Debian package with desktop entry and icon
  - `hlam-linux-x86_64.tar.gz` - portable archive
  - `hlam-linux-x86_64.AppImage` - single-file bundle

Both Windows artifacts and the Linux archives ship `hlam` (GUI) and `hlam-cli` (console CLI/MCP)
side by side. Verify downloads against the combined `SHA256SUMS.txt` and the platform-specific
`hlam-windows.bundle.json` / `hlam-linux.bundle.json` receipts attached to the release.

## Highlights

- Native Rust core for MDL/DOL/Xash/Sven/Counter-Strike Nexon StudioModel parsing, editing,
  saving and QC data generation, verified against frozen golden reference outputs (dump,
  roundtrip, bones and QC fixtures).
- Rune UI (`hlam-ui`) with native window title/menu bar, native Open/Save dialogs (Win32
  `IFileDialog` / Linux XDG portal), dockable panels (splits/tabs, hide/restore/reset, drag and
  drop), timeline, controls bar under the viewport, integrated viewport using `rune-gpu` with
  legacy-parity rendering (12/12 visual references pass) and continuous display-rate sequence
  playback. The viewport samples the renderer's GPU texture directly (no per-frame
  readback/re-upload), reaching ~165 FPS in the release build on the reference machine.
- Legacy-style shell layout: compact single-row dock tabs, resizable/collapsible bottom dock
  (190 pt default, remembered in settings), FPS and Drawn Polygons readouts, Scene/Texture
  view tabs, Pose Sequences/Skeleton selector, and F11 fullscreen that hides all edit chrome.
- Compact select-based panels for sequences, events, body-part models, skins, bones, bone
  controllers, pose parameters, attachments and hitboxes, with multi-column field layouts so
  most panels fit without scrolling.
- Image import/export in PNG, BMP, JPEG and WebP for textures, Export UV Mesh and Take
  Screenshot (F10, with transparent screenshots); WebP export is lossless.
- Complete editing surface: Scene, Model Display, Sequences, Body Parts, Textures, Model Data,
  Bones, Cameras, Lighting, Transformation, Attachments, Hitboxes, Bone Controllers, Pose
  Parameters, Ground, Background and Model panels. Undo/redo is byte-exact and covered by
  adversarial tests.
- Options dialog (7 pages), Show QC Data, Export UV Mesh, About, external program prompts,
  File Browser, Messages, `HLAM-Log.txt` logging.
- RON settings persistence with one-time import of the legacy `Half-Life Asset Manager.ini`
  and `--portable` mode.
- Game configuration manager and auto-detection wizard (Steam/VDF/registry/`liblist.gam`),
  Crowbar/Edit QC/Source 1/Nexon/Quake 1 forwarding, single-instance file forwarding and
  command-line model opening.
- Cross-platform packaging through `rune bundle`: Windows setup/portable zip and Linux
  `.deb`/tar.gz/AppImage.
- Headless CLI and MCP server (`hlam-cli mcp`), including read-only roots, undoable editing,
  offscreen rendering (`render_view` / batch `render_views`) and texture/UV/QC export.

## Known limitations

- Live timeline audio playback is not yet triggered by the UI poll (the audio engine, WAV/MP3
  decoding and cpal/dummy backends are implemented and tested).
- Procedural bone IK/jiggle solvers cover only the rules present in current fixtures (empty IK,
  zero jiggle); base transforms and skinning weights match the reference outputs.
- Docks are docked splits/tabs; native floating windows are not provided in v1.
- Linux desktop testing was performed in WSL Ubuntu (lavapipe).
- Release binaries are unsigned; Windows SmartScreen may warn on first launch.

## Requirements

- Windows x86_64 with Direct3D 12 (WARP fallback) or Linux x86_64 with Vulkan (lavapipe
  fallback).
- Linux runtime: standard desktop libraries (`libvulkan1`, `libxkbcommon0`,
  `libwayland-client0`, `libX11-6`).
- License: see `LICENSE.md` and `THIRD_PARTY_NOTICES.md` in the repository.
