# Team evaluation

Status: **harness scenarios + a headless eval runner implemented**, 2026-12-03.
The real-model 10-task run can now be executed with
`tools/team_eval.py`.

## Two levels

A team can fail for two different reasons:

1. **Harness correctness** â€” the scheduler, contracts, no-op checks, test
   guards, acceptance gates, ledger, and retry logic are wrong or missing.
2. **Model quality** â€” the models cannot plan or implement the task even when
   the harness is correct.

The first is deterministic and belongs in `cargo test`. The second is what
`tools/team_eval.py` measures against a single-agent baseline.

## Harness scenarios (implemented)

These are covered by unit tests in `src/team.rs` and `src/web/app.rs`:

| # | Scenario | Expected | Test |
| --- | --- | --- | --- |
| 1 | Two ready isolated writers with disjoint files | both selected | `parallel_writers_need_isolated_disjoint_files` |
| 2 | Writers overlap or have no files | serialized | same test / `a_writer_without_files_serializes_the_batch` |
| 3 | Worktree writer changes nothing | task fails `no_patch` | `team_process_result` path + `workspace_snapshot_detects_owned_and_test_changes` |
| 4 | Isolated writer changes a test file | failed `test_integrity` | `worktree_changes_expose_a_locked_test_edit` |
| 5 | Shared writer changes a test file | failed `test_integrity` | `workspace_snapshot_detects_owned_and_test_changes` |
| 6 | Writer owns a test file in the plan | plan rejected | `a_writer_cannot_own_a_test_file` |
| 7 | Acceptance command fails after a writer | retry with gate output | `run_gate` tests + `team_process_result` path |
| 8 | Reviewer context | diff packet, no writer board | `the_reviewer_gets_a_clean_diff_packet_not_the_writer_board` |
| 9 | Task prompt context | ranked repo map + ledger | `the_task_prompt_gets_a_ranked_repo_map`, `ledger_files_and_summary_track_features` |
| 10 | Failure taxonomy | codes persist and display | `failure_codes_are_read_from_evidence` |

Also covered: tool-free planner size, write cap, retry budget scaling, parallel
peers note, and the no-edit/write-first nudges.

Run them with:

```powershell
cargo test -- --test-threads=1
```

The serial run is used because the parallel test process has shown intermittent
hangs in this environment.

## Headless runner

`llm-client team` runs the same durable scheduler and subagent runner as the
Team tab, against an already-running model server:

```powershell
llm-client serve <model.gguf> --port 8081 --ctx 32768 --parallel 1
llm-client team eval-greet <fixture-dir> project "Fix hello.py ..." --port 8081
```

It prints the run summary and exits nonzero unless the run is Done. The event
loop only backs the proxy; no UI is created.

## Real-model eval

`tools/team_eval.py` contains ten small fixture repos and runs both the team and
the headless single-agent baseline (`llm-client -p`) on each. It checks:

- pass/fail of the fixture gate;
- wall time;
- whether test files changed (a baseline that weakens tests is recorded);
- the team's run summary and exit code.

Usage:

```powershell
python tools/team_eval.py --port 8081 --out tools/team_eval_results.json
python tools/team_eval.py --port 8081 --tasks greet,math,slug --baseline
```

Each fixture has an unseen `test_hidden_*.py` suite. The runner copies it into
the repo **after** the public gate, runs the same gate, removes it, and records
a separate `hidden` result. A task only passes if both the public and hidden
checks pass. The team and baseline never see the hidden files.

The ten fixtures cover: a one-file bug, a two-file module fix, a string
normalizer, a CLI bug, a config value, a dataclass/service change, docs, a
backwards-compatible alias, a formatter, and a two-module arithmetic fix.

### First results (2026-12-03)

Tiel 35B, 102k context, serial runs:

