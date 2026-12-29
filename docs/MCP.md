# HLAM MCP and headless CLI (`hlam-cli`)

Half-Life Asset Manager ships two executables:

- **`hlam`** (or `hlam.exe`) - the Rune desktop GUI (GUI-subsystem on Windows).
- **`hlam-cli`** (or `hlam-cli.exe`) - a console, fully headless CLI with direct commands and a
  [Model Context Protocol](https://modelcontextprotocol.io) server on stdio. It does not link
  Rune or open a window.

The MCP server is built into `hlam-cli` (there is no separate `hlam-mcp` binary). It can run
headless over files, or bridge to a live GUI started with `hlam --control <port>`.

## Quick start

Windows (installed by the per-user installer next to `hlam.exe`, for example
`%LOCALAPPDATA%\Programs\Half-Life Asset Manager\hlam-cli.exe`):

```json
{
  "mcpServers": {
    "hlam": {
      "command": "C:/Users/you/AppData/Local/Programs/Half-Life Asset Manager/hlam-cli.exe",
      "args": [
        "mcp",
        "--automation-read-root", "C:/Projects/hl-models",
        "--automation-write-root", "C:/Projects/hl-models/out"
      ]
    }
  }
}
```

Linux (`.deb`/`.tar.gz`/AppImage install `hlam-cli` in `/usr/bin/hlam-cli`):

```json
{
  "mcpServers": {
    "hlam": {
      "command": "/usr/bin/hlam-cli",
      "args": [
        "mcp",
        "--automation-read-root", "/home/you/models",
        "--automation-write-root", "/home/you/models/out"
      ]
    }
  }
}
```

Claude Code:

```sh
claude mcp add hlam -- hlam-cli mcp --automation-read-root /work/models --automation-write-root /work/models/out
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.hlam]
command = "hlam-cli"
args = ["mcp", "--automation-read-root", "/work/models", "--automation-write-root", "/work/models/out"]
```

OpenCode (`opencode.json`):

```json
{
  "mcp": {
    "hlam": {
      "type": "local",
      "command": ["hlam-cli", "mcp", "--automation-read-root", "/work/models", "--automation-write-root", "/work/models/out"],
      "enabled": true
    }
  }
}
```

Use absolute root paths in client configurations: relative roots are resolved against the
client's launch directory. `--automation-read-root` is repeatable (read-only grants);
`--automation-write-root` is a single grant. Without any root, file access is disabled
(modelled models can still be edited in memory if one was opened). The write root also grants
reads inside it; read roots never grant writes. Relative reads resolve against each read root
in declaration order, then the write root, and the first existing candidate wins. Relative
writes always resolve against the write root.

## CLI direct commands

`hlam-cli` also works without an MCP client:

```sh
hlam-cli info model.mdl [--json]          # compact summary or structured overview
hlam-cli validate model.mdl               # structural checks + in-memory roundtrip; exit 1 on errors
hlam-cli qc model.mdl [-o model.qc]       # generated QC text to stdout or a file
hlam-cli render model.mdl -o out.png [--width 1280 --height 720 --sequence 0 --frame 0 \
    --pose-skeleton --bodygroup 1 --skin 0 --transparent --format png|bmp|jpg|webp \
    --mode wireframe|flat_shaded|smooth_shaded|texture_shaded \
    --camera yaw,pitch,dist,tx,ty,tz --camera-kind arc_ball|free_look|first_person \
    --yaw 180 --pitch 10 --distance 90 --fov 65 --target 0,0,0 \
    --display-flags bones,axes --ground|--no-ground --shadow|--no-shadow \
    --background '#rrggbb|r,g,b[,a]']
hlam-cli render --batch jobs.json|-      # many jobs, one process + cached GPU renderer
hlam-cli mcp [options]                   # MCP server on stdio
```

`render --batch` accepts `{"jobs":[{"model":"a.mdl","out":"a.png", ...}, ...]}` or a bare job
array (`-` reads stdin). Every job requires `model` and `out`; the remaining fields match
`render_view`'s preview overrides (`camera` object, `render_mode` or `mode`, `display_flags`
array, `ground`, `shadow`, `background`, `transparent`, `width`, `height`, `format`,
`sequence`, `frame`, `pose_skeleton`, `bodygroup`, `skin`). Output is one compact JSON line per
job (no image data) and the exit code is `1` if any job failed.

Direct commands access only the paths you pass them (no automation roots). Exit codes: `0`
success, `1` operation failed, `2` usage error. `--help` and `<command> --help` print usage.

## MCP options

