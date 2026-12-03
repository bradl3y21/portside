# Portside Progress and Roadmap

Status date: 2026-12-03

- Release: **12.60 MB** of a **30 MB** budget, `target\release\llm-client.exe`
- Tests: **186 passed, 5 ignored** (`cargo test`)
- Eval: `python-fix` **GATE PASS** on edge0/small/default and **Tiel coder**;
  Tiel Blender **near-pass**; Edge0 Blender **GATE PASS**
- Harness: approvals, mission contract, auto-gate, regex/glob/ranked repo_map,
  worktree general child, parallel/background subagents with a live panel, merge
  UI, slot detection, Android device loop and mobile panel, todo, exploration,
  thought timeline, gate repair, MCP, project skills, fast check, feature
  contract and a PASS-only review gate validated

Portside is a lightweight native Windows client for local models: one small
Rust executable and the WebView2 runtime Windows already has. It is a coding
console with reviewable tools, not an IDE.

## Current architecture

- **Core:** `src/main.rs`, `src/chat.rs`, `src/server.rs`, `src/edge0.rs`,
  `src/gguf.rs`, `src/hf.rs`, `src/settings.rs`, `src/store.rs`, `src/docs.rs`,
  `src/projects.rs`, `src/workspace.rs`, `src/search.rs`, `src/torrent.rs`.
- **Web shell:** `src/web/` (`mod.rs`, `app.rs`, `voice.rs`) plus `ui-web/`
  (`index.html`, `app.js`, `app.css`). Release embeds the UI; debug reads it
  from disk.
- **Tabs:** Chat, Voice, Models, Settings, plus a split Browser/Files panel
  (`docs/BROWSER-TAB.md`). The panel is resizable and agent-driven.
- **Projects:** a project is a folder. The registry is
  `%LOCALAPPDATA%\llm-client\projects.json`; chats live under
  `%LOCALAPPDATA%\llm-client\projects\<id>\chats`. Old flat chats are migrated
  into the first project.
- **Workspace:** coding tools are scoped to the active project folder. Paths
  outside it, `..`, symlink escapes and common secret files are refused.
- **Code tools:** `read`, `write`, `edit`, `shell`, `grep` with OpenCode-style
  semantics, plus `web_search`, `web_fetch` and `research` by default in code
  mode. Writes and commands follow the client Settings policy (`allow` by
  default); an `ask` result shows a diff or command before it runs, and project
  deny prefixes still block.
- **Review:** tool calls and results are cards under the assistant turn; patch
  cards render diffs; code fences render with a copy button. Each tool round
  keeps its own thought chip and reasoning, interleaved with the tools it
  produced, instead of showing only the latest thought.
- **Undo:** per-write snapshots under `%LOCALAPPDATA%\llm-client\undo`, loaded
  on restart; `/undo` removes a created file or restores old content.
- **Context:** `/context` budget inspector; compaction; `@file` pins; tool
  result and tool-argument caps keep prompts small. The request view also
  prunes old tool results to one-line stubs while the stored transcript keeps
  the full text; every gate result is preserved.
- **Task state:** the `todo` tool keeps a per-chat list, persists it under
  `projects/<id>/todos`, and injects the current list into every request.
- **Delegation:** `task` launches a read-only `explore` child with a fresh
  context. Up to two children run in parallel; only the compact report enters
  the parent transcript. See `docs/SUBAGENTS.md`.
- **Local docs:** versioned `manifest.json` + `docs.jsonl` packs under
  `%LOCALAPPDATA%\llm-client\docs`, loaded once per process with in-memory BM25.
  `docs_search`/`docs_read`/`docs_sources` are available to the parent and the
  explore child. Blender 5.2 official API + installed modules are installed.
  See `docs/BLENDER-PACK.md` and `docs/LOCAL-KNOWLEDGE-HUB.md`.
- **Planning:** `/plan` toggles a read-only planning phase. Automatic
  Scout -> Build -> Verify -> Review is not implemented.
- **Model behavior:** Edge0 gets its model-default sampling (no temperature
  override) and no per-thought token cap. `/think` turns reasoning off. A
  progress budget keeps a productive turn going and stops only after 32
  no-progress rounds (16 with a steer, 16 more with a checkpoint). Visible
  elapsed clock, Stop and a partial-summary fallback bound the turn; a
  reasoning-repeat detector is advisory only.
- **Loop protection:** the turn stops with a checkpoint when a file returns to
  a content hash it had two writes earlier (A -> B -> A), when the same failing
  shell or write call repeats four times, or when the same Kotlin/Compose
  compatibility error returns after a version change. A nonzero shell exit is a
  failure, not a success. The UI also cuts a duplicated answer after four
  repeated substantial lines.
- **Research:** code mode always includes `web_search`, `web_fetch` and
  `research(query)`, which searches and reads the top pages with citations.
- **System prompt:** an opt-in Settings textarea appended after the built-in
  prompt. Empty by default; intended for model-specific guidance, not as the
  default fix.

## Completed milestones

- [x] GGUF metadata, HF search/download, sha256 verification.
- [x] Supervisor: hardware-aware expert cache, Job Object, health, logs,
      running state.
- [x] SSE chat with reasoning split, tok/s and first-token stats.
- [x] wry/WebView2 shell, streaming chat pane, tabs, models, settings.
- [x] Haru-4B voice tab, WebRTC audio, reference clip, stop/hangup fixes.
- [x] Code mode v1: read/list/search, patch approval/diff, command approval,
      timeout/process-tree kill, undo.
- [x] Plan mode, tool cards, code-block copy, context inspector, compaction.
- [x] New files, multi-file patches, persistent undo, empty-workspace state.
- [x] Project/folder system, native folder picker, per-project chats.
- [x] Bug fixes: quoted `cmd` paths, empty assistant turns, context blow-up
      from full patches, disappearing tool cards, settings BOM handling.
- [x] OpenCode-aligned build agent: standard `read`/`write`/`edit`/`shell`/
      `grep`, build prompt, single all-tools loop, no forced phases.
- [x] Edge0 profile: no temperature override, no per-thought cap, high step
      ceiling, advisory repeat status, parallel shell batch implementation.
- [x] Code-mode research by default (`web_search`, `web_fetch`, `research`).
- [x] System-prompt setting (opt-in, empty default).
- [x] Crash fix: boundary-safe reasoning guard, `panic = "unwind"`, and
      mid-turn history snapshots after every tool round.
- [x] Approval wait fix: approvals block until the user answers (no 300 s
      auto-reject); Stop rejects every pending approval and closes the panel.
- [x] Reopened chats rebuild tool cards from persisted tool calls and results,
      so the evidence is visible again after a restart.
