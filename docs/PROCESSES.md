# Managed background processes

Status: **implemented and verified**  
Date: 2026-12-02

A one-shot shell is right for builds and tests, but a dev server has to stay
alive. Portside now owns named background processes with captured output and a
Stop path.

## Tools

- `process_start` — `{name, command, cwd?}`. Starts `cmd /C` in the workspace,
  returns a name and PID immediately.
- `process_logs` — `{name, tail?}`. Last stdout/stderr lines (default 80, max
  500).
- `process_stop` — `{name}` or `{all: true}`. Kills the whole process tree.
- `process_list` — status, PID, age and command for every managed process.

Names are short, stable labels (`dev-server`, `metro`, `api`) and may contain
letters, digits, `-`, `_` and `.`.

## Behaviour

- Output is a bounded ring buffer (500 lines); both stdout and stderr feed it.
- Process status is refreshed lazily by list/log calls: `running`,
  `exited 0`, `failed <code>` or `stopped`.
- A stopped/exited process stays in the list so its logs are still readable.
- App shutdown and New chat do **not** silently kill a dev server; Stop and
  process shutdown do. The app always stops every managed process on exit.
- `process_start` follows the same shell policy and approval path as
  `run_command`. `ask` shows the command and working directory.
- Long-lived servers are the use case. Do not use this for a build that should
  finish; use `shell` for that.

## Panel

`Ctrl+Alt+P` opens **Processes**: name/status/PID/age, a log pane, per-process
Stop and Stop all. It refreshes every 2.5 s while open.

## Verification — 2026-12-02

`PROCTEST` in the release UI:

| Step | Result |
| --- | --- |
| `process_start` | `proctest` running, pid 11224, `ping -n 60 127.0.0.1` |
| `process_list` | `proctest [running] pid 11224` |
| `process_logs` | returned status (no output yet; ping was stopped immediately) |
| `process_stop` | `proctest stopped (pid 11224)` |
| `process_list` | `proctest [stopped]` |
| Processes panel | listed `proctest · stopped · 11224` |
| tree kill | no `PING.EXE` remained |

`cargo test`: **191 tests: 186 passed, 5 ignored, 0 failed**. Release:
**13,208,576 bytes (12.60 MiB of 30 MB)**, 0 warnings.

## Limits

- No pseudo-terminal; an interactive REPL does not work.
- No automatic restart, log persistence across restart, or process dependency
  graph.
- Output beyond 500 lines is dropped from the head.
- Only one instance per name; stop it or choose another name.