```
hlam-cli mcp [options]

  --automation-read-root <dir>   Folder the agent may read; repeatable. Relative reads search
                                 read roots in declaration order, then the write root.
  --automation-write-root <dir>  Folder the agent may write (single root; also readable).
  --bridge <host:port>           Connect to a live GUI started with `hlam --control <port>`.
  --control-token-file <path>    Control token file (required with --bridge).
  --lazy                         With --bridge: start even if the GUI is not running; calls
                                 fail with instructions until the GUI answers.
  --log <path>                   Append diagnostics to a file (never stdout).
  -h, --help / --version
```

Flags are strict: unknown options, missing values, duplicate flags and stray positional
arguments exit `2` on stderr before the protocol starts; stdout stays clean JSON-RPC. With
`--bridge`, root flags and `--lazy` misuse are rejected (roots are configured on the GUI).
`--lazy` without `--bridge` and `--control-token-file` without `--bridge` are usage errors.

`hlam` GUI options for the bridge:

```
hlam --control <port> [--control-token-file <path>]
     [--automation-read-root <dir>]... [--automation-write-root <dir>]
```

The GUI listens only on `127.0.0.1:<port>`. A token is required on every request. If
`--control-token-file` is omitted, the token is generated in
`<config dir>/control-token.txt` (`%APPDATA%\Half-Life Asset Manager\control-token.txt` on
Windows, `~/.config/Half-Life Asset Manager/control-token.txt` on Linux). An existing non-empty
token file is reused. The GUI answers bridge requests on its UI thread and wakes its event
loop every 50 ms while the control server is active.

Example bridge session:

```sh
hlam --control 7979 --control-token-file /tmp/hlam-token.txt \
     --automation-read-root /work/models --automation-write-root /work/models/out &

hlam-cli mcp --bridge 127.0.0.1:7979 --control-token-file /tmp/hlam-token.txt
```

Without `--lazy`, `hlam-cli mcp --bridge` fails at startup with an actionable message if the GUI
is unreachable. With `--lazy`, startup succeeds and each tool call returns an error (with
instructions) until the GUI answers. It never silently falls back to a headless session.

## Protocol

- Newline-delimited JSON-RPC 2.0 on stdio, MCP tool/resource/prompt methods. stdout is reserved
  for protocol messages; logs go to `--log` or nowhere.
- `initialize` negotiates `protocolVersion` (`2026-07-28`, `2025-06-18`, `2025-03-26`,
  `2024-11-05`; unknown requested versions receive `2025-06-18`), returns `capabilities`
  (`tools`, `resources`, `prompts`) and `serverInfo: {name: "hlam-cli", version}`.
- `notifications/initialized` and other notifications get no response. `ping` returns `{}`.
- Invalid JSON returns JSON-RPC `-32700` with `id: null` and the next line is still processed;
  oversized lines (> 8 MiB) are drained and rejected with `-32700`.
- Unknown methods return `-32601`; unknown tools, unknown argument keys, wrong argument types,
  missing required arguments, bad tool calls with non-object `arguments` return `-32602` naming
  the key; notifications with unknown methods are ignored.
- Tool failures after validation (out-of-range values, missing asset, unsupported media, GPU
  unavailable, path policy refusal) return a normal result with `isError: true` and an
  actionable message. Unknown arguments are rejected before execution; validated edits do not
  leave partial state.
- Every tool result includes `content` (text, or image block + metadata text) and
  `structuredContent` for clients that prefer parsed data.

## Tools

Indices are 0-based like the UI. `asset_id` is optional on all model tools and defaults to the
active asset. Read tools are paginated (`offset`, default 0; `limit`, default 25, max 200) and
return `{offset, limit, total, returned, truncated, items}`.

### Session and reading

| Tool | Purpose |
|---|---|
| `model_open {path}` | Open `.mdl`/`.dol` inside roots, make active; returns id, type, counts and compact summary |
| `model_list {}` | Open assets with id, path, name, modified, active |
| `model_close {asset_id?, discard?}` | Close a tab; unsaved changes require `discard: true` |
| `model_overview {asset_id?}` | Type, flags, bounds, counts, sequences/bodyparts/textures/attachments/hitboxes summaries, undo state |
| `model_section {asset_id?, section, sequence?, offset?, limit?}` | Sections: `metadata`, `bones`, `sequences`, `events`, `bodyparts`, `textures`, `attachments`, `hitboxes`, `controllers`, `pose_parameters` |
| `model_validate {asset_id?}` | Name/length/uniqueness/structure checks and in-memory save/parse roundtrip; never writes |

### Editing (undoable, validated)

Every edit is one or more `ModelCommand`s on the document undo stack; the result reports
`edited` labels, `undo_label`, `undo_depth`, `redo_depth`, `modified`.

