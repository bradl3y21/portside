# Portside — handoff

**Scope: the app only.** This is the working copy at
`C:\Users\magnu\Documents\Default Project\llm-client - Copy`; the clean public
snapshot is `C:\Users\magnu\Documents\Default Project\portside-public`. It does
not cover The Quiet Reach, Blender, or any game asset work.

Updated 2026-12-03 after the subagent evidence and team-reviewer repair.

Portside is a local Windows client for local models: one small Rust binary and
the WebView2 runtime Windows already has. It is a coding console with reviewable
tools, not an IDE.

## Current release

- Public repo: `https://github.com/bradl3y21/portside`
- Latest release: **v0.1.20** —
  `https://github.com/bradl3y21/portside/releases/tag/v0.1.20`
- Installer: `portside-public\dist\PortsideSetup.exe`
- Source commit: `a549ee7`; public commit: `670d82a`.
- `cargo test`: **230 passed, 5 ignored, 0 failed**.
- Binary: **13,817,344 bytes (13.18 MiB)** of a **30 MB** budget.

## Run

```powershell
cd "C:\Users\magnu\Documents\Default Project\llm-client - Copy"
.\target\release\llm-client.exe web
```

Build (close the app first — the exe is locked while running):

```powershell
cargo build --release
cargo test
```

Tiel server used for team verification:

```powershell
.\target\release\llm-client.exe serve C:\Users\magnu\models\Tiel-Coder-35B-A3B\Tiel-Coder-35B-A3B-UD-IQ3_XXS.gguf --port 8081 --ctx 65536 --parallel 1 --extra --no-reasoning-preserve
```

Views: **Chat**, **Team**, **Voice**, **Models**, **Settings**. The `panel` chip
opens the Browser / Files / Network split pane.

| What | Where |
| --- | --- |
| Settings | `%LOCALAPPDATA%\llm-client\settings.json` |
| MCP servers | `%LOCALAPPDATA%\llm-client\mcp.json` |
| Projects registry | `%LOCALAPPDATA%\llm-client\projects.json` (the UI owns it) |
| Chats | `%LOCALAPPDATA%\llm-client\projects\<id>\chats` |
| Server logs | `%LOCALAPPDATA%\llm-client\logs\server-<port>.log` |
| App log | `%LOCALAPPDATA%\llm-client\logs\app.log` |
| Crash log | `%LOCALAPPDATA%\llm-client\crash.log` |

## Latest session: reviewer and subagent loop repair

- The web-preset reviewer completed on Tiel with `VERDICT: PASS` in a clean
  four-phase run: architect 8s, implementer 29s, frontend 15s, reviewer 57s.
- Root cause of the empty reviewer reports: a subagent request kept only its two
  newest tool results. A reviewer that read six file chunks forgot the first
  chunks and re-read them forever; Tiel then returned an empty message.
- Fix: subagents keep their newest ten tool results (twelve for a reviewer),
  reviewers get a final no-tools report round after eight tool rounds, and a
  no-progress stall guard stops six read-only rounds with no new evidence or ten
  writer rounds with no edit. Tool arguments are canonicalized before the
  repeated-call comparison.
- Shared team writers now get an accurate Windows/shared-workspace system prompt
  instead of the isolated-worktree prompt; the earlier run had burned rounds on
  `ls`/`head` and created a stray file with bad shell quoting.
- Empty reports still get two retries, the second with tools disabled. A failed
  member is reported as `failed`, never as an empty success.
- The Team tab emblem, phase board, steering, browser-offscreen behavior and the
  rest of the phase-based team release are unchanged.
- The old crash report was not reproduced and no new dump was found.

## Size and tests

- Binary: **13,817,344 bytes (13.18 MiB)** of a **30 MB** budget.
- `cargo test`: **230 passed, 5 ignored, 0 failed** (2026-12-03).

## Private publishing

All four repositories are public:

- `https://github.com/bradl3y21/portside`
- `https://github.com/bradl3y21/edge0-strata`
- `https://github.com/bradl3y21/llama-moe-tier`
- `https://github.com/bradl3y21/portside-knowledge-hub`

The clean public client snapshot lives at
`C:\Users\magnu\Documents\Default Project\portside-public`; the old history is
kept privately at `bradl3y21/portside-archive`. The working tree's `private`
remote points at the archive; push public work to the snapshot's `origin`.

The knowledge-hub repository contains importers, manifests and the license audit
only; generated packs are excluded. The llama.cpp repo is a full source snapshot
at upstream `b1b770d` with `patches/moe-pack.patch` applied; the original
b12210/`b65bf6921` tree is still missing. See `PUBLISHING.md` and
`docs/PACK-LICENSES.md` before any pack or release publication.

## Installer

