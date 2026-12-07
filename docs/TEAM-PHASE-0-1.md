# Team Phase 0/1 — implemented 2026-12-06

This is the first slice of `TEAM-FEATURE-REDESIGN.md`. It is deliberately a
shadow store plus hard completion gates, not the full builder/verifier rewrite.

## What landed

### Phase 0 — memory substrate

- **`src/team_db.rs`** (new): SQLite (rusqlite `bundled`) beside the JSON runs.
  - WAL, `busy_timeout`, schema for `runs`, `tasks`, `events`, `artifacts`,
    `verdicts`, `costs`, `evals`, `leases`, plus an optional FTS5
    `memory_fts`.
  - `record` upserts the run and its tasks and appends an append-only `state`
    event with a SHA-256 payload.
  - `import_existing` imports every pre-existing `team-*.json` once.
  - `load_run` / `list_runs` / `delete_run`, `append_event`,
    `record_artifact`, `record_verdict`, `record_cost`, `record_eval`,
    `search_memory`.
  - **One writer lease**: `try_lease` / `renew_lease` / `release_lease` /
    `clear_lease`; a second process is refused while the first lease is live.
- **`team::save_at`** still writes the JSON export and ledger, then records the
  shadow DB. A DB failure is logged, never allowed to lose the JSON run.
- **`team::load_at`** prefers the database and falls back to JSON/`.bak`.
- **`team::list_at`** merges JSON and DB by id, taking the newer `updated`.
- **`team::move_chat_runs_at`** deletes the source DB row after the move.
- **`team::recover`** clears a stale lease before marking an interrupted run
  paused.
- **`team_runner`** acquires the run lease before the loop, renews it each
  iteration, and stops if the lease is lost. The CLI prints the refusal; the
  GUI gets the blocked event.

### Phase 1 — completion and evidence gates

- **Incomplete report** (`team_incomplete_report`): empty, `TASK BUDGET
  REACHED`, `time budget reached`, `no report text was produced`, `no report
  was produced`, `empty report` -> task failure (`incomplete_report`), never
  `done`.
- **Plan scope** (`team::validate_plan_scope`):
  - a writer may own at most **3 files** (`MAX_WRITER_FILES`);
  - a writer may not own a test file unless the task is explicitly a test task
    (title/prompt says test); otherwise the plan is rejected and the preset
    fallback is used;
  - a review in the planner batch must depend on every writer in that batch.
  - the plan task's JSON is checked before it is marked done; a rejected plan
    retries instead of entering the run.
  - `apply_plan_inner` enforces the same scope for the GUI/paste path.
- **Research evidence** (`team_research_evidence`): every non-plan/non-replan
  research task must cite a `path:line` (Windows and POSIX paths; URLs are
  ignored). A plan-only report fails with `research_evidence`.
- **Prompt/acceptance**: the planner prompt now states the 3-file/one-defect
  split, the research `path:line` rule, and the review dependency rule; the
  research task prompt and default acceptance carry the citation requirement.
- **Retryable codes**: `incomplete_report`, `plan_scope`, and
  `research_evidence` are added to the explicit-resume allowlist.

## Verification

- `cargo test`: **377 passed, 0 failed, 5 ignored**.
  - Includes new `team_db` tests (round-trip, import, events, artifact hash,
    FTS search, lease, delete) and the Phase 1 gate tests (incomplete report,
    research citation, plan scope, mega-writer rejection).
- `cargo build --release`: **15.70 MB** (`16,466,944` bytes), under the 30 MB
  cap.
- The production `team.db` imported the existing runs: **5 runs / 68 tasks /
  109 FTS rows**, `json_imported=1`. The imported runs are rows, not synthesized
  events; the event log starts with the next save.
- The full suite was run twice; the first pass caught the sample-run task count
  and the existing writer-test fallback test; both were fixed without changing
  the existing test's intent.

## What was deferred in this slice

These four items were **deferred, not rejected**, and were implemented on
2026-12-06 — see `docs/TEAM-DEFERRED-ITEMS.md` for the design and verification:

- explicit `task_started` / `task_finished` / `gate` / `verdict` / `artifact` /
  `cost` events, with content-addressed evidence bundles;
- a write lease on every GUI mutation, not only `team_runner`;
- the Team workbench (timeline, diff, evidence, verdicts, screenshots, cost,
  replay/export) over `team.db`;
- the 32-case deterministic harness eval suite and baseline
  (`docs/TEAM-EVAL-BASELINE.md`).

Still outside this line of work (Phase 4+): exposing `search_memory` to the
builder, the negotiated sprint contract, a separate Playwright evaluator, and
vector memory. The schema keeps `tasks` as the per-run unit; the proposal's
`sprints` map to implement/fix tasks.

## Files touched (Phase 0/1 slice)

- `Cargo.toml` - `rusqlite` bundled.
- `src/main.rs` - `mod team_db`, later `mod team_eval`.
- `src/team_db.rs` - new store.
- `src/team.rs` - DB hooks, lease recovery, plan scope, prompt/acceptance,
  retry codes, tests.
- `src/web/app.rs` - completion/evidence pre-check, plan validation, lease in
  `team_runner`, tests.
- `src/team_eval.rs` - deterministic harness suite (later slice).
- `ui-web/{index.html,app.js,app.css}` - Team workbench (later slice).
