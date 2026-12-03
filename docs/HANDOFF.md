# Session Handoff â€” Portside / Blender Addon Stress Test

> **Current state:** see `docs/HANDOFF-CURRENT.md` (2026-12-01). This file is the
> historical session log.

Date: 2026-11-29 14:45 (updated 2026-12-01 05:35)  
Branch: `web-port` (checkpoint)  
Release: **10.05 MB** of a **30 MB** budget, `target\release\llm-client.exe`  
Tests: **97 passed** (`cargo test`)  
App: **closed** (last PID 4568; Edge0 was healthy before shutdown)

## What this session was

A stress test of Portside: a lightweight native Rust/WebView2 client for local
models. The task was to let **Edge0** build a BoxCutter-style Blender 5.2 addon
from a simple prompt, then verify it with a headless Blender test.

Constraints that still apply:

- Use Edge0; do not switch to a coding model.
- Keep the app light: no Electron, Node sidecar, Playwright or bundled Chromium.
- No per-thought cap, no temperature override; behavior changes are a last resort.
- Do not run Tandem reviews.
- Continue the existing context-rich chat rather than starting over.

## Current state

- The app is alive and responsive. `app.log` has only `web start`; `exit.log`
  is empty. A detached watcher records the exit code if the process dies.
- Chat: `chat-1795940538.json`, **96.3 KB / 101 messages**. The title is the
  recovery prompt. It contains the addon test loop.
- Addon: `%USERPROFILE%\Documents\src\blender-addon\boxcutter\__init__.py`,
  **32,113 bytes / 876 lines**.
- Test: `%USERPROFILE%\Documents\src\blender-addon\test_headless.py`,
  67 lines. It imports/registers the addon, creates a cube, calls
  `boxcutter_apply(..., 'CUT', ...)`, and checks that the cut removed the
  +X half.
- The addon is past the earlier import errors:
  - unused `MenuItem` import removed;
  - missing `StringProperty` import added;
  - `select_all_all` -> `select_all`;
  - `bpy.utils.register_classes` replaced with a per-class loop.

### Latest headless probe

```text
REG_OK BoxCutterModal
REG_OK BoxCutterMenu
Warning: 'boxcutter_pie' does not contain '_MT_' with prefix and suffix
REG_OK BoxCutterPie
REG_FAIL BoxCutterTool
ValueError: register_class(...): expected a subclass of a registerable RNA
type (WorkSpaceTool does not support registration)
```

Edge0 wrote a new `probe.py` to inspect `bpy.utils.register_tool`,
`bpy.utils.unregister_tool` and `bpy.types.Tool`, and was thinking/running it
when this handoff was written.

## Gate status (as of 14:45; see 15:55 update at the end)

**Not passed yet.** Blockers:

1. `BoxCutterTool` cannot be registered with `bpy.utils.register_class`.
   Use `bpy.utils.register_tool` (check the Blender 5.2 signature), or drop the
   WorkSpaceTool from registration and rely on the modal operator and keymap.
2. `BoxCutterPie` has a `bl_idname` without `_MT_`; rename it to something like
   `BOXCUTTER_MT_pie` to silence the warning and follow Blender's menu naming.
3. `test_headless.py` must actually pass. Blender exits **0** even when a
   Python script raises an uncaught exception, so the test should wrap its body
   in `try/except` and call `sys.exit(1)` on failure. Do not trust exit code 0
   alone; read the output for `TEST_PASS`.

## Harness fixes completed in this session

- **Crash:** the reasoning guard split a UTF-8 character with
  `String::drain(..cut)` under `panic = "abort"` (`BEX64`, `c0000409`).
  Fixed with a boundary-safe trim, `panic = "unwind"`, and a history snapshot
  after every tool round. 40 tests pass.
- **Approvals:** `approve` used a 300 s `recv_timeout` and turned silence into
  a rejection. It now blocks until the user answers. Stop rejects every pending
  approval and sends `approval_closed` so the panel hides.
- **Tool cards:** reopening a chat rebuilds tool cards from persisted tool calls
  and results instead of showing only user turns and final answers.
- **Compaction:**
  - `chat::complete_no_think` so a summary request cannot spend its whole
    output budget thinking and return nothing.
  - 1200-token cap, minimum-length validation; an empty/short summary is
    rejected and the original history is left untouched.
  - Keeps the last **3 user turns**, not arbitrary message pairs, so the request
    that started the turn is preserved.
  - Estimator counts tool-call JSON and uses the last real prompt size, so
    compaction triggers before the 131k wall.
  - Permanent â€œCompacting context...â€ banner with spinner and elapsed timer;
    health events no longer overwrite the compaction status.
  - Send is disabled during manual compaction; the backend also rejects sends.
- **Documentation:** `docs/ROADMAP.md` and `docs/BROWSER-TAB.md` cover the
  verified state, gaps, roadmap and the planned embedded WebView2 browser.

## Incident: the 419 KB addon chat was lost

At 13:53 a manual `/compact` used `max_tokens = 900` without a thinking budget.
Edge0 spent all 900 tokens thinking and returned no answer. `compact_history`
did not validate the result, so it stored an empty summary and replaced the
419 KB history with 8 messages.

- The addon file and all workspace probe files survived.
- The old chat messages are **not recoverable**.
- The same chat was recovered with a focused message naming the exact headless
  errors. Its current title is that recovery prompt.
- Do not claim the original context was preserved.

## Important harness quirks

- Tool-call arguments over 1200 characters are replaced in history with
  `<omitted from history; N bytes>`. The model can lose large file bodies and
  once copied that placeholder into `probe12.py` (which then failed its syntax
  sensor). The real file is on disk; use `read` to inspect it.
- `python_sensor` only runs `py_compile`; it does not import Blender modules.
  Only a real Blender headless run catches missing `bpy` names or registration
  errors.
- Blender `--background --python` returns 0 on an uncaught exception. The test
  must catch and exit nonzero; inspect stdout/stderr for `TEST_PASS`.
- Compaction is a single blocking model call. On a large chat it pays a long
  prefill. The banner shows elapsed time, but there is no chunked/background
  compaction yet.
- The app's health poll runs every 2 seconds; the compaction status is preserved
  only while `App.compacting` is true. The automatic compaction path sets it via
  `status_event` on â€œcompacting context...â€.

## Next moves

1. Read the current `probe.py` result and fix `BoxCutterTool` registration.
   Try:
   ```python
   bpy.utils.register_tool(BoxCutterTool)
   # unregister with bpy.utils.unregister_tool(BoxCutterTool)
   ```
   If the tool API is awkward, remove `BoxCutterTool` from `register()` and
   `unregister()`; the modal operator, menu and keymap are the core feature.
2. Rename `BoxCutterPie.bl_idname` to a name containing `_MT_`.
3. Harden `test_headless.py`:
   ```python
   import traceback, sys
   try:
       main()
   except Exception:
       traceback.print_exc()
       sys.exit(1)
   ```
   and make sure `sys.exit(1)` is reached on a failed bbox assertion.
4. Run the test and fix the cut path if needed. The current assertion expects
   the cube's bounding box to start at x > 0.49 after removing the +X half.
5. When the test passes, update `docs/ROADMAP.md` and
   `%USERPROFILE%\Documents\raea\portside\projects\brand\plan.org`, then
   commit. There has been no commit since the checkpoint.
