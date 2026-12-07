# Portside â€” handoff

**Scope: the app only.** This is the working copy at
`C:\Users\magnu\Documents\Default Project\llm-client - Copy`; the clean public
snapshot is `C:\Users\magnu\Documents\Default Project\portside-public`. It does
not cover The Quiet Reach, Blender, or any game asset work.

Updated 2026-12-07 for **v0.19.0**: Team Mission Control, the SQLite team store
and completion gates, composer Plan/Build modes, and the long-run reliability
fixes.

Portside is a local Windows client for local models: one small Rust binary and
the WebView2 runtime Windows already has. It is a coding console with reviewable
tools, not an IDE.

## Current release

- Public repo: `https://github.com/bradl3y21/portside`
- Latest release: **v0.19.0** —
  `https://github.com/bradl3y21/portside/releases/tag/v0.19.0`
- Installer: `dist\PortsideSetup.exe`, **6,148,776 bytes**,
  SHA-256 `2A579FD943A40C9948AA971EC315F022F87F9487A1AB28993A6D3C73BA5850A5`
- Public commit: `8dab912`; public tag: `v0.19.0`.
- `cargo test`: **388 passed, 6 ignored, 0 failed**.
- Binary: **16,896,000 bytes (16.11 MiB)** of a **30 MB** budget.
- Context engine: public **31/31**, hidden **16/16**, locked tests unchanged
  (fixture commit `473c980`). See `docs/DURABILITY.md`.
- Team eval: **32 cases, pass@1 100%, fake-done 0%**, evidence-complete 100%.
  See `docs/TEAM-EVAL-BASELINE.md`.

## What changed in v0.19.0

- **Team Mission Control.** The Team tab now has a live stage over the emblem:
  task cards with owner/model/attempt, live tokens, budgets and owned files; a
  run strip; typed-event trace; a task drawer with rounds, tools, prompt,
  report, diff, gate and evidence; a files heat map, screenshot wall, gate
  console, replay scrubber and per-task steering.
- **Team durability and gates.** `team.db` (SQLite) sits beside the JSON runs
  and is preferred on load: runs, tasks, append-only events, artifacts,
  verdicts, costs, evals and one writer lease. Incomplete reports, oversized
  writer scopes, missing research citations and unrun gates can no longer pass.
  Typed events, content-addressed artifacts, cost rows, guarded GUI mutations
  and a 32-case harness eval baseline are recorded.
- **Composer modes.** The normal-chat composer has a Build/Plan picker that
  also lists project primary agents. `Shift+Tab` cycles them; Plan is
  read-only and requires code mode; choosing Build or an agent clears Plan.
  The picker is chrome only and adds nothing to the prompt.
- **Reliability.** Subagents compact at 70% of the live slot; explicit Resume
  retries harness-side blocks; a mechanical build and UI smoke gate runs before
  a passing review; new chats stay in the open project; the last finished team
  run only attaches to a team chat.
- **Edge0 and CLI.** Edge0 overrides also apply to the vision launch template,
  and `team-eval` runs the deterministic 32-case harness without a model.

## What changed in v0.18.0

- **Code tab viewer.** A workspace tree with filters, preview/pinned tabs, a
  fixed **+** tab button, syntax highlighting for the common languages, line
  numbers, find, quick open, image previews, word wrap, and a status line with
  size/hash/truncation. The viewer follows OpenCode's read-only file pane.
- **Direct editor.** **Edit** overlays a textarea on the highlighted code.
  **Save** (`Ctrl+S`) writes directly; **cancel** (`Esc`) discards. Dirty tabs
  show `*`. There is no per-save approval prompt for a human edit; project
  `deny` still blocks, secret files stay refused, and a SHA-256 `base_hash`
  guard refuses to overwrite an agent write. CRLF is preserved. See
  `docs/CODE-VIEWER.md`.
- **Changes and diff review.** `git status` badges in the tree, a `changes`
  filter, unified diffs with old/new line numbers, deleted-file diffs, and a
  **diff** button on tool cards whose result is already a unified diff.
- **Live agent ownership.** Running team tasks mark their files in the tree
  (`t3`, `t4`, …) and the active file's status line says `t3 writing`; finished
  tasks keep their badge as context.
- **Mobile adapter fixes.** The Mobile panel now uses correct Gradle task paths
  (`:app:assembleDebug`, `:app:testDebugUnitTest`), passes the detected Android
  SDK to Gradle, and reads `applicationId`/`namespace` from Gradle when the
  manifest has no `package`.
- **Mobile confirmation.** The Android note app (`portside-notes`) was built
  from the project with Gradle after adding the Compose compiler plugin, a
  Gradle wrapper and `android.useAndroidX=true`. The **8.7 MB** debug APK was
  installed and launched on an API 37 emulator, a note was created, and it
  survived a force-stop/relaunch. The project is open in Android Studio.
  Screenshots are in `docs/screenshots/portside-notes-android*.png`.
- **Mobile adapter fixes.** The Mobile panel now uses correct Gradle task paths
  (`:app:assembleDebug`, `:app:testDebugUnitTest`), passes the detected Android
  SDK to Gradle, includes `build.gradle.kts` in its project scan, and reads
  `applicationId`/`namespace` when the manifest has no `package`.
- **Context-engine hidden gaps closed.** The follow-up fix at `473c980` makes
  the v3 fitter shrink the newest mandatory messages first, keep the truncation
  marker, keep every tool result in a group, let true orphan tools survive, and
  count each shortened message once. Public **31/31**, hidden **16/16**.
- **Routes rerun.** At 65536 context, `routes` now passes both the public and
  hidden cases; `port` still fails the same whitespace-only `int("  ")` case.
  The result is recorded in `tools/team_eval_routes_port.json` and
  `docs/TEAM-EVAL.md`; the hidden tests were not weakened.

## Team reliability fixes (2026-12-05, after v0.18.0)

