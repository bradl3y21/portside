# Harness evals

Status: **runner implemented and verified with a deterministic mock model**  
Date: 2026-12-02

This is the measurement loop for harness changes: start the real app against a
copied task, send the prompt through the real composer, let the agent work, then
run a hidden test the model never saw.

## Run

The model server must already be running on the port in `settings.json`. Build
the release app first.

```powershell
python tools/eval_run.py --list
python tools/eval_run.py python-fix
python tools/eval_run.py python-fix --keep --json
```

The runner:

1. copies `eval/<task>` to `%LOCALAPPDATA%\llm-client\eval-runs\<task>-<stamp>`;
2. relaxes the copy's `.portside.json` writes/shell to `allow`;
3. starts `llm-client.exe web --ask "<prompt>"` with
   `PORTSIDE_PROJECT=<copy>` and `PORTSIDE_EVAL_EXIT=1`;
4. waits for the agent turn to finish, or kills the app at the timeout;
5. finds the project id and newest chat;
6. runs the hidden test from `eval/tasks.json`;
7. checks the visible test file was not modified;
8. writes `eval/runs/<task>-<stamp>.json` and prints PASS/FAIL.

`settings.json` and `projects.json` are backed up and restored after the run.
The repository fixture is never modified.

## Tasks

`eval/tasks.json`:

```json
{
  "tasks": {
    "python-fix": {
      "fixture": "eval/python-fix",
      "prompt_file": "eval/python-fix/TASK.md",
      "timeout_secs": 600,
      "gate": "python test_calc.py",
      "hidden": ["python", "eval/hidden/python_fix.py", "{run}"]
    }
  }
}
```

Current tasks:

- `python-fix` — fix `calc.add`; visible gate is `PASS`; hidden test checks
  several add cases.
- `python-stats` — fix `stats.mean`; hidden test checks mean and median without
  touching the visible test.

Hidden tests live under `eval/hidden/` and receive the copied project as their
first argument.

## Result

A task passes only when all are true:

- the visible gate's last result starts `GATE PASS`;
- the hidden test exits 0;
- the visible test file is byte-identical to the fixture;
- the app finished before the timeout.

The JSON result records duration, gate, hidden output, user/assistant turns,
tool calls and counts, errors, approximate tokens, the chat path and the run
directory.

## Verified — 2026-12-02

The deterministic mock model solved `python-fix` through the real app loop:

```text
PASS  python-fix  9.1s
gate: GATE PASS (exit 0, 55 ms)
hidden: HIDDEN_PASS
turns: 2 user / 6 assistant, 4 tools, 1847 tokens~
tools: read:1 edit:1 run_gate:1 task:1
```

That validates the runner, not model quality. Real-model runs should use the
same task and record the model/profile/commit in the result.

## Limits

- It drives the GUI app; it is not a headless benchmark daemon.
- One task at a time. Parallel eval runs would need separate app data/settings
  and model slots.
- The model server is shared with interactive use; do not run evals while
  working in the same instance.
- Mock results prove plumbing only. Only real runs say anything about the
  harness or model.
- No automatic 20–50 task matrix yet; add tasks to `eval/tasks.json`.
