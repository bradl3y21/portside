# Team chats

Status: **implemented**, 2026-12-04.

A team chat is a normal Portside chat marked as a team. All of its team
interaction lives in the **Team** tab: the chat transcript and composer, the
start form, the live member board and per-member reports. The Chat tab remains
for ordinary coding and conversation.

The current implementation is a durable task graph, not yet the full redesign.
For the research-backed plan — one accountable writer, read-only scouts, task
contracts, patch-first tools, host-run acceptance checks, a clean-context
reviewer and an eval harness — see `docs/TEAM-IMPROVEMENTS.md`.

## Start one

Open the **Team** tab and type a goal in the start form, or send:

```text
/team Build a landing page for a coffee shop in this folder
```

The start form creates a fresh chat and sends `/team <preset> <goal>`. `web` is
the default preset; `app` and `review` are also selectable.

`/team` switches the chat to code mode, marks it as a team chat, and sends a
mission prompt that tells the lead agent to:

1. initialize the mission and acceptance criteria;
2. call `team(goal=..., preset="web")` or `preset="app"`;
3. inspect and fix the combined result;
4. run the gate and `quality_report`;
5. ask `task(agent="review")` for an independent review;
6. continue autonomously until the gate and review pass.

The sidebar shows team chats as a team marker plus the title. Opening a team chat switches to the Team tab. The Team tab streams the same conversation you would see in Chat, so the team chat is the view of what the members are doing, not a separate panel.

## Team presets

| Preset | Members |
| --- | --- |
| `web` | architect (explore), implementer (general), frontend (general), reviewer (review) |
| `app` | architect, implementer, backend, tester, reviewer |
| `review` | architect (explore), reviewer (review) |
| `project` | planner (explore) -> a validated task graph -> gate -> reviewer |

The host builds the role prompts, so the model only supplies a one-line goal.
Members share a live team board of earlier reports. Every member appears in the
subagent card list and in the Team view. For each task, the prompt renders the
board with dependency reports first, then entries that share a task file, then
newest entries. Duplicate summaries collapse, each summary is deterministically
shortened, and the rendered board stays within a 2000-token budget.

## Phases

A team runs in phase order, not as a free-for-all:

1. **research** Ã¢â‚¬â€ read-only members (for example `architect`) run concurrently.
   Their reports are on the board before any writer starts.
2. **implement** Ã¢â‚¬â€ general writers run in preset order. In the default shared
   workspace they run one at a time, so each sees the previous writer's report
   and files. With `worktrees` on, ready writers with non-empty, disjoint file
   lists run in parallel in separate git worktrees; the host applies their
   patches one at a time afterwards.
3. **review** Ã¢â‚¬â€ read-only reviewers run concurrently after the writers and see
   the finished workspace.

The `review` preset is research followed by review. `web` and `app` run research,
implementation and a final review. Empty phases are skipped. After the team
returns, the lead still inspects the result, runs the gate and asks for its own
independent review.

The `project` preset starts with one read-only planner task. The planner returns
a compact JSON task graph (4-24 tasks, up to 32 accepted, with dependencies and
owned files). The host validates ids, dependencies, cycles, the task ceiling and
writer ownership, synthesizes prompts/acceptance checks and ensures a final
review exists. If the JSON is invalid or the planner fails, a `project` run
falls back to a generic research -> implement -> review graph; `web`, `app` and
`review` use their own preset graphs. A project run never falls back to
web-page tasks. This is the multi-day path: the graph can describe a roadmap
larger than one sitting, and milestone replanning can add 1-12 tasks at a time.
Replanned writers are checked against every earlier planner batch, not just the
current one; normalized paths make `./a.js`, `src\a.js` and `A.js` count as the
same ownership. A later writer may reuse a file when it depends on the earlier
writer (directly or through a verify/review task), so an implement -> verify ->
fix chain is valid; two independent writers may not overlap. Host-generated
`fix-*` writers are exempt because they intentionally touch files named by a
failure or review.

## Durable team runs (v1)

The Team tab start form starts a **durable run** through `team_start`; it does
not rely on the lead model calling `team`. The run is a persisted `TeamRun`
with a task graph and a background runner, so it survives a closed turn and an
app restart. The chat `/team` command remains the model-driven path.

- Tasks have a phase, agent, owner, dependencies, files, acceptance checks,
  attempts, report and evidence.
- The host scheduler runs ready tasks. Read-only tasks may be picked in a batch;
  writers follow the worktree/disjoint-file rule below.
- Every task prompt gets the goal, its dependency reports, the shared board,
  the last gate result and the user's steering.