- **Subagent compaction.** `run_subagent` now compacts its stored history when
  the estimated prompt reaches **70% of the live per-slot context**, read from
  the server's `/props`. A 227-message writer had reached 52,054 tokens against
  a 51,200-token slot and failed with HTTP 400 after it had already written the
  product; a child now summarizes older turns with the v3 fitter (tool groups
  kept) instead of overflowing.
- **A verifying retry is not a failed retry.** In a shared workspace, if the
  previous attempt already wrote the owned files and the retry verifies them
  without editing, the task is skipped as complete. `no_patch` still fails a
  first attempt that changed nothing.
- **Resume retries harness-side blocks.** An explicit Resume gives tasks
  blocked by `no_patch`, context/`subagent_failed`, budget, tool-loop or
  empty-report failures one fresh attempt, with a prompt note to verify rather
  than rewrite. `test_integrity` and `patch_conflict` stay blocked.
- **Resume finds a blocked run from any chat.** The fallback only considered
  running/paused runs, so a blocked run was invisible unless its chat was open.
  `team::resumable` now includes blocked runs.
- **Mechanical build + UI smoke gate.** Before a passing review can complete a
  run, the host detects a `.sln`, WPF `.csproj`, `Cargo.toml` or `package.json`
  build and runs it, then runs `tools/ui-smoke.ps1` when the project provides
  one. A failure becomes a synthetic `VERDICT: FAIL` with a fix task. This
  closes a false PASS where the reviewer accepted a non-compiling WPF app, and
  a runtime crash on Settings/Add URL. Four detection tests were added; the
  client was rebuilt.
- **New chat stays in the open project.** `new_chat` used to jump to the
  default project, so "+ new team" in `portside-notes` silently switched back
  to `Portside` and started the run in the wrong workspace. The default-project
  switch is gone.
- **The last finished team run only attaches to a team chat.** `team_status`
  fell back to the newest run for any chat, so "+ new team" immediately
  reattached the done run and hid the start form. The fallback now requires the
  current chat to be a team chat.
- `cargo test`: **350 passed, 5 ignored, 0 failed** (two new tests). Binary
  **15,293,952 bytes**.

## Qwen4-35B-A3B (installed, not the team model)

- Installed at `%USERPROFILE%\models\Qwen4-35B-A3B-GGUF\UD-Q4_K_M\`: 22.04 GiB
  main + 10.73 GiB n-gram table, SHA-256 verified against the HF LFS objects.
  Native context is **1,048,576** tokens.
- The MoE-Tier engine needed one tokenizer alias: `qwen4` now maps to the
  existing `QWEN35` pre-tokenizer with `ignore_merges` (upstream parity) in
  `moe-tier-mixed\vendor\llama.cpp\src\llama-vocab.cpp`; `llama.dll` was
  rebuilt. The old engine is kept at `build-mixed\bin.bak-before-qwen4`.
- Q4 does not fit a 16 GB RTX 5080: **19.3 GiB of the 22 GiB is expert
  weights**. All-CPU experts decode at ~20 tok/s. `server::plan_expert_offload`
  now splits expert layers between GPU and CPU, giving **~42.5 tok/s at 102k
  context** with 8-13 expert layers on GPU. More cache was slower; MTP
  speculative decoding helped all-CPU (20 -> 33) but hurt partial offload.
- 80 tok/s is not reachable with Q4 on 16 GB; that needs a 24 GB card or a
  smaller quant. Tiel remains the team model at 90-140 tok/s. Tiel and
  Edge0-145B both have vision, so Qwen4's only remaining advantage is its
  native 1M window; keep it for work beyond Edge's 128k context.
- The UI's `·` / `—` mojibake was source double-encoding in `src/web/app.rs`
  and `ui-web/chat-window.js`, repaired.
- A **Qwen4-Coder** variant would change the calculus. The tokenizer alias and
  `plan_expert_offload` already make a same-architecture GGUF a drop-in; a
  smaller coder size that fits fully on the 5080 could combine coding quality
  with Tiel-class speed. Watch the Qwen HF org for it.
- **Quality-neutral speed idea, not started:** the engine supports
  `--moe-pack PATH`, an index-mode expert pack for faster CPU expert reads.
  It targets the offload bottleneck, not the VRAM wall, so it could add tok/s
  without changing weights. The app already has a `pack` setting and passes
  `--moe-pack`; `moe-tier-mixed\src\llama-moe-pack.cpp` holds the pack code.
  It needs a pack built from the Qwen4 GGUF and an A/B against the 42.5 tok/s
  partial-offload baseline.

## What changed in v0.17.0

- **Live subagent usage.** Child metadata now carries cumulative prompt tokens,
  completion tokens and rounds; the Team/Agents cards update them while a child
  runs, and persisted records keep the final totals.
- **Mission queue.** Settings → Mission lists every unfinished mission across
  projects and resumes them one chat at a time, leaving the original chat idle.
  **stop after current** stops scheduling new missions without killing the
  active turn; team chats are skipped because their runs resume separately.
- **Hugging Face auth and cards.** Settings stores an HF token; API calls and
  downloads send it as a Bearer header for gated/private repos. Model cards now
  fetch the README through `/resolve/`, render a safe subset of Markdown and show
  up to four repo-hosted images.
- **REA setup and evidence.** The target has file/folder pickers, Settings
  detects common providers on `PATH` (Hopper, Ghidra, IDA, Kuna, Rizin,
  radare2, GDB, LLDB, Node/npx), and a project evidence index lists REA evidence
  IDs with sizes/targets. **inspect** prepares an `inspect_analysis_view` prompt
  for the chat.
- **Semantic repo map.** `repo_map` now adds an import-graph PageRank boost for
  Rust, JS/TS, Python and C/C++ edges to the term ranking; LSP workspace symbols
  still add a boost when a server is running. Regex edges keep the binary and
  the map fast; tree-sitter remains future work.
- **20-task eval matrix.** The team eval runner grew from 10 to 20 fixtures,
  each with a public and unseen hidden test. The new tasks cover FIFO queues,
  CSV/Decimal sums, order-preserving dedupe, templating, dates, route
  normalization, bank validation, matrix transpose, word ties and port parsing.
  Results: **18/20 team**, **18/20 hidden**, baseline **9/10** on the new ten.
  `routes` and `port` exposed real edge-case gaps (leading `//`; whitespace-only
  port input) and are kept as failures in `tools/team_eval_20.json`.
