# Team orchestrator: long-horizon teams

Status: **implemented v1**, 2026-12-03. The phase-based team remains the chat
tool path; the Team tab starts a durable run through the orchestrator in
`src/team.rs` and `web::app`.

## Problem

The phase-based team is good for one sitting: research, write, review, return
one report. It is not enough for a multi-day project:

- It lives inside one agent turn. Closing the app, stopping the turn, or a
  model failure ends the whole team.
- The plan is a fixed preset. There is no task graph, dependency tracking,
  retry policy, or way to add work after the first review.
- Writers share one workspace and run serially. There is no file ownership or
  isolated merge step.
- The board is free text. Later members get a truncated pile of reports, not a
  structured handoff.
- There is no budget, no blocked state, and no supervisor that keeps a project
  moving for days.

## Goals

- **Durable**: every state change is persisted; the app can restart and resume.
- **Long-horizon**: a run can execute for days, one bounded task at a time,
  until acceptance is met or a real blocker is found.
- **Orchestrated**: a host scheduler owns the task graph, dependencies,
  retries and budgets. Models plan, work and review; they do not own the loop.
- **Cooperative**: every task sees the goal, acceptance criteria, its files,
  dependency reports and a compact shared board. Reports are structured.
- **Verified**: no writer task is done without evidence; a milestone gate and a
  reviewer verdict decide whether the run is done.
- **Safe**: writers are serialized in the shared workspace (or isolated in a
  worktree with an explicit apply step), approvals and gate stay in force, and
  repeated calls, stalls and budgets stop runaway work.

## What is live in v1

- A `TeamRun` is stored under
  `%LOCALAPPDATA%\llm-client\projects\<project>\teams\` after every transition,
  with an atomic temp-file write and a `.bak` fallback.
- The Team tab start form calls `team_start`; the run is a background thread,
  not an agent turn. Chat no longer has to stay in a "generating" state.
- The runner executes the preset task graph (`web`, `app`, `review`), passes
  dependency reports and the board into each task, runs the project gate before
  review, and keeps the existing subagent guards.
- The `project` preset starts with a read-only planner. The planner returns a
  compact JSON graph (ids, titles, phases, dependencies, owned files); the host
  validates it, synthesizes the prompts and acceptance checks, forces read-only
  phases to explore/review agents, and falls back to the `web` preset when the
  JSON is invalid or truncated. A narrow delimiter repair rescues an unclosed
  tail that ends at a complete task; a stray early close, a mid-token cut-off
  and a truncated last task still fall back. The planner gets an 8192-token
  output budget.
- Read-only research and verification tasks run in parallel up to the server's
  slots. With the opt-in `worktrees` mode, ready writers whose non-empty file
  lists are disjoint also run in parallel worktrees; the host applies their
  patches one at a time. Shared-workspace writers always run alone.
- A durable team borrows team server slots (`settings.team_parallel`, default 2,
  max 4) by restarting the app-owned Tiel server; normal chat keeps one slot and
  the full context. The run strip shows the slot budget and running count.
- Planner and review tasks route to a healthy Edge0 server on `settings.e_port`
  when one is running; writers stay on the main Tiel port. Subagent records now
  carry `model` and `port`, shown in the Team/Agents lists.
- After a passing `project` review, a read-only replanner can add up to
  `budget.max_replans` new task batches. It returns `{"tasks":[]}` to finish;
  each added batch gets a fresh review and gate.
- Every task has a wall-clock and completion-token budget (`max_secs`,
  `max_tokens`; phase defaults are 20 min / 30k for writers and 10 min / 15k for
  read-only roles). A budget stop returns `TASK BUDGET REACHED`, or
  `VERDICT: UNKNOWN` for a reviewer, never a pass.
- A writer only resets its no-progress timer by editing an owned file. Test-file
  churn triggers the report nudge; the task budgets are the backstop.
- The `Edge0 plan` handoff stops the app-owned Tiel server, loads Edge0 on
  `e_port`, runs the planner, then ejects Edge0 and reloads Tiel before writers.
  A failed load restores Tiel and continues with the preset planner.
- Isolated writer worktrees are opt-in (the Team tab `worktrees` checkbox). They
  need a clean git tree with a HEAD commit. Each writer patch is applied to the
  main tree with `git apply --3way`, committed as `team: <title>`, and the
  worktree is removed. A conflict or dirty tree blocks the run and keeps the
  worktree for inspection; otherwise the shared serialized path is used.
- A review `VERDICT: FAIL` adds a fix task and a follow-up review. `UNKNOWN`
  adds a read-only verification task and another review. The cycle/task budgets
  bound this loop. A reviewer that returns no text gets an explicit UNKNOWN,
  never a fake pass.
- A run left by a closed app is recovered as paused/interrupted on the next
  Team tab poll, then auto-resumed when the server is healthy. A task that was
  running is retried with its interrupted attempt recorded.
- The Team tab shows the run status, current task, gate/review line, task list,
  board and member reports, with pause, resume, stop and steering. The older
  member diff/apply controls still work for worktree children.
- Verified live: a web run completed research -> implement -> frontend -> gate
  -> review with `VERDICT: PASS`; a second run was killed during review,
  restarted, recovered the interrupted review and finished with `VERDICT:
  PASS` (`resume_count: 1`).

## Data model

Store one `TeamRun` per file:

```text
%LOCALAPPDATA%\llm-client\projects\<project>\teams\<team-id>.json
```

```rust
TeamRun {
  id, project, chat, goal, preset, workspace,
  status: Planning | Running | Paused | Blocked | Done | Failed | Stopped,
  created, updated, resume_count,
  planned, isolate_writers, replans, replan_done,
  budget: TeamBudget,
  tasks: Vec<TeamTask>,
  board: Vec<BoardEntry>,
  gate: TeamGate,          // last gate result
  review: TeamReview,      // last verdict and report
  last_error, version,
}

