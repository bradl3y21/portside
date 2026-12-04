# Portside

A lightweight native Windows client for local GGUF models. One small exe and
the WebView2 runtime Windows already ships.

## Install

Download `PortsideSetup.exe` from
<https://github.com/bradl3y21/portside/releases/latest> and run it. The default **Full installation**
installs the client, downloads the prebuilt llama.cpp MoE-Tier engine, clones the
Edge0/Strata source, and installs the knowledge-hub tooling. Clear any optional
component you do not want.

- Client: Windows 10/11 x64 + WebView2; no admin rights.
- Engines/hub: Git, or a GitHub zip download when Git is absent. The
  repositories are public, so no GitHub CLI is needed.
- llama.cpp: prebuilt CUDA engine when an NVIDIA GPU is present (the CUDA
  runtime is bundled, so no toolkit is needed); CPU fallback otherwise.
  Source-build fallback only if the download fails.
- Edge0: cloned and built with CUDA when the toolchain is present; source and
  `EDGE0.md` remain when it is not.
- Knowledge hub: tooling and license audit only; no packs are downloaded.
- No model is bundled; choose a GGUF in **Models** after launch.

Full details, silent-install switches and troubleshooting: `docs/INSTALL.md`.

## Screenshots

| Chat | Models |
| --- | --- |
| ![Portside chat](docs/screenshots/chat.png) | ![Portside models](docs/screenshots/models.png) |
| Browser panel | Voice |
| ![Portside browser panel](docs/screenshots/browser.png) | ![Portside voice](docs/screenshots/voice.png) |

More screenshots: [browser, tools/MCP and projects](docs/SCREENSHOTS.md).

Status: active. CLI, supervisor, WebView2 shell, projects, the coding console, embedded browser/split panel, subagent panel, custom commands/agents, Android device loop, LSP tools, managed background processes and harness evals work. Current state and roadmap: `docs/ROADMAP.md`. OpenCode V2 parity plan: `docs/OPENCODE-PARITY.md`. Claude Code parity: hierarchical `CLAUDE.md` memory with `@imports`, `.claude/commands`, `.claude/agents`, the extended lifecycle command-hook set with timeouts, Claude permission-rule merge, and a headless `-p` tool loop with sessions. Plan: `docs/CLAUDE-CODE-PARITY.md`; hooks: `docs/HOOKS.md`; headless: `docs/HEADLESS.md`. Commands/agents: `docs/COMMANDS-AGENTS.md`.

Repositories:

- Client: <https://github.com/bradl3y21/portside>
- Edge0/Strata fork: <https://github.com/bradl3y21/edge0-strata>
- llama.cpp MoE-Tier fork: <https://github.com/bradl3y21/llama-moe-tier>
- Knowledge-hub tooling and license audit: <https://github.com/bradl3y21/portside-knowledge-hub>

Publishing and license rules: `PUBLISHING.md` and `docs/PACK-LICENSES.md`.
Generated knowledge packs are not committed; build them locally. Browser panel: `docs/BROWSER-TAB.md`. Mobile: `docs/MOBILE.md`. LSP: `docs/LSP.md`. Processes: `docs/PROCESSES.md`. Evals: `docs/EVAL.md`. Session handoff: `docs/HANDOFF.md`.

## Why

LM Studio and Bionic are Electron apps: hundreds of megabytes of RSS and
repaints per token. This is plain Win32 + Rust. The supervisor also knows the
hardware: it sizes the expert cache from the model's real expert size and
watches VRAM while loading, because on a 16 GB card the difference between
1.6 GB and 500 MB of headroom is 35 tok/s versus 1.7 tok/s.

## Commands