- **Context-engine durability task.** A separate fixture
  (`portside-durability/context-engine`) starts from the real v2 Python engine
  and its 16 tests; the team adds the v3 budgeted message-fitting API while
  keeping v2 green. A hidden suite is kept outside the repo. The app was killed
  mid-writer after 4 tasks, restarted against the same profile, resumed with
  `resume_count=1`, and finished **done** with **GATE PASS** and
  **VERDICT: PASS**. The hidden suite found 5 edge-case gaps (11/16); details
  and evidence are in `docs/DURABILITY.md`.
- **Unique chat ids.** `store::new_id` now includes the process id and a
  per-process counter. The old `chat-<seconds>` id could collide for two chats
  created in the same second or across a quick restart, sharing a chat file and
  worktree root. This also removes a parallel-test flake.
- **Sequential writer ownership and project fallback.** A later writer may reuse
  a file when an earlier writer is in its dependency chain (implement -> verify
  -> fix); independent overlap is still rejected. A rejected project plan now
  falls back to research/implement/review instead of the web-page preset.
- **Context-bounded requests.** `stream_turn` now fits every request to the
  server's real context before sending it: system prompt, task request and the
  newest tool round are kept, older rounds are dropped and oversized messages
  are truncated. The app reads `default_generation_settings.n_ctx` from
  `/props` (or `max_context` from `/health`) and uses the smaller of that and
  the configured context. A 65k server can no longer be sent a 106k prompt by a
  long team run. Tool-call groups stay paired so chat templates stay valid.

## What changed in v0.16.0

- **LSP rename.** `lsp_rename` resolves the symbol through the language server,
  validates the returned `WorkspaceEdit`, and applies it through the normal
  write policy. `preview=true` returns the diff only.
- **LSP formatting.** `lsp_format` uses the server's formatting provider with
  configurable tab size/insert-spaces; applies by default, previews on request.
- **LSP code actions.** `lsp_code_actions` lists actions at a position/range;
  `apply=true` plus a 1-based index applies one with an edit. Deferred edits are
  resolved with `codeAction/resolve`.
- Workspace edits are path-checked, applied from the end, mapped from LSP
  UTF-16 positions to UTF-8 byte offsets, and CRLF-normalized while editing.
  Python files must pass the syntax sensor. Every changed file gets an undo
  record and a unified diff; an ask-policy edit shows one combined approval.
- File create/rename/delete operations are rejected rather than partially
  applied. Command-only code actions are listed but not executed.
- The fake LSP server now covers rename, formatting and code actions; a real
  stdio integration test starts it through the client and applies its edits.

## What changed in v0.15.0

- **Cross-batch planner ownership.** A planner report and every replan batch
  now check writer file ownership before the tasks are admitted. New writers
  may not overlap each other or any earlier planner writer; normalized paths
  (`./a.js`, `src\a.js`, `A.js`) count as the same file. Host `fix-*` writers
  are exempt because they intentionally touch files named by a failure/review.
- A rejected replan records the concrete task/file conflict in `last_error`
  and ends replanning rather than admitting duplicate ownership.
- **Larger planner graph.** The planner prompt asks for 4-24 tasks (32 accepted),
  up from 4-12 (24 accepted). A replan adds 1-12 tasks with a 16-task hard
  admission limit.
- New tests cover overlap inside one batch, overlap against the first plan,
  overlap across multiple replan batches, host-fix exemption, the extension
  ceiling, the larger parse cap, and the runner's rejected-replan path.

## What changed in v0.14.0

- **Rust context engine.** Ported the v2 Python engine to `src/context.rs`:
  SHA-256 blob store, budgeted item selection, compact team-board rendering,
  JSONL item/board storage with dedupe/GC, and deterministic extractive
  summaries.
- **Chat compaction** now keeps the dropped messages in a hash-addressed
  per-project context store, then summarizes a token-budgeted, deduplicated
  selection of them instead of every message. Per-message bodies use the
  deterministic summary, and the compaction status shows the source blob's
  short digest.
- **Team board** rendering now comes from the context engine: dependency
  reports first, then entries sharing a task file, then newest. Duplicate
  summaries collapse, each summary is deterministically shortened, and the
  rendered board stays within 2000 tokens.
- The Python engine remains the reference fixture; its README points at the
  Rust port. New tests cover token estimates, blob addressing, selection,
  board priority/dedupe/budget, JSONL storage, compaction/GC and the message
  conversion used by chat compaction.

## What changed in v0.13.0

- **Conflict card.** The `patch_conflict` card now shows the writer worktree's
  base commit and its per-file staged diff in collapsed file blocks. After a
  resolution, the immediate status shows the short commit hash and the task
  report records it.
- **Ask model.** A new card action writes diff3 markers when needed, switches
  to Chat and prefills a resolution prompt for the chat model. The user reviews
  and sends it; the model edits the main tree and the user then presses
  **commit resolved**.
- The card actions no longer inherit the sidebar's fixed-width `.ghost`
  geometry, and the card scrolls internally so the actions stay reachable.
- **Team budgets.** Settings → Team budgets exposes writer and read-only
  wall-clock/token limits. They are copied onto each run's tasks (task-specific
  values win), shown in the task row, and long run still multiplies them by
  four.
- **Edge0 settings.** Settings → Edge0 plan by default pre-checks the Team
  form's handoff checkbox. Settings → auto-start Edge0 controls whether the
  handoff may load Edge0 when none is already healthy on the configured port;
  off means only an already-running Edge0 is used.
- New tests cover conflict diff splitting, budget parsing/clamping and
  run-level budget defaults. The conflict card and ask-model path were verified
  in the UI with a real Git conflict and writer worktree.