TeamTask {
  id, title, phase: Research | Implement | Review | Verify | Fix,
  agent: explore | general | review | <project agent>,
  prompt, depends_on: [task-id], files: [path],
  acceptance: [string],
  max_secs, max_tokens,   // per-task budgets; 0 = phase default
  status: Pending | Ready | Running | Done | Failed | Blocked | Skipped,
  attempts, max_attempts, owner, report, evidence: [string],
  started, finished,
}

BoardEntry {
  task, phase, owner, summary, files, evidence, at,
}

TeamBudget {
  max_wall_secs, max_tasks, max_attempts_per_task,
  max_consecutive_failures, max_cycles, max_replans, max_idle_secs,
}
```

Writes are atomic (write a temporary file, then rename). The transcript and
the full subagent reports stay in the existing subagent store; the board keeps
short summaries only.

## Scheduler

One runner thread per active run. It is independent of a chat turn, so the
Team tab stays interactive and the run survives a closed turn.

```text
loop:
  control = stop | pause | run
  run = load()
  if stopped/paused/done/blocked/failed: save and yield
  if budget exhausted or no progress for max_idle_secs: block and notify
  ready = tasks whose dependencies are done
  if ready is empty:
      if all tasks done: supervisor review
      else: block with "dependency cycle or no ready task"
  pick the next batch:
      - read-only tasks may run in parallel
      - isolated writers with non-empty disjoint files may run in parallel
      - shared-workspace writers run one at a time in task order
  for each picked task:
      mark Running, save
      run the existing subagent runner with a task prompt
      store report/evidence, mark Done or Failed, save
      run check/gate after a writer if configured
  after each cycle: update board, prune prompt slices, save