- The project gate runs before the first review. A gate failure adds a fix task;
  a review `VERDICT: FAIL` adds a fix and another review; `UNKNOWN` adds a
  read-only verification task. Cycle and task budgets bound the loop.
- Every task has a wall-clock and completion-token budget: writers default to
  20 min / 30k tokens; research, verify and review to 10 min / 15k. Settings →
  **Team budgets** overrides those defaults; a task that names its own limit
  wins, and **long run** multiplies the window by four. The task row shows the
  effective window. A budget stop returns an explicit `TASK BUDGET REACHED`
  report (a reviewer gets `VERDICT: UNKNOWN`), never a silent pass.
- A writer's stall timer only resets when it edits a file the task owns. Editing
  or re-running its own test harness for ten rounds triggers the report nudge;
  the task budgets are the backstop.
- A run left active by a closed app is marked interrupted on the next Team tab
  poll and auto-resumed when the server is healthy. The interrupted task is
  retried with its attempt recorded.
- The run strip in the Team tab shows status, current task, gate/review, a task
  list and pause/resume/stop; the composer queues steering for the next task.

### Team server slots

Normal chat starts the app-owned Tiel server with one slot and the full context.
A durable team temporarily restarts it with **team server slots** (Settings,
default 2, max 4), so the scheduler can actually run more than one member at a
time; llama.cpp divides the configured `-c` across slots (at `-c 102400` and two
slots each slot has 51200 tokens). When the run ends, stops or is resumed after a
restart, the slot count is restored or reapplied accordingly. The Team run strip
shows the slot budget and the number of running tasks, and the Settings server
line shows the configured slot count.

An external `serve` process cannot be resized by the app. Team start then
records `server slots unchanged` and falls back to one slot.

### Parallel work

Research and verification tasks may run together, up to the slot budget.
Writers are serialized by default because they share one workspace.

With `worktrees` on, the scheduler may start multiple ready writers in the same
batch, but only when every selected writer names at least one owned file and the
file sets do not overlap. Each writer runs in its own git worktree; the host
applies the patches sequentially, commits each as `team: <title>`, and checks the
main tree is clean before every apply. An apply conflict or dirty main tree
blocks the run and keeps the worktree for inspection. A writer with no file list
always runs alone.

On a `--parallel 1` server the batch is still one task at a time. The scheduler
never starts more members than the slot budget reported by the run.

### Planner JSON repair

The planner is asked for a compact JSON graph. Before falling back to the preset
graph, the host repairs one common class of delimiter slip in the planner's JSON
(a stray `]`/`}` or a missing closer). The repair never changes text inside
strings and is only attempted after a strict parse fails; a repaired plan still
goes through the same host validation. It is deliberately conservative: a stray
early close that would drop later tasks, a report cut off mid-token, and a
truncated tail without a complete last task are rejected and use the preset
graph. This matters for parallelism: a single typo used to discard a plan that
already described two independent writers.

Owned-file overlap is normalized before parallel-writer selection: `./a.js`,
`a.js`, `A.js`, `src\a.js`, `src/a.js` and a `src` directory entry are treated as
the same path, so two writers cannot be selected for the same file or a file
inside another writer's directory.

### Edge0 planner and reviewer

If an Edge0 server is healthy on `settings.e_port` (default 8000) and it is not
the main port, planner/reviewer tasks route there with the Edge0 profile while
writers stay on the main Tiel port. If Edge0 is not running, those tasks fall
back to the main model. Member records show `model:port` in the Team and Agents
lists.

### Edge0 planning handoff

The `Edge0 plan` checkbox on a `project` run means: stop the app-owned Tiel
server, load Edge0 on `e_port`, run the planner there, then stop Edge0 and reload
Tiel before any writer starts. This frees VRAM instead of keeping both models
resident. Settings → **Edge0 plan by default** pre-checks the box.

- The app must own the current server (use Start/autostart, not an external
  `serve` process).
- Settings → **auto-start Edge0** controls whether the handoff may load Edge0
  when no Edge0 server is already healthy on `e_port`. With it off, the handoff
  uses only an Edge0 server that is already running.
- A failed Edge0 load restores Tiel and continues with the compact planner on
  Tiel; it does not block the run.
- If Edge0 was already healthy, the plan uses it; review/writers return to Tiel
  without stopping an external Edge0.
- The handoff is shown as `Edge0 plan` in the run strip and `model:port` on the
  planner member.

### Replanning after a milestone

