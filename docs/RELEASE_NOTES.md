# Half-Life Asset Manager 1.0.1 (Rust + Rune rewrite) - Release Notes

Half-Life Asset Manager (HLAM) is a viewer and editor for Half-Life 1 StudioModel (`.mdl`)
files. This 1.0.1 patch release builds on the 1.0.0 Rust + Rune rewrite and adds live
sequence event audio playback in the UI.

## Downloads

- **Windows x86_64**
  - `hlam-windows-x86_64-setup.exe` - per-user self-extracting installer
  - `hlam-windows-x86_64.zip` - portable archive
- **Linux x86_64**
  - `hlam_1.0.1_amd64.deb` - Debian package with desktop entry and icon
  - `hlam-linux-x86_64.tar.gz` - portable archive
  - `hlam-linux-x86_64.AppImage` - single-file bundle

Both Windows artifacts and the Linux archives ship `hlam` (GUI) and `hlam-cli` (console CLI/MCP)
side by side. Verify downloads against the combined `SHA256SUMS.txt` and the platform-specific
`hlam-windows.bundle.json` / `hlam-linux.bundle.json` receipts attached to the release.

## Highlights

- Sequence sound events now play during timeline playback in the UI. When a sequence plays,
  the shell resolves event sound files from the configured game's `sound/` search paths,
  decodes WAV/MP3 audio, and triggers events through the audio engine.
- Audio event sound registration is keyed by event id and options string, so different sounds
  that share an event id no longer collide in the sound bank.
- The UI starts with the dummy audio backend and opens the cpal output device lazily on first
  playback, falling back to the dummy backend when no usable audio output device is available
  (for example headless runs). This avoids a Windows WASAPI crash when parallel tests or
  headless runs initialize audio at startup.
- Release metadata and user documentation updated for 1.0.1 and the new audio playback behavior.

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