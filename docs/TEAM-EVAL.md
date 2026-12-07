# Team evaluation

Status: **harness scenarios + a headless eval runner implemented**, 2026-12-04.
The matrix now has 20 fixtures; real-model runs use `tools/team_eval.py`.
A separate deterministic 32-case gate suite and baseline were added on
2026-12-06 — see `docs/TEAM-EVAL-BASELINE.md`.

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

## 20-task matrix (2026-12-04)

The runner now ships **20 fixtures**. The original ten are joined by:

| Task | What it checks |
| --- | --- |
| `queue` | FIFO queue and empty-pop behavior |
| `csvsum` | CSV parsing, Decimal sum and negative rows |
| `dedupe` | first-seen order instead of set order |
| `template` | `{{key}}` replacement and missing-key preservation |
| `dates` | ISO date parsing |
| `routes` | slash normalization and root handling |
| `bank` | non-positive/overdrawn withdrawal validation |
| `matrix` | row/column transpose |
| `words` | frequency count with alphabetical ties |
| `port` | empty default and invalid port rejection |

Every task has a public test plus an unseen `test_hidden_*` case. The runner
materializes the fixture, runs the team, checks that test files did not change,
copies the hidden suite in, runs the same gate, and removes it. Baseline runs
use `llm-client -p` on the same fixture.

Team prompts are now bounded to the server's real context before every request
(see `docs/HARNESS.md`). This matters for small-context runs: an unbounded
65k run can otherwise build a 100k+ replanner/writer prompt and kill the
server. The new-10 Tiel run uses a dedicated settings profile whose `ctx`
matches the 65536-token server.

Confirmed locally before model runs: all ten new fixtures fail their public
gate before a fix and pass both the public and hidden gates after an
independent reference fix. Use `--tasks` to run a subset:

```powershell
python tools/team_eval.py --port 8081 --tasks queue,csvsum,dedupe --baseline
```

### 20-task results (2026-12-04)

Tiel 35B: the first ten at **102400** context (team only), the new ten at
**65536** with bounded requests and a matching settings profile. Full data:
`tools/team_eval_20.json`.

| Task | Team | Team s | Hidden | Baseline | Baseline s |
| --- | --- | ---: | --- | --- | ---: |
| `greet` | PASS | 31.4 | PASS | - | - |
| `math` | PASS | 25.9 | PASS | - | - |
| `slug` | PASS | 48.8 | PASS | - | - |
| `cli` | PASS | 27.1 | PASS | - | - |
| `config` | PASS | 29.2 | PASS | - | - |
| `models` | PASS | 43.5 | PASS | - | - |
| `docs` | PASS | 40.1 | PASS | - | - |
| `alias` | PASS | 17.0 | PASS | - | - |
| `render` | PASS | 24.9 | PASS | - | - |
| `double` | PASS | 37.5 | PASS | - | - |
| `queue` | PASS | 34.4 | PASS | PASS | 4.4 |
| `csvsum` | PASS | 38.5 | PASS | PASS | 3.6 |
| `dedupe` | PASS | 17.9 | PASS | PASS | 4.0 |
| `template` | PASS | 41.5 | PASS | PASS | 4.1 |
| `dates` | PASS | 24.4 | PASS | PASS | 3.9 |
| `routes` | FAIL | 41.6 | FAIL | PASS | 8.7 |
| `bank` | PASS | 41.5 | PASS | PASS | 3.2 |
| `matrix` | PASS | 13.7 | PASS | PASS | 2.8 |
| `words` | PASS | 24.5 | PASS | PASS | 5.3 |
| `port` | FAIL | 37.2 | FAIL | FAIL | 5.2 |

**Team 18/20**, hidden **18/20**; baseline **9/10** on the new ten (the first
ten baseline was recorded in the earlier 102k tables; that JSON kept team
results only).

The two failures are real generalization gaps, not harness errors:

- `routes`: the team collapsed internal slashes but left a leading `//`
  (`"//a/b"` instead of `"/a/b"`). The public test only covered
  `"users//1/"`; the hidden leading-slash case caught it. The baseline passed.
- `port`: the team and baseline both used `int(text)` without stripping, so a
  whitespace-only `"  "` raised instead of defaulting to 8080. Public inputs
  `"9090"`, `""` and `"nope"` did not expose it.

Both runs passed their public gate and the independent review; the hidden
suite did its job. Do not weaken it to match these implementations.

### Rerun: routes and port (2026-12-05, 65536)

Command:

```powershell
python tools\team_eval.py --port 8081 --tasks routes,port --baseline `
  --out tools\team_eval_routes_port.json
```

Tiel-Coder-35B-A3B at **65536** context; result file
`tools/team_eval_routes_port.json`:

| Task | Team | Team time | Hidden | Baseline | Baseline time |
| --- | --- | --- | --- | --- | --- |
| `routes` | PASS | 94.3 s | PASS | PASS | 49.3 s |
| `port` | FAIL | 65.2 s | FAIL | FAIL | 17.0 s |

The rerun closes `routes`: the team's normalization now handles the hidden
leading-slash case as well as the public one. `port` still fails the same
hidden whitespace-only case; both the team and the baseline guard `""` but then
keep `int(text)`, so `"  "` raises instead of returning 8080. No test files
changed in either run, and the hidden tests were not weakened.

With this rerun the 20-task tally would be **team 19/20**, **hidden 19/20**;
the original **18/20** remains the record of the first run. The new-ten
baseline is unchanged at **9/10**.

The bounded 65k run completed every new task without a context-overflow
request; the largest logged prompt was 23,293 tokens. The server process was
restarted after the run for the separate context-engine durability test.

## Deterministic harness suite (2026-12-06)

`llm-client team-eval [output-dir]` runs 32 seeded host-gate cases × 3 trials
without starting a model or a team. It covers the failure modes that the
redesign calls out: budget-only and empty reports, no-op writers, ten-file
plans, test-owned files, weak/URL research, visual PASS without screenshots,
secrets, multi-part plans, replanner extensions, locked-test regressions,
review verdicts, cost rows, evidence bundles and event order.

Baseline: **32/32**, `pass@1` and `pass@3` **100%**, fake-done **0%**, evidence
**100%**, 6,460 seeded tokens, 1.72 s. Full table:
`docs/TEAM-EVAL-BASELINE.md`; raw JSON: `tools/team_eval_harness.json`.

This is the fast regression gate. The real-model 20-task matrix above remains
the model-quality measurement and is not run by `cargo test`.
