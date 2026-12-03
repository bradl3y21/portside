# Approvals

Status: **client defaults in Settings**, 2026-12-02

Portside **allows writes and shell commands by default**. An approval prompt
appears only when the client setting or the project policy says `ask`; `deny`
refuses without a prompt. Read-only tools (`read`, `grep`, `list_files`) never
ask. On Windows the prompt is a native message box with three answers:

- **Yes** — allow once
- **No** — allow for this session
- **Cancel** — deny

A native dialog is used instead of a WebView modal so detached chat windows
cannot miss the click when they lose focus.

## Client defaults

Settings → **Approvals** has two selects:

| Control | Values | Default |
| --- | --- | --- |
| writes | `allow`, `ask`, `deny` | `allow` |
| shell | `allow`, `ask`, `deny` | `allow` |

These apply to **every project** and override `permissions.writes` /
`permissions.shell` in `.portside.json`. That is deliberate: a client-wide
`allow` means unattended work and cannot be turned back into prompts by a
project file. Per-project guardrails that still block without prompting are the
`deny` command prefixes; those win over every mode.

## What “allow for session” does

- The approval key is the target, not the whole UI event:
  - `write:<relative path>` for `write` and `create_file`
  - `edit:<relative path>` for `edit` and multi-file patches
  - `shell:<trimmed command>` for `shell`
- A later request is skipped only when **every** key in it is already allowed.
  A batch with one new command still asks for the whole batch.
- Choosing the session button adds all keys in that request to an in-memory set.
- The set is cleared when you switch projects and when the app exits. It is not
  saved to disk.
- Stop still rejects every pending approval.

Example: approve `python -m py_compile boxcutter/__init__.py` once, and later
compiles of the same command skip the panel. A different command, a different
file, or a batch containing a new command asks again.

## Project policy (P1 slice B)

`.portside.json` can set defaults and command prefixes:

```json
{
  "permissions": {
    "shell": "ask",
    "writes": "ask",
    "allow": ["dir", "type ", "where ", "python -m py_compile", "git status"],
    "deny": ["format ", "shutdown", "reg delete", "rd /s", "del /s", "rm -rf"]
  }
}
```

- `shell` / `writes` are still parsed, but the client Settings mode is
  authoritative. Use Settings to change prompts for the whole client.
- `allow` / `deny`: case-insensitive command **prefixes**. These stay
  project-specific.
- Precedence: a `deny` prefix wins over every mode. Allow prefixes are checked
  next. Otherwise the client Settings mode applies.
- A denied command or write is refused without a panel and returns a policy
  error to the model. An allowed command runs without a panel.
- Session approvals still apply to every `ask` result.
- The gate command is trusted project config and is not subject to `shell`
  policy.

The Blender project demonstrates the prefix rules: read-only
`dir`/`type`/`where`, git inspection and `python -m py_compile` are allowed;
destructive prefixes are denied. Its project `shell`/`writes` modes no longer
create prompts while the client Settings are `allow`.

## What it deliberately does not do

- No saved approvals across restarts.
- No command parser. Prefixes are literal string starts: `del /s` does not catch
  `del "/s"` or a different flag order. Use a deny list as a guardrail, not as a
  sandbox.
- Writes have no path-prefix policy yet; only the `writes` mode.
- There is no UI editor for `.portside.json`; use Settings for the client-wide
  default, or edit the file for a project-specific override.
- Session approval is broad for a path: it covers future writes/edits to that
  file for the rest of the session. Use it for files you are actively iterating
  on, not for unrelated paths.
- The approval covers a command string, not a process tree. A shell command that
  changes after approval cannot happen, but the command itself can do anything
  its shell can.

## Verification

```text
cargo test        # 130 passed, 5 ignored
cargo build --release
```

Tests cover the “every key must be allowed” rule, the Stop path's explicit
`Deny`, the deny > allow > mode precedence, default permissions and the write
mode.