```
llm-client info <file.gguf>              arch, layers, experts, per-expert size,
                                         and how many experts each cache size holds
llm-client search <query> [limit]        GGUF repos on the HF Hub
llm-client files <repo> [rev]            file list with sizes and hashes
llm-client get <repo> <path>             resumable download, sha256 verified
llm-client get-set <repo> <shard>        all shards of a split model, with --dry-run
llm-client sha <file>

llm-client serve <model.gguf> [--ctx N] [--port N] [--parallel N]
                               [--cache-mib N] [--pack PATH] [--host-mib N]
                               [--hot-file PATH] [--extra "..."]
llm-client status
llm-client stop
llm-client logs [port]

llm-client chat [--port N] [--system TEXT] [--temperature F] [--no-reasoning]
llm-client chat --once "prompt"
llm-client -p "prompt" [--output-format text|json|stream-json] [--port N]
  [--system TEXT] [--temperature F] [--max-turns N]
  [--permission-mode default|acceptEdits|plan|bypassPermissions]
  [--allowedTools A,B] [--disallowedTools A,B] [--continue | --resume ID]
  [--web|--no-web]                              headless tool loop
```

In-chat: `/exit`, `/clear`, `/system TEXT`, `/temp F`. Reasoning streams first,
dimmed, then the answer; each turn prints tokens, tok/s and time to first token.

GUI extras: `/compact` summarises the conversation on demand, and `/search QUERY`
forces a search first. Search is normally **model-driven**: every request offers a
`web_search` and a `web_fetch` tool and the model calls them when it needs facts.
The client runs the tool, shows one merged `Sources` list for the turn, feeds the
result back, and loops. At most two tool rounds, then one final tool-free call so
the model has to answer.

The **web** button beside Send is the fast path and the tool switch: while it is
on, the request carries the `web_search` / `web_fetch` / `torrent_search` schemas
and the first round skips the long planning think, so tool choice is quick. With
it off, no tool schema is sent at all — that saves ~250 prompt tokens per request —
and every round thinks normally. Reasoning resumes as soon as there are results.
`/search QUERY` still forces one search without the toggle.

There is a third tool, `torrent_search`, which queries the public Knaben index
(api.knaben.org) and returns name, size, seeders, category and info hash. It is
metadata only — nothing is downloaded — and `hide_xxx`/`hide_unsafe` are on.
`llm-client torrent "ubuntu 24.04"` does the same from the CLI. Phrase queries are
strict in that API, so the client retries with the longest word when a search
comes back thin or dead.

Searches use DuckDuckGo's HTML endpoint; set `SEARXNG_URL` to use a SearXNG
instance's JSON API instead. A failed search does not fail the turn: the model is
told the search failed and answers from its own knowledge.

The GUI also compacts automatically: when the last request used 82% of the
context window, everything except the last three turns is replaced by one
summary message before the next request goes out. The dropped messages are kept
in a hash-addressed project context store, and the summary request gets a
token-budgeted, deduplicated subset rather than every message. The window shows
`compacting context...` while it happens.

Chats are saved as JSON under `%LOCALAPPDATA%\llm-client\chats`, one file per
conversation with attached images inlined. The sidebar lists them newest first;
click to reload, `+ New chat` starts a fresh one. A session is written as soon as
you send, and again when the answer finishes.

Defaults: models under `%LLM_MODELS_DIR%` or `%USERPROFILE%\models`, server exe
from `%LLM_SERVER_EXE%` or a known build path, `--ctx 32768`, `--port 8080`.

## What the supervisor does

- Reads the GGUF and sets `--n-cpu-moe` to the layer count for MoE models.
- Adds `-ot per_layer_token_embd.*=CPU` automatically when that tensor exists
  (a sparse-lookup table that otherwise eats tens of GB of VRAM).
- Sizes `--moe-cache-mib` from free VRAM minus a 1200 MiB rail when not given.
- Puts the child in a Job Object with `KILL_ON_JOB_CLOSE`: close or crash the
  client and the model process dies with it, releasing VRAM.
- Samples free VRAM while loading and warns if headroom falls under 800 MiB.
- Polls `/health`, detects early exit instead of waiting out the timeout.
- Logs to `%LOCALAPPDATA%\llm-client\logs\server-<port>.log`.
- Records the running server in `%LOCALAPPDATA%\llm-client\running.json`, which
  `status` and `stop` use.