6. Optional: exercise the new compaction banner with a synthetic 4-user-turn
   chat or the mock server. The code is built and unit-tested, but the banner
   has not been visually exercised.
7. Future option: **Hindsight** (agent memory) is evaluated in
   `docs/HINDSIGHT.md`. It is a Python/Postgres service with a 1.4-4.5 GB image
   and an LLM extraction pipeline, so it is not a drop-in for a 9 MB client.
   The promising part is project **pages/mental models** as durable briefs.
   Do a bounded spike against the Blender chat before writing any integration;
   keep the current compaction as the fallback.

## Commands and paths

```powershell
# tests / build
Set-Location 'C:\src\portside'
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test
& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release
# target\release\llm-client.exe  (9.02 MB)

# app / server processes
Get-Process llm-client
Get-NetTCPConnection -LocalPort 8000 -State Listen
# stop: Stop-Process -Name llm-client -Force
# then taskkill /PID <port-owner> /T /F

# logs and chat
%LOCALAPPDATA%\llm-client\logs\app.log
%LOCALAPPDATA%\llm-client\logs\server-8000.log
%LOCALAPPDATA%\llm-client\logs\exit.log
%LOCALAPPDATA%\llm-client\projects\f909293db5f238d4\chats\chat-1795940538.json

# addon / test
%USERPROFILE%\Documents\src\blender-addon\boxcutter\__init__.py
%USERPROFILE%\Documents\src\blender-addon\test_headless.py
%USERPROFILE%\Documents\src\blender-addon\probe.py

# Blender
C:\PROGRA~1\BLENDE~1\BLENDE~1.2\blender.exe --background --factory-startup `
  --python "%USERPROFILE%\Documents\src\blender-addon\test_headless.py"