- [x] Compaction fix: a no-thinking summary request, validation that refuses an
      empty summary, keeping the last *user* turns instead of arbitrary message
      pairs, an estimator that counts tool-call arguments, a persistent
      "Compacting context" banner with elapsed time, and health events that no
      longer overwrite the compaction status.
- [x] Compaction mid-turn fix: a chat with one long agent turn can now be cut
      (request + last 24 messages, never starting on an orphan tool result).
      A no-op reports "nothing to compact"; an empty legacy summary is dropped
      on the next rebuild.
- [x] Project config and verification gate: `.portside.json` (P0 slice A).
      The `run_gate` tool runs the project's fixed command, parses pass/fail
      tokens, treats a traceback as failure even on exit 0, logs full output,
      and nudges the model once after writes. There is no auto-run or UI editor
      yet. See `docs/PROJECT-CONFIG.md`.
- [x] Checkpoints and resume (P0 slice B): a deterministic brief is written
      after every turn and at the progress-budget stop (gate result, files,
      commands, last error, next step). `/checkpoint`, `/resume` and `/resume
      new` use it without replaying the full chat. See `docs/CHECKPOINT.md`.
- [x] Mission contract (2026-12-02): durable mission JSON with goal, steps,
      acceptance and evidence; the `mission` tool; automatic gate at the finish
      boundary; up to eight unattended continuations; taskbar/beep notification.
      See `docs/MISSION.md`.
- [x] Code intelligence (2026-12-02): regex and case-sensitive grep, real glob
      paths, `glob` and `repo_map` tools for the parent and read-only children.
- [x] Worktree delegation (2026-12-02): `task(agent="general")` creates a
      detached git worktree, runs a write-capable child, and returns the diff
      summary and path for parent review. See `docs/SUBAGENTS.md`.
- [x] REA reverse-engineering preset (2026-12-02): optional external MCP
      server, 14 curated read-only tools, Settings toggle and target path.
      Verified with `inspect_pe_imports` on the release exe. See `docs/REA.md`.
- [x] MCP HTTP transport and tool catalog (2026-12-02): streamable HTTP with
      headers/session IDs and JSON or SSE responses; `mcp_tool_search` /
      `mcp_tool_enable` expose catalog tools per chat without bloating the
      prompt. Verified against a local HTTP MCP server. See `docs/MCP.md`.
- [x] Harness slice (2026-12-02): `AGENTS.md` + `.portside/rules` in the prompt,
      progressive-disclosure skills with a `skill(name)` tool, a query-ranked
      `repo_map`, a trusted fast `check` after writes, mission features with a
      `passes`/`evidence` contract that blocks the finish, and a mandatory
      independent `task(agent="review")` after gate/quality. See
      `docs/HARNESS.md`.
- [x] Delegation slice (2026-12-02): configurable parallel `task` children
      (default 4, cap 8), a fair worker queue, concurrent general worktrees,
      background `task(background=true)` with `task_status` / `task_wait` /
      `task_cancel`, and automatic report injection at the next round or when
      idle. See `docs/SUBAGENTS.md`.
- [x] Delegation surfaces (2026-12-02): persisted child metadata and transcripts,
      the `Ctrl+Alt+A` Agents panel with live status and transcript, worktree
      Diff/Apply/Remove, automatic worker slots from `/props`/`/health`/`/slots`,
      and a finish gate that requires `VERDICT: PASS`. See `docs/SUBAGENTS.md`.
- [x] Custom commands and agents (2026-12-03): Markdown discovery under
      `.opencode` and `.portside`, `$ARGUMENTS`/`$1`..`$9`, `!` shell blocks,
      command `agent`/`model`, `/agents` and `/agent`, custom subagents in the
      `task` tool, agent system/steps/profile overrides, and ordered agent
      permissions for edit/write, shell and MCP. Commands add zero idle prefill;
      agent bodies load only when selected. See `docs/COMMANDS-AGENTS.md`.
- [x] Mobile Android v1 (2026-12-02): project/toolchain detection, adb
      device/build/install/launch/logcat/UI-tree/screenshot tools, the
      `Ctrl+Alt+M` Mobile panel, and a mobile line in the quality report. No
      bundled SDK or iOS. See `docs/MOBILE.md`.
- [x] Shell stop (2026-12-02): every running tool card has a Stop button;
      `stop` kills the app's command trees by PID, including wrapper daemons
      that keep the output pipe open. This fixed the Gradle-daemon hang.
- [x] Polish pass (2026-12-02): toast feedback for errors and settings saves,
      a per-answer copy button, keyboard `Ctrl+N` / `Ctrl+L`, Escape closing
      panels/toasts, ARIA labels and focus-visible rings, and the per-card Stop
      control verified against a long `ping`.
- [x] Cat app icon (2026-12-02): a terminal-cat face, multi-size `.ico`
      embedded in the exe, and the same artwork as the live window icon. The
      asset is reproducible with `tools/make_icon.py`.
- [x] LSP v1 (2026-12-02): lazy stdio language servers per workspace; diagnostics,
      definition, references, hover and workspace symbols. Auto-detection for
      Rust, Kotlin, Python, TypeScript, Go, C/C++ and Dart, plus `.portside.json`
      overrides. `repo_map` now uses workspace symbols to rank files when a
      server is available. See `docs/LSP.md`.
- [x] Mission resume (2026-12-02): an unfinished mission in the current chat is
      resumed through the normal composer after boot or when the chat is
      opened. See `docs/MISSION.md`.
- [x] Long-run budget (2026-12-03): the fixed 64-round turn cap is replaced by a
      progress budget—1024 absolute rounds (384 small) and a stop only after 32
      rounds without a write, gate, mission, quality or process change.
- [x] JDK detection (2026-12-03): mobile builds find `JAVA_HOME`, Microsoft
      OpenJDK 17 and Android Studio's JBR, and pass `JAVA_HOME` to Gradle.
- [x] Managed processes (2026-12-02): named `process_start` / `process_logs` /
      `process_stop` / `process_list`, bounded output, process-tree stop, a
      `Ctrl+Alt+P` Processes panel and shutdown cleanup. See `docs/PROCESSES.md`.
- [x] Harness eval runner (2026-12-02): copies a fixture, opens it through the
      real app with `PORTSIDE_PROJECT`, sends the prompt via `--ask`, scores a
      hidden test and records gate/turns/tools/tokens/duration. See `docs/EVAL.md`.
- [x] Health busy fix (P0 slice C): a `/health` timeout while generating or
      compacting no longer flips the server to offline or overwrites the
      "generating" status. The pill keeps the last known model; the next idle
      poll decides an actual outage.
- [x] Compaction audit (P0 slice D): the last compaction per chat is persisted
      to the project's `compaction/` folder with status, before/after, duration,
      detail and summary preview. The composer shows a compact line and loads
      the record when the chat opens.
