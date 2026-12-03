# Project config and the verification gate

Status: **implemented (P0 slice A)**, 2026-11-29

Portside reads an optional `.portside.json` from the active project folder. The
first supported feature is a **verification gate**: one command, a success token
and optional failure tokens. The gate is evidence, not an exit code. Blender, for
example, exits 0 even when a `--python` script raises.

## File

Place `.portside.json` at the project root:

```json
{
  "gate": {
    "command": "\"C:\\Program Files\\Blender Foundation\\Blender 5.2\\blender.exe\" --background --factory-startup --python \"C:\\src\\blender-addon\\test_headless.py\"",
    "pass": "TEST_PASS",
    "fail": ["TEST_FAIL", "Traceback (most recent call last)"],
    "timeout": 300
  },
  "instructions": "Blender 5.2 addon project. The headless test is the gate; TEST_PASS is the only success evidence.",
  "references": {
    "docs": "C:/reference/docs",
    "api": "vendor/api"
  }
}
```

| Field | Meaning |
| --- | --- |
| `gate.command` | Required. Runs in the project root through `cmd.exe`. Quote paths with spaces. |
| `gate.pass` | Token that proves success. If set, its absence is `UNKNOWN`, never a pass. |
| `gate.fail` | Tokens that prove failure. A Python `Traceback (most recent call last)` always counts. |
| `gate.timeout` | Seconds, 1â€“900, default 300. |
| `instructions` | Optional project conventions for future context loading. |
| `references` | Optional map of `name -> local folder or file`; `@name` in a prompt attaches a hidden tree/README or file body. |
| `permissions` | Default tool modes, deny/allow prefixes and ordered Claude-style rules. |
| `test`, `lint`, `build` | Reserved for the next gate slice. |

A missing file is fine. A malformed file disables the gate and reports the
error in the boot payload.

## References and `@` mentions

`references` maps names to local files or folders. In the composer, `@docs`
attaches a hidden context block for that reference: a file is included as text,
a folder becomes a capped file tree plus its `README.md` body. `@path/to/file`
attaches a workspace file. Context is capped at 48 KB and never enters the
GUI transcript.

```text
@api/add_user explain this handler
@docs what does the ingestion pipeline do?
```

## How the gate runs

- The `run_gate` tool is offered only in code mode, only when the project has a
  gate, and not in plan mode.
- The tool takes no arguments. The command comes from the config, which the
  user wrote, so it does not ask for the generic shell approval. The tool card
  shows the command and result.
- After the model writes files, the harness nudges it once:
  â€œCall run_gate now and report PASS/FAIL.â€ This is the only behavior change;
  there is no automatic run yet.
- The result is `GATE PASS`, `GATE FAIL` or `GATE UNKNOWN`, with exit code,
  duration, the log path and the last 4,000 characters of output. The full
  stdout/stderr is written to
  `%LOCALAPPDATA%\llm-client\projects\<id>\gate\gate-<ms>.log`.
- The tool result is fed back into the same agent turn, so a failure can be
  fixed immediately.

## Verdict rules

1. A failure token, or `Traceback (most recent call last)`, wins even when the
   exit code is 0.
2. A configured pass token must be present and the exit code must be 0.
3. With no pass token, exit 0 is a pass and a nonzero exit is a failure.
4. A configured pass token that is absent on exit 0 is `UNKNOWN`, not a pass.
   This is deliberate: no evidence, no green.

## Current limits

- No auto-run after every write and no UI editor yet. The model calls
  `run_gate`; the user can ask it to run the gate.
- The gate is trusted because the user authored it. Do not put secrets in
  `.portside.json`; the command and output go to the log and the model.
- `test`/`lint`/`build` are parsed but not wired yet.
- The config is loaded when a project is opened. Editing it requires reopening
  the project or restarting the app.

## Verification

```text
cargo test                          # 97 passed
cargo build --release               # 10.05 MB of a 30 MB budget
```

The Blender project config was exercised end to end: Blender exits 0, the
output contains the traceback, and the gate reports `FAIL` rather than `PASS`.