`dist\PortsideSetup.exe` is the Inno Setup 6 wizard. It bundles the client exe,
installs per-user under `%LOCALAPPDATA%\Portside`, and runs `install.ps1` for
the optional components:

- llama.cpp MoE-Tier downloads the self-contained prebuilt CUDA engine when an
  NVIDIA GPU is present (CUDA 13.5 runtime DLLs bundled), otherwise the CPU
  engine; a source clone and build are the fallback;
- Edge0/Strata is cloned and built with CUDA when the C++/Python toolchain is
  present, including `strata-vision.exe`; otherwise the source and `EDGE0.md`
  remain;
- the knowledge hub is cloned as tooling, the pack audit is run, and the
  13-pack DevDocs starter set can be built locally; no packs are published;
- the starter-model task downloads Qwen2.5-Coder 3B (~2 GB) and writes it into
  settings.

The repositories are public, so no `gh auth login` is needed. The installer
uses Git, or a GitHub zip download when Git is absent. The installer does not
bundle a model. Setup and troubleshooting: `docs/INSTALL.md`.

The engine release is `engine-v0.1.0` in `llama-moe-tier`: the CUDA asset
bundles the CUDA 13.5 runtime and was verified on an RTX 5080; the CPU asset is
the fallback. The client installer release is `v0.1.19`. The public snapshot was
verified with a fresh clone plus `cargo check`, and the no-gh/no-git install
path was verified with HTTP zip downloads.

## What is in the tree right now

Public commits (clean snapshot):

- `ca8106d` phase-based teams: research, serialized writers, review;
- `cddf26f` exact team emblem in the Team tab;
- `5476f0c` keep team interactions in the Team tab;
- `4681fe0` let subagents run long tasks;
- `b63709d` keep truncated tool arguments valid JSON;
- `ea3fcef` make team chats live in the Team tab;
- `6a5d9d0` download progress in the setup console;
- `2c4399a` self-contained CUDA engine asset;
- `9ad4432` public snapshot cleanup;
- `962be1d` first public snapshot.

Private archive commits:

- `a7eaaa7` prebuilt CUDA/CPU engine downloads and Edge0 build;
- `60a2efa` non-interactive silent uninstall and release link;
- `2ebb872` the Inno Setup UI installer;
- `3ba2908` private publish record and remaining license work;
- `a5a9ebe` Apache-2.0/NOTICE and machine-specific client cleanup;
- `00f595e` publishing audit and knowledge-pack license gate;
- `33e26b0` agent permission rules for edit/write, shell and MCP;
- `dd43d7c` OpenCode-style custom commands and agents;
- `0f2b6c6` tool-level loop guards and the Tiel compatibility trace;
- `f10dfc0` repeated-answer cutoff and progress-gated auto-continue;
- `76c8cae` progress-based turn budget, auto-continue 32 and JDK 17 detection;
- `a095523` semantic LSP repo map and mission resume;
- `b87feb9` end-to-end harness eval runner with hidden tests;
- `58eccb3` managed background processes and the Processes panel;
- `9780d81` read-only LSP bridge: diagnostics, definition, references, hover and symbols;
- `8030f1a` terminal-cat app icon: multi-size ICO in the exe and live window;
- `908a925` polish: toast feedback, copy buttons, shortcuts and accessibility;
- `504a13f` shell stop: running tool cards have Stop and kill command trees;
- `ac4d4ec` mobile Android v1: detection, adb device/build/install/launch/
  logcat/UI/screenshot tools and the Mobile panel;
- `4ca2573` subagent surfaces: persisted transcripts, Agents panel, worktree
  Diff/Apply/Remove, server-slot detection and the PASS-only review gate;
- `ac4d4ec` mobile Android v1: detection, adb device/build/install/launch/
  logcat/UI/screenshot tools and the Mobile panel;
- `da062fe` panic-settled background children + final sizes;
- `1f4f892` parallel and background subagents: worker pool, concurrent
  worktrees, `task_status`/`task_wait`/`task_cancel`, auto-injected reports;
- `05b8f20` handoff pointer to the delegation slice;
- `ca4255c` handoff pointer to the harness slice;
- `065dbfd` harness slice: `AGENTS.md`/rules/skills, ranked repo map, fast
  check, mission features and mandatory independent review;
- `b47b6f4` HTTP/SSE MCP transport and searchable tool catalog;
- `a4e509f` REA model-facing Evidence summary and PE hardening swap;
- `07f9b2c` Blender evidence record;
- `9e6a357` REA reverse-engineering MCP preset;
- `713b119` mission contract, worktree `general` child, auto-continue and
  finish notification;
- `88f050d` regex grep, glob and repo map;
- `5310858` client-controlled writes/shell approvals, default `allow`;
- `fcc4c33` MCP tools and project policy (verified: 7 servers, 83 tools);
- `5d2714e` dead phase code removed and the build made warning-free.