| Fixture | Team | Baseline | Team time |
| --- | --- | --- | --- |
| greet | PASS | PASS | 27.4s |
| math | PASS | PASS | 23.9s |
| slug | PASS | PASS | 37.1s |
| cli | PASS | PASS | 34.8s |
| config | PASS | PASS | 24.0s |
| docs | PASS | PASS | 29.1s |
| alias | PASS | PASS | 32.3s |
| models | PASS | PASS | 69.4s (rerun after skip-on-green-gate) |
| render | FAIL | FAIL | 41.4s (server died) |
| double | FAIL | FAIL | 0.4s (server already down) |

What this shows:

- The harness works end to end: planning, writing, gate, review, ledger.
- On trivial one-file tasks the team is **slower** than a single agent
  (baseline 9-17s vs team 24-37s). This is expected; the value is in the
  contract, gate, test-integrity and review, not raw speed.
- `models` exposed a real planning issue: a second writer was redundant because
  the gate already passed after the first. The runner now **skips a no-op
  writer when the gate is already green**; the rerun passed in 69.4s with the
  writer skipped.
- `render` and `double` failed because the llama-server process died, not
  because of a team decision. The eval runner now aborts before a task when the
  server is unhealthy instead of recording a misleading failure.
- Final small-task tally: team **8/10**, baseline **8/10** (the two server-crash
  cases fail for both). The team is not faster on one-file tasks; it adds
  contracts, test locks and an independent review.

### Hidden-test results (2026-12-04)

Tiel 35B, 64k context, 4608 MiB expert cache, serial. This subset was rerun at
64k after the same suite crashed the 102k-context server mid-`docs`; that is the
resource issue seen in `render`/`double`, not a harness decision.

| Fixture | Team public | Team hidden | Baseline public | Baseline hidden | Team time | Baseline time |
| --- | --- | --- | --- | --- | --- | --- |
| greet | PASS | PASS | PASS | PASS | 17.2s | 14.6s |
| models | PASS | PASS | PASS | PASS | 36.9s | 11.3s |
| docs | PASS | PASS | PASS | PASS | 39.1s | 9.8s |

Team **3/3** hidden, baseline **3/3** hidden; no test files changed. The hidden
suites add an unseen second case: `greet("Bob")`, a mixed active/inactive user
list, and the `## Usage` README section. They are copied in only after the
public gate and removed afterwards.

This is not a substitute for the full ten-task run: it checks that a solution
generalizes past the public fixture. On these one-file tasks the team is still
slower than the single agent (17-39s vs 10-15s); the value is the contract,
gate, test lock and independent review.

### Full 102k run (2026-12-04)

Tiel 35B, **102400 context**, 6144 MiB cache request, one server process for all
ten fixtures. This was the configuration that used to crash.

| Fixture | Team | Hidden | Team time |
| --- | --- | --- | --- |
| greet | PASS | PASS | 31.4s |
| math | PASS | PASS | 25.9s |
| slug | PASS | PASS | 48.8s |
| cli | PASS | PASS | 27.1s |
| config | PASS | PASS | 29.2s |
| models | PASS | PASS | 43.5s |
| docs | PASS | PASS | 40.1s |
| alias | PASS | PASS | 17.0s |
| render | PASS | PASS | 24.9s |
| double | PASS | PASS | 37.5s |

**Team 10/10**, hidden **10/10**, no test files changed. A direct server run and
a second run through `llm-client serve` both passed 10/10.

The earlier intermittent failures were not a VRAM or harness decision. The
MoE-tier server's **reasoning-preserve** prompt path was the trigger: the log
ended on a request carrying the ` thinking` block, and the process disappeared
without a CUDA error or a Windows event. `--no-reasoning-preserve` is now a
default llama-server argument. With it, the 102k server stayed alive at roughly
**670-800 MiB free** for the entire suite. The earlier `render`/`double`
failures were the same server fault; they pass at 102k now.

The eval is a harness check on small tasks, not a SWE-bench score. Larger tasks
with hidden tests are the next measurement.