## What changed in v0.12.0

- **Workspace merge.** The active workspace has a **merge** action that merges
  its `portside/<name>` branch into the parent project with a `--no-ff` merge
  commit authored as Portside.
- Both the workspace and the parent must be clean. A conflict or failed commit
  aborts the merge, leaving no `MERGE_HEAD` or conflict markers behind. Merging
  an already-merged branch is a no-op.
- **Nested workspace list.** When a parent project is active, its workspaces
  appear in a separate `-- workspaces --` section. Under any other project they
  stay nested beneath their parent with a `↳` marker.
- Merging was verified through the UI with a disposable Git repo, and new tests
  cover a clean merge plus commit, an already-merged no-op, dirty workspace,
  dirty parent, and conflict abort.

## What changed in v0.11.0

- **Team chat move.** A finished team chat now moves its team run and ledgers
  with the transcript. The run project/workspace are rewritten, the old base
  commit is cleared and the completion summary is regenerated for the new
  workspace. Active runs, kept writer worktrees, and destination run-id
  collisions block the move.
- **Project workspaces.** A Git project has **+ workspace**, which creates a
  worktree under `Documents\Portside\workspaces/<name>` on a
  `portside/<name>` branch, registers it as a child project, and switches to
  it. A workspace has its own chats and can create its own team runs.
- Workspaces show a **WORKSPACE** badge and branch line; project rows show a
  `↳` marker. The active workspace has a **delete** action that removes the
  worktree; a dirty worktree blocks removal rather than being discarded.
- Workspace creation is refused inside a workspace, and a workspace that is
  the default project cannot be deleted until another default is chosen.
- New tests cover moving a finished team run, blocking an active run, blocking
  a kept writer worktree, and moving all chat sidecars.

## What changed in v0.10.0

- **Chat move/warp.** A normal chat row has a move action and a project picker.
  Moving moves the transcript and every sidecar: checkpoints, todos, mission,
  compaction audit, turns, redo and the subagent record directory.
- Moving the open chat switches to the destination project and reopens it;
  moving a closed chat leaves the current project in place.
- A destination that already has the same chat id is refused, and an invalid or
  empty chat id is rejected.
- Team chats are deliberately blocked in v0.10.0: their run state and
  worktrees are tied to the project. v0.11.0 adds the finished-run migration.
- Covered by a sidecar round-trip test and a team-chat rejection test; the UI
  move flow was verified with two disposable projects for both open and closed
  chats.

## What changed in v0.9.1

- **Sidebar fits at the default window size.** The project list and chat list
  show whole rows instead of clipping, and model/status, inspect-context and
  the Start/Stop/External row are visible without scrolling. The sidebar still
  scrolls on shorter windows.
- **Project card is quieter.** The current project is removed from the project
  list (no duplicate active row), `default` and `remove` are hidden while the
  active project is the default, and the action row fits on one line.
- **Controls use the dark theme.** Selects and checkboxes are styled instead of
  using native white Windows controls; the Search button and project actions
  use the app palette. The Settings page is titled **Settings**, not Server.
- **Team page layout.** The start form wraps cleanly, checkboxes/selects match
  the theme, the right-hand side no longer gets a horizontal scrollbar, and the
  member report text wraps.
- **Models page cleanup.** The local model metadata separator is fixed
  (`145B | edge0-145b-q3k | 131072 ctx`), HF empty-state borders no longer show
  when hidden, and the HF search/card/file list is verified with the Qwen4
  35B card and split-set grouping.
- **Reading width.** Assistant bubbles cap at 820 px instead of spanning the
  full chat pane.

## What changed in v0.9.0

- **Portside now has its own default project.** On first run it creates
  `Documents\Portside`, separate from OpenCode's working tree. The global
  **+ New chat** starts there; a project's **+ chat** starts in that project.
  The project header has **default**, **pin** and **remove** actions, and the
  current project is persisted when a temp/missing project falls back.
- **Project registry cleanup.** Registry entries under the user temp folder
  (eval and one-off test folders) are forgotten at startup without deleting
  folders or chats. Duplicate paths are collapsed, legacy hand-written ids are
  resolved by canonical path, and the old `the-return` duplicate no longer
  appears twice.
- **Hugging Face model browser** on the Models tab: search GGUF repos, inspect
  a model card (author emblem/avatar, license, base model, languages, tags,
  downloads/likes), choose a quant or a complete split shard set, and download
  into the models folder. Transfers are resumable (`.part`), show progress and
  ETA, can be cancelled, and refresh/select the new model when finished.
- Documentation is updated in `README.md`; the project sidebar keeps its
  terminal-style layout.

## What changed in v0.8.1

- **The 102k server crash is fixed.** The MoE-tier server's reasoning-preserve
  prompt path was the trigger: the log ended on a request carrying the
  ` thinking` block and the process disappeared without a CUDA error or a
  Windows event. `--no-reasoning-preserve` is now a default llama-server
  argument, so the server no longer enters that path.
- **Full 102k validation**: team **10/10**, hidden **10/10**, no test files
  changed, on one server process at 102400 context. A direct server run and a
  run through `llm-client serve` both passed 10/10. The server stayed alive at
  roughly 670-800 MiB free for the whole suite.
- `render` and `double` were the same server fault, not harness decisions; they
  now pass at 102k. The old 8/10 public result is historical.
- The MoE cache argument is only passed when experts actually live on the CPU.
  Before, it was passed with every expert on the GPU and the server logged
  "MoE cache is disabled"; the startup line no longer claims a cache that is
  not used.
- `tools/team_eval_102k.json` records the full 102k run.

## What changed in v0.8.0

- **Conflict resolution UI and backend**: a `patch_conflict` keeps its writer
  worktree and shows a Team-tab card with **take theirs**, **keep ours**,
  **write markers**, **commit resolved** and **discard**. The host applies with
  `git apply --3way`, resolves ours/theirs per file, or leaves diff3 markers in
  the main tree. A resolution commits as a normal `team:` commit and resumes the
  run. Marker commits are refused while `<<<<<<<` remains.
