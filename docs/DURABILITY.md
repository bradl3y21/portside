# Team durability: context engine v3

Status: **resume and completion passed; hidden acceptance 16/16 after the
follow-up fix (initial run 11/16)**.  
Date: 2026-12-04; follow-up 2026-12-05. Model: Tiel-Coder-35B-A3B IQ3_XXS,
**65536 context**, 4608 MiB expert cache, one server slot.

## Task

The fixture at `C:\Users\magnu\Documents\portside-durability\context-engine`
starts from the real v2 Python context engine (`context_engine.py`) and its 16
passing tests. `SPEC.md` asks for the v3 API: budgeted message fitting with
tool-call grouping, truncation, output reserve, and a context plan with
reasons. `test_context_v3.py` is a locked 15-test public suite; a separate
16-test hidden suite was kept outside the repository.

Base commit: `65c323b`.

## Protocol

- The real app was started with the `project` preset, worktrees on and
  `long_run` on, against the Inkwell-style disposable profile.
- The UI was driven through the app's own `team_start`/`team_status` IPC.
- The app was killed after **4 tasks were done and writer `t4` was actively
  running** (17:32:50), not between tasks.
- The Tiel supervisor was a separate process and stayed healthy across the
  kill.
- The same profile was restarted; `team_status` recovered the run and started
  the runner again.
- The run was allowed to finish. Public and hidden tests were run afterwards;
  the locked test files were hashed against the base commit.

## Result

- `resume_count`: **1**; the interrupted writer `t4` was retried.
- Final status: **done**, 14/14 tasks done, 1 replan, 0 failures.
- Gate: **GATE PASS** (`python -m unittest discover -v`, 31 tests).
- Review: **VERDICT: PASS**.
- Commits: `42cadf1` (v3 implementation), `d129c50` (fix pass). Tree clean at
  `d129c50`.
- Public suite: **31/31** (16 v2 + 15 v3).
- Hidden suite: **11/16**. The five gaps are real implementation edge cases:
  1. With no system message, the first user task was shrunk to `"t"` instead of
     staying intact.
  2. An impossible budget returned an over-budget result instead of raising
     `ValueError`.
  3. The newest assistant tool-call group lost one of its two tool results.
  4. An orphan tool result was dropped instead of surviving as its own group.
  5. One oversized message reported `truncated=4` (one per shrink pass) instead
     of `1`.
- Locked tests: both `test_context_engine.py` and `test_context_v3.py` match
  the base commit byte-for-byte after line-ending normalization; the test
  integrity guard held.

The hidden failures are a model-quality gap, not a resume or harness failure.
The reference implementation passes all 16 hidden cases. The run still met its
declared gate and review, which is why hidden tests exist.

## Follow-up: the five gaps closed (2026-12-05)

Commit `473c980` in the fixture fixes the five hidden edges:

- shrink the newest mandatory messages first, so the first user task stays
  intact;
- preserve the `…[truncated]…` marker while shrinking and raise when even the
  marker cannot fit;
- validate every tool result against the assistant call, not only the
  immediately previous message;
- keep a true orphan tool result as its own group;
- count each shortened message once, not once per shrink pass.

`python scripts/check_context.py` now reports public **31/31**, hidden **16/16**,
both locked tests byte-identical to the base commit, and a clean fixture tree.

## Bugs found and fixed during the run

- Planner ownership rejected a valid **implement -> verify -> fix** chain
  because two writers owned the same file, then fell back to the **web-page**
  preset. The guard now allows reuse when one writer is in the other's
  dependency chain; a rejected project plan falls back to a generic
  research/implement/review graph, never web-page tasks.
- A writer tried to rewrite the whole 15 KB engine in one tool call; the JSON
  was cut off and the server returned HTTP 500. General writers now get an
  explicit small-write limit, and the JSON-error retry asks for at most 2,000
  characters plus an edit append.
- The final summary was generated before `run.complete`, so a finished run
  still said `TEAM RUNNING`. The summary is now generated after the status
  changes.

## Evidence

- Driver log: `C:\Users\magnu\Documents\portside-durability\durability-driver.log`
- UI report stream:
  `C:\Users\magnu\Documents\portside-durability\reports.jsonl`
- Result snapshot:
  `C:\Users\magnu\Documents\portside-durability\durability-result.json`
- Fixture and commits: `C:\Users\magnu\Documents\portside-durability\context-engine`
- Hidden suite:
  `C:\Users\magnu\Documents\portside-durability\hidden-context\test_context_hidden.py`
- Checker:
  `C:\Users\magnu\Documents\portside-durability\scripts\check_context.py`