Uncommitted work is unrelated: `tools/import_project_docs.py` (a docs-pack
importer) and `docs/RADICAL-HARNESS-IDEAS.md`. Leave both alone unless asked.

## What works (verified in the docs)

- Projects are folders; `.portside.json` gives `gate`, `check`, `permissions`
  (`shell`, `writes`, `mcp`, `mcp_servers`), `instructions` and quality
  commands.
- Project context: `AGENTS.md`, `.portside/rules/*.md` and skills from
  `.portside`/`.claude`/`.agents`; skill bodies load on demand through
  `skill(name)`. See `docs/HARNESS.md`.
- Tools: `read`, `write`, `edit`, `shell`, `grep` (regex/case-sensitive),
  `glob`, `repo_map` (query-ranked), `web_search`, `web_fetch`, `research`,
  `run_gate`, `quality_report`, `skill`, `task(agent=explore|review|general)`,
  `task_status` / `task_wait` / `task_cancel`, the LSP tools, the process
  tools, the browser tools, `todo` and `mission`.
- Fast check: a trusted `.portside.json` `check` command runs after writes when
  no gate ran, capped at 180 s; a failure keeps the turn open.
- Mission contract: durable goal/steps/acceptance/evidence plus numbered
  features with `passes`/`evidence`; auto-gate at the finish boundary, up to
  eight unattended continuations, and a taskbar/beep notification. A failing
  feature blocks the finish. See `docs/MISSION.md`.
- Delegation: up to 8 `task` children at once (default 4, Settings, automatic
  server-slot detection), a fair worker queue, concurrent general worktrees,
  and background `task(background=true)` with `task_status` / `task_wait` /
  `task_cancel`. Child metadata and transcripts persist; `Ctrl+Alt+A` opens the
  Agents panel with report/transcript, worktree Diff/Apply/Remove and cancel.
  Finished reports inject at the next round or appear as `subagent>` when
  idle. The review gate requires `VERDICT: PASS`. See `docs/SUBAGENTS.md`.
- Teams: `/team <goal>` or the Team tab starts a team chat. Presets are `web`,
  `app` and `review`; the host supplies roles and the model passes only goal and
  preset. Members run in phases (research, serialized writers, review) with a
  shared report board, live Team board, steering and Stop. Team interaction
  stays in the Team tab. See `docs/TEAMS.md`.
- MCP: stdio and streamable HTTP servers from `mcp.json` (headers/session IDs,
  JSON or SSE responses), `mcp__<server>__<tool>` in both chat and code,
  deny-by-src policy, and the composer `mcp` chip.
- MCP tool catalog: `mcp_tool_search` / `mcp_tool_enable` add catalog tools to
  the chat on demand; the prompt only carries the default set. See
  `docs/MCP.md`.
- REA: optional reverse-engineering MCP preset, 14 curated read-only tools,
  Settings toggle and target path. See `docs/REA.md`.
- Approvals: Settings controls writes/shell for the whole client (`allow` by
  default) and overrides project modes; session-scoped allow and project deny
  prefixes still apply.
- Rollback: `/revert`, `/redo`, `/turns`, per-turn records, sha256 guards.
- Polish: toast feedback for errors and settings, copy-answer buttons, `Ctrl+N`
  new chat, `Ctrl+L` focus composer, Escape closing panels/toasts, ARIA labels,
  live status regions, focus-visible rings and disabled-button states.
- Icon: terminal-cat face embedded in the exe and used as the live window icon;
  regenerate with `python tools/make_icon.py`.
- Memory ledger, checkpoints (`/checkpoint`, `/resume`), compaction with an
  audit record and a persistent banner.
- Browser: WebView2 split panel, tabs, comments, uploads, blocked downloads,
  network tab, viewport emulation, screenshots used as quality evidence.
- Quality gate: secrets, forbidden patterns, budgets, lint/test/audit, a11y,
  screenshots; `PASS` / `INCOMPLETE` / `FAIL`.
- Independent review: after gate/quality, a write-bearing turn must run
  `task(agent="review")` in a fresh read-only context and receive
  `VERDICT: PASS`; FAIL/UNKNOWN gets one nudge, then a checkpoint.
- Model profiles: `edge0`, `coder`, `small`, `default`.
- Mobile Android v1: detect Android/Flutter/React Native, run
  build/test/analyze, install/launch/stop/clear, read logcat, dump the UI,
  click/type/press, screenshot, and open the `Ctrl+Alt+M` Mobile panel. No
  bundled SDK, no iOS. See `docs/MOBILE.md`.
- LSP v1: lazy external language servers with `lsp_diagnostics`,
  `lsp_definition`, `lsp_references`, `lsp_hover` and `lsp_symbols`; configured
  per project or auto-detected. `repo_map` uses workspace symbols when a server
  is available. See `docs/LSP.md`.