- **Host-side REA broker/cache**: `mcp__rea__*` calls are serialized through one
  broker and successful results are cached by target content hash + tool +
  canonical arguments in `%LOCALAPPDATA%\llm-client\rea-cache`; hits/misses are
  reported in the server payload.
- **Dual review**: the Team start form has **dual review**. The primary
  clean-context review runs on Edge0 and a second independent review
  (`review_local`) runs on Tiel; the host merges verdicts deterministically
  (PASS only if both pass, FAIL if either fails, otherwise UNKNOWN). It needs a
  healthy Edge0 and otherwise records a clear notice and uses one reviewer.
- **Hidden-test eval**: each fixture has an unseen `test_hidden_*` suite that is
  copied in after the public gate, run with the same gate, and recorded
  separately. The team and baseline never see the hidden files. Hidden subset
  (greet, models, docs): **3/3 team and 3/3 baseline** on both checks.
- `tools/team_eval.py` now refuses to run a task when the model server is
  unhealthy, so a llama-server crash is reported instead of scored as a team
  failure.
- Public eval remains **team 8/10, baseline 8/10**; `render` and `double` were
  local llama-server crashes, not harness decisions. See `docs/TEAM-EVAL.md`.

## What changed in v0.7.0

- P0 harness: test files are locked for writers, the project gate runs after
  every isolated writer as its acceptance check, no-op writers fail and retry,
  a single writer `write` over 20k chars is rejected with a split-the-file
  message, `apply_patch` is offered for multi-hunk edits, Python edits that fail
  `ast.parse` are rolled back, and `feature_list.json` / `progress.json` are
  written beside the run state with a compact ledger in every task prompt.
  Failure codes, adaptive retry budgets and shared-workspace no-op/test guards
  are in.
- P1: the reviewer gets a clean git diff packet (no writer board), task prompts
  get a ranked repo map, and parallel writers see their peers and owned files.
  P2 partial: patch conflicts are recorded as `patch_conflict` with the kept
  worktree.
- Headless runner: `llm-client team <project> <workspace> <preset> <goal...>
  --port N` runs the same durable scheduler without the UI. Live smoke:
  shared-workspace fixture **34s, 6/6, gate PASS, review PASS**; worktree
  fixture **49s, 6/6, gate PASS, review PASS**. The worktree completion summary
  now lists the team commits since the base commit.
- No-op writers after a green gate are recorded as Skipped instead of blocking
  a redundant plan. The `models` eval exposed this; it is fixed and the rerun
  passed.
- REA scouts: a plan can request `"agent":"rea"` on a research/verify task and
  the child receives the read-only `mcp__rea__*` schemas when the project allows
  MCP and lists the rea server. The host broker/cache is still open.
- First eval results (10 fixtures, Tiel 35B): team passed greet, math, slug,
  cli, config, docs, alias and models (after the no-op skip fix); render and
  double hit a llama-server crash (both team and baseline failed). Team 8/10,
  baseline 8/10 on these small tasks; the team is slower (24-69s vs 9-17s), so
  the value is the contract/gate/review, not speed. See `docs/TEAM-EVAL.md`.
- `tools/team_eval.py`: ten small fixture repos, team-vs-single-agent baseline,
  gate and test-file-change checks. `docs/TEAM-EVAL.md` documents it.
- The team-built **v2 context engine is now shipped** in
  `tools/context_engine` (blob-backed storage/GC, thread-safe appends,
  query/tag relevance, task-file board relevance); **23 Python tests pass**.
- Planning tasks are now **tool-free**. The host supplies a bounded workspace map
  and a 20k-character brief (`NEXT.md`/`SPEC.md`/`README.md`/`AGENTS.md`). The
  context-engine planner went from a 22,488-token, 10-read prompt to a ~5.5k-token,
  zero-tool request and produced a plan in under a minute.
- Writers get **8192 output tokens** (4096 was truncating whole-file writes), a
  no-change worktree is a **failure and retry**, and a writer gets a
  **write-first stall nudge** plus a no-edit retry instead of being told to
  report before it writes.
- These writer changes are unit-tested but not yet verified in a full live team
  run; the next run should be a small smoke task before another deep pass.
- Research-backed redesign: `docs/TEAM-IMPROVEMENTS.md`; harness scenarios:
  `docs/TEAM-EVAL.md`; task contract:
  `docs/team-task.schema.json`.

## Run

```powershell
cd "C:\Users\magnu\Documents\Default Project\llm-client - Copy"
.\target\release\llm-client.exe web
```

Build (close the app first â€” the exe is locked while running):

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

## Latest session: real parallel teams

- The Team tab is no longer a serialized task organizer. A durable run now
  borrows `settings.team_parallel` server slots (Settings â†’ **team server
  slots**, default 2, max 4) by restarting the app-owned Tiel server with
  `--parallel N`. Normal chat still starts at one slot and the full context.
- When the run finishes, stops or fails, the runner restores one slot. A resume
  reapplies the run's saved `max_parallel`. External servers are left alone and
  the run records `server slots unchanged`.
- The Team run strip shows `N slot(s)` and the number of running tasks; the
  Settings server line shows the configured slot count. The slot budget is persisted
  in the run and survives a restart.
- Read-only batches already used multiple slots. Now ready writers may also run
  in parallel, but only with the opt-in `worktrees` checkbox and only when every
  selected writer names a non-empty, disjoint file list. Each writer gets its
  own worktree; patches are applied and committed one at a time. A shared
  workspace, an empty file list, or overlapping files serializes the writer.
- `next_batch` and `team_batch_can_parallel` share the same eligibility rule, so
  the UI cannot report concurrency the runner will not execute.
- The planner JSON reader repairs a stray or missing delimiter before falling
  back to the preset graph. A live planner had produced the intended two-writer
  plan but one delimiter typo discarded it. The repair only accepts an unclosed
  tail that ends at a complete task; a stray early close, a mid-token cut-off
  and a truncated last task still fall back.