- Sets the pack environment (`ASYNC`, `QD8`, `UNBUFFERED`, `LAYER_MAJOR`, host
  tier with `HOST_MIB`/`HOT_FILE`) when `--pack` is given. Without it a pack
  model runs at 18 tok/s instead of 29 on this box.

Measured: 28.85 tok/s mean (33.9 / 31.6 / 21.0) serving Qwen3.8-Flash-Next at
100K context, 1024 MiB VRAM headroom, with a 6.0 MB client working set.

## Roadmap

For the current client roadmap, see docs/ROADMAP.md. The list below is the
original engine/shell roadmap.

1. ~~GGUF + HF fetch~~ done
2. ~~supervisor~~ done
3. ~~SSE chat path: stream tokens, split `reasoning_content`, live tok/s~~ done
4. ~~WebView2 shell over the same core~~ done

## GUI

```
llm-client web [model.gguf] [--autostart] [--ask "prompt"] [--page N]
```

wry/WebView2 window with a server sidebar (status, VRAM headroom, Start/Stop)
and a streaming chat pane. Five tabs: **Chat**, **Team**, **Voice**, **Models** and
**Settings**.

- **Voice** runs Haru-4B locally: start the server, press Talk, and speak. Haru
  listens while it answers, and its words appear under the live waveform. The
  tab also owns the model, Python and reference-clip paths. It needs about
  13 GB of VRAM, so stop the text server first.
- **Models** lists every GGUF under the models folder with size, architecture,
  expert count and bytes per expert (read from the file header), and picks the
  one Start will launch. The same tab has a **Hugging Face** browser: search
  GGUF repos, inspect the model card (author emblem, license, base model,
  languages, tags, downloads/likes), choose a quant or a complete split set,
  and download into the models folder with progress and cancel. A completed
  download is refreshed and selected automatically. The card also renders the
  repo README and repo-hosted images. A Hugging Face token in Settings unlocks
  gated/private repos and authenticated downloads.
- **Settings** holds context, expert cache, port, pack path, hot-expert list and
  the vision projector as editable fields; they are used on the next Start and
  do not restart a running server. It also sets the per-task writer and
  read-only time/token limits, the default **Edge0 plan** choice, whether the
  handoff may auto-start Edge0, the Hugging Face token, and the REA target,
  provider detection and evidence panel. The Mission section has a queue that
  resumes unfinished missions across projects one chat at a time.
- **Split panel** (the `panel` chip, `Ctrl+Alt+B`, `Ctrl+Alt+F`, `Ctrl+Alt+N`)
  opens a resizable right pane with **Browser**, **Files** and **Network** tabs.
  The browser is an embedded WebView2 with multiple tabs, agent `browser_*`
  tools, element comments and a user handoff. Files searches the workspace and
  previews a file. `Ctrl+K` opens the panel command palette.
- **Team chats** — start one from the **Team** tab or with `/team <goal>`. Team
  chats are marked `team · <title>` in the sidebar, and all team work lives in
  the **Team** tab: start form, live chat transcript, member board, composer and
  stop. Typing while a team runs steers it. A `patch_conflict` card shows the
  writer worktree, its base commit and the per-file writer diff; **ask model**
  writes markers and prepares a resolution prompt for the chat model. Subagent
  cards show cumulative prompt/completion tokens and rounds while they run. See
  `docs/TEAMS.md`.
- **Chat windows** (the ↗ button on a chat row) open a chat-only window with
  its own process: transcript, composer, tool cards, approvals and stop. The ◫
  button or **+ Split** also tiles the main window left and the chat right.
  They connect to the already-running local server and share the project and
  chat files, without copying the full app shell. Details:
  `docs/CHAT-WINDOWS.md`.