When a `project` run's tasks are done and the review passes, a read-only
replanner reads the goal, board and last review. It returns either additional
tasks or `{"tasks":[]}`. Additional batches get a new gate/review and are
bounded by `budget.max_replans` (default 3); an empty plan marks the run done.

### Isolated writer worktrees

The Team start form has a `worktrees` checkbox. It is off by default. When it is
on and the project is a clean git tree with a HEAD commit:

- each writer gets a detached worktree from the current HEAD;
- its patch is applied to the main tree with `git apply --3way`;
- the applied changes are committed as `team: <task title>`;
- the worktree is removed and the next writer starts from the new HEAD.

A dirty tree, a missing HEAD, or a conflict blocks the run and keeps the
worktree for inspection. With the checkbox off, or a tree that is not ready,
writers use the shared serialized workspace and no commits are created.

### Conflict resolution

A `patch_conflict` is not a dead end. The Team tab shows a conflict card with
the task, kept worktree, its base commit, the writer's per-file diff and the
files, plus six actions:

- **take theirs** - resolve every conflicted file with the writer's version;
- **keep ours** - keep the main tree's version;
- **write markers** - leave diff3 conflict markers in the main tree and block
  the run so the user or the lead agent can edit the files and then press
  **commit resolved**;
- **ask model** - write markers if needed, switch to Chat and prefill a
  resolution prompt for the chat model; the prompt tells it to edit the files
  without committing, then the user presses **commit resolved**;
- **commit resolved** - verify there are no unmerged files and no `<<<<<<<`
  markers, commit the resolution, remove the worktree and resume the run;
- **discard** - remove the worktree and block the run so it can plan different
  work.

The card opens each file's diff in a collapsed `<details>` block. The backend
always starts with a real `git apply --3way`. Ours/theirs resolve per file, then
require a clean index before committing; a clean three-way apply commits
directly. The resolution is a normal `team:` commit; its short hash is shown in
the immediate status line and recorded in the task report, and the resumed run
continues at the gate. Conflict paths are validated so a card cannot point
outside Portside's worktree folder.

### Dual review

`dual review` on the start form asks for two independent clean-context reviews
after the writers and gate pass. The primary review uses Edge0; the second
review (`review_local`) uses Tiel. The host merges the two verdicts
deterministically: **PASS only if both pass**, **FAIL if either fails**, and
**UNKNOWN** otherwise. The merged report keeps both reviews, capped, so a
disagreement stays visible.

The option needs a healthy Edge0 on `e_port`; without it the run records
`second independent review needs a healthy Edge0` and uses the single reviewer.
The primary and second reviews never share the writer board or conversation.

### REA broker/cache

When a plan assigns `"agent":"rea"`, the REA tools go through one host-side
broker. Calls are serialized, so parallel scouts cannot hammer the same native
tool at once, and successful results are cached by **target content hash + tool
+ canonical arguments** under `%LOCALAPPDATA%\llm-client\rea-cache`. Cache
hits/misses are exposed in the server payload. Errors are never cached. The
cache key sorts object keys, so equivalent argument objects share an entry.
This keeps large evidence out of prompts (the normal result summarizer still
runs) and avoids repeated analysis of the same binary or file.

The old phase-based `team` tool still runs one research -> implement -> review
cycle in the chat. The durable runner is the long-horizon path.

## Team view

The **Team** tab in the main shell lists the current chat's members. Select a
member to see its report and transcript, stop it, inspect its worktree diff, or
apply its worktree. The composer at the bottom of the Team tab sends into the
same chat. While a team is running, **Enter steers the team**: the note is queued
and folded into the next model or member round, and a new member sees it in its
prompt. The Stop button cancels the running turn.

Team chats do not open detached chat windows; open them in the main window so
the board and steering stay together.

## Limits

- Read-only phases run concurrently. Writers are serialized unless `worktrees`
  is on and their file lists are non-empty and disjoint; then they run in
  parallel worktrees and their patches are applied one at a time.
- The board updates from saved member metadata; it does not stream every token
  from every member live.
- The durable runner uses the existing subagent runner and worktrees. It is a
  background thread in the app, not a separate team process or remote worker
  pool.
- The lead model still chooses whether to call `team`; `/team` strongly shapes
  that choice but does not fake a team result. The Team tab start form does not
  depend on that choice.

## Verification

- `/team` from the Team tab started a team chat and switched to the Team view.
- A web team ran in phase order: architect (research), implementer and frontend
  (serialized writers), then reviewer. Each writer's prompt contained the
  earlier reports from the shared board.
- A steering note sent through the Team composer while the team was running
  reached the writers and added `steering-ok` to the generated footer.