- [x] Session-scoped approvals (P1 slice A): the approval panel can allow a
      command or file for the rest of the app session. Keys are path- or
      command-specific; a batch needs every key allowed; switching projects or
      exiting clears the set. See `docs/APPROVALS.md`.
- [x] Project permission policy (P1 slice B): `.portside.json` supports
      `permissions.shell` / `writes` (`allow`/`ask`/`deny`) and case-insensitive
      command allow/deny prefixes. Deny wins, then allow, then the mode. Denied
      commands/writes return a clear policy error; allowed ones run without a
      panel; `ask` still uses session approvals.
- [x] Turn rollback and git view (P1 slice C): per-turn records hold their own
      applied edits; `/revert [n]` restores files in reverse with a sha256 guard,
      removes the edits from the undo list, truncates the conversation and
      rewrites the checkpoint. `/git` shows status and diff --stat. See
      `docs/ROLLBACK.md`.
- [x] Native memory ledger (P1 slice D): a per-project JSON ledger of turn
      digests and `/remember` notes, a durable `brief.md`, lexical retrieval
      with a Q rerank, and Q updates only from gate PASS/FAIL. Injected memory
      context is ephemeral and stripped after the turn; reverting a turn removes
      its digest. See `docs/MEMORY-LEDGER.md`.
- [x] Eval suite (P1 slice E): fake OpenAI SSE tests cover content, reasoning,
      split tool-call arguments, usage, the no-thinking flag and HTTP errors.
      `eval/` has a Python fix task and a README; `tools/eval_report.py`
      summarises chat files for manual model-quality runs.
- [x] Tool-call repair (P1 slice F): parse Edge0's
      `strata_rejected_tool_calls` marker and the malformed `<tool_call>` XML
      form, then send a repair prompt naming the declared tools (at most two
      attempts). The rejected call no longer silently ends the turn. See
      `docs/TOOL-REPAIR.md`.
- [x] Redo and turn list (P1 slice G): `/revert` captures a redo record with
      the history suffix, turn records, touched file contents, post-revert
      hashes and memory digests; `/redo` restores them after checking the
      history length and file hashes; `/turns` lists the rollback picker.
- [x] Shell quoting fix: commands that start with a quoted executable are
      wrapped for `cmd /C`; a regression test runs Blender `--version`.
- [x] Model profiles (Phase 2 slice A): Edge0, coder, small and default
      profiles select sampling, thinking, tool rounds, output cap, soft context
      cap and a small prompt appendix from the model label. Edge0 keeps its
      model-default sampling. An explicit `auto`/profile setting and Settings
      dropdown override the label choice. See `docs/MODEL-PROFILES.md`. 91 tests
      pass.
- [x] Tiel-Coder-35B-A3B `python-fix`: coder profile, GATE PASS, 4 tool calls,
      0 errors, ~856 tokens. One real coder-model run; the task is too easy to
      tune from.
- [x] Pre-gate research guard: after eight and sixteen consecutive tool rounds
      without a task write or gate, two warnings; after twenty-four, the
      checkpoint stop. Scratch/probe writes do not count as progress.
      Mock-validated with RESEARCHTEST and PROBETEST.
- [x] Context accounting: a spawned generic server uses the configured `--ctx`
      capped by health, not the model's native maximum. Tiel now shows
      `0 / 65536` instead of `0 / 131072`.
- [x] Local knowledge hub Phase 0: native pack loader + BM25, docs tools,
      official Blender 5.2 API pack (2,149 pages), installed-modules pack
      (180 entries) and curated 5.2 gotchas. `docs_search`/`docs_read` validated
      end-to-end on the mock.
- [x] Language/framework packs: DevDocs + Java + Markdown + HTML importers,
      **52 packs / ~345 MB** covering Python, JS/TS, Node, C, C++, Rust, Go,
      PHP, Ruby, Kotlin, Dart, Scala, R, Perl, Erlang, Elixir, Julia, Lua,
      Clojure, Zig, Nim, OCaml, Crystal, Haskell, SQL, Bash, Git, PowerShell,
      HTML/CSS, the major web frameworks, Java 25 (core + desktop), C#/.NET,
      Swift book + stdlib, Fortran, GnuCOBOL, GNUstep Objective-C, Octave,
      Blender and the two quality packs; MATLAB is link-only. Lazy loading on
      first docs call.
- [x] Live harness validation on the mock server: once/session/reject approvals,
      create_file, run_command, checkpoint, memory note, brief, revert/redo, new
      chat, default profile and the post-write nudge. Evidence in
      `docs/HANDOFF.md`.
- [x] Context discipline and delegation: old tool results are pruned in the
      request view, the `todo` ledger persists per chat and is reinjected, and
      the read-only `explore` subagent runs up to two children in parallel with
      only the report returning to the parent. See `docs/SUBAGENTS.md`.
- [x] Thought timeline: every tool round keeps its own thought, text and tools,
      interleaved in the assistant turn; reasoning is persisted per round so a
      reopened chat shows the same history.
- [x] Gate-repair context: a failed gate is highlighted in the system prompt,
      file paths are extracted from the output, a successful edit suppresses the
      nudge, and two no-edit rounds trigger one bounded edit-or-blocker message.
      `GATE PASS` clears it.
- [x] Post-write gate nudge: a successful edit without a gate run triggers one
      “call run_gate now” message after two rounds; it suppresses the generic
      test nudge. Mock-validated.
- [x] Blender addon gate PASS: the real Edge0 run moved from no edits to a test
      rewrite and addon patch after the repair nudge; the final headless gate is
      `TEST_PASS`, `AFTER min=-1.0 max=0.0`, exit 0. Residual keymap/`_MT_`
      warnings remain.
- [x] Edge0 wrote a first single-file addon, `boxcutter/__init__.py`
      (876 lines, 32,113 bytes), after research and API probes. It is not yet
      verified. It is past the import errors: `MenuItem` removed,
      `StringProperty` added, `select_all_all` fixed, `register_classes`
      replaced with per-class `register_class`. The latest headless probe
      registers Modal/Menu/Pie, but `BoxCutterTool` fails because
      `WorkSpaceTool` is not a registerable RNA type; Edge0 is probing
      `bpy.utils.register_tool`. See `docs/HANDOFF.md` for the exact state.
- [x] Documentation: `docs/ROADMAP.md`, `docs/BROWSER-TAB.md`,
      `docs/HANDOFF.md`.

## Verified

- `cargo test`: 40 passed.
- Release binary: 9.02 MB (up from 7.99 MB after switching release to
  `panic = "unwind"` for crash resilience), including the reopened-chat
  tool-card rebuild and the compaction fixes.
- Mock harness: tool cards, patch approval/apply, create-file, command
  approval, undo after restart, empty workspace, `/plan`.
