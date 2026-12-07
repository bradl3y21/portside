# Team harness eval baseline — 2026-12-06

Command:

```powershell
cargo run -- team-eval <output-dir>
```

No model server, no team process, no headless team run. The suite seeds the
failure modes and executes the same host gates a real run hits.

## Baseline

| Metric | Value |
| --- | ---: |
| Cases | **32** |
| Trials per case | 3 |
| `pass@1` | **100%** (32/32) |
| `pass@3` | **100%** (32/32) |
| Fake-done rate | **0%** |
| Evidence-complete rate | **100%** |
| Seeded input cost | **6,460 tokens / $0.00** (local inference) |
| Wall time | **1.72 s** |

The per-case data is `tools/team_eval_harness.json`. Every trial is also
recorded in `team.db` (`evals`, `task`, `run_id='harness'`, `trial=1..3`) when
the suite runs.

## Coverage

| Category | Cases | What it proves |
| --- | ---: | --- |
| fake-done | 5 | budget-only, empty, degenerate-loop and unverified-claim reports are failed |
| no-op | 1 | a writer that changes no owned file fails `no_patch` |
| plan | 3 | >3 files and writer-owned tests are rejected; a 3-file slice is accepted |
| research | 3 | weak and URL-only reports fail; `path:line` evidence passes |
| ui | 3 | a UI PASS needs a VISUAL line per screenshot and a real capture |
| security | 2 | an AWS key is flagged; clean code is not |
| multi-part | 2 | two writers are covered by one review; a missing review dependency is rejected |
| extension | 2 | a valid replanner addition passes; a 4-file writer is rejected |
| regression | 2 | an existing test edit fails `test_integrity`; a new test is allowed |
| evidence | 2 | a claimed file must exist; a bundle is written, hashed and recorded |
| review | 5 | missing/PASS/FAIL verdicts, dual-review conflict, review-only FAIL block |
| cost | 1 | input/output tokens round-trip through `team.db` |
| replay | 1 | typed events are ordered and available to the workbench |

## Notes

- `pass@3` equals `pass@1` because the cases are deterministic. The repeated
  trials exist to catch flaky DB or filesystem behavior, not model variance.
- The suite does not replace the real-model matrix in `docs/TEAM-EVAL.md`. It
  is the harness regression gate that runs in seconds and needs no GPU.
- Do not weaken a case to make an implementation pass. A red case means a host
  contract regressed.