```

Every task run is a fresh subagent context, so model context cannot grow for
days. The task prompt is rebuilt from durable state:

```text
Team goal, acceptance criteria, budget/cycle
Your task, phase, owned files, acceptance checks
Dependency reports (full for direct deps, summaries for the rest)
Shared board (recent entries plus the research/plan)
User steering (persisted queue)
What to return: files changed, commands and results, evidence, risks
```

## Planning and supervision

The host does not trust a model to keep the loop alive. It owns a deterministic
fallback plan from the preset:

| Preset | Tasks |
| --- | --- |
| `project` | planner -> research -> implementer -> verify -> reviewer; a bad plan uses a generic research/implement/review fallback, never web-page tasks |
| `web` | architect (research) -> implementer -> frontend -> gate -> reviewer |
| `app` | architect -> implementer -> backend -> tester -> gate -> reviewer |
| `review` | architect -> reviewer |

A planner agent may refine the plan into a larger task graph: 4-24 tasks (up to
32 accepted), and replans add 1-12 tasks at a time. The host validates unique
ids, known dependencies, no cycles, the task ceiling and writer ownership
(including overlap with earlier planner batches; normalized paths count as the
same file). A later writer may reuse a file when it depends on the earlier
writer, so implement -> verify -> fix chains are allowed; independent overlap is
rejected. It falls back to the preset plan if parsing fails.

After the planned tasks are done, a **supervisor** reviews the whole run against
the goal and acceptance criteria:

- `VERDICT: PASS` -> run is Done.
- `VERDICT: FAIL` -> add a fix task with the findings, re-run gate, re-review.
- `VERDICT: UNKNOWN` -> add a research/verification task, or block after the
  cycle budget is spent.

This is what allows a run to continue for days: work is not a fixed list, but a
loop that turns verified failures into new bounded tasks. A cycle that adds no
new task and no new evidence blocks the run instead of spinning.

## Cooperation

- **Board**: every finished task appends a compact entry (summary, files,
  evidence). Later tasks see the research plan, their direct dependencies in
  full, and recent entries in summary.
- **File ownership**: a task declares the files it owns. Writers cannot run at
  the same time in the shared workspace; a task that touches another writer's
  files waits or is rejected. This becomes the merge contract when worktrees
  are added.
- **Handoff**: a writer must return files changed, commands and results,
  evidence and remaining risk. The next task receives that report, not just the
  final prose.
- **Steering**: user notes are appended to a durable queue. Every new task sees
  the queue; a running task sees new notes at its next round.
- **Review**: the reviewer sees the board, gate result and screenshots (only
  when the server reports image support). Its verdict is a gate, not a comment.

## Durability and resume

- Save before and after every task.
- On boot/open, load unfinished runs. A task left `Running` becomes `Pending`
  with `attempts += 1` and an `interrupted` evidence line.
- Auto-resume only when the run is autonomous and the app has the same
  workspace, port and model. Otherwise show a Resume button and the reason.
- `resume_count` is bounded; repeated crashes pause the run instead of looping.
- Pause stops after the current subagent returns. Stop cancels the subagent and
  marks the run Stopped.
- A taskbar/beep notification fires on Done, Blocked and Failed.

## Budgets and safety

- Per subagent: existing 4 hour wall clock, repeated-call guard, stall guard.
- Per task: wall clock and completion-token budget. Writers 20 min / 30k;
  research, verify and review 10 min / 15k. A budget stop is an explicit report,
  not a silent crash.
- Per team: wall clock (default 7 days), max tasks (200), attempts per task (3),
  consecutive failures (3), supervisor cycles (20), replan passes (3), idle time
  (1 hour).
- Writers are serialized in the shared workspace by default. The opt-in
  worktree mode requires a clean tree with a HEAD commit; ready writers with
  non-empty disjoint file lists may run in parallel there, and each patch is
  three-way applied and committed one at a time. A conflict blocks instead of
  forcing a merge, and the main tree is checked clean before every apply.
- A team borrows `settings.team_parallel` server slots (default 2) and restores
  one slot when it ends. Each slot receives a share of `-c`; the UI shows both
  the slot budget and the running task count.
- Gate and approvals remain in force. A blocked run reports the exact command,
  file or decision it needs.

## UI

The Team tab becomes a control room, not a chat transcript:

- run header: goal, preset, status, elapsed, budget, cycle;
- task board: phase, status, owner, attempts, evidence, current task;
- shared board and member reports (existing cards);
- gate and review verdicts;
- pause / resume / stop / steer;
- a resume banner for interrupted runs.

The Chat tab remains the conversation surface. The Team tab polls `team_status`
and renders durable state; it does not depend on a model turn being open.

## Implementation status

1. **Done** - `src/team.rs`: data model, preset plan, dependency scheduler,
   retry/budget/replan rules, atomic persistence and 14 module tests.
2. **Done** — background runner per run, task prompt builder, subagent calls,
   pause/resume/stop, save after each transition.
3. **Done** — `team_start`, `team_status`, `team_pause`, `team_resume`,
   `team_stop`, `team_steer`; run strip, task board and controls in the Team tab.
4. **Done** - gate before review, supervisor FAIL/UNKNOWN loop, fix and verify
   tasks; live PASS and interrupted-resume runs.
5. **Done** - `project` planner: compact JSON graph, host validation and prompt
   synthesis, read-only agent enforcement, and preset fallback. Live 8-task run
   ended in `VERDICT: PASS`.
6. **Done** - parallel read-only research/verify batches; shared-workspace
   writers stay serialized.
7. **Done** - Edge0 planner/reviewer routing on a healthy `settings.e_port`,
   plus `model`/`port` in child records and Team/Agents rows.
8. **Done** - milestone replanning after a passing `project` review, bounded by
   `budget.max_replans`.
9. **Done** - opt-in isolated writer worktrees: clean-tree check, `git apply
   --3way`, one `team:` commit per writer, worktree cleanup, and a blocked run
   with the worktree kept on conflict.
10. **Done** - per-task wall-clock/token budgets and owned-file progress, so a
    writer testing its own harness cannot run for hours without a report.
11. **Done** - Edge0 planning handoff: stop app-owned Tiel, load Edge0, plan,
    eject Edge0, reload Tiel before writers; failed load restores Tiel.
12. **Done** - team server slots (`settings.team_parallel`, default 2, restored
    to 1 at run end), parallel writers with disjoint files in worktree mode,
    slots/running count in the Team strip, and planner delimiter repair.

## Next

- **Remaining budget**: the task row shows the configured window; add elapsed
  time and consumed tokens so the remaining budget is visible live.
- **Model-assisted conflict resolution**: the card can prefill a resolution
  prompt and write markers; a future pass can let the run request it directly
  and verify the result before the commit.
- **Token/cost budget**, auto-start on login, and a notification policy for
  multi-day runs.
