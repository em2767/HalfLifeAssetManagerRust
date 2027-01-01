# Half-Life Asset Manager 1.0.3 (Rust + Rune rewrite) - Release Notes

Half-Life Asset Manager (HLAM) is a viewer and editor for Half-Life 1 StudioModel (`.mdl`)
files. This 1.0.3 patch release builds on 1.0.2 and fixes an audio backend initialization
crash when playing sequence events without a resolvable sound file.

## Downloads

- **Windows x86_64**
  - `hlam-windows-x86_64-setup.exe` - per-user self-extracting installer
  - `hlam-windows-x86_64.zip` - portable archive
- **Linux x86_64**
  - `hlam_1.0.3_amd64.deb` - Debian package with desktop entry and icon
  - `hlam-linux-x86_64.tar.gz` - portable archive
  - `hlam-linux-x86_64.AppImage` - single-file bundle

Both Windows artifacts and the Linux archives ship `hlam` (GUI) and `hlam-cli` (console CLI/MCP)
side by side. Verify downloads against the combined `SHA256SUMS.txt` and the platform-specific
`hlam-windows.bundle.json` / `hlam-linux.bundle.json` receipts attached to the release.

## Highlights

- **Audio backend fix**: the audio output device is now opened lazily only when a triggered
  sequence event actually resolves to a configured sound file. Models whose events have no
  sound (common in headless/CI sessions and on machines without an audio endpoint) no longer
  initialize WASAPI/cpal and no longer risk an access violation. Injected/custom audio engines
  still receive every triggered event.
- **Timeline playback controls**:
  - Play/pause and single-frame previous/next buttons.
  - Skip-back/skip-forward buttons that move 6 frames at a time instead of jumping to the
    sequence ends, using standard monochrome glyphs.
  - Runtime loop toggle, enabled by default and independent from the sequence's saved
    `STUDIO_LOOPING` flag.
  - Playback speed slider and numeric field from 0x to 10x, applied to both animation and
    event audio pitch; 0x holds the current frame.
  - Fixed-step animation driven by the configurable tick rate in *Options > General*
    (1-1000 Hz), which also applies to audio event timing.
  - Removed the timeline zoom and tick-rate duplicate buttons; zoom remains wheel-driven in
    the viewport.
- **Refresh (F5)**: *Tools > Refresh* now reloads the active model from disk, keeping the tab,
  camera and display settings while resetting the undo history. If the asset has unsaved edits
  it prompts to Save, Discard or Cancel first.
- **Bones panel**:
  - Fields are pre-filled from the selected bone: name, flags, parent and all six bone axes.
  - Flags show the raw hex value plus decoded `Normals`, `Vertices`, `BBox` and `Chrome` bits.
  - Parent names are resolved in the selection summary, and a parent dropdown chooses any bone
    by name (with self-parent and cycle validation).
  - Per-axis sliders for Position, Rotation and Rotation Scale (plus Position Scale in the
    advanced toggle), two sliders per row, with exact numeric fields, live viewport preview and
    a single undo entry per drag.
  - A per-slider Reset button restores that axis to the value in the loaded/saved file
    (disabled when already at the original value); controller-linked axes show a `cN` badge.
- **UI cleanup**:
  - Removed the bottom status bar; user-facing feedback is logged to the Messages panel and
    `HLAM-Log.txt`.
  - Selection and diagnostics messages were removed from the status channel.

## Known limitations

- Sequence sound events play during timeline playback when the event options name a sound file
  under the configured game's `sound/` directory; events are silent when no game configuration
  matches or the sound file is missing. The cpal backend requires an F32 output format.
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
