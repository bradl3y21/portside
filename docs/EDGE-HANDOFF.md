# Edge handoff - Portside (llm-client)

Written 2026-11-25 from this tree. Line numbers are current; re-grep the lines
you actually touch before editing.

## What it is

Rust + Slint desktop client that starts and stops local model servers
(llama.cpp on :8081, Edge0 on :8000) and chats with them. The GUI is the `gui`
subcommand of `target\release\llm-client.exe`.

## Source map

| file | lines | owns |
|---|---:|---|
| src/gui.rs | 2713 | every callback handler, streaming, apply_server_info, window setup |
| src/main.rs | 693 | CLI and subcommands |
| src/server.rs | 650 | llama-server/edge0 process lifecycle, health, Job object |
| src/chat.rs | 529 | Msg, SSE streaming, tool calls, reasoning |
| src/edge0.rs | 449 | Edge0 pack discovery and model.json overrides, 12 tests |
| src/winimg.rs | 361 | clipboard image, PNG encode |
| src/search.rs | 321 | web search |
| src/gguf.rs | 316 | GGUF reader |
| src/torrent.rs | 300 | torrent index search |
| src/dl.rs | 213 | resumable downloads |
| src/hf.rs | 102 | Hugging Face helpers |
| src/store.rs | 92 | chat persistence |
| src/util.rs | 63 | formatting helpers |
| src/settings.rs | 52 | settings.json load/save |
| ui/app.slint | 930 | the entire UI |
| ui/tokens.slint | 86 | the design system |

## Design system already exists

`ui/tokens.slint:10` - `export global Tokens`:

- colours: bg, surface, panel, active, hover, chip, border, border-line,
  border-input, border-selected, text, text-secondary, muted, muted-strong,
  faint, accent, accent-hover, accent-on, accent-soft, amber, red
- `global Space`: x4, x8, x12, x16, x24
- `global Radius`: input 8, card 12, pill 999
- `global Type`: body 13, title 15, meta 11, track 0.44

`ui/app.slint` has **0 raw hex colours** and 109 `Tokens.*` references. The
token layer is done. Do not rebuild it; add to it only what is missing.

## UI anchors in ui/app.slint

- 335 `page` (0 chat, 1 models, 2 settings)
- 359-360 `ctx-fill`, `ctx-label` - the context meter plumbing
- 386-396 callbacks: send, stop-gen, start-server, stop-server, pick-model,
  refresh-models, clear-image, toggle-thought, toggle-web, new-chat, open-chat
- 423-424 tabs Chat / Models
- 458 "+ New chat", 462 PROJECTS, 468 CHATS, 476 chat rows
- 507 session stats line (`context N / max`, speed)
- **512-513 Start / Stop (top centre)** - duplicate
- **589-594 Start / Stop (session footer)** - duplicate
- 608-621 empty state, "No conversation yet"
- 713 send, 719 composer TextInput, 768-769 placeholder
- 740 the context meter bar itself, driven by `ctx-fill`

A context meter is already wired: `set_meter()` at `src/gui.rs:98`, called from
1191, 1264, 1329, 1398 and 219. Do not add a second one.

## Build, run, look

    Get-Process llm-client -ErrorAction SilentlyContinue | Stop-Process -Force
    cargo build --release --offline
    cargo test --release --offline          # 15 tests
    wscript Portside.vbs                    # launch, no console
    powershell -NoProfile -ExecutionPolicy Bypass -File tools\shot.ps1 -Out docs\shots\after-1.png

`tools\shot.ps1` captures the Portside window, downscales it to 1400 px and
writes a PNG. Then read the PNG and look at it.

## Gotchas

- The exe is locked while the app runs: close it before `cargo build`.
- One model server at a time; this task does not need to start or stop any.

## Detached server (External), for UI work

The console strip's **External** button spawns `llm-client serve` from a copy in
`%LOCALAPPDATA%\llm-client\supervisors\`, so the model survives closing or
rebuilding the app. Closing the window leaves it running; reopening the app
adopts it (`using :8081`) instead of starting another. **Stop** detaches from a
server the app did not start; `llm-client stop 8081` is the way to actually end
one. Because the copy is what runs, `cargo build` can replace
`target\release\llm-client.exe` while the server is up (only the GUI process
holds that file, so close the window first).

Logs live in `%LOCALAPPDATA%\llm-client\logs\`:

| file | content | bound |
|---|---|---|
| `server-<port>.log` | engine output, warnings and errors only (`-lv 2`) | 32 MiB, rotates to `.log.1` (64 MiB total); `LLM_LOG_MAX_MB` overrides |
| `supervisor-<port>.log` | `serve` startup lines for that launch | tiny: the engine log is no longer mirrored when stdout is not a terminal |

Before this, one session wrote 27 GB into `server-8080.log` and filled the disk.
- Do not edit model.json, Edge0 code, or server.rs for a UI pass.
- The screenshot is 1400 px wide: you can judge layout, spacing, contrast and
  alignment, but small labels are not legible. Read the source for exact sizes.