# launch hooks used in this session
C:\AI\continue_probe.js
C:\AI\build_probe.js
C:\AI\compact_build_probe.js
C:\AI\recovery_probe.js
C:\AI\watch_portside.ps1
```

## Key source files

| Path | Purpose |
| --- | --- |
| `src/web/app.rs` | Agent loop, approvals, compaction, tools, persistence |
| `src/chat.rs` | Request body, streaming, `complete_no_think` |
| `src/workspace.rs` | Path guards, read/list/search, documents |
| `src/projects.rs` | Project registry |
| `src/store.rs` | Per-project chat storage |
| `src/settings.rs` | Settings JSON |
| `src/web/mod.rs` | IPC bridge, panic/exit logging, event loop |
| `ui-web/app.js` | Transcript, tool cards, compaction banner, events |
| `ui-web/index.html` | Compaction banner markup |
| `ui-web/app.css` | Banner/spinner styles |
| `docs/ROADMAP.md` | Verified state, gaps, roadmap |
| `docs/BROWSER-TAB.md` | Embedded WebView2 browser design |
| `docs/HINDSIGHT.md` | Agent-memory evaluation, optional future backend |
| `tools/mock_openai.py` | Deterministic harness mock |

## Working agreements

- Model behavior is an input, not a defect. Prefer harness capabilities over
  behavior changes.
- No per-thought cap; use a loop advisory, stream timeout, Stop and checkpoints.
- A system-prompt behavior change is opt-in and a last resort.
- Every write/command is reviewable and approved; undo stays.
- Keep it light: no Electron, Node sidecar, Playwright or bundled Chromium.
  The release binary budget is 30 MB.
- Gate on outcomes and evidence, not step counts.
- Every harness fix gets a deterministic test; document decisions and failures.
- Do not run Tandem reviews in this project.

## Update â€” 2026-11-29 15:55

The gate is **half complete**. The addon now imports and registers; the cut
assertion has not been reached. The work was not done in one uninterrupted
session: the original chat was lost, the recovery chat hit the tool-round limit,
and the remainder moved to a new chat. That is a finding of the stress test, not
a one-session pass. The app and the addon are still working.

Current blockers (verified with Blender 5.2.2):

1. `BoxCutterPie.bl_idname` is `boxcutter_pie`; it needs `_MT_` (e.g.
   `BOXCUTTER_MT_pie`).
2. `KEYMAP_DATA` uses the pre-5.2 2-tuple shape. Blender 5.2's
   `bpy_extras.keyconfig_utils.addon_keymap_register` takes
   `(name, {"space_type", "region_type"}, {"items": [(idname, args, None)]})`.
   Verified: `("3D View", VIEW_3D/WINDOW, boxcutter.menu, key "D")` registers
   and unregisters cleanly.
3. `test_headless.py` reads `Object.bounding_box`; Blender has `bound_box`.
   It also needs a `try/except -> sys.exit(1)` wrapper: Blender exits 0 even on
   an uncaught Python exception.

Resolved since 14:45:

- `BoxCutterTool` now registers with `bpy.utils.register_tool` (and unregisters
  with `unregister_tool`); `register()` reaches `REGISTER_OK`.
- A bracket error in `KEYMAP_DATA` stopped the module importing; fixed.
- The `BoxCutter keymap skipped: not enough values to unpack (expected 3, got
  2)` message is the old data shape, not a Blender fault.

Compaction fix (harness):

- A chat with a single long agent turn could never compact: the split required
  more than three user turns. Added a mid-turn cut that keeps the request plus
  the last 24 messages, never starts on an orphan tool result, reports
  "nothing to compact" when no cut exists, and drops an empty legacy summary.
- 44 tests pass. The app was rebuilt and restarted with the fix; the empty
  summary in the Blender chat is replaced on the next successful `/compact`.

## P0 slice A â€” 2026-11-29 18:00

Implemented `.portside.json` project config and a `run_gate` tool. The gate
runs the project's fixed command, requires the configured pass token, treats a
traceback as failure even on exit 0, writes the full output to a log under the
project's local data, and nudges the model once after a write. The Blender
project now has `.portside.json` pointing at `test_headless.py`; it correctly
reports FAIL on the current `bounding_box`/traceback state.

50 tests pass, release is 9.50 MB. Details: `docs/PROJECT-CONFIG.md`.

Next P0: checkpoint/resume at the 64-round cap, then the health "busy" fix and
compaction audit. The app is closed, so the client can be rebuilt freely.

## P0 slice B â€” 2026-11-29 18:40

Added deterministic checkpoints and resume. A checkpoint is written after every
turn and at the 64-round cap, with the goal, gate result, files, commands, last
error and next step. `/checkpoint` writes one; `/resume` injects it into the
current chat; `/resume new` starts a fresh chat from it without the old
transcript. No LLM call is involved.

53 tests pass; release is 9.53 MB. Details: `docs/CHECKPOINT.md`.

Still open in P0: the health "busy" fix and a compaction audit panel. The
64-round cap remains hard but is now resumable; auto-continue is not enabled.

## P0 slice C â€” 2026-11-29 23:30

Fixed the false offline state. A health probe timeout while the engine is
generating or compacting is now treated as transient: `ready` keeps its last
value, the "generating" status is not overwritten by "ready :port", and the
next idle poll decides whether the server is actually gone. This removes the
"server not running" pill from the long-prefill screenshot.

54 tests pass; release remains 9.53 MB. Remaining P0: the compaction audit
panel. The app is still closed.

## P0 slice D â€” 2026-11-29 23:50

Completed the compaction audit. Every manual or automatic compaction writes a
record with status, before/after, duration, detail and summary preview to the
project's `compaction/<chat>.json`; opening a chat reloads it. The composer
meter row shows the last result, including a warning-colored `failed` state, and
the tooltip carries the detail and summary preview.

55 tests pass; release is 9.57 MB. P0 is complete. The app is still closed.

## P1 slice A â€” 2026-11-30 00:20

Added session-scoped approvals. The approval panel now has "allow for session"
next to apply/reject. Keys are `write:<path>`, `edit:<path>` or
`shell:<command>`; a batch is skipped only when every key is already allowed.
The set is in memory, clears on project switch and app exit, and Stop still
rejects every pending approval. Project-level allow/ask/deny policies are the
next permissions slice.

56 tests pass; release is 9.58 MB. See `docs/APPROVALS.md`.

## P1 slice B â€” 2026-11-30 04:50

Added the project permission policy. `.portside.json` now supports
`permissions.shell` / `permissions.writes` (`allow`, `ask`, `deny`) and
case-insensitive command prefixes in `permissions.allow` / `deny`. Deny wins
over allow and over the default mode. Denied commands/writes return a clear
policy error; allowed ones run without a panel; `ask` still uses session
approvals. Batch shell calls are decided per job: allowed jobs run, ask jobs
share one panel, denied jobs are refused. The Blender project config now allows
read-only commands and `py_compile`, denies destructive prefixes, and keeps all
writes at `ask`.

59 tests pass; release is 9.60 MB. The app is still closed.

## P1 slice C â€” 2026-11-30 05:20

Added turn rollback. A turn record is created before the user message with the
history position, and every applied edit is appended to it as a self-contained
undo entry. `/revert [n]` restores the turn's files in reverse, removes the
edits from the session undo list, truncates the conversation, rebuilds the
transcript and rewrites the checkpoint. `/git` shows a read-only status and
diff --stat. The sha256 guard refuses to overwrite a file changed outside the
agent; `/undo` also removes that edit from its turn record. Compaction clears
turn records because message indices change.

62 tests pass; release is 9.65 MB. No `/redo` yet; the app is still closed.

## P1 slice D â€” 2026-11-30 05:45

Added the native project memory ledger and brief. Turn digests and
`/remember` notes live in `projects/<id>/memory/memory.json`; `brief.md` is the
durable project brief. Before a send, the top four memories by
`0.5 * lexical + 0.5 * q` are injected with the brief in an ephemeral context
that is stripped after the turn. Gate PASS/FAIL updates Q (1.0/0.2, alpha 0.2);
UNKNOWN and no-gate turns leave Q unchanged. Reverting a turn removes its
digest. `/memory`, `/brief`, `/brief set` and `/remember` are available.

80 tests pass; release is 9.72 MB. The app is still closed.

## P1 slice E â€” 2026-11-30 06:00

Added the eval suite. Deterministic SSE tests start a local fake OpenAI server
and cover content, reasoning, split tool-call arguments, usage, the no-thinking
flag and HTTP error propagation. The model-quality layer is `eval/README.md`
plus a `python-fix` fixture and `tools/eval_report.py`, which summarises turns,
tool calls, gate results, errors and approximate tokens from saved chats. There
is no automatic task runner yet.

80 tests pass; release remains 9.72 MB. The app is still closed.

## P1 slice F â€” 2026-11-30 06:10

Added tool-call repair. `chat::stream_turn` now parses Edge0's
`strata_rejected_tool_calls` marker from the last SSE chunk, and the agent
detects a malformed `<tool_call><function...` form when no call parsed. In
either case it sends a repair prompt naming the declared tools, resets the
answer and retries, at most twice per turn. A rejected call no longer silently
ends the turn. Tests cover the marker and the prompt.

80 tests pass; release is 9.74 MB. The app is still closed.

## P1 slice G â€” 2026-11-30 06:30

Finished rollback with `/redo` and `/turns`. `/revert` now saves a single redo
record per chat: history suffix, turn records, touched file contents,
post-revert hashes and the removed memory digests. `/redo` refuses if the
history length or a file hash changed, then restores files, conversation,
turns, memories and undo entries and rewrites the checkpoint. `/turns` lists
the user turns with edit counts for choosing `/revert N`. A new send, `/clear`,
another revert or a successful redo invalidates the slot.

80 tests pass; release is 9.80 MB. The app is still closed.

## Phase 2 slice A â€” 2026-11-30 07:05

Added model profiles: `edge0`, `coder`, `small` and `default`, auto-selected
from the model label (Edge0 first). A profile sets temperature, thinking
capability, tool-round budget, output cap, soft context cap for compaction,
whether the verify nudge is used, and an optional prompt appendix. Edge0 keeps
model-default sampling and 64 rounds; coder uses 0.2/48; small forces no-think
and uses 24 rounds, 8k output and a 32k soft context cap. The profile is shown
in the server detail.

80 tests pass; release is 9.81 MB at that checkpoint. The app is still closed.

## Phase 2 slice B â€” 2026-11-30 07:50

Added the explicit profile override and Settings UI. `settings.profile` is
`auto` by default; `edge0`/`coder`/`small`/`default` win over label detection.
The Settings page has a model-profile dropdown, saved through the normal
settings path and applied immediately via recompute. A profile can now be
tested on a model whose name would auto-select another one.

80 tests pass; release is 9.84 MB. The app is still closed.

## Eval run â€” 2026-11-30 08:00

Ran the `python-fix` task through the real app with Edge0 and the auto profile
(â†’ edge0). A temp copy of the fixture was used with writes and shell allowed;
the repository fixture was untouched. Result:

```text
GATE PASS
1 user Â· 6 assistant Â· 6 tool calls
read:3  edit:1  shell:1  run_gate:1
0 tool errors Â· ~818 tokens
```

The app settings and project registry were restored to the blender-addon
project afterwards. The Blender eval task was not run in this pass.

## Profile comparison â€” 2026-11-30 08:40

Ran the same `python-fix` task under `small` and `default`, with a fresh fixture
each time. All three profiles reached GATE PASS:

| Profile | User | Assistant | Tools | Errors | Tokens~ | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| auto â†’ edge0 | 1 | 6 | 6 | 0 | 818 | readÃ—3, edit, shell, gate |
| small | 2 | 4 | 4 | 0 | 824 | one empty-response retry |
| default | 1 | 4 | 4 | 0 | 772 | fastest / most economical |

One run each; the task is too easy to separate the profiles on correctness.
`small` forced no-think on Edge0 and needed the empty-retry path. The Blender
task remains the long, high-value eval. Settings and projects were restored;
the app is closed.

## Blender eval â€” 2026-11-30 09:30

Ran the real addon project with the auto â†’ Edge0 profile, writes temporarily
allowed so approvals could not stall it. The first attempt exposed a gate-runner
bug: `cmd /C` stripped the leading quote from the quoted Blender path
(`'C:\Program' is not recognized`). Fixed by wrapping commands that start with a
quoted executable in an extra quote pair; a regression test runs
`blender.exe --version`. That is the 80th test.

The second run got the real gate evidence and then failed to act on it:

```text
GATE FAIL
1 user Â· 25 assistant Â· 41 tool calls Â· 7 errors Â· ~18,995 tokens
shell:29  read:11  run_gate:1  edits/writes:0
```

Edge0 saw the `bounding_box` traceback, then spent the rest of the run reading
Blender keymap internals. It never edited `test_headless.py` or the addon, and
the gate stayed at the same failure. The run was stopped after ~36 minutes; it
had not reached the 64-round cap.

The addon/test files are unchanged (mtime 11/29), `.portside.json` was restored
to writes/shell ask, and the app is closed. This is the original stress-test
failure mode reproduced under the eval framework: the harness gives correct
evidence, but the model over-researches and does not write.

## Harness validation â€” 2026-11-30 10:30

Ran the real app against the deterministic mock server on a temporary project,
with project permissions set to `ask` so every write and command needed
approval. Two scripts covered the feature sequence, then a fresh app session
covered reject.

| Check | Result | Evidence |
| --- | --- | --- |
| create_file approval ("apply") | pass | tool card and `tmp/nested/new-test.txt` |
| command approval ("apply") | pass | `echo run-ok` returned exit 0 |
| allow for session | pass | the next two identical commands ran with no approval panel |
| reject | pass | tool result: `command rejected by the user; nothing was run` |
| revert + redo | pass | redo restored the created file; redo refuses to overwrite a created file that still exists, so revert had removed it |
| checkpoint | pass | `checkpoints/chat-*.md` carries goal, gate, files and next step |
| memory note | pass | `memory.json` contains `harness validation marker` |
| brief | pass | `memory/brief.md` contains `Harness validation brief` |
| new chat | pass | a second chat was created and persisted |
| profile `default` | pass | the request carried no `enable_thinking` and no reasoning budget |
| post-write verification nudge | pass | injected after the create_file turn, as designed |

The mock log shows five requests across the feature sequence, all with
`tools=True`, `cap=32768`, and no thinking flags under the `default` profile.
No chat recorded a tool error.

Not validated live in this pass: compaction, `/resume` from a checkpoint, and
the gate-failure/write nudge (not implemented). Compaction and resume remain
unit-tested only. The app was closed, the mock stopped, and the original
settings and project registry were restored from
`%LOCALAPPDATA%\llm-client\Temp\opencode\harness-backup`.

The harness is credible enough to build on. The remaining behavioral problem is
specific: Edge0 does not write after a correct gate failure. That needs the
gate-failure/write nudge, not another broad feature.

## Todo, pruning and explore subagents â€” 2026-11-30 11:30

Implemented the first context-discipline slice:

- **Pruning:** `request_view` keeps the newest four tool results in full and
  every gate result, and replaces older results with a one-line stub. The
  persisted chat, checkpoints and UI keep the full outputs.
- **Todo:** the `todo` tool enforces one `in_progress` item, caps the list at
  12, persists it under `projects/<id>/todos/<chat>.json`, and appends the
  current list to every request.
- **Explore child:** the `task` tool starts a fresh-context child with
  `read`, `grep` and the web tools only. It has no write, edit, shell, gate,
  todo or nested task. It runs six rounds and returns one report.
- **Scheduler:** up to two children per parent turn, run in scoped threads;
  non-task calls in the same turn stay sequential. Stop cancels children.

Live mock validation, temp project, default profile:

| Check | Result |
| --- | --- |
| `TODOTEST` | todo card/result and `todos/chat-*.json` |
| todo reinjection | parent follow-up request logged `todo True` |
| `SUBTEST` | one `task` call; parent received only `SUBAGENT REPORT` |
| child isolation | no child `read` result in the parent chat |
| `SUBTEST2` | two children started within 1 ms and finished together |
| child tools | child request used a workspace `read` |

`cargo test`: **97 passed**. Release: **10.05 MB**. The original settings and
project registry were restored from `%LOCALAPPDATA%\Temp\opencode\eval-backup`
(the second setup run had overwritten the harness backup with temp settings;
the setup script now refuses to do that). The app is closed and the mock is
stopped.

Not in this slice: persisted child transcripts, background children, a
write-capable `general` child, external docs roots and a visible subagent
panel. See `docs/SUBAGENTS.md`.

## Thought timeline — 2026-11-30 14:10

Assistant turns now keep every thought round instead of only the latest one.
Each completed round stores its reasoning, text and the tools that followed it;
the next round starts a new thought. Reopening a chat rebuilds the same
timeline from the persisted assistant messages, which now carry reasoning and
thought duration.

Live mock validation (`THOUGHTEST`):

```text
thoughts=3  reasonings=3  tools=2
texts=first thought | second thought | final thought
```

The same counts and texts were rebuilt after closing and reopening the app and
opening the saved chat. `cargo test`: **97 passed**. Release: **10.05 MB**. The
test app was closed, the mock stopped, and the original settings/project
registry were restored.

## Gate-repair state — 2026-11-30 14:45

The last failed gate is now an active repair context, not one buried tool
result:

- `run_gate` FAIL/UNKNOWN stores a 2.4k-char failure block, extracts
  `File "..."` paths, and appends `Active gate failure ...` to the system
  prompt on later requests.
- A successful write marks `wrote_since` and suppresses the nudge until the
  gate is rerun.
- After **two tool rounds with no successful write**, the harness injects one
  bounded repair message: edit an implicated file or state a concrete blocker.
  A nudge resets the quiet-round counter; two nudges per failure are allowed.
- `GATE PASS` clears the block and the counters.
- `run_gate` still uses the project's configured command; the nudge never
  invents a shell command.

Live mock validation (`GATEFAILTEST`, gate command `python fail_gate.py`):

```text
request 2: gate True  nudge False   # active failure in the system prompt
request 3: gate True  nudge True    # injected after two no-edit rounds
```

The chat persisted the nudge before the final assistant turn. `cargo test`:
**97 passed**. Release: **10.05 MB**. The test app was closed, the mock stopped,
and the original settings/project registry were restored.

This is the harness behavior the Blender eval needs; the real before/after is
one Blender run, not another synthetic scenario.

### Post-write gate nudge — 2026-11-30 17:20

The Blender run exposed the next gap: after editing the addon at 16:30, Edge0
went back to research and never reran the gate. The harness now tracks a
successful edit that has not been verified by a gate run; after two further
tool rounds it injects:

> You changed files and have not rerun the gate. Call run_gate now and report
> the exact PASS/FAIL result.

It fires once per edit, clears on `run_gate`, and suppresses the generic
“run the narrowest test” nudge so the model does not receive three overlapping
instructions. Mock `POSTWRITETEST` confirmed the post-write nudge and the
remaining gate reminder; `cargo test`: **97 passed**.

## Blender gate PASS — 2026-11-30 17:40

The real resumed run with Edge0 produced the behavior change we needed:

- 16:01 gate FAIL; the active failure was kept in the system prompt.
- 16:03 the repair nudge fired.
- 16:12 Edge0 rewrote `test_headless.py` (bound_box + exception wrapper).
- 16:16 the gate reran, now exiting 1 instead of 0.
- 16:18 and 16:24 further repair nudges fired.
- 16:30 Edge0 patched `boxcutter/__init__.py`.

The run then went back to research instead of rerunning the gate, which is why
the post-write nudge above was added. The final passing gate also required
three direct API fixes after the run:

- `mathutils.Matrix` no longer accepts tuple indexing; both matrix builders now
  construct a 4x4 row matrix.
- `ObjectModifiers.new()` now requires the modifier type; the boolean modifier
  is created with it and the read-only `type` assignment was removed.
- `_box_mesh` and `_box_matrix` were both scaling the extents; `_box_mesh` is
  now a unit cube and the matrix carries the extents.

Final headless gate:

```text
exit 0
BEFORE verts=8 min=-1.0 max=1.0
AFTER  verts=8 min=-1.0 max=0.0
CUT_REMOVED_X_GT_0 True
UNREGISTER_OK
TEST_PASS
```

Residual warnings, not covered by this gate:

- `boxcutter_pie` has no `_MT_` in its `bl_idname`.
- The keymap data is still the pre-5.2 2-tuple shape, so keymap registration is
  skipped.

The addon and test changes are left in place. `.portside.json` permissions were
restored to `ask`, the app/mock/strata processes are closed, and settings point
back at the blender-addon project. `cargo test`: **97 passed**. Release:
**10.05 MB** of the 30 MB budget.

## Tiel coder eval — 2026-12-01 00:55

Ran the same `python-fix` suite on the real coder model, not Edge0 forced into
the coder profile:

- model: `%USERPROFILE%\models\Tiel-Coder-35B-A3B\Tiel-Coder-35B-A3B-UD-IQ3_XXS.gguf`
- profile: `coder` (explicit), 65,536 context
- temp fixture, writes/shell allowed, one run

```text
GATE PASS
1 user · 4 assistant · 4 tool calls · 0 errors · ~856 tokens
read:2  edit:1  run_gate:1
```

Tiel read `calc.py` and `test_calc.py`, changed only `calc.py`
(`return a - b` → `return a + b`), ran the gate, and stopped with the PASS
evidence. No retry and no empty turn. The task is too easy to separate profiles
on correctness, but the coder profile now has one real-model pass. Repeated
runs, the real small model and Blender on Tiel remain open.

Settings and the project registry were restored; the app and its llama-server
were closed. Phase 2 is still **not complete**: profile definitions exist, but
real-model coverage and tuning are only starting.

## Tiel Blender attempt — 2026-12-01 01:15

Restored the original failing addon and ran the same Blender prompt on Tiel
(`coder`, 65,536 context) to compare with Edge0.

Tiel used the todo tool and read the addon in chunks, but after **65 messages**
it had not run the gate and had not edited a file. The model then went idle:
the llama-server CPU stopped advancing and the chat stopped updating. The run
was stopped after ~20 minutes.

This is a distinct failure from Edge0’s over-research-after-gate-failure:

- The gate-repair nudge could not fire because the gate was never run.
- The post-write nudge could not fire because no edit was made.
- Nothing capped the read-only streak.

The known passing addon/test was restored from
`%LOCALAPPDATA%\Temp\opencode\blender-tiel-passing-backup`; settings and
permissions were restored.

## Pre-gate research guard — 2026-12-01 04:40

Added and hardened the missing convergence guard:

- Track consecutive tool rounds with no successful **task** write and no gate
  run.
- After **8 read-only rounds**, inject the first edit-or-blocker message.
- After **16**, inject a second and final warning.
- After **24**, set the round budget so the existing checkpoint path stops the
  turn instead of looping forever.
- A real write or gate run resets the streak. Scratch files (`probe*`,
  `scratch*`, `debug*`) do **not** count as progress.
- It is suppressed when a gate-repair or post-write nudge already fired in the
  same round, so instructions do not stack.

Live mock `RESEARCHTEST`: nine read requests; request 9 logged
`research_nudge True`, and the chat persisted the nudge.

Live mock `PROBETEST`: nine `probe*.py` writes; request 9 still logged
`research_nudge True`. Before the scratch-file fix, those writes would have
reset the streak.

`cargo test`: **97 passed**. Release: **10.05 MB**. App/mock closed; settings
restored.

## Fresh Tiel Blender attempt — probe loop — 2026-12-01 04:35

The fresh Tiel run started from the original failing addon with the research
guard active. The guard fired at eight rounds, but Tiel ignored it and began
creating `probe.py`, `probe2.py` … `probe12.py`. Each probe write was treated
as progress and reset the guard, so it kept looping.

The run was stopped after 33 messages. The probe files were removed, the known
passing addon/test was restored, and the guard now excludes scratch paths. This
is the first real test of the guard against a model that actively works around
it; the next fresh Tiel Blender run is still open.

## Fresh Tiel run with hardened guard — 2026-12-01 04:55

Started again from the original failing addon. This time:

- The eight-round research warning fired; no probe files were created.
- The sixteen-round second warning fired.
- Tiel ran the gate at 04:37 (`GATE FAIL`).
- It made several test/addon edits and gate runs between 04:46 and 04:47.
- It correctly diagnosed the last mismatch: its test printed `PASS` while the
  gate requires `TEST_PASS`.
- It then stalled before applying that one-line fix.

Changing the token to `TEST_PASS` made the gate pass:

```text
ORIG_DIMS <Vector (2.0000, 2.0000, 2.0000)>
TEST_PASS
exit 0
```

Tiel’s rewritten test was weaker than the verified version (it dropped the
vertex/result checks), so the stronger passing addon/test was restored from
`blender-tiel-passing-backup`. The harness did its job — no probe loop, two
warnings, gate feedback and edits — but Tiel stalls at the final consistency
step. This evaluation is **closed as a near-pass**; a clean unattended Tiel pass
is backlog, not a blocker.

## Context accounting fix — 2026-12-01 05:10

The fresh Tiel run also exposed a real context bug. Tiel was launched with
`--ctx 65536`, but the generic `/health` endpoint reported the model’s native
`max_context` (131072). The app trusted that value, so the compaction threshold
was 82% of 131072 (~107k), well past the server’s real 65k limit. The turn ran
out of context without compacting in time.

Fix: a spawned generic server uses the configured `settings.ctx`, capped by the
health value. Adopted/external servers still trust health; Edge0 still uses its
own reported context.

Live check with Tiel at 65,536:

```text
0 / 65536
0 / 65536 (0%)
```

`cargo test`: **97 passed**. Release: **10.05 MB**. App and llama-server closed;
settings restored.

## Local knowledge hub Phase 0 — 2026-12-01 05:35

Implemented the native docs core and installed two real Blender packs.

- `src/docs.rs`: `manifest.json` + `docs.jsonl`, in-memory BM25, identifier
  tokenization, title/tag boosts, snippets, line-numbered reads and source
  lists. Packs load once per process from
  `%LOCALAPPDATA%\llm-client\docs`.
- `docs_search`, `docs_read`, `docs_sources` are offered in the parent agent and
  the read-only explore child. They are read-only and take no approvals.
- `tools/import_blender_docs.py` consumes the official
  `blender_python_reference_5_2.zip` (95.3 MB download). It produced 2,149 pages
  (9.3 MB) plus curated 5.2 gotchas.
- `tools/import_blender_modules.py` indexes installed `bpy_extras`,
  `bl_keymap_utils` and `bpy` source into 180 entries (0.4 MB), covering
  internal APIs missing from the public reference.
- `tools/import_devdocs.py` consumes the DevDocs `docs.json` catalog and
  per-set `db.json`. The installed catalog is now **50 packs / ~334 MB**:
  Python, JavaScript, TypeScript, Node, C, C++, Rust, Go, PHP, Ruby, Kotlin,
  Dart, Scala, R, Perl, Erlang, Elixir, Julia, Lua, Clojure, Zig, Nim, OCaml,
  Crystal, Haskell, SQL, Bash, Git, PowerShell, HTML, CSS, React, Vue, Angular,
  Svelte, Express, Django, Flask and Blender, plus Java 25 (core + desktop),
  C#/.NET, the Swift book + stdlib, Fortran, GnuCOBOL, GNUstep Objective-C and
  Octave; MATLAB is link-only.
  See `docs/LANGUAGE-PACKS.md`.
- `tools/import_java_docs.py` (Javadoc), `tools/import_swift_stdlib.py` (Apple
  DocC), `tools/import_markdown_docs.py` (C#/PowerShell/Swift book) and
  `tools/import_html_site.py` (Fortran/Octave/GNUstep/GnuCOBOL) close the
  remaining language gaps.
- Docs are lazy: manifests are scanned at startup; the BM25 index loads on the
  first `docs_*` call. The full 334 MB catalog takes ~42 s to build once.
- Remaining limits: MATLAB official content is link-only; Apple's official
  Objective-C docs are replaced by GNUstep.

Evidence:

```text
Object.bound_box: 1 -> blender-5.2/portside/gotchas
addon_keymap_register: 2 -> blender-modules-5.2/bpy_extras/keyconfig_utils.py#addon_keymap_register
WorkSpaceTool: 3 -> blender-5.2/bpy.types.WorkSpaceTool
```

Live mock `DOCSTEST`: `docs_search` returned the pack results, `docs_read`
returned the curated guide, and the next request logged `docs_hit True`.
`cargo test`: **97 passed**. Release: **10.05 MB**. App/mock closed; settings
restored.

Phase 0 remains open on project-level pack config, pack hashes/updates, a docs
panel, and a Blender before/after probe-count eval. See
`docs/LOCAL-KNOWLEDGE-HUB.md`, `docs/LANGUAGE-PACKS.md` and
`docs/BLENDER-PACK.md`.

## Code intelligence research — 2026-12-01 06:45

Wrote `docs/CODE-INTELLIGENCE.md` with the source catalog, licenses and build
plan for the quality/security/design/bloat layer.

Can be packaged locally:

- **Security:** OWASP ASVS 5.0, Top 10 and Cheat Sheets (CC BY-SA 4.0), CWE
  (MITRE terms), NIST SSDF (public/fair use). CERT is link/metadata. Semgrep
  community rules are internal-use only and must not be redistributed; CodeQL
  queries are MIT.
- **Design/accessibility:** WCAG 2.2, WAI-ARIA APG (W3C document license), MDN
  accessibility (CC BY-SA), web.dev/Core Web Vitals (CC BY 4.0), GOV.UK Design
  System (OGL v3/MIT). Material/Carbon/HIG are link/metadata unless reviewed.
- **Code quality:** Google style guides (CC BY 3.0), Microsoft .NET docs
  (CC BY 4.0), Rust API guidelines (MIT/Apache), Effective Go (BSD), PEP 8,
  Google code review, 12-Factor/C4 (check licenses).
- **Bloat/tooling:** Lighthouse (Apache 2.0), axe-core (MPL 2.0), cargo
  audit/bloat, npm/pip audits, size-limit, depcheck/knip.
- **Books/papers:** metadata/link by default; owned books go into a private
  `personal` pack via Docling.

Architecture: `quality-core` packs + `quality_report` scorecard + a read-only
reviewer subagent + a Quality card. Checks cover secrets, dependency audit,
forbidden patterns, binary/bundle/dependency delta, startup/memory, axe/
Lighthouse/contrast/keyboard/states/responsive screenshots, lint/warnings/
tests/dead code. `unknown` is not a pass; waivers are explicit.

Build order: Phase A quality corpus and citations; Phase B `quality_report` and
budgets; Phase C web design checks plus reviewer; Phase D optional repo/symbol
map. The first code slice is in the next section.

## Quality report first slice - 2026-12-01 07:05

Implemented the first code-intelligence gate, built on the `quality-core` pack
(**1,947 docs / 6.9 MB**): OWASP ASVS 5.0, Top 10 and Cheat Sheets, WCAG 2.2,
WAI-ARIA APG, Google style guides, Rust API guidelines, Effective Go, web.dev
and 12-Factor.

- `QualityConfig` in `src/project_config.rs`: `artifact`, `max_artifact_mb`,
  `max_workspace_mb`, `forbidden`, `lint`, `test`, `audit`.
- `quality_report` in `src/web/app.rs`: scans text files up to 512 KB and skips
  `.git`, `node_modules`, `target`, `dist`, `build`, `.next`, `__pycache__`,
  `.venv`, `venv` and `coverage`.
- Checks: secrets (AWS, GitHub, Google, `sk-`, private-key markers), forbidden
  patterns (case-insensitive; the declaring `.portside.json` is skipped),
  artifact size, workspace size, lint/test/audit configuration and web
  accessibility readiness.
- Statuses: `pass`, `fail`, `unknown`, `n/a`. `unknown` is not a pass; `n/a`
  means not applicable or not configured. Verdict is `FAIL` if any check fails,
  `INCOMPLETE` if any is unknown, otherwise `PASS`.
- Wiring: offered in non-plan code mode, capped at 6,000 chars for the model,
  and the system prompt says to call it after `run_gate` passes and to report
  unknown checks honestly.

Live mock `QUALITYTEST` on a temp project with a fake AWS key, `eval(` and a
tiny artifact budget:

```text
quality_report: FAIL
- secrets: fail - 1 finding(s)   app.py:1: AWS access key
- forbidden: fail - 1 finding(s) app.py: eval(
- artifact_size: fail - 0.00 MB > 0.00 MB budget
- workspace_size: pass - 0.00 MB <= 1.00 MB budget
- lint/tests/audit/accessibility: n/a
```

The first run exposed a false positive: `.portside.json` matched its own
forbidden list. The scanner now skips the config file and a regression test
covers it. `docs_search` smoke queries resolve `quality-core` for SQL injection,
Cross Site Scripting, Focus Visible, performance budget and input validation.

`cargo test`: **105 passed, 2 ignored**. Release: **10.09 MB** of the 30 MB
budget. The live test app and mock are closed and settings/projects were
restored from `%LOCALAPPDATA%\Temp\opencode\quality-live-backup`.

Still open: execute configured lint/test/audit commands (currently `unknown`),
dependency-count delta, startup/memory budgets, Quality card and checkpoint
field, browser axe/Lighthouse and contrast checks, read-only reviewer, and the
`quality-web-design` pack.

## Quality gate second slice - 2026-12-01 07:20

Closed the five open quality items:

1. **Executed checks.** `quality.lint`, `quality.test` and `quality.audit` now
   run in the workspace with `command_timeout` (default 180 s). Evidence is the
   exit code plus the last output line; non-zero exits fail.
2. **Dependencies and performance.** `max_dependencies` counts direct entries in
   `Cargo.toml`, `package.json`, `pyproject.toml`, `requirements.txt` or
   `go.mod` and compares with a baseline under
   `%LOCALAPPDATA%\llm-client\quality\<hash>.json`, reporting the delta. A
   `quality.perf` probe prints `STARTUP_MS=...` and `RSS_MB=...`, checked against
   `startup_ms` and `max_rss_mb`.
3. **Card, checkpoint and final-answer gate.** The transcript renders
   `quality_report` as a Quality card with a PASS/FAIL/INCOMPLETE badge. The
   checkpoint carries a `## Quality` section and a next step. If the model
   finishes after a gate pass without a report, one bounded `QUALITY_NUDGE` is
   injected.
4. **Accessibility and reviewer.** `quality.a11y` runs an axe or Lighthouse JSON
   command; violations fail and axe `color-contrast` findings are counted. A
   missing command leaves a web project `unknown`. `task(agent="review")` is a
   fresh-context read-only reviewer with read, grep and the local docs; it
   returns `VERDICT: PASS|FAIL|UNKNOWN` with `path:line` findings and cannot
   edit or run commands.
5. **`quality-web-design` pack.** 2,901 docs / 4.8 MB from MDN accessibility
   guides and learning path, GOV.UK Design System components and patterns, and
   the web.dev accessibility and design courses. The HTML importer now ignores
   page chrome before `<main>` and uses the body only when a page has no main
   region.

Live mock `QUALITYNUDGETEST`, temp project with a passing gate:

```text
request 1: tools 0  -> run_gate
request 2: tools 1  -> answer without quality
request 3: nudge seen True -> quality_report
request 4: quality_final PASS
```

The report ran every configured check:

```text
quality_report: PASS
- dependencies: pass - 2 <= 2 direct dependencies; Cargo.toml
- lint: pass - exit 0; LINT_OK
- tests: pass - exit 0; TEST_PASS
- dependency_audit: pass - exit 0; AUDIT_OK
- performance: pass - startup 120 ms <= 500 ms; rss 64.0 MB <= 256.0 MB
- accessibility: pass - 0 axe violations
```

The checkpoint recorded the same result and the transcript stored the card with
`ok: true`.

Catalog is now **52 packs / ~345 MB**. `docs_search` smoke queries resolve
`quality-web-design` for accessible name, skip link, media queries and button
component, and `quality-core` as before.

`cargo test`: **112 passed, 2 ignored**. Release: **10.13 MB** of the 30 MB
budget. Live app and mock are closed; settings/projects were restored from
`%LOCALAPPDATA%\Temp\opencode\quality-live2-backup`.

Still open: browser screenshots and responsive states, vision review for taste,
a project-docs pack (`project:<path>`), dependency trend history beyond the last
baseline, and self-measured startup/memory without a project probe.

## Embedded browser and split panel - 2026-12-01 07:40

Built the browser OpenCode-style: chat on the left, a resizable right panel with
Browser and Files tabs, and a command palette. No Chromium bundle; it is the
WebView2 already on Windows.

- **Native pane.** `wry::WebViewBuilder::build_as_child` creates a second
  WebView2 inside the app window. The UI measures `#browser-host`, sends CSS
  pixels plus `devicePixelRatio`, and Rust calls `set_bounds` in physical
  pixels. The child is hidden on other tabs and shown again on Browser.
- **Toolbar.** URL bar, back/forward/reload, screenshot, DevTools and a status
  line with title/URL. `Ctrl+Alt+B`, `Ctrl+Alt+F`, `Ctrl+K` and the `panel` chip
  control the split. The splitter width persists in localStorage.
- **Files tab.** Searches `workspace_files`, previews through `workspace_read`,
  and inserts the path into the composer.
- **Palette.** `Ctrl+K` lists Browser panel, Files panel, Close split panel and
  Focus chat, matching the OpenCode command-palette feel.

Agent tools, all offered in code mode:

| Tool | Result |
| --- | --- |
| `browser_navigate` | load and wait for the page, normalize localhost to http |
| `browser_snapshot` | page text plus up to 80 interactive elements with `eN` refs |
| `browser_click` | click a ref, return URL/title |
| `browser_type` | set value, fire input/change, optional submit |
| `browser_press` | key event to the focused element |
| `browser_eval` | evaluate an expression, return JSON |
| `browser_screenshot` | PNG via `ICoreWebView2::CapturePreview` |
| `browser_console` | captured errors, warnings and rejections |
| `browser_nav` | back, forward or reload |

Live mock `BROWSERTEST` against a local page:

```text
browser navigated to http://127.0.0.1:8794/
browser typed into e1
browser clicked e2 at http://127.0.0.1:8794/ (Browser Test)
browser eval: "hello world"
browser screenshot saved: ...\llm-client\browser\shot-1796110224.png
browser_result_ok True
```

The first run exposed two real bugs, both fixed:

- the initial `about:blank` load consumed the navigation waiter, so
  `browser_navigate` reported `about:blank`; the load handler now ignores blank
  loads;
- `browser_eval` wrapped the input as statements without a `return`, so
  expressions came back `null`; it now evaluates an expression.

UI checks: the split Browser pane, Files list with preview, and Ctrl+K palette
were captured from the real app.

`cargo test`: **116 passed, 2 ignored**. Release: **10.32 MB** of the 30 MB
budget. App, mock and static server closed; settings/projects restored from
`%LOCALAPPDATA%\Temp\opencode\browser-live-backup`.

Still open: a dedicated browser profile, origin allowlist and submit/upload
approvals, network panel, `browser_scroll`, `browser_wait_for`, an
agent-control indicator, and destroying the child after close to release
memory. Console capture is implemented but not yet exercised by a failing page.

## Browser hardening v1.1 - 2026-12-01 07:55

Closed the safety and interaction gaps from v1:

- **Isolated profile.** The child uses the named WebView2 profile
  `portside-browser`, separate from the app UI's cookies and storage.
- **Origin approval.** localhost, `127.*`, `0.0.0.0`, `[::1]`, `about:`, `data:`
  and `file:` need no prompt. Any other origin asks through the normal approval
  panel; the key is `browser:<host>` and "session" remembers it. Every agent
  action re-checks the current URL, so manually opening an external page does
  not silently grant control.
- **New tools.** `browser_scroll`, `browser_wait_for` (selector or text, up to
  15 s) and `browser_network` (Performance API resources with status, duration
  and size).
- **Agent-control indicator.** A running browser tool shows
  `agent: browser_* ...` in the panel status and a dot on the Browser tab.

Live runs:

```text
browser_features_ok True wait True network True
browser wait: condition met after 905 ms
browser network ... 200 5 ms 0 KB link http://127.0.0.1:8794/style.css
browser console (1 message(s)): error: boom
browser_approval_blocked True
browser_navigate failed: browser action was not approved for example.com
```

The approval run clicked Reject through the real modal. A form submit/upload
confirmation, download policy and an in-panel Stop are still open.

`cargo test`: **118 passed, 2 ignored**. Release: **10.36 MB** of the 30 MB
budget. App, mock and static server closed; settings/projects restored from
`%LOCALAPPDATA%\Temp\opencode\browser-live-backup`.

## Browser controls v1.2 - 2026-12-01 08:00

- **Submit confirmation.** On an external origin, a submit button, an external
  link click, `browser_type(... submit: true)` and Enter ask separately from
  page access. The key is `browser-submit:<host>`; local pages stay frictionless.
- **In-panel Stop.** While a browser tool is running the status line shows
  `agent: browser_* ...`, the Browser tab gets a dot and a `stop` button sends
  the normal Stop.
- **Screenshot thumbnails.** `browser_screenshot` cards open automatically and
  show the PNG via a `browser_image` IPC that only reads
  `%LOCALAPPDATA%\llm-client\browser`. The live BROWSERTEST card showed the
  captured page under the tool result.

The submit gate is code-tested through the same approval path as origin access;
the live denial run covered navigation. Uploads and downloads still have no
policy.

`cargo test`: **118 passed, 2 ignored**. Release: **10.37 MB** of the 30 MB
budget. The test app, mock and static server are closed and settings/projects
are restored.

## Responsive browser checks v1.3 - 2026-12-01 08:05

- Added `browser_viewport(width, height, mobile)`, backed by
  `Emulation.setDeviceMetricsOverride` / `clearDeviceMetricsOverride` through
  WebView2's DevTools protocol. Width or height 0 clears the override.
- The agent can now set 375x800 mobile, screenshot, switch to 1440x900 desktop,
  screenshot again, and compare. `browser_screenshot` remains viewport-sized.
- Fixed a real bug the test exposed: two screenshots in the same second used the
  same filename and overwrote each other. Names now include an atomic sequence
  (`shot-<seconds>-<n>.png`).

Live run:

```text
browser viewport set to 375x800 (mobile)
browser eval: 375
browser screenshot saved: ...\shot-1796111669-0.png
browser viewport set to 1440x900
browser eval: 1440
browser screenshot saved: ...\shot-1796111669-1.png
```

`cargo test`: **118 passed, 2 ignored**. Release: **10.39 MB**. Test app, mock
and static server closed; settings/projects restored from the browser-live
backup.

## Visual quality evidence v1.4 - 2026-12-01 08:10

`quality_report` now closes the visual loop for web projects:

- if the project has HTML/CSS/JS files and a page is open in the browser, it
  captures desktop 1440x900 and mobile 375x800 screenshots, then clears the
  emulation;
- it counts console errors and resource statuses >= 400 (favicon 404 ignored);
- a clean run is `visual: pass`, errors are `fail`, and no page/screenshot is
  `unknown`; the verdict is merged with the existing quality result;
- it does not claim taste. A human or a vision reviewer still judges the images.
- the Quality card shows both screenshots as thumbnails, using the scoped
  `browser_image` IPC.

Live run against a local page with `.portside.json` quality config:

```text
quality_report: PASS
- accessibility: pass - 0 axe violations
- visual: pass - http://127.0.0.1:8794/; 0 console errors,
  0 failed resources; desktop 1440x900: ...\shot-...-0.png;
  mobile 375x800: ...\shot-...-1.png
```

`merge_visual_evidence` has unit coverage for PASS/FAIL/INCOMPLETE and n/a, and
`quality_has_web_ui` is covered. `cargo test`: **120 passed, 2 ignored**.
Release: **10.41 MB**. App, mock and static server closed; settings/projects
restored from the browser-live backup.

## Blocked downloads v1.5 - 2026-12-01 08:15

- Registered WebView2's `DownloadStarting` event on the child controller and
  cancelled every download.
- A blocked download is appended to the browser console and shown as a browser
  status message. The live check clicked a `data:` link with a `download`
  attribute and read `download blocked by Portside` from `browser_console`.
- Agent-side file uploads do not exist yet, so there is no upload path to gate.

`cargo test`: **120 passed, 2 ignored**. Release: **10.41 MB**. Test app, mock
and static server closed; settings/projects restored.

## Browser file uploads v1.6 - 2026-12-01 08:20

- Added `browser_upload(ref, path)`. The file must resolve inside the workspace.
- Uses CDP `DOM.getDocument`, `DOM.querySelector` on the snapshot ref, then
  `DOM.setFileInputFiles`. This sets the real file input rather than faking a
  `FileList`.
- Local pages upload without a prompt; external origins ask with
  `browser-upload:<host>`.
- Live run: uploaded `index.html` into the file input and read back
  `"index.html"` from `input.files[0].name`.

`cargo test`: **120 passed, 2 ignored**. Release: **10.44 MB**. Test app, mock
and static server closed; settings/projects restored.

## Network tab v1.7 - 2026-12-01 08:25

- Added a third split-panel tab, **Network**, next to Browser and Files.
- It lists recent resources with status, duration, size, initiator type and URL,
  plus the captured console messages; refresh and clear are in the header.
- `Ctrl+Alt+N` opens it; the palette includes "Network panel".
- The agent-facing `browser_network` tool is unchanged.
- Live run against a local page showed the favicon 404 and `no console
  messages`; the UI screenshot is `docs/shots/browser-network-tab.png`.

`cargo test`: **120 passed, 2 ignored**. Release: **10.45 MB**. Test app, mock
and static server closed; settings/projects restored.

## Vision review v1.8 - 2026-12-01 08:30

- `task(agent="review")` now accepts `images: [path, ...]` (at most two).
  Paths must resolve inside `%LOCALAPPDATA%\llm-client\browser`; PNG bytes up to
  8 MB each are base64-attached to the child request.
- The review prompt now judges hierarchy, spacing, typography, contrast,
  clarity, states and responsive composition, and is told to cite only what it
  can see.
- The main prompt points the agent at the quality screenshot paths when asking
  for a review.
- Live mock: the review child logged `review True image True` and returned a
  `VISUAL REVIEW ... VERDICT: PASS` report that the parent received.

This uses the selected model's vision; if the local server has no image
support, the request fails and the parent must fall back to the human.

`cargo test`: **120 passed, 2 ignored**. Release: **10.45 MB**. Test app, mock
and static server closed; settings/projects restored.

## Release browser memory v1.9 - 2026-12-01 08:35

- The panel close button now sends `browser_close`, which drops the child
  WebView2 and resets its state instead of only hiding the pane.
- Reopening recreates the child at the last bounds with a fresh `about:blank`
  page. Page state is intentionally not preserved; the memory is returned.
- Switching between Browser, Files and Network still only hides/shows the child.
- Live check: open the panel, navigate to the local page, close, reopen; the
  browser came back cleanly at `about:blank` with no crash. An earlier timing
  test missed the reopen; a longer-delay run confirmed it.

`cargo test`: **120 passed, 2 ignored**. Release: **10.45 MB**. Test app and
static server closed; settings/projects restored.

## Browser complete v2.0 - 2026-12-01 08:40

Closed the last browser items:

- **Multiple tabs.** Each tab is an independent WebView2 page with its own URL,
  title, console and download handler. The panel strip has select/close and `+`;
  `browser_tabs` lists/opens/selects/closes from the agent. Waiter routing is
  per page id.
- **Handoff.** `browser_handoff(reason)` and the panel `hand` button pause all
  agent browser tools until the user clicks `resume`. The next agent snapshot
  returns `browser is in user handoff`.
- **Element comments.** A `note` button starts click-to-comment mode; the child
  posts the nearest `data-ps-ref`, the panel asks for a note, and comments appear
  in a collapsible strip. `browser_comment`/`browser_comments` give the agent
  the same store.
- **Download allow path.** `dl` toggles downloads for the session; the default
  remains blocked.

Live checks:

```text
browser_final_ok True comment True handoff True
browser comment added to e1 (name input)
browser comments: [ ... test note ... ]
browser handed to the user: 2FA...
browser_snapshot failed: browser is in user handoff
```

Two tabs loaded `?one` and `?two` independently, and the tab strip switched the
active page and URL. Closing the panel still releases all children.

`cargo test`: **120 passed, 2 ignored**. Release: **10.55 MB** of the 30 MB
budget. App, mock and static server closed; settings/projects restored.