| Tool | Fields |
|---|---|
| `model_set_properties` | `eye`, `bbox_min`, `bbox_max`, `cbox_min`, `cbox_max`, `flags`, `origin_offset` (vectors `[x,y,z]`, range -16384..16384) |
| `model_edit_bone` | `index` + `name`, `flags`, `parent` (index or -1/null), `axes` (up to 6 `{value, scale, controller}`), `controllers` |
| `model_rename_submodel` | `bodypart`, `model`, `name` (uniqueness/length validated) |
| `model_edit_sequence` | `index` + `label` (<= 32 bytes), `fps` (0.01..1000), `flags`, `looping`, `activity`, `activity_weight` (0..1000000) |
| `model_edit_event` | `sequence`, `action: add|update|remove`, `index`, `frame` (0..num_frames), `event_id` (-1e6..1e6), `type`, `options` (<= 64 bytes) |
| `model_edit_attachment` | `action: add|update|remove`, `index`, `name`, `bone`, `origin`, `vectors[3]`; add defaults `attachmentN`, bone 0, unit axes |
| `model_edit_hitbox` | `action: add|update|remove`, `index`, `bone`, `group` (0..1024), `min`/`max` (min <= max, -16384..16384) |
| `model_edit_controller` | `index` + `type`, `start`, `end` (-10000..10000), `rest`, `index_value` (-100000..100000), `bone` (or -1/null), `axis` (0..5) |
| `model_edit_pose` | `index`, `value` within the parameter's `start..end` |
| `model_edit_texture` | `index` + `name` (validated), `flags`, `flip_normals: true` |
| `model_import_texture` | `index`, `path` (PNG/BMP/JPEG/WebP inside roots; quantized to palette) |
| `model_undo` / `model_redo` | Undo/redo one edit; errors if the stack is empty |
| `model_save` | No `path`: save in place (model must be inside write root). `path`: save-as (`.mdl`/`.dol` inside write root) |

`model_validate` checks bone/attachment/texture/model names (length, uniqueness, non-empty),
bone parent ranges and cycles, attachment/hitbox bone ranges, controller attachments, sequence
labels/fps/frame counts, event frames/options, texture dimensions/pixel counts, and a
`convert_from_editable` -> `parse_model_bytes` -> `convert_to_editable` roundtrip. Returns
`{valid, errors, warnings, roundtrip: {ok, bytes?}, counts}`.

### Rendering and export

| Tool | Purpose |
|---|---|
| `render_view` | Offscreen render -> inline image content block (base64 PNG/BMP/JPEG/WebP) or write to `path` inside write root |
| `render_views` | Batch render up to 32 jobs in one call with a cached GPU renderer; compact path metadata by default, `inline:true` for images |
| `view_set` / `view_get` | Store/read reusable preview overrides per asset (`view_set {}` clears; fields merge; `null` removes) |
| `export_texture {index, path, format?, scale?}` | Export texture with optional nearest resize (scale 0.05..8) |
| `export_uv_map {index, path, image_scale?, line_width?}` | UV/wireframe preview (image_scale 0.5..8, line_width 0.5..20) |
| `export_qc {asset_id?, path?}` | QC data text (returned as `qc` or written to `path`) |

`render_view` arguments: `width`/`height` (defaults 1280x720, clamped 16..4096), `format`
(`png` default, `bmp`, `jpg`/`jpeg`, `webp` lossless), `path`, plus preview overrides:

- `camera`: `{kind: "arc_ball"|"free_look"|"first_person", origin?, target?, pitch?, yaw?, distance?, fov?}` (degrees, target only for arc_ball)
- `sequence` (0-based or -1 bind pose), `frame`, `pose_skeleton`
- `bodygroup`: `{index, value}` or an array of those objects; `skin` (validated against skin families)
- `render_mode`: `wireframe`, `flat_shaded`, `smooth_shaded`, `texture_shaded`
- `display_flags`: array of `ground`, `bones`, `hitboxes`, `attachments`, `bbox`, `cbox`, `normals`, `axes`, `origin`, `crosshair`, `wireframe_overlay`, `eye_position`, `shadow` (enables exactly those overlays); `ground`/`shadow` booleans override individually
- `background`: `[r,g,b]`/`[r,g,b,a]` in 0..1 or `#rrggbb`/`#rrggbbaa`; `transparent: true` for alpha
- `width`/`height` stored by `view_set` apply to later renders unless overridden