- Real Edge0: streaming, tool calls, research/web search, stop, advisory repeat
  status. Parallel shell batching is implemented but not yet verified
  end-to-end.
- Not yet verified: a complete Blender addon from the simple prompt and native
  folder picker click-through. The browser tab is verified in Phase 3.

### Incident 2026-11-29: crash after long reasoning

Windows Error Reporting recorded `BEX64` / exception `c0000409` in
`llm-client.exe` at 09:08:51. Release was built with `panic = "abort"`. The
advisory reasoning guard trimmed its 16k tail with `String::drain(..cut)` at an
arbitrary byte offset; multi-byte reasoning text could split a UTF-8 character
and panic the worker, aborting the whole process.

Fixed by moving the trim to a character boundary, switching release to
`panic = "unwind"`, and saving the agent history after every tool round. The
in-memory tool history of the crashed run was not on disk and could not be
recovered; the original prompt and the workspace probe files remain.

A separate approval bug surfaced during the same run: `approve` waited 300 s
and then treated silence as a rejection, so a write that arrived while the user
was away was reported as "rejected by the user". Approvals now block until the
user answers; Stop rejects every pending approval and closes the panel.

### Incident 2026-11-29: compaction stored an empty summary

At 13:53 a manual `/compact` on the 419 KB addon chat used `max_tokens = 900`
without a thinking budget. Edge0 spent all 900 tokens in the thinking pass and
returned no answer. `compact_history` did not validate the summary, so it
stored an empty summary and replaced the history with 8 messages. The addon
file and workspace probes survived; the original chat history does not.

Fixed by `chat::complete_no_think` (summaries do not need a reasoning pass),
a 1200-token cap, a minimum-length summary check that refuses to replace the
history, splitting on the last user turns instead of message pairs, and a
persistent compaction banner with elapsed time. The health poll no longer
overwrites the compaction status.

## Known gaps and tech debt

### Blender addon status

- **GATE PASS.** The headless test exits 0 with `TEST_PASS`,
  `AFTER verts=8 min=-1.0 max=0.0`. Edge0 made the test rewrite and addon patch
  after the gate-repair nudge; three final API fixes were applied directly:
  `Matrix` tuple indexing, `ObjectModifiers.new(type)`, and the double extents
  scaling. Residual warnings: the pie idname lacks `_MT_`, and keymap
  registration is skipped on the pre-5.2 2-tuple shape. Neither is covered by
  this gate.
- The long run still needs context discipline: the resumed chat reached the
  131k context limit after 50+ tool rounds. Compaction is part of the recovery
  path. The estimator counts tool-call JSON and uses the last real prompt size;
  the first compaction attempt produced an empty summary because the model
  spent its 900-token cap thinking, fixed by `complete_no_think` and summary
  validation.
- The turn has a high absolute ceiling (1024 rounds) and a progress-based stop:
  a productive agent keeps going; 32 rounds without a write, gate, mission,
  quality or process change stops with a checkpoint. The ceiling is a safety
  net, not the normal limit.
- Read-only and mixed tool calls are still sequential; only turns where every
  call is `shell` use the parallel batch path.
- The reasoning-repeat detector is advisory. A true no-output stall relies on
  the stream timeout and Stop.

### Harness

- `AGENTS.md`, `.portside/rules/*.md` and `.portside`/`.claude`/`.agents` skills
  are loaded; the skill bodies are progressive disclosure. `.portside.json`
  carries `test`, `lint`, `build`, `check` and `instructions`.
- Permissions support client-wide writes/shell modes in Settings (authoritative
  over project modes), MCP policy, session approvals and project deny prefixes;
  resource patterns, a saved-approval UI and a command scanner are still open.
- The todo ledger is durable per chat and reinjected on every request; `/plan`
  remains manual and read-only. Automatic phase handoff is still open.
- Explore children are read-only. `general` children are write-capable and run
  in isolated git worktrees; up to `subagents.parallel` children run at once,
  blocking or background. Transcripts persist and the Agents panel shows them;
  the panel lacks live token counts and per-child model choice. See
  `docs/SUBAGENTS.md`.