- A slot change is refused while a chat turn is streaming, so a team start
  falls back to one slot instead of killing the turn. If a run ends while a turn
  is streaming, the one-slot restore is deferred until the health poll sees the
  app idle. The slot value is only committed after a successful restart, so an
  external server cannot leave normal chat silently at two slots.
- Parallel eligibility normalizes Windows paths (`./a.js`, `a.js`, `A.js`,
  `src\a.js`, `src/a.js`) and treats a directory entry as overlapping files
  below it. The scheduler and the runner guard use the same helper.
- Live verification on a fresh git project: the planner's `t2` (a.txt) and `t3`
  (b.txt) writers both started at the same second and finished 5-6s later in
  separate worktrees; `/slots` showed **2 slots at n_ctx 51200** during the run
  and **1 slot at n_ctx 102400** after it; the gate and review both passed.
- `cargo test`: **261 passed, 5 ignored, 0 failed** (2026-12-03).

## Previous session: task budgets, Edge0 handoff and the context engine

- Every team task now has a wall-clock and completion-token budget. Writers
  default to 20 min / 30k; research, verify and review to 10 min / 15k. A budget
  stop is an explicit `TASK BUDGET REACHED` report (a reviewer gets `VERDICT:
  UNKNOWN`), never a pass.
- A writer's no-progress timer only resets when it edits an owned file. The
  stuck Node-test writer was nudged after ten test-only rounds and returned a
  partial report; the run continued.
- A writer that returns an empty answer is now told to write, not summarize, and
  the empty retry disables the thinking pass. This fixed the context-engine
  writer's empty reports.
- The `Edge0 plan` checkbox stops the app-owned Tiel server, loads Edge0 on
  `e_port`, runs the planner, ejects Edge0 and reloads Tiel before writers. Live:
  Edge0 loaded on 8000, the plan hit its then-600s budget, Edge0 was ejected,
  Tiel came back healthy and the fallback graph continued. The Edge0 planner
  budget is now 1800s.
- The handoff fixed two latent bugs: `server.py` paths were relative while the
  process cwd was the pack, and a team could start tasks before the server was
  healthy (HTTP 503 `Loading model`). Both are now guarded; the runner waits for
  the active port and falls back on a failed Edge0 load.
- A `project` team built a real context engine under `tools/context_engine`:
  16/16 Python tests, `GATE PASS`, `VERDICT: PASS`. It stores blobs by hash,
  budget-selects context items, renders a compact team board, persists JSONL and
  summarizes deterministically.
- Audit hardening: pinned items cannot exceed the budget, digests are validated
  against path traversal, a long first line is marked truncated, board entries
  are newest-first within a priority, and the rendered board budget counts its
  separators.
- Long-run budgets: the `long run` checkbox multiplies task time/tokens by 4,
  extends idle to 6 hours and the team wall clock to 14 days, and gives the
  Edge0 planner 60 minutes.
- The Team tab now shows a durable completion summary: goal, tasks done, replans,
  gate, review, changed files, duration and each task's first report line. A
  done/blocked toast fires, and the last finished run is returned after a
  restart even if no run is active.
- The Edge0 handoff now updates the sidebar model label and port, so Tiel's name
  no longer sits next to Edge0's `:8000`.
- A second `project` run built the v2 context engine: **23/23 Python tests**,
  10/10 tasks, 1 replan, `GATE PASS`, `VERDICT: PASS`, 172 insertions in
  `context_engine.py`. It adds blob-backed storage, GC, thread-safe appends,
  query/tag relevance and explicit task-file board relevance. It is still in the
  run project; the shipped `tools/context_engine` remains the 16-test v1 until
  the v2 output is audited and ported.
- `cargo test`: **251 passed, 5 ignored, 0 failed**; shipped context engine: **16
  Python tests passed** (2026-12-03).

## Previous session: parallel readers, Edge0 routing, replanning and worktrees

- Read-only research/verify tasks now run in parallel up to the server slots;
  writers still run alone. `--parallel 2` exposes two slots to the scheduler.
- Planner/reviewer tasks route to a healthy Edge0 on `settings.e_port` when it
  is not the main port; writers stay on Tiel. Child records now carry `model`
  and `port`, shown in the Team/Agents lists.
- A passing `project` review can add a read-only replanner task. It returns
  `{"tasks":[]}` to finish or up to six new tasks; each batch gets a new gate
  and review, bounded by `budget.max_replans` (default 3).
- Isolated writer worktrees are opt-in (`worktrees` checkbox). They require a
  clean tree with a HEAD commit; each patch is `git apply --3way` applied,
  committed as `team: <title>`, and the worktree removed. A conflict blocks the
  run and keeps the worktree.
- Live worktree run: the first two writers landed as `team:` commits on the
  main tree and `git status` stayed clean; the third writer stayed in its own
  Node test harness. This became the owned-file stall guard and task budgets
  recorded in the latest session.
- `cargo test`: **244 passed, 5 ignored, 0 failed** (2026-12-03).

## Previous session: durable team orchestrator

- The Team tab start form now starts a persisted `TeamRun` through `team_start`,
  not an agent turn. The run is a background thread with a task graph,
  dependencies, attempts, evidence and a shared board. The phase-based `team`
  tool remains for chat-driven one-shot teams.
- A run survives a closed turn and an app restart. Interrupted tasks are
  recovered as retried tasks; the Team tab auto-resumes when the server is
  healthy.
- The runner serializes writers in the shared workspace, runs the project gate
  before review, and passes dependency reports, the shared board, the last gate
  result and user steering into each task.
- A review `FAIL` adds a fix task and a follow-up review; `UNKNOWN` adds a
  verification task and another review. Cycles, tasks and attempts are bounded.
  A reviewer that returns no text becomes an explicit `UNKNOWN`, never a pass.
