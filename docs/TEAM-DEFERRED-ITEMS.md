# Team deferred items — implemented 2026-12-06

This closes the four items that `docs/TEAM-PHASE-0-1.md` explicitly deferred.
Phase 0/1 remains unchanged and the full suite is still green.

## 1. Explicit events, artifacts and cost

`team_db` already had the append-only tables; the runner now writes the typed
rows on the transitions, not only on a state save.

| Event | When | Payload |
| --- | --- | --- |
| `task_started` | after `mark_running`, before the model call | task, phase, owner, agent, attempt, files, model |
| `task_finished` | whenever status/finished/attempts changed | status, failure code, report excerpt, evidence count, artifact SHA, model |
| `gate` | every host gate: review gate, writer acceptance, post-writer build, mechanical build/smoke | source, command, pass/fail, output excerpt |
| `verdict` | a Done review task | verdict, reviewer, model, findings, evidence SHA |
| `artifact` | task evidence bundle, review screenshots, final run bundle | kind, path, SHA-256, bytes |
| `cost` | every processed task | role, model, input/output/total tokens, USD |
| `run_finished` | terminal run | status, summary, last error, final summary |

Artifacts:

- `teams/artifacts/<run>/task-<id>-a<attempt>-<finished>.json` — task report,
  evidence, gate/review context, model, screenshots.
- `teams/artifacts/<run>/run-<status>-<updated>.json` — final run view, task
  summaries, changed files, screenshots.
- Review screenshots are recorded as `kind='screenshot'` artifacts.
- Every artifact row is content-addressed with SHA-256 and size, and its path is
  in the `artifacts` table. The event points at the same hash.

Cost: `run_blocking_subagent_traced` returns the child's prompt/completion
tokens. The runner records them per task in `costs` (USD 0 for local inference;
the token counts are what matter for routing and eval comparisons).

## 2. Full write lease

- `team_db::try_lease` now uses one conditional upsert. Two processes cannot
  both pass a check and then both insert; a live foreign lease changes zero
  rows.
- `team_db::guard_write` is the short-mutation guard. If this process already
  owns the runner lease, the guard is non-releasing; if the run is idle, it
  takes the lease and releases it on drop.
- `team::process_owner()` is one stable `pid-<n>` id for the runner and every
  GUI mutation in the process.
- `start_team_runner` acquires the lease **before** the first save and hands it
  to the runner thread. There is no unsaved/leased gap.
- Guarded GUI paths: start, pause, resume, stop, steer, conflict apply, conflict
  commit, conflict discard, and the automatic saves in `team_status`
  (final-summary repair, interrupted-run recovery).
- `team::recover` no longer clears a live foreign lease and skips a run that
  another process is still working on.
- Tests: atomic race with eight contenders (one winner), foreign guard refusal,
  same-owner guard does not release the runner lease.

## 3. Team workbench

Backend:

- `team_db::workbench(dir, run)` returns the run payload plus ordered events,
  artifacts, verdicts, costs and eval rows.
- `team_db::export_bundle(dir, run)` writes
  `teams/exports/<run>-workbench.json`.
- Commands: `team_workbench`, `team_workbench_export`, `team_open` (allowlisted
  to the team evidence folder or the current workspace).

UI:

- A **workbench** button in the run card opens a panel with:
  - event timeline (click an event to expand its JSON payload),
  - evidence/artifact list (click opens the file),
  - verdicts with findings,
  - cost rows with input/output tokens,
  - task/run diff,
  - screenshot buttons,
  - **replay** (steps the timeline every 700 ms),
  - **export** (writes and opens the portable JSON bundle).

## 4. Eval suite and baseline

- `llm-client team-eval [output-dir]` runs **32 deterministic cases × 3 trials**
  against the real host gates. It starts no model and no team process.
- Baseline: `docs/TEAM-EVAL-BASELINE.md` and
  `tools/team_eval_harness.json`.
- Result: `pass@1` **100%**, `pass@3` **100%**, fake-done **0%**, evidence
  **100%**, 6,460 seeded tokens, 1.72 s.
- The suite covers fake-done (budget, empty, loop, unverified claim), no-op
  writer, 10-file plan, test-owned plan, weak/URL research, UI screenshots,
  security, multi-part, extension, regression, review verdicts, cost, evidence
  bundles and event order.

## Verification

- `cargo test`: **388 passed, 0 failed, 6 ignored** (one ignored child process
  fixture, five pre-existing ignored tests).
- `cargo build --release`: **16.10 MB** (`16,883,712` bytes), under the 30 MB
  cap.
- The workbench export was exercised against the production `team.db` through
  the running GUI (export written, read back, then removed).
- Production `team.db` is unchanged by the read paths; the eval writes under
  `%LOCALAPPDATA%\llm-client\evals\harness`.