- Mission resume: an unfinished mission in the current chat is resumed through
  the composer after boot or chat open. See `docs/MISSION.md`.
- Long-run budget: 1024 absolute rounds (384 small), no-progress stop after 32;
  auto-continue up to 32 mission turns, but only after a turn with real file,
  gate, quality or process progress. Loop guards stop an A -> B -> A file
  rewrite, four repeats of the same failing call, and a repeated Kotlin/Compose
  compatibility error after a version change; nonzero shell exits are failures.
  Duplicate answer text is stopped by the UI after four repeated lines. See
  `docs/MODEL-PROFILES.md`, `docs/MISSION.md` and the Tiel trace in
  `docs/ROADMAP.md`.
- JDK 17 is detected via `JAVA_HOME`/Microsoft/Android Studio JBR and passed to
  Gradle.
- Note app repaired: Compose Multiplatform **1.6.11** + Kotlin **1.9.23**,
  `CanvasBasedWindow` inside `onWasmReady`, `OutlinedTextField` editor and an
  upsert save. `browserDistribution` builds and add/edit/delete pass in Edge.
- Processes: named background dev servers with `process_start`, `process_logs`,
  `process_stop` and `process_list`, plus the `Ctrl+Alt+P` Processes panel. See
  `docs/PROCESSES.md`.
- Commands and agents: Markdown discovery under `.opencode` and `.portside`
  plus the global config; `$ARGUMENTS`/`$1` and `!` shell blocks for commands;
  custom subagents in the `task` tool; `/agents` and `/agent`; ordered agent
  permissions for edit/write, shell and MCP. Agent bodies load only when
  selected. See `docs/COMMANDS-AGENTS.md`.
- Evals: `tools/eval_run.py` copies a fixture, runs it through the real app,
  scores a hidden test and records gate/turns/tools/tokens/duration. See
  `docs/EVAL.md`.

## Known problems

1. **`mcp.json` can be BOM-prefixed.** PowerShell saves it that way. The client
   now tolerates the BOM and logs a parse error instead of silently disabling
   every server; keep that behavior when touching `src/mcp.rs`.
2. **Servers can be alive but useless.** `trellis` needs TRELLIS-Studio on
   `127.0.0.1:7860`; `blender` needs Blender open with the addon server. A
   server that fails to start contributes no tools.
3. **Edge0 runs long.** The 1024-round absolute ceiling plus a 32-round
   no-progress checkpoint keep a long turn bounded; auto-continue can run up to
   32 mission turns. Compaction is still a single blocking call.
4. **Reviewer evidence is bounded on purpose.** A reviewer keeps its twelve
   newest tool results and must report after eight tool rounds. A workspace that
   needs more evidence gets `UNKNOWN`, not an endless re-read loop.
5. **The old client crash is unreproduced.** No dump was found. If it recurs,
   inspect `%LOCALAPPDATA%\llm-client\logs\app.log`,
   `%LOCALAPPDATA%\llm-client\logs\server-8081.log` and Windows Event Viewer.

## Next, in order

1. **Long-horizon team orchestrator**: a durable task graph, background runner,
   resume after app restart and a supervisor loop that turns failed reviews into
   new bounded tasks. Design: `docs/TEAM-ORCHESTRATOR.md`. The current team is
   still one synchronous tool call that returns one report.
2. **Physical Android device pass**; the fake-adb loop passes, but real
   rendering, logcat and performance still need hardware.
3. **LSP rename/code actions/formatters**; diagnostics and navigation exist.
4. **Grow the eval matrix** to 20–50 tasks and record real-model baselines.
5. **Deeper semantic map**: LSP symbol ranking is in; tree-sitter/PageRank and
   symbol-aware search across files are next.
6. **Worktree merge conflict handling**; Diff/Apply/Remove exists, but Apply
   refuses a dirty main tree and has no three-way UI.
7. **Per-child model/profile and live token counts** in the Agents panel.
8. **Mission queue**: unfinished missions resume on boot/chat open; a queue
   that runs multiple missions while the parent chat stays idle is next.
9. **iOS via remote Mac/CI**; local iOS on Windows is not possible.
10. **REA provider setup and evidence UI**; the preset exposes 14 core tools and
    a target path, but deep native analysis still needs Hopper/Ghidra/IDA.

## Rules

- Keep the binary under 30 MB: no Electron, Node sidecar, Playwright or bundled
  Chromium.
- Writes and commands are controlled by Settings (`allow` by default); `ask` /
  `deny` there, and project deny prefixes, still apply. Diffs stay reviewable
  and undo stays.
- A harness fix gets a deterministic test; a model change gets a behavioural
  eval.
- `blender-addon` is a separate product. Do not touch it.
- Do not hand-edit `projects.json`; the UI owns the list.