- **Shortcuts:** `Ctrl+K` palette, `Ctrl+N` new chat, `Ctrl+L` focus composer,
  `Ctrl+1..4` Chat/Voice/Models/Settings, `Ctrl+Alt+B/F/N/A/M/P` side panels,
  `Esc` closes the palette, toast or side panel.

### Projects

A project is a folder. On first run Portside creates `Documents\Portside` and
uses it as the **default project**: the global **+ New chat** starts there, and
the active project's **+ chat** starts a chat in that project. The project
header shows the folder and has **default**, **pin** and **remove** actions.
Removing a project only forgets its registry entry; the folder and its chats
stay on disk. Registry entries under the user temp folder (eval and one-off
test folders) are forgotten automatically at startup.

**+ Open folder** adds a folder and makes it current; the project path becomes
the coding workspace. Chats are stored per project under
`%LOCALAPPDATA%\llm-client\projects\<id>\chats`, so switching projects switches
the chat list, the `@file` picker, the context, and the undo snapshots. A
project is identified by its canonical path, so legacy entries with hand-written
ids still resolve to the same folder. The old flat chat directory is migrated
into the first project without deleting the originals.

Each normal chat row has a small move action. It moves the transcript and every
sidecar (todos, mission, turns, compaction, checkpoints, redo and subagent
records) to another project. Moving the open chat switches to that project and
reopens it; moving a closed chat leaves the current project in place. A finished
team chat moves its run and ledger too; active runs or kept writer worktrees
block the move.

A Git project can create a **workspace**: a new worktree under
`Documents\Portside\workspaces` with its own `portside/<name>` branch, project
entry and chats. Workspaces show a `↳` marker and a **WORKSPACE** badge with the
branch. When a parent project is active, its workspaces appear in a nested
`-- workspaces --` section; otherwise they sit under their parent in the project
list. Deleting a workspace removes its worktree; uncommitted changes block the
delete instead of being discarded. A workspace cannot create another
workspace.

The active workspace also has a **merge** action. It merges the workspace branch
into the parent with a merge commit authored as Portside. Both trees must be
clean first; a conflict or failed commit aborts the merge and leaves the parent
untouched. Merging an already-merged branch is a no-op.

Project-level config lives in `.portside.json`: the verification gate, shell and
write policy, ordered Claude-style permission rules, project instructions, LSP
servers and named local `references`. The **Settings** tab edits the client
defaults; `.portside.json` is the project overlay.

### Plugins and references

Local plugins are opt-in bundles under `.portside/plugins/<id>/`,
`.claude/plugins/<id>/` or `.claude-plugin/plugin.json`. A plugin can contribute
namespaced commands, agents, skills, hooks and MCP config files. `/plugins`
lists them; `/plugin enable demo` and `/plugin disable demo` change
`.portside/plugins.json`. `/trust` and `/untrust` manage committed project hook
trust.

`@file` pins a workspace file. Named `references` in `.portside.json` add
`@docs`-style mentions: a file body, or a folder tree plus its `README.md`,
capped at 48 KB and hidden from the visible transcript.

### Commands

Type `/` in the composer to open the command list. Type to filter, use
Up/Down to move, Enter or Tab to choose, Escape to close. Commands without
arguments run immediately; `/search` inserts its argument prompt.

`/help`, `/new`, `/clear`, `/compact`, `/search <query>`, `/context`, `/plan`,
`/think`, `/undo`, `/rewind [both|code|chat] [turns]`, `/stop`, `/web`, `/voice`,
`/models`, `/settings`, `/plugins`, `/plugin enable|disable <id>`, `/trust`,
`/untrust`, `/window`, `/team <goal>`

### Coding mode

Set **workspace folder** under Settings, then enable the **code** chip in the
composer. The model gets read tools (`list_files`, `read_file`,
`search_files`) and gated tools (`apply_patch`, `apply_patches`,
`create_file`, `run_command`). Paths are workspace-relative; `..`, absolute
paths, symlink escapes and common secret files are refused. Results are
capped: 160 lines / 24 KB per read, 40 search matches, 400 files. `repo_map`
ranks a task query by path/body hits plus an import-graph PageRank (Rust,
JS/TS, Python and C/C++ edges); LSP workspace symbols add a boost when a
language server is running.