- A new `project` preset starts with a read-only planner. The planner returns a
  compact JSON graph (ids, titles, phases, dependencies, owned files); the host
  validates it, synthesizes prompts/acceptance, forces read-only phases to
  explore/review agents, and falls back to the `web` preset if the JSON is
  invalid or truncated. The planner gets an 8192-token output budget.
- Verified live on Tiel: a project run planned 8 tasks, executed all writers and
  a verify task, and finished with `VERDICT: PASS`; the earlier one-shot web
  run passed, a run killed mid-review resumed (`resume_count: 1`) and passed,
  and a review-preset run turned `FAIL` into `fix-3` and passed the follow-up
  `review-4` (`cycles: 2`).
- The Team tab now shows the run strip, current task, task board and gate/review
  line, with pause/resume/stop/steer. The existing member cards, diff and apply
  remain.
- `cargo test`: **239 passed, 5 ignored, 0 failed** (2026-12-03).

## Previous session: reviewer and subagent loop repair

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

- Binary: **14,988,800 bytes (14.29 MiB)** of a **30 MB** budget.
- Installer: **5,311,319 bytes**.
- `cargo test`: **341 passed, 5 ignored, 0 failed** (2026-12-04).
- Context engine: **v2, 23 Python tests passed**; Rust port: **10 tests**.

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
the fallback. The client installer release is `v0.17.0`. The public snapshot was
verified with a fresh clone plus `cargo check`, and the no-gh/no-git install
path was verified with HTTP zip downloads.

## What is in the tree right now

Public commits (clean snapshot):

- `6f450cc` add gated LSP rename, formatting and code actions;
- `bc1720e` docs: record the v0.15.0 public commit;
- `ad43b73` validate planner ownership across replan batches;
- `aac801b` docs: record the v0.14.0 public commit;
- `9a54cc0` port the context engine into the Rust runtime;
- `a01e6ac` docs: correct the v0.13.0 installer size;
- `59c99dc` enrich conflict cards and expose team budgets;
- `afcbe9e` docs: record the v0.12.0 public commit;
- `3cf59bc` merge workspaces and nest the workspace list;
- `bc82f45` docs: record the v0.11.0 public commit;
- `8310c5b` move team runs and add project workspaces;
- `9b2ee5a` docs: record the v0.10.0 public commit;
- `734944b` move chats and their sidecars between projects;
- `72013b3` docs: record the v0.9.1 public commit;
- `5c2dfc7` polish: compact sidebar, themed controls and cleaner Team/Models layout;
- `0946a93` docs: record the v0.9.0 public commit;
- `d3b00c7` default projects and Hugging Face model browser;
- `ce93480` docs: record the v0.8.1 public commit;
- `2d3a368` fix: stabilize the 102k llama server;
- `0350e6e` docs: record the v0.8.0 public commit;
- `dbce07d` P2 conflict UI, REA broker/cache, dual review and hidden-test eval;
- `b401c6a` docs: record the v0.7.0 public commit;
- `04fe67a` team harness P0/P1, headless runner and v2 context engine;
- `4616cac` run team writers in parallel with server slots;
- `b0d67df` docs: record the team summary release;
- `77804d8` long-run team budgets and a durable completion summary;
- `75a1fc2` harden the team-built context engine to 16 tests;
- `96886c9` task budgets, owned-file writer guard, Edge0 planning handoff and
  the team-built context engine;
- `b5d06c7` parallel readers, Edge0 planner/reviewer routing, milestone
  replanning and opt-in writer worktrees;
- `fb7bd13` project planner: compact JSON graph, host validation and fallback;
- `00b4bc2` durable teams from the Team tab: task graph, background runner,
  gate/supervisor, pause/resume/stop and restart resume;
- `670d82a` keep subagent evidence and stop read loops;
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
  commands. Portside creates `Documents\Portside` as the default project;
  global **+ New chat** starts there, project rows have their own **+ chat**,
  and the header sets default/pin/removes a registry entry. Temp/eval project
  entries are forgotten at startup without deleting folders or chats. A normal
  chat can move to another project with its transcript and sidecars; a finished
  team chat moves its run and ledger too. Git projects can create a child
  worktree **workspace** with its own branch and chats; active workspaces nest
  in a `-- workspaces --` list and can merge back into the parent when both
  trees are clean.
- Project context: `AGENTS.md`, `.portside/rules/*.md` and skills from
  `.portside`/`.claude`/`.agents`; skill bodies load on demand through
  `skill(name)`. See `docs/HARNESS.md`.
- Models: the Models tab scans local GGUFs and has a Hugging Face browser with
  GGUF search, a model card and author emblem, split-set grouping, README and
  repo-image rendering, optional Hub token auth for gated/private repos, and
  resumable downloads with progress/cancel into the models folder. The CLI
  still exposes `search`, `files`, `get` and `get-set`.
- Tools: `read`, `write`, `edit`, `shell`, `grep` (regex/case-sensitive),
  `glob`, `repo_map` (query-ranked), `web_search`, `web_fetch`, `research`,
  `run_gate`, `quality_report`, `skill`, `task(agent=explore|review|general)`,
  `task_status` / `task_wait` / `task_cancel`, the LSP tools, the process
  tools, the browser tools, `todo` and `mission`.
- Fast check: a trusted `.portside.json` `check` command runs after writes when
  no gate ran, capped at 180 s; a failure keeps the turn open.
- Mission contract: durable goal/steps/acceptance/evidence plus numbered
  features with `passes`/`evidence`; auto-gate at the finish boundary, up to
  thirty-two unattended continuations, a Settings mission queue across projects,
  and a taskbar/beep notification. A failing feature blocks the finish. See
  `docs/MISSION.md`.
- Delegation: up to 8 `task` children at once (default 4, Settings, automatic
  server-slot detection), a fair worker queue, concurrent general worktrees,
  and background `task(background=true)` with `task_status` / `task_wait` /
  `task_cancel`. Child metadata and transcripts persist; `Ctrl+Alt+A` opens the
  Agents panel with live cumulative prompt/completion tokens and rounds,
  report/transcript, worktree Diff/Apply/Remove and cancel. Finished reports
  inject at the next round or appear as `subagent>` when idle. The review gate
  requires `VERDICT: PASS`. See `docs/SUBAGENTS.md`.