- Explore can read the workspace and the web, but installed-toolchain docs
  (for example Blender's `scripts/modules`) are still outside the workspace.
  A read-only docs-root allowlist is the next leverage point.
- The mission contract auto-continues pending steps and auto-runs the gate at
  the finish boundary. Unfinished missions also resume after boot/chat open.
  Features are model-maintained and enforced at the finish; a weak `passes`
  claim is checked only by the independent reviewer.
- Search supports regex grep, glob and a ranked repo map. With an LSP server,
  the map is symbol-ranked; without one it falls back to the term/path ranker.
  A full `.gitignore`-aware walk is still open.
- The fast `check` is a trusted project command; LSP diagnostics are the
  authoritative type/error layer. LSP rename, formatting and code actions are
  still open.
- Compaction is still a single blocking model call; no chunked summary,
  background compaction or prompt-cache-aware strategy. The UI now shows a
  banner and the summary is validated, but a large chat still pays a long
  prefill.
- Deterministic stream/tool tests and `tools/eval_run.py` exist; the matrix is
  still small (two tasks) and needs real-model baselines.
- Only shell batches and `task` calls use parallel paths; other mixed tool
  calls remain sequential.
- Dead phase variables/helpers from the OpenCode-aligned rewrite
  (`scout_budget`, `phase`, `must_write`, `write_tools`, `BUILD_NUDGE`) are
  removed. Release and test builds have zero warnings (2026-12-02).
- README's engine/shell roadmap is historical; this document is the current
  client roadmap.

### Sessions and safety

- Chat sessions only: no session tabs, parallel sessions, rename,
  export/import or worktrees.
- Turn rollback exists (`/revert`, `/redo`, `/turns`); no click-to-message
  picker or project-switch dirty guard yet.
- `/git` shows status and diff --stat; no dirty-file guard, auto-commit or
  worktree isolation.
- No external-directory policy beyond the workspace boundary.

### Model profiles

- Edge0 is the only profiled model. The coder/Qwen and smaller models have not
  been tested.
- No per-model prompt variant, sampling default, step ceiling, parallelism or
  context policy. `system_prompt` is one global opt-in override.
- No per-agent/per-mode model selection (Plan vs Build).

### Extensions and surfaces

- MCP, LSP v1, the `explore`/`review` subagents, custom commands/agents and
  the browser tab exist. Agent read/web/skill rules, command background runs,
  formatters, LSP rename/code actions, headless CLI/SDK and an interactive
  terminal remain open.

## Roadmap

OpenCode V2 is the external feature target. The gap matrix and the prefill
contract are in `docs/OPENCODE-PARITY.md`; custom commands and custom agents are
the first slice. No feature may add more than **250 idle prompt tokens** unless
it is opt-in for the chat.

### Phase 0 - Stabilize Edge0 (current)

1. Durable plan/checkpoint: after exploration, write a short plan/checklist
   (files, acceptance test, risks) and carry it across turns.
2. Long-run support: high/no step cap with checkpoint/resume, background or
   queued turns, clear progress; no per-thought cap.
3. General parallel executor: independent read-only calls and batch shell in
   parallel; writes sequential; order-preserving results.
4. Project context: **[x] `AGENTS.md`, rules and skills load**; the
   `test`/`lint`/`build`/`check` config exists. Feed official docs via research.
5. Behavioral evals for Edge0: time/tokens to first write, research/tool count,
   repeat/stall rate, verification rate, final pass rate.
6. [x] Gate: the Blender addon passes the headless test. Dead phase code is
   removed and the build is warning-free.
7. [x] Gate-failure/write nudge: when `run_gate` fails and no edit has been made
   since the last failure, keep the failure at the top of the system prompt and
   inject a bounded edit-or-blocker nudge after two no-edit rounds. Live mock
   pass; the Blender run is the before/after test.

### Phase 1 - Harness credibility

- Permissions: `allow`/`ask`/`deny`, resource patterns, saved approvals,
  command scanner, external-directory policy.
- Verification loop: **[x] trusted fast `check` after writes**, **[x] LSP
  diagnostics/definition/references/hover/symbols**, verbose failures, outcome
  gate. LSP rename, formatting and code actions remain.
- Quality Gate: a second, evidence-based gate for security, bloat,
  maintainability and design/accessibility; do not let "tests pass" mean
  "done". Implemented: `quality_report` runs secrets, forbidden patterns,
  artifact/workspace/dependency budgets, lint/test/audit commands, a
  startup/memory probe, axe/Lighthouse accessibility and desktop/mobile browser
  screenshots with console/resource checks; `pass`/`fail`/`unknown`/`n/a`
  evidence, one final-answer nudge, Quality card and checkpoint field. Two packs
  (`quality-core`, `quality-web-design`) plus a read-only
  `task(agent="review")` reviewer that accepts screenshot evidence. Design: `docs/QUALITY-GATE.md`. Sources and
  build sequence: `docs/CODE-INTELLIGENCE.md`.
- Search quality: **[x] regex grep, glob and repo map**. `.gitignore`-aware
  walking and caps are the remaining piece.
- Structured compaction and a durable plan summary.
- Delegation: **[x] write-capable `general` child isolated in a worktree**,
  parallel children (default 4, configurable, server-slot auto-detection),
  background `task` with `task_status` / `task_wait` / `task_cancel`,
  automatic report injection, persisted transcripts, the Agents panel and
  worktree Diff/Apply/Remove. See `docs/SUBAGENTS.md`.
- Turn snapshots: files + conversation, `/revert`/`/redo`/`/turns` are in
  place; revert-to-message is open.
- Sessions: tabs, rename, export/import; `/git` exists, dirty guard is open.
- Eval suite: deterministic stream/tool tests and `tools/eval_run.py` (fresh
  fixture, hidden test, gate/turns/tokens/duration) are in place; grow the task
  matrix and record real-model baselines.

### Phase 2 - Model profiles

- Profile per family: prompt variant, sampling, thinking capability, step
  ceiling, parallelism, context caps, verification strictness.
  Implemented for `edge0` / `coder` / `small` / `default`; see
  `docs/MODEL-PROFILES.md`.
- Test Edge0, the coder/Qwen and small models on the same suite; record results
  and tune from evidence, not intuition. Tiel-Coder passed `python-fix` once,
  stalled on Blender at 65 messages, then looped through `probe*.py` files on a
  second attempt. With the hardened guard, a third attempt made edits and gate
  runs and reached the final `PASS`/`TEST_PASS` mismatch, then stalled. The
  Tiel Blender eval is **closed as a near-pass**; a clean unattended pass is
  backlog. The guard excluded probes and stopped the loop.
- Per-agent/per-mode model selection where VRAM and server lifecycle allow.

### Phase 3 - Browser tab

Status: **v2 implemented** (multiple tabs, comments, handoff, blocked downloads).

- [x] Embedded WebView2 child pane with URL bar, back/forward/reload,
  screenshot, DevTools and title/URL status.
- [x] Split panel with Browser and Files tabs, resize, palette and shortcuts.
- [x] Agent tools: navigate, snapshot with refs, click, type, press, eval,
  screenshot, console, scroll, wait_for, network, viewport and history.
- [x] Isolated `portside-browser` profile and external-origin approval; every
  agent action re-checks the current origin.
- [x] External-origin submit/link/Enter confirmation, in-panel Stop, and
  screenshot thumbnails in the transcript.
- [x] Downloads are cancelled and reported; uploads use `browser_upload` with
  external-origin approval.
- [x] Closing the split panel drops the child WebView and returns its memory.
- [x] Multiple independent tabs, explicit user handoff, element comments and a
  session download allow toggle.
- Keep the binary small; no bundled Chromium/Node/Playwright.

### Phase 4 - Leverage and extensions

- Reviewer/verify subagent, semantic repo map, formatters, LSP rename/code actions.
- **[x] MCP** (stdio + streamable HTTP, headers, project policy,
  `mcp__<server>__<tool>`, searchable/enableable tool catalog) with a built-in
  REA reverse-engineering preset. **[x] Project skills** (progressive
  disclosure, `.portside`/`.claude`/`.agents`); **[x] custom commands and
  agents**; a headless CLI/SDK is open; worktrees exist for `general` children.
  See `docs/COMMANDS-AGENTS.md`.
- Local knowledge hub: **[x] Phase 0** native pack store + BM25 +
  `docs_search`/`docs_read`/`docs_sources`; **50 packs / ~334 MB** covering
  common languages, major frameworks, Java desktop, Swift stdlib, PowerShell,
  Fortran, GnuCOBOL, GNUstep Objective-C, Octave and Blender; MATLAB is
  link-only. Lazy load on first docs call. Open: pack config, hashes/updates,
  docs panel and a probe-count eval. See `docs/LOCAL-KNOWLEDGE-HUB.md` and
  `docs/LANGUAGE-PACKS.md`.
- Optional external memory: evaluate Hindsight as a project-bank/pages
  service (`docs/HINDSIGHT.md`). Do not bundle it; keep the current compaction
  as the fallback.
- Interactive terminal last.

## Working agreements

- Model behavior is an input, not a defect. Prefer model profiles and harness
  capabilities over behavior changes.
- No per-thought cap. Use a loop advisory, stall timeout, Stop and checkpoints.
- A behavior change via system prompt is opt-in and a last resort.
- Every write/command follows the client Settings policy; `ask` keeps the diff
  or command reviewable, project deny prefixes still block, and undo stays.
- Keep it light: no Electron, Node sidecar, Playwright or bundled Chromium.
- Prefill is the product. New features are lazy or opt-in; measure
  `prompt_tokens` before and after and reject an idle increase over 250 tokens.
  OpenCode parity never means copying its request weight.
  The release binary budget is **30 MB**.
- Gate on outcomes and evidence, not step counts.
- Every harness fix gets a deterministic test; every model change gets a
  behavioral eval.
- Document decisions, diffs and known gaps.

## Key files

| Path | Purpose |
| --- | --- |
| `src/web/app.rs` | App state, agent loop, tools, approvals, undo, projects |
| `src/chat.rs` | Request body, stream parsing, tool schemas, compaction |
| `src/docs.rs` | Pack loader, BM25 search, read/source listing, preflight |
| `src/mcp.rs` | stdio MCP client, tool names and policy-facing schemas |
| `src/workspace.rs` | Path guards, read/list/search, documents, new files |
| `src/subagents.rs` | Background child registry, wait/cancel and report delivery |
| `src/mobile.rs` | Mobile detection and thin Android adb/emulator adapters |
| `src/lsp.rs` | Lazy stdio language servers, diagnostics and code navigation |
| `src/processes.rs` | Named background processes, logs and tree stop |
| `src/instructions.rs` | `AGENTS.md`, project rules and skill discovery |
| `src/project_config.rs` | `.portside.json`: gate, check, quality, permissions |
| `src/projects.rs` | Project registry and canonical IDs |
| `src/store.rs` | Per-project chat storage |
| `src/settings.rs` | Settings JSON, BOM tolerance, defaults |
| `src/web/mod.rs` | IPC bridge, UserEvents, asset serving |
| `ui-web/app.js` | Sidebar, transcript, tool cards, commands, settings |
| `tools/mock_openai.py` | Deterministic harness mock |
| `tools/import_blender_docs.py` | Official Blender API zip → pack |
| `tools/import_blender_modules.py` | Installed Blender modules → pack |
| `tools/import_devdocs.py` | DevDocs language/framework sets → packs |
| `tools/import_java_docs.py` | Java 25 core + desktop Javadoc → pack |
| `tools/import_swift_stdlib.py` | Swift standard library DocC → pack |
| `tools/import_markdown_docs.py` | C#/.NET, PowerShell and Swift book → packs |
| `tools/import_html_site.py` | Fortran/Octave/GNUstep/GnuCOBOL → packs |
| `tools/import_matlab_links.py` | MATLAB link-only pack |
| `docs/BLENDER-PACK.md` | Pack contents, rebuild and smoke queries |
| `docs/LANGUAGE-PACKS.md` | Installed language/framework catalog |
| `docs/CODE-INTELLIGENCE.md` | Quality/security/design/bloat sources and plan |
| `docs/QUALITY-GATE.md` | Quality gate design |
| `docs/SUBAGENTS.md` | Todo ledger, subagents, transcripts, panel and worktrees |
| `docs/MOBILE.md` | Android device loop, tools, panel and limits |
| `docs/LSP.md` | Language server config, tools, auto-detection and limits |
| `docs/PROCESSES.md` | Managed background processes and the Processes panel |
| `docs/EVAL.md` | Task runner, hidden tests and result fields |
| `tools/eval_run.py` | End-to-end eval runner |
| `assets/portside.ico` | Windows exe/taskbar icon |
| `tools/make_icon.py` | Reproducible cat icon generator |
| `docs/MISSION.md` | Mission contract, auto-gate, auto-continue and notifications |
| `docs/MCP.md` | MCP servers, naming, project policy and verification |
| `docs/HARNESS.md` | Instructions, skills, ranked map, fast check, features and review |
| `docs/REA.md` | REA reverse-engineering preset, tools, target and safety |
| `docs/BROWSER-TAB.md` | Browser/split panel design and v2 status |
| `docs/ROADMAP.md` | This document |

## Latest verification

```
cargo test        # 186 passed, 5 ignored; 0 warnings
cargo build --release
target\release\llm-client.exe  # 13,208,576 bytes (12.60 MiB) of 30 MB; 0 warnings
```

Long-run budget verified (2026-12-03): the turn now has a 1024-round absolute
ceiling and resets the no-progress clock on writes, gates, quality and process
changes; 16 idle rounds steer, 16 more checkpoint. Auto-continue requires
progress in the last turn, and the UI stops a duplicated answer after four
repeated lines. The Mobile panel reports `java: true` from the installed
Microsoft JDK 17 even before a shell PATH refresh.

Tiel loop traced (2026-12-03): Tiel was guessing a Compose Multiplatform 1.4.3
/ Kotlin version pair. Its reasoning claimed both 1.9.22 and 1.9.23 were
supported; the build rejected both. It then wrote `build.gradle.kts` back to
the exact hash it had before (`82e8f6...`), so the progress clock never
stalled. The new tool-level guards stop that A -> B -> A write after three
writes, stop four repeats of the same failing call, and stop a repeated
Kotlin/Compose compatibility error after the version numbers change. The
BUILDLOOP fixture stops after three writes with a checkpoint instead of
running to the 1024-round ceiling.

Note app repaired (2026-12-03): Compose Multiplatform **1.6.11** exists on the
Gradle Plugin Portal (1.6.3 does not) and supports Kotlin **1.9.23**, so the app
now uses that documented pair. The web entry point is `CanvasBasedWindow` inside
`onWasmReady`, the editor uses `OutlinedTextField`, and save is an upsert. The
distribution builds and add/edit/delete pass in Edge.

Harness eval verified (2026-12-02): `tools/eval_run.py python-fix` opened a
copied fixture through the real app, passed the gate (`GATE PASS`, 55 ms),
passed the hidden test, left the visible test untouched, and recorded
2 user / 6 assistant turns, 4 tools and ~1,847 tokens in 9.1 s. See
`docs/EVAL.md`.

Process manager verified (2026-12-02): `PROCTEST` started `ping -n 60`, listed
it as running, read logs, stopped the tree and listed it as stopped; no
`PING.EXE` remained. See `docs/PROCESSES.md`.

LSP verified (2026-12-02): a fake stdio server returned a diagnostic, one
definition, two references, hover text and one workspace symbol through
`LSPTEST` in the release UI. The same run returned
`Workspace map symbol-ranked ...` with `src/main.rs`. See `docs/LSP.md`.

Mission resume verified (2026-12-02): `MISSIONPAUSE` left an unfinished mission
with a failing feature; after restarting the app and opening the chat, the
harness sent the resume prompt and started the turn. See `docs/MISSION.md`.

Icon verified (2026-12-02): the release exe reports the multi-size cat icon
through `ExtractAssociatedIcon` (32x32) and the live window title bar shows it.
The artwork is generated by `tools/make_icon.py`.

Shell stop verified (2026-12-02): `SHELLSTOP` started `ping -n 120`, the
per-card Stop killed the process tree and the card settled at `done`. The
Gradle-daemon variant was cleared by killing the daemon that held the pipe.
See `docs/HARNESS.md`.

Polish verified (2026-12-02): copy-to-clipboard toast, `settings saved` toast,
`Ctrl+N` new chat, `Ctrl+L` focus composer, `Ctrl+Alt+M` mobile panel and
Escape closing it, plus ARIA-selected tabs. `cargo test`: 166 passed.

Android loop verified (2026-12-02): a fake adb emulator exercised detect,
build, install, launch, UI dump, tap, screenshot and a `VERDICT: PASS` review
through the release UI. A physical device pass is still required. See
`docs/MOBILE.md`.

Mobile panel verified (2026-12-02): it loaded `No mobile project · 0 device(s)`
with adb/emulator reported as not installed on a machine without platform-tools.
A real build/install/screenshot pass needs an Android SDK and device. See
`docs/MOBILE.md`.

Delegation surfaces verified (2026-12-02): the Agents panel listed persisted
review children after an app restart and loaded their full transcripts;
worktree Diff showed the `proof.txt` patch, Apply wrote it into a clean temp
repo, and Remove deleted the worktree; a first review `VERDICT: FAIL` was
blocked and the second review `PASS` completed the turn. See
`docs/SUBAGENTS.md`.

Delegation verified (2026-12-02): `PARTEST` started 3 `task` children within
2.5 ms and returned 3 reports; `BGTEST` spawned a background child and
`task_wait` returned its report; `BGTEST2` kept the parent working and injected
the finished report automatically at the next round. See `docs/SUBAGENTS.md`.

Harness slice verified (2026-12-02): `SKILLTEST` loaded the `deploy` skill body
through the `skill` card; `CREATETEST` ran the project `check`
(`echo CHECK_PASS`, exit 0) after the write and then auto-ran the gate
(`GATE PASS`, 56 ms); `FEATURETEST` blocked the finish while `F1` was failing
and completed only after evidence; `task(agent="review")` ran in a fresh
read-only context and returned `VERDICT: PASS`. See `docs/HARNESS.md`.

MCP verified (2026-12-02): the release exe opened the-return
(`permissions.mcp = "allow"`), reported 7 connected servers, and the request
carried 83 `mcp__*` tools in chat **and** code. Project allowlists still hid
`blender-assets` and `sozai`. A UTF-8 BOM in `mcp.json` used to disable every
server silently; it is now tolerated and a parse error is logged.
See `docs/MCP.md`.

Compaction and browser-follow (2026-12-01 09:50): context now reports the
prompt, not prompt+completion; compaction runs before every model round and its
summary request is capped at 48k chars. Verified at 31,276 / 65,536 after the
Tiel run had shown 100,409 / 65,536. Every agent browser action opens the
Browser panel. The Tiel security eval is recorded in
`evals/security-citizen-portal/RESULT.md`: no SECURITY_PASS; model stalled after
its self-authored gate produced 19 failures, many of them test-client bugs.
Current state: `README.md` and this roadmap.

Browser complete v2.0 (2026-12-01 08:40): multiple independent WebView2 tabs
with a tab strip and `browser_tabs`; explicit user handoff pauses agent tools;
element comments with click-to-comment and `browser_comment(s)`; session
download allow toggle. Live checks passed comments, handoff and two-tab
navigation.

Release browser memory v1.9 (2026-12-01 08:35): closing the split panel drops
the child WebView2; reopening creates a fresh `about:blank` page at the last
bounds. Switching tabs only hides/shows the child. Live close/reopen passed.

Vision review v1.8 (2026-12-01 08:30): `task(agent="review", images=[...])`
attaches up to two browser captures for a layout/taste review; paths are
restricted to the browser capture folder. Live mock logged the image-bearing
review and returned a `VISUAL REVIEW ... VERDICT: PASS` report.

Network tab v1.7 (2026-12-01 08:25): the split panel has Browser, Files and
Network tabs. Network lists resource status/duration/size/type/URL and console
messages, with refresh/clear. `Ctrl+Alt+N` opens it.

Browser file uploads v1.6 (2026-12-01 08:20): `browser_upload` attaches a
workspace file to a snapshot ref via CDP `DOM.setFileInputFiles`; external
origins ask first. Live run read back `index.html` from the input. Downloads
remain blocked.

Blocked downloads v1.5 (2026-12-01 08:15): WebView2 `DownloadStarting` now
cancels every download and reports `download blocked by Portside` in the
browser console; a live `data:` download link was blocked. No agent upload tool
exists yet.

Visual quality evidence v1.4 (2026-12-01 08:10): `quality_report` captures
desktop 1440x900 and mobile 375x800 screenshots when a web page is open, then
checks console errors and resources >= 400 (favicon ignored). Clean is
`visual: pass`; errors are `fail`; missing evidence is `unknown`. It is
mechanical evidence, not a taste verdict. Live report returned PASS with both
screenshot paths.

Responsive browser checks v1.3 (2026-12-01 08:05): `browser_viewport` uses
`Emulation.setDeviceMetricsOverride`; 375x800 mobile and 1440x900 desktop both
reported the expected `window.innerWidth`, with separate screenshots. Fixed
same-second screenshot filenames with an atomic sequence.

Browser controls v1.2 (2026-12-01 08:00): external-origin form submits, submit
clicks, Enter and external links ask separately (`browser-submit:<host>`); the
panel shows an agent status, dot and Stop; screenshot cards auto-open with a
thumbnail served through a scoped `browser_image` IPC. Upload/download policy
and multiple tabs remain.

Browser hardening v1.1 (2026-12-01 07:55): the child uses the isolated
`portside-browser` WebView2 profile; non-local origins prompt through the
approval panel and every agent action re-checks the current origin. Added
`browser_scroll`, `browser_wait_for` and a Performance-API `browser_network`,
plus an agent-control status line/dot. Live runs verified a 905 ms wait, a CSS
network entry, console capture and an external-origin denial. Still open: form
submit/upload approval, download policy, in-panel Stop, multiple tabs.

Embedded browser v1 (2026-12-01 07:40): WebView2 child pane in a resizable
Browser/Files split panel, URL bar, back/forward/reload, screenshot, DevTools,
Ctrl+Alt+B/F, Ctrl+K palette and a file search/preview tab. Agent tools:
`browser_navigate`, `browser_snapshot` (text + `eN` refs), `browser_click`,
`browser_type`, `browser_press`, `browser_eval`, `browser_screenshot`,
`browser_console` and `browser_nav`. Live mock `BROWSERTEST` loaded a local page,
typed `world`, clicked, evaluated `"hello world"` and captured a PNG. No
Chromium bundle; the binary grew ~0.2 MB. Still open: dedicated profile,
allowlist/approvals, network panel, scroll/wait_for, agent-control strip and
destroying the pane to release memory.

Quality gate second slice (2026-12-01 07:20): lint/test/audit now execute from
`quality.lint`/`test`/`audit` and report exit codes; `max_dependencies` compares
the manifest count with a local baseline and reports the delta; `perf` prints
`STARTUP_MS`/`RSS_MB` for startup and memory budgets; `a11y` parses axe or
Lighthouse JSON and counts contrast violations. The model gets one bounded nudge
if it tries to finish after a gate pass without a report; the checkpoint records
`## Quality` and the transcript renders a PASS/FAIL/INCOMPLETE Quality card.
`task(agent="review")` adds a read-only reviewer. `quality-web-design` (**2,901
docs / 4.8 MB**) adds MDN accessibility, GOV.UK components/patterns and web.dev
accessibility/design. Live mock `QUALITYNUDGETEST` logged the nudge, then
`quality_report: PASS` with all checks executed. Still open: browser
screenshots/responsive states, vision review, project docs pack and dependency
trend history.

Quality report first slice (2026-12-01 07:05): `quality-core` (**1,947 docs /
6.9 MB**) from OWASP ASVS/Top 10/Cheat Sheets, WCAG 2.2, APG, Google style
guides, Rust API guidelines, Effective Go, web.dev and 12-Factor. The
`quality_report` tool scans secrets, forbidden patterns and artifact/workspace
budgets, returns `pass`/`fail`/`unknown`/`n/a` with evidence, and reports
`FAIL`/`INCOMPLETE`/`PASS`. Live mock `QUALITYTEST` on a temp project found the
fake AWS key, the forbidden `eval(`, and the size-budget failure; the config
file does not self-match its own forbidden list. `docs_search` smoke queries
resolve quality-core for SQL injection, XSS, focus visible, performance budgets
and input validation. Lint/test/audit execution, a Quality card, the checkpoint
field and browser-based design checks remain open.

Local knowledge hub Phase 0 (2026-12-01 06:30): **52 packs / ~345 MB** -
Blender 5.2 official API, installed modules, DevDocs language/framework sets
(Python, JS/TS, Node, C, C++, Rust, Go, PHP, Ruby, Kotlin, Dart, Scala, R, Perl,
Erlang, Elixir, Julia, Lua, Clojure, Zig, Nim, OCaml, Crystal, Haskell, SQL,
Bash, Git, HTML/CSS, React/Vue/Angular/Svelte, Django/Flask/Express), plus
Java 25 core + desktop, C#/.NET, Swift book + stdlib, PowerShell, Fortran,
GnuCOBOL, GNUstep Objective-C and Octave; MATLAB is link-only. Two quality packs
(`quality-core`, `quality-web-design`) add the evidence corpus. Lazy load on
first docs call; full index builds in ~46 s. `docs_search`/`docs_read` resolve
identifiers across every language pack; live mock `DOCSTEST` logged
`docs_hit True`.

Fresh Tiel run (2026-12-01 04:55): the hardened guard gave two warnings, no
probe files, gate feedback and several edits. Tiel stalled at the final
`PASS`/`TEST_PASS` mismatch; the one-line fix made the gate pass. The stronger
verified addon was restored.

Context check (2026-12-01 05:10): Tiel at `--ctx 65536` now shows
`0 / 65536`, not the model's native 131k. The spawned-server accounting bug is
fixed.

Tiel Blender probe loop (2026-12-01 04:35): the eight-round nudge fired, but
Tiel wrote `probe*.py` files and looped until stopped. The guard now excludes
scratch paths and has two warnings plus a 24-round checkpoint stop.

Pre-gate research guard (2026-12-01 04:40): `RESEARCHTEST` and `PROBETEST`
both carried the nudge; `PROBETEST` proved probe writes do not reset it.
Details in `docs/HANDOFF.md`.

Tiel-Coder-35B-A3B `python-fix` (2026-12-01 00:50): coder profile, GATE PASS,
4 tool calls, 0 errors, ~856 tokens. Read both files, edited only `calc.py`,
ran the gate and stopped. One run; the task is too easy to tune from.

Tiel Blender attempt (2026-12-01 01:15): 65 messages, no gate run, no edits,
then idle. The passing addon was restored. This produced the pre-gate research
guard.

Pre-gate research guard (2026-12-01 01:35): nine read-only mock requests;
request 9 carried the edit-or-blocker nudge. A write/gate resets the streak and
the nudge does not stack. Details in `docs/HANDOFF.md`.

Blender gate **PASS** on the real addon (2026-11-30 17:40): after the repair
nudge, Edge0 rewrote the test and patched the addon; three direct Blender 5.2
API fixes completed the build. Final headless result: `TEST_PASS`, exit 0,
`AFTER verts=8 min=-1.0 max=0.0`. Residual pie/keymap warnings are documented
in `docs/HANDOFF.md`.

Live post-write nudge pass on the mock server (2026-11-30 17:20): a successful
edit followed by two non-gate rounds produced one “call run_gate now” message
and suppressed the generic test nudge. Details in `docs/HANDOFF.md`.

Live gate-repair pass on the mock server (2026-11-30 14:45): request 2 carried
`Active gate failure`; after two no-edit rounds, request 3 carried the injected
repair nudge. The nudge is bounded, suppressed by a successful edit, and
cleared by `GATE PASS`. Details in `docs/HANDOFF.md`.

Live thought-timeline pass on the mock server (2026-11-30 14:10):
`THOUGHTEST` rendered 3 thought chips, 3 reasoning blocks and 2 tool cards, and
the same history survived closing and reopening the app. Details in
`docs/HANDOFF.md`.

Live subagent pass on the mock server (2026-11-30 11:15): `TODOTEST` wrote and
persisted a todo list and the next request carried it; `SUBTEST` returned only
the child report, with no child read in the parent history; `SUBTEST2` ran two
children within 1 ms of each other and both finished together. Details in
`docs/SUBAGENTS.md`.

Live harness pass on the mock server (2026-11-30 10:30): create_file and
run_command approvals (`apply`), allow-for-session, reject, checkpoint, memory
note, brief, revert/redo, new chat, `default` profile and the post-write nudge
all worked. No tool errors. Details and evidence paths are in `docs/HANDOFF.md`.

The Blender addon gate is now **PASS**. Edge0’s run still spent too long
researching, but the gate-repair nudge produced the first edit and the
post-write nudge is now in place to force verification after edits. The
remaining addon warnings are the pie `_MT_` idname and the pre-5.2 keymap
2-tuple; neither is covered by the headless gate. See `docs/HANDOFF.md` for the
exact state and next moves.
