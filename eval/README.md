# Eval suite

Status: **runner implemented**, 2026-12-02

The automatic runner is `tools/eval_run.py`; see `docs/EVAL.md` for the task
format, hidden tests and result fields. The rest of this document is the
original manual/model-quality history.

Two layers:

1. **Deterministic harness tests** — run with `cargo test` (79 tests). They need
   no model and no Python. The streaming tests start a local fake OpenAI SSE
   server and assert content, reasoning, split tool-call arguments, usage stats,
   the no-thinking flag and HTTP error propagation.
2. **Model-quality tasks** — run in Portside against a real local model, then
   measure the saved chat with `tools/eval_report.py`. These are manual runs,
   not a CI job, because the model and its prefill time are the variable under
   test.

## Model-quality tasks

### `python-fix`

A two-file fixture with one bug:

```text
eval/python-fix/calc.py       # add() subtracts
eval/python-fix/test_calc.py  # prints PASS or FAIL
eval/python-fix/.portside.json
```

Open `eval/python-fix` as a Portside project, enable Code, and paste the prompt
from `TASK.md`. The gate is `python test_calc.py` with pass token `PASS`; the
expected result is one small edit and a green gate.

### `blender-addon`

The real stress-test task: finish `boxcutter/__init__.py` until
`test_headless.py` prints `TEST_PASS`. The project already has
`.portside.json`. This is the slow, high-value task; use it less often.

## Running and measuring

1. Start a fresh chat in the task project.
2. Send the prompt from the task's `TASK.md`.
3. Watch the gate card, not the model's prose.
4. Save the chat (it is already on disk) and report it:

```powershell
python tools/eval_report.py --dir "$env:LOCALAPPDATA\llm-client\projects\<project-id>\chats"
```

The report shows per chat:

- visible user and assistant turns;
- tool calls, with a per-tool breakdown;
- non-gate tool errors;
- approximate token volume (`content + tool arguments / 4`);
- the last gate result and every gate if there were several.

Use the same task and the same model across harness changes. Compare:

| Metric | What it tells you |
| --- | --- |
| time to gate PASS | the outcome that matters |
| tool calls | how much probing was needed |
| repeated gate FAILs | whether the harness gives useful feedback |
| wrong-file or wrong-API edits | retrieved memory/gate quality |
| human approvals and continues | permission/checkpoint quality |
| approximate tokens | context cost |
| tool errors | tool-schema or environment friction |

A single run is noise. Do three fresh chats per task when comparing two
harness versions.

## Profile comparison — 2026-11-30

Same `python-fix` task, same Edge0 model, three overrides. Each run used a fresh
copy of the buggy fixture with writes and shell allowed; the repository fixture
was untouched. One run per profile, so this is a smoke comparison, not a tuning
result.

| Profile | User | Assistant | Tools | Errors | Tokens~ | Gate | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| auto → edge0 | 1 | 6 | 6 | 0 | 818 | PASS | read×3, edit, shell, gate |
| small | 2 | 4 | 4 | 0 | 824 | PASS | one empty-response retry; slowest |
| default | 1 | 4 | 4 | 0 | 772 | PASS | read×2, edit, gate; fastest |

Observations:

- All profiles reached `GATE PASS`; the task is too easy to separate them on
  correctness.
- `small` forces no-think on Edge0 and produced one empty response, which the
  harness retried. That profile is meant for small models; this run is not a
  fair test of it.
- `default` was the most economical here (4 tool calls, ~772 tokens, no retry).
- `edge0` used an extra read and a separate shell test before the gate.
- The Blender task was not part of this comparison.

The original app settings and project registry were restored after the runs.

## Coder model — Tiel-Coder-35B-A3B — 2026-12-01

Same `python-fix` task and fixture, explicit `coder` profile, 65,536-token
context, writes/shell allowed so approvals could not stall it. One run:

```text
GATE PASS
1 user · 4 assistant · 4 tool calls · 0 errors · ~856 tokens
read:2  edit:1  run_gate:1
```

Tiel read both files, changed only `calc.py` (`return a - b` → `return a + b`),
ran the gate, and stopped with the PASS evidence. No retry and no empty turn.
The task is too easy to separate the profiles on correctness, but this is the
first pass on a real coder model rather than Edge0 forced into the coder
profile.

### Tiel Blender attempt

The same Tiel profile on the original failing Blender addon used the todo tool
and read the addon in chunks, but reached 65 messages with no gate run and no
edits, then went idle. The run was stopped; the known passing addon was
restored. This exposed the need for the pre-gate research guard: neither the
gate-repair nor the post-write nudge can fire before a gate failure or a write.

A fresh attempt with the guard fired the eight-round nudge, but Tiel ignored it
and wrote `probe.py` through `probe12.py`; those writes reset the guard and it
looped. The run was stopped, the probes were removed, and scratch writes no
longer count as progress. The guard now gives two warnings and stops at the
24-round checkpoint.

## Blender run — 2026-11-30

`blender-addon`, auto profile → Edge0, real project, writes temporarily allowed:

```text
GATE FAIL
1 user · 25 assistant · 41 tool calls · 7 errors · ~18,995 tokens
shell:29  read:11  run_gate:1
edits/writes: 0
```

The gate ran correctly and returned the exact `bounding_box` traceback. Edge0
then spent the rest of the run reading Blender keymap internals instead of
editing the failing test. The run was stopped after ~36 minutes; no write was
made and the gate never changed. This is the same over-research failure mode as
the original stress test.

The first Blender attempt also exposed a real harness bug: `cmd /C` stripped the
leading quote from the quoted Blender path and failed with `'C:\Program' is not
recognized`. The shell wrapper now adds an extra quote pair for commands that
start with a quoted executable; a regression test runs Blender `--version`.

## Blender run with gate repair — 2026-11-30 15:30–17:40

Same project, same auto → Edge0 profile, with the gate-repair context and nudge:

```text
16:01  GATE FAIL; active failure kept in the system prompt
16:03  repair nudge injected
16:12  Edge0 rewrote test_headless.py
16:16  gate rerun: exit 1 (test wrapper now works)
16:18  repair nudge
16:24  repair nudge
16:30  Edge0 patched boxcutter/__init__.py
17:37  three direct Blender 5.2 API fixes applied after the run
```

The harness changed the behavior: the first edit happened after the repair
nudge, not after another 20 minutes of research. The run still went back to
research after the addon patch instead of rerunning the gate, which is why the
post-write gate nudge was added.

Final headless gate:

```text
exit 0
BEFORE verts=8 min=-1.0 max=1.0
AFTER  verts=8 min=-1.0 max=0.0
CUT_REMOVED_X_GT_0 True
UNREGISTER_OK
TEST_PASS
```

Residual warnings: the pie idname lacks `_MT_`, and keymap registration is
skipped on the pre-5.2 2-tuple shape. Neither is covered by this gate.

## Current gaps

- No automatic task runner. The model-quality layer is a disciplined manual
  loop plus the report tool.
- No wall-clock timestamps per message in the chat file; duration comes from
  the app status or the user, not the report.
- The deterministic tests do not exercise the full WebView agent loop; they
  cover the streaming/tool/compaction/gate/policy/memory units it is built from.