- The review preset's reviewer returned a report with `Screenshots attached: 0`
  on Tiel, which does not report image support; no image-input error occurred.
- A clean web team on Tiel completed all four phases: architect (research,
  8s), implementer (29s), frontend (15s), reviewer (57s, `VERDICT: PASS`).
  The reviewer had previously looped on re-reading files because only its two
  newest tool results stayed in the request.
- Reviewers now keep twelve tool results and get a final no-tools report round
  after eight tool rounds. Read-only children stop after six rounds without new
  evidence; writers stop after ten rounds without an edit.
- Browser tool activity and a background `browser_screenshot` ran while the
  Team tab stayed active. The native browser was hidden offscreen for capture
  and the screenshot file was written.
- A durable web run started from the Team tab completed research -> implement
  -> frontend -> gate -> review with `VERDICT: PASS` without an agent turn; the
  Team tab showed the run strip, current task and task board.
- That run was then killed during review, the app was restarted, and the run
  recovered the interrupted task (`resume_count: 1`) and finished with
  `VERDICT: PASS` once the server was healthy.
- A review-preset run returned `VERDICT: FAIL`, added `fix-3`, and the follow-up
  `review-4` passed (`cycles: 2`).
- A `project` run on Tiel planned 8 tasks in one compact JSON graph; the host
  validated it, ran all writers and a verify task, and finished with
  `VERDICT: PASS`.
- A team-built context engine under `tools/context_engine` passed its gate and
  review: 16/16 Python tests, `GATE PASS`, `VERDICT: PASS`.
- A second long-run project team built the v2 context engine: 23/23 Python
  tests, 10/10 tasks, 1 replan, `GATE PASS`, `VERDICT: PASS`. The Team tab now
  shows a durable completion summary with goal, tasks, gate/review, changed
  files and task reports; the last finished run survives a restart.
- A writer that stayed in its own Node test harness was stopped by the
  owned-file stall guard: it nudged the writer, got a partial report, and the
  run completed.
- The Edge0 planning handoff loaded Edge0 on port 8000, ran the planner, hit its
  then-600s budget, ejected Edge0, reloaded Tiel and continued with the preset
  graph. The Edge0 planner budget is now 1800s.
- A worktree-mode project run applied its first two writers as `team:` commits
  and kept `git status` clean; the third writer remained in its own Node test
  harness, which is recorded as a remaining task-level guard risk.
- A live two-writer run planned `t2` (a.txt) and `t3` (b.txt) with no dependency,
  repaired one stray planner delimiter, started both writers at the same second
  and finished them 5Ã¢â‚¬â€œ6s later in separate worktrees. `/slots` showed two slots
  at `n_ctx 51200` during the run; after the run it showed one slot at
  `n_ctx 102400`. Gate and review both passed.
- Parallel-batch policy, team slot settings, the slot restore, planner JSON
  repair and worktree apply/commit each have deterministic tests.
- Team harness (P0/P1): test files are locked for writers, the project gate runs
  after every isolated writer, no-op worktrees and shared writers fail and
  retry, oversized writes are rejected, `apply_patch` is offered, the reviewer
  gets a clean diff packet, and `feature_list.json` / `progress.json` track the
  run. Failure codes and adaptive retry budgets are shown in the Team tab.
- Headless: `llm-client team <project> <workspace> <preset> <goal...> --port N`
  runs the durable scheduler against an already-running server. Smoke runs:
  shared workspace 34s and worktrees 49s, both 6/6 with gate/review PASS.
- P2: a conflicted worktree produces a conflict card and all five actions;
  take-theirs, keep-ours and markers are covered by a real git test, and the
  marker path refuses to commit while `<<<<<<<` remains.
- P2: the REA broker cache key is stable across argument order, separates
  targets and tools, and round-trips a cached result.
- P2: a dual-review run schedules one second review on `review_local` with the
  writer dependencies; merged verdicts are PASS/PASS, FAIL on either failure,
  and UNKNOWN otherwise.
- P2: `tools/team_eval.py` appends a hidden `test_hidden_*` suite after the
  public gate and records it separately. Hidden subset (greet, models, docs):
  team and baseline both pass the public and hidden checks; see
  `docs/TEAM-EVAL.md`.
- Full 102k run: **team 10/10, hidden 10/10**, no test files changed. The
  server's reasoning-preserve prompt path was the cause of the earlier
  intermittent crashes; `--no-reasoning-preserve` is now a default llama-server
  argument.
- `cargo test`: **289 passed, 5 ignored, 0 failed**; shipped context engine:
  **v2, 23 Python tests passed** (2026-12-04).