- Teams: `/team <goal>` runs the phase-based tool path; the Team tab starts a
  durable `TeamRun` with a persisted task graph, shared board, gate and review
  supervisor, pause/resume/stop/steer and restart resume. Presets are `web`,
  `app`, `review` and `project` (a planner generates the graph). Durable runs
  borrow `settings.team_parallel` server slots (default 2) and restore one slot
  at the end; normal chat keeps one slot. Read-only research runs in parallel,
  isolated writers with disjoint files also run in parallel, planner/reviewer
  tasks use a healthy Edge0 on `e_port`, the `Edge0 plan` handoff ejects Edge0
  and reloads Tiel before writers, milestone replanning extends a project, and
  the opt-in `worktrees` mode applies each writer as a `team:` commit. Tasks have
  wall-clock/token budgets (editable under Settings → Team budgets and shown on
  each task row) and an owned-file stall guard. The conflict card shows the
  writer diff and base commit and can prepare a model-assisted resolution. Team
  interaction stays in the Team tab. See `docs/TEAMS.md` and
  `docs/TEAM-ORCHESTRATOR.md`.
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
- LSP: lazy external language servers with `lsp_diagnostics`,
  `lsp_definition`, `lsp_references`, `lsp_hover`, `lsp_symbols`, plus gated
  `lsp_rename`, `lsp_format` and `lsp_code_actions`; configured per project or
  auto-detected. Edits use the normal write policy, approval diff, Python syntax
  check and undo records. `repo_map` adds an import-graph PageRank boost and
  uses workspace symbols when a server is available. See `docs/LSP.md` and
  `docs/HARNESS.md`.
- Mission resume: an unfinished mission in the current chat is resumed through
  the composer after boot or chat open; the Settings queue runs unfinished
  missions across projects one at a time. See `docs/MISSION.md`.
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
4. **The Edge0 planning handoff needs an app-owned Tiel server.** External
   `serve` processes cannot be swapped; the checkbox then falls back to Tiel.
5. **A team steer can be lost.** `team_steer` saves the run to disk, but the
   runner holds its own `TeamRun` and overwrites it on the next task
   transition. A steer sent mid-task may never appear in `run.steering`; deliver
   it through the live control queue instead of the saved file.
   Settings now has the Edge0 plan default and an auto-start toggle, but the
   handoff still needs an app-owned server. Edge0's thinking pass is slow
   (minutes); the planner budget is 1800s and a failed load restores Tiel.
5. **Durable runs need the app open.** A closed app is recovered on the next
   launch and auto-resumes when the Team tab polls and the server is healthy,
   but a Windows reboot or a long sleep needs the app relaunched. There is no
   login-task auto-start yet.
6. **Replanning is bounded.** Only `project` runs replan. The planner returns
   4-24 tasks (32 accepted); a replan adds 1-12; `max_replans` defaults to 3.
   Invalid/truncated JSON or an ownership conflict ends replanning. Writer
   ownership is checked inside each batch and against every earlier planner
   batch.
7. **Worktree mode is opt-in and consequential.** It needs a clean tree with a
   HEAD commit and writes one `team:` commit per writer to the current branch.
   A conflict blocks the run and keeps the worktree; the Team tab can take
   theirs, keep ours, write diff3 markers, commit a manual resolution or discard.
   It is not an automatic semantic merge: the markers path still needs a human
   or the lead agent to edit and commit. A writer interrupted after its commit
   but before its task save can re-run from the new HEAD.
8. **Team slots trade context for concurrency.** A durable team restarts the
   app-owned Tiel server at `settings.team_parallel` slots (default 2); llama.cpp
   divides `-c` across slots (102400 becomes 2 x 51200). Normal chat restores one
   slot and the full window. An external `serve` cannot be resized and falls back
   to serial; parallel writers additionally need `worktrees` and disjoint files.
9. **The writer test-loop guard is bounded.** A writer that only edits outside
   its owned files is nudged after ten rounds, and each task has time/token
   budgets. A writer that touches an owned file occasionally can still run to
   the budget; there is no per-goal cost cap yet.
10. **The old client crash is unreproduced.** No dump was found. If it recurs,
    inspect `%LOCALAPPDATA%\llm-client\logs\app.log`,
    `%LOCALAPPDATA%\llm-client\logs\server-8081.log` and Windows Event Viewer.
11. **102k is still close to the 16 GB limit.** The fixed server passes the full
    suite at 102400 context but leaves only ~670-800 MiB free on an RTX 5080.
    Closing other GPU apps or using a smaller context keeps more headroom. The
    app defaults to 32k; the 102k figure is for the eval and power users.
12. **Hugging Face auth is token-only.** A token in Settings unlocks public
    gated/private repos and downloads; split shards and resume still work. The
    Models card renders a safe README subset and up to four repo images; the
    token is not used for Hub OAuth or login flows.

## Next, in order

1. **Physical Android device pass**; the fake-adb loop passes, but real
   rendering, logcat and performance still need hardware.
2. **iOS via remote Mac/CI**; local iOS on Windows is not possible.
3. **Team activity view**: the centre pane should show per-agent cards (current
   tool, file, round, elapsed, budget spend) and a structured activity timeline
   instead of the idle emblem, with steering addressed per agent. See
   `docs/TEAM-ACTIVITY-VIEW.md`; requested 2026-12-05, deliberately deferred.
4. **Team project folders**: a run should create or choose its own project root
   when the goal does not belong in the open workspace, instead of nesting in an
   unrelated repo or reusing a random folder. See `docs/TEAM-PROJECT-FOLDER.md`;
   requested 2026-12-05, deliberately deferred.
5. **Later harness work**: a full tree-sitter symbol graph, per-child
   model/profile selection, mission scheduling that survives a closed app, and
   REA provider auto-configuration. These are larger follow-ups, not blockers
   for the current software list.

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