`/plan` toggles a read-only planning phase: the model gets only the read tools,
produces a concrete plan with files and acceptance tests, and cannot edit or
run. `/plan` again returns to the editing phase.

Code mode keeps the reasoning pass on without a per-thought token cap, so
Edge0 can finish its normal planning instead of being wrapped up early.
`/think` turns reasoning off for the fast path. A code turn caps total output
at 32768 tokens (thinking included), and a stream that goes silent for 300 s
fails instead of hanging. The composer shows a waiting/elapsed clock while a
turn runs.

Type `@` to pick a workspace file; the selected file is pinned into the next
request with its SHA-256 and line numbers. `/context` opens the prompt-budget
inspector; tool schemas, history, tool results, pinned files and images are
shown separately.

`apply_patch` takes the base SHA-256 from `read_file` and exact-text edits;
`apply_patches` reviews several files in one combined diff; `create_file`
creates a new file, creating missing folders inside the workspace. Every write
shows a diff and requires **apply**; writes are hash-checked and the old content
is kept for undo. Undo snapshots live under `%LOCALAPPDATA%\llm-client\undo`,
so `/undo` works after a restart.
`run_command` shows the exact command and working directory before it runs,
captures capped stdout/stderr, and kills the process tree on timeout
(1-120 s).

Tool activity is rendered as reviewable cards under the assistant turn, with
arguments and output; fenced code blocks have a copy button. A tool round keeps
its text and cards on screen while the next round starts, with a working line,
so the turn never goes blank between rounds. An empty project folder is normal
at the start: `@` says the folder is empty, and `create_file` creates the first
file and any missing folders. `/plan` separates
planning from editing. The deterministic harness test suite covers path guards,
reads, search, line endings, new files, edit validation and diff output; a
model-quality eval suite is still to come. This is a coding console, not an
editor: it has no interactive terminal or inline completion. Keep a real editor
open beside it.

### Language server (LSP)