`render_views` takes `{jobs: [...], inline?: false}`. Each job accepts `asset_id`, `format`,
`path` and the same preview overrides as `render_view`. By default (`inline:false`) every job
must provide a non-empty `path` inside the write root and the result contains only compact
per-job metadata (`asset_id`, `width`, `height`, `format`, `drawn_polygons`, `bytes`, `path`);
no image bytes enter the LLM context. With `inline:true`, image content blocks are returned for
each job and `path` is optional (when present the file is still written). The response is
`{count, inline, results:[...]}`. Job shapes/keys/paths are validated before anything renders;
at runtime an error names `jobs[i]` and stops the call (files from earlier jobs remain).

Output path format rules: explicit `format` wins and adjusts the file extension; otherwise the
path extension selects the format (`jpg`/`jpeg` -> jpg; missing extension becomes `.png`;
unrecognized extension is rejected unless `format` is given). Render metadata includes
`asset_id`, `width`, `height`, `format`, `drawn_polygons`, `bytes` and `path` when written.
Rendering requires a working GPU adapter (`LegacyGpuRenderer`); if unavailable the tool returns
`isError: true` with a clear message and the rest of the session keeps working. The headless
session keeps the GPU renderer alive across `render_view`/`render_views`/`ui_screenshot` calls
so repeated renders do not recreate it each time.

### Live GUI tools (`--bridge` only)

| Tool | Purpose |
|---|---|
| `ui_inspect {}` | Live shell state: active asset overview, assets, camera/entity/view selection, render mode, display flags, panels, selection indices, viewport stats, status |
| `ui_screenshot {path?, width?, height?}` | Current GUI view (scene or texture view) as inline image and/or saved under the GUI write root (defaults to viewport size or 1280x720) |

All model/render/export tools are forwarded to the GUI's active documents with the GUI's
configured roots, so edits appear immediately in the live window and use the same undo stack.
Headless-only catalog checks are still enforced client-side (unknown tools and unknown
arguments are rejected before any network request).

## Resources and prompts

Resources (`resources/list`, `resources/read`; uncached):

- `hlam://document` (`application/json`) - compact overview of the active model
- `hlam://commands` (`application/json`) - tool descriptions plus the editable fields catalogue
- `hlam://model/{asset_id}/qc` (`text/plain`) - QC data for an open asset

`resources/templates/list` advertises the `hlam://model/{asset_id}/qc` template.

Prompts (`prompts/list`, `prompts/get`; optional string arguments):

- `review_model` (`focus` optional) - review overview/sections/validation and propose validated edits
- `fix_hitboxes` - inspect hitboxes/bones and propose safe fixes
- `inspect_texture` (`index` optional) - inspect, preview, export or replace a texture

## Security and limits

- **Confinement**: every read must resolve inside one of the read roots or the write root;
  every write must resolve inside the write root. Relative reads try each read root in
  declaration order then the write root (first existing candidate wins); relative writes use
  the write root. Paths are canonicalized and symlinks/junctions escaping a root are refused.
  `..` traversal, UNC/device paths (`\\server\share`, `\\.\...`) and the write root directory
  itself are rejected.
  Subfolders missing under the write root are created only for export/save outputs after the
  path passes the policy.
- **No external execution**: MCP never launches Crowbar, URLs, external viewers or shell
  commands, and the control server listens on loopback only with a shared token.
- **Limits**: pagination max 200; render dimensions clamped 16..4096; batch render max 32 jobs
  per call; texture export scale 0.05..8 (output clamped 1..8192); line width 0.5..20; request
  lines over 8 MiB rejected; protocol/tool errors never print to stdout.
- **No `unsafe`**: every crate keeps `#![forbid(unsafe_code)]`.
- **Token hygiene**: keep the control token file private; on Unix it is created with mode 0600
  when generated. Do not reuse tokens across machines.

## Manual smoke checklist

```sh
# Headless MCP over a rooted fixture tree (from the repository root):
hlam-cli mcp --automation-read-root fixtures --automation-write-root target/mcp-out

# Direct commands:
hlam-cli info fixtures/models/multi/multi.mdl --json
hlam-cli validate fixtures/models/multi/multi.mdl
hlam-cli qc fixtures/models/multi/multi.mdl -o target/multi.qc
hlam-cli render fixtures/models/visual/models/visual/visual.mdl -o target/render.png --width 640 --height 480 \
    --mode texture_shaded --camera 200,10,90,0,0,5 --display-flags bones --background '#112233'

# Bridge with a live GUI:
hlam --control 7979 --control-token-file target/control-token.txt \
     --automation-read-root fixtures --automation-write-root target/mcp-out
hlam-cli mcp --bridge 127.0.0.1:7979 --control-token-file target/control-token.txt
```

Send `initialize`, `tools/list`, `model_open`, `model_overview`, `model_edit_*`,
`model_validate`, `render_view`, `ui_inspect` and `ui_screenshot` from any MCP client to
confirm the flow end to end.