Portside lazily starts an external language server for the current workspace.
It exposes `lsp_status`, `lsp_diagnostics`, `lsp_definition`, `lsp_references`,
`lsp_hover` and `lsp_symbols`, plus gated `lsp_rename`, `lsp_format` and
`lsp_code_actions`. The edit tools use the normal write policy, one approval
diff, Python syntax checks and undo records; `preview=true` returns the diff
without writing. Servers are
configured in `.portside.json` (`lsp.rust`, `lsp.python`, …) or auto-detected
from `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, Gradle,
`pubspec.yaml` and `CMakeLists.txt`. Nothing is bundled. See `docs/LSP.md`.

### Background processes

`process_start` launches a named dev server or other long-lived command in the
workspace; `process_logs`, `process_stop` and `process_list` manage it. The
**Processes** panel (`Ctrl+Alt+P`) shows status, PID, age, a log pane and Stop /
Stop all. Process starts follow the same shell policy and approval path as
`run_command`. See `docs/PROCESSES.md`.

### Harness evals

`tools/eval_run.py` copies a task fixture, opens it in the real app, sends the
prompt through the composer, waits for the turn, and scores a hidden test the
model never saw. It records gate, turns, tools, errors, tokens and duration to
`eval/runs/`. The runner verifies `python-fix` and `python-stats`; see
`docs/EVAL.md`.

### Mobile development

Portside detects Android, Flutter and React Native projects and drives one
connected device/emulator through `adb`: `mobile_info`, `mobile_devices`,
`mobile_emulator`, `mobile_wait`, `mobile_build`, `mobile_test`,
`mobile_analyze`, `mobile_install`, `mobile_launch`, `mobile_stop`,
`mobile_clear`, `mobile_logs`, `mobile_shell`, `mobile_snapshot`,
`mobile_click`, `mobile_type`, `mobile_press` and `mobile_screenshot`.

`Ctrl+Alt+M` opens the **Mobile** panel: project summary, device and variant
pickers, Build / Install / Launch / Logs / Screenshot buttons, live screenshot,
and a “send screenshot to review” action. A JDK 17 is auto-detected from
`JAVA_HOME`, Microsoft OpenJDK, or Android Studio’s JBR and passed to Gradle.
It does not bundle an SDK or emulator, does not sign releases, and has no local
iOS path on Windows. See `docs/MOBILE.md`.

### Voice (Haru-4B)

The Voice tab drives a local full-duplex Haru-4B server. Portside owns the
process, uploads the reference clip and proxies the WebRTC offer; audio goes
directly between WebView2 and Haru over UDP, so Rust never copies it.

Install once, outside the app:

```
cd C:\AI\Haru
python -m venv .venv
.venv\Scripts\python -m pip install torch --index-url https://download.pytorch.org/whl/cu128
.venv\Scripts\python -m pip install -e ".\haru[webrtc]"
```

Download `higurashi-ai/Haru-4B` (`config.json`, `model.safetensors`,
`tokenizer.json`, ~10.5 GB) and point **model folder** at it. The defaults match
`C:\AI\models\Haru-4B` and `C:\AI\Haru\.venv\Scripts\python.exe`.

Haru ships without voices. **reference clip** is a clean, single-speaker clip of
3 seconds to 3 minutes; **choose** writes a local copy under
`%LOCALAPPDATA%\llm-client\voice-reference.*`. Only use a voice you have the
right to use. This installation defaults to a 28-second reference built from
three public-domain LJSpeech clips by one speaker:
`C:\AI\models\Haru-4B\reference-lj.wav`. Replace it whenever you want a
different voice.

The server loads in roughly 20 seconds and warms up with one conversation. At
that point the first section of a 13-second offline test ran at 72 ms per
133 ms frame on the RTX 5080, so live speech fits inside the frame budget.
Playback uses a hidden media element, not WebAudio: closing the WebAudio graph
on Stop hung the WebView2 renderer. The ASCII waveform is a speaking indicator,
not a live analyser.
Haru is a speech-to-speech model, not a text-to-speech wrapper: it replies to
what it hears, and its words are not fed back into the text chat.

### Images

Drop a PNG/JPEG/BMP/GIF on the window, or press Ctrl+V with an image on the
clipboard. The attachment shows above the composer with a remove button and goes
out with the next message as an `image_url` part. Dropped files go through the
native OS drop handler and keep their original bytes; pasted images are resized
to 1600px JPEG in the page.

Vision needs the model's projector. The client looks for `mmproj*.gguf` next to
the selected model and passes it as `--mmproj`; the path is editable under
Settings. For Qwen3.8-Flash-Next that is `mmproj-F16.gguf` (862 MiB) from the
same HF repo. It costs about 1 GB of VRAM: with a 6144 MiB expert cache the
headroom drops from 3.1 GB to 2.1 GB.

`--autostart` starts the server on launch, `--ask` sends one prompt when it is
ready, and `--page N` opens a specific tab (used for smoke tests).

The window opens at 1180x780 and can be resized freely; the chat column stays at
860px. It also detaches from the terminal it was started from, so closing that
terminal does not close the app; a hidden console is kept only so the `serve`
child inherits valid stdio.

Measured: 12.60 MB release exe; the shell process idles at ~24 MB (WebView2 runs
its own processes on top), 29.6 tok/s streaming, 3.0 s to first token on a cold
prompt. `cargo test`: 212 passed, 5 ignored, 0 warnings.

Known gaps: the model list is scanned once at startup, so a model downloaded
mid-session needs a restart to show up. Current gaps and the roadmap are in
`docs/ROADMAP.md`; the browser/split panel is in `docs/BROWSER-TAB.md`.

## Build

```
cargo build --release      # target\release\llm-client.exe
```
