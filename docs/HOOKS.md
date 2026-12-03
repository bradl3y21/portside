# Claude Code hooks

Status: **Phase 2 implemented**, 2026-12-03. Portside runs
`PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch`,
`UserPromptSubmit`, `UserPromptExpansion`, `Stop`, `StopFailure`, `PreCompact`,
`PostCompact`, `SessionStart`, `SessionEnd`, `Setup`, `PermissionRequest`,
`Notification`, `SubagentStart` and `SubagentStop` command and HTTP hooks.

Hooks are deterministic gates. Unlike `CLAUDE.md`, which is guidance, a hook
that exits with code 2 stops the tool call. Hooks are off unless a settings file
configures one.

## Settings

Hooks merge, in this order:

```text
%USERPROFILE%\.claude\settings.json          (or $CLAUDE_CONFIG_DIR/settings.json)
<workspace>\.claude\settings.json
<workspace>\.claude\settings.local.json
```

A malformed settings file is ignored with no prompt. The hook definitions never
enter the model prompt.

**Trust gate:** global settings and a project's personal
`.claude/settings.local.json` run normally. Hooks in a committed project
`.claude/settings.json` run only after you trust the project, because a cloned
repository could otherwise execute arbitrary commands. Trust it with:

```powershell
New-Item -ItemType File -Force .portside/trust-hooks
```

or set `PORTSIDE_TRUST_PROJECT_HOOKS=1` for one launch.

## Format

```json title=".claude/settings.json"
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash|PowerShell",
        "hooks": [
          {
            "type": "command",
            "command": "${CLAUDE_PROJECT_DIR}/.claude/hooks/block-rm.ps1",
            "args": ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "Edit|Write",
        "hooks": [
          { "type": "command", "command": "cargo fmt --all" }
        ]
      }
    ]
  }
}
```

Supported fields:

| Field | Behavior |
| --- | --- |
| `matcher` | `*` or empty matches every tool. `Bash`, `Edit|Write` and `A,B` match exact names. `prefix.*` matches a prefix, so `mcp__.*` matches all MCP tools. |
| `hooks[].type` | `command` and `http` run. Other types are skipped. |
| `hooks[].url` | HTTP hooks: absolute URL. `${CLAUDE_PROJECT_DIR}` expands. |
| `hooks[].method` | HTTP hooks: `GET`, `POST` (default), `PUT`, `PATCH` or `DELETE`. |
| `hooks[].headers` | HTTP hooks: optional string map. |
| `hooks[].body` | HTTP hooks: optional body template; defaults to the event JSON. |
| `hooks[].command` | A shell command, or an executable when `args` is set. |
| `hooks[].args` | Optional argument vector. When present, the command is spawned directly with no shell. |
| `hooks[].shell` | `powershell` runs the command through PowerShell. The default is `cmd /C` on Windows. |
| `hooks[].timeout` | Seconds before the hook is killed. Default 60, clamped to 1-600. A timeout blocks the tool or turn. |

`${CLAUDE_PROJECT_DIR}` and `$CLAUDE_PROJECT_DIR` are expanded in the command
and in each argument, so a hook can refer to its project without hardcoding a
path.

### HTTP hooks

```json
{
  "type": "http",
  "url": "http://127.0.0.1:8787/hook",
  "method": "POST",
  "headers": { "Authorization": "Bearer local-token" },
  "timeout": 10
}
```

The event JSON is sent as the body. A 2xx response is parsed like command
stdout for `permissionDecision`, `decision`, `reason` and `additionalContext`.

## Event input

Command hooks receive JSON on stdin:

```json
{
  "hook_event_name": "PreToolUse",
  "cwd": "C:\\src\\project",
  "tool_name": "Bash",
  "tool_input": { "command": "git status" },
  "tool_use_id": "portside"
}
```

`PostToolUse` adds `"tool_response": "<the tool result>"`.

## Decisions

- **Exit code 2** blocks the tool. The reason is stderr, or stdout when stderr
  is empty.
- **Exit code 0 + JSON** can return:

```json
{
  "hookSpecificOutput": {
    "hookEventName": "PreToolUse",
    "permissionDecision": "deny",
    "permissionDecisionReason": "Do not run that command"
  }
}
```

`permissionDecision` accepts `deny` and `ask`; Portside treats `ask` as a block
because hooks run without an approval dialog. `allow` continues.
`additionalContext` is appended to the tool result for the model.

- **`{"decision":"block","reason":"..."}`** also blocks.
- Plain stdout from a `PostToolUse` hook is appended to the tool result as
  `[hook] ...` feedback.
- Any other non-zero exit code is non-blocking.

## Examples

### Block a destructive shell command

```powershell title=".claude/hooks/block-rm.ps1"
$input = [Console]::In.ReadToEnd() | ConvertFrom-Json
if ($input.tool_input.command -match 'rm -rf|Remove-Item.*-Recurse') {
  [Console]::Error.WriteLine('Recursive delete blocked by project hook')
  exit 2
}
exit 0
```

```json title=".claude/settings.json"
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash|PowerShell",
        "hooks": [
          { "type": "command", "command": "powershell.exe",
            "args": ["-NoProfile", "-File", ".claude/hooks/block-rm.ps1"] }
        ]
      }
    ]
  }
}
```

### Format after every write

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Edit|Write",
        "hooks": [
          { "type": "command", "command": "cargo fmt --all" }
        ]
      }
    ]
  }
}
```

If `cargo fmt` exits 0 with no JSON, the tool result is unchanged. If it prints
formatter feedback, that text is appended for the model.

## Prompt and turn events

### `UserPromptSubmit`

Runs after a plain prompt or a `.claude/commands` expansion is ready, before the
model request. `permissionDecision: deny` rejects the prompt; `additionalContext`
is appended to the prompt.

```json
{
  "hooks": {
    "UserPromptSubmit": [
      {
        "hooks": [
          { "type": "command", "command": "powershell.exe",
            "args": ["-NoProfile", "-File", ".claude/hooks/check-prompt.ps1"] }
        ]
      }
    ]
  }
}
```

### `Stop`

Runs after a successful turn, with `last_assistant_message`. `additionalContext`
and a block reason are appended to the final answer as `[hook] ...` so the next
turn sees them. A Stop hook **cannot force another agent round in this slice**.

### `PreCompact`

Runs before automatic or manual compaction. Exit code 2 or `decision: "block"`
cancels compaction. `additionalContext` is included in the summary prompt as a
`[PreCompact hook]` note.

### `SessionStart` and `SessionEnd`

`SessionStart` runs when a session begins or resumes. Its input has
`session_id` and `source` (`startup` or `resume`); `additionalContext` is added
to the system prompt. In headless mode this is the `-p` session. `SessionEnd`
runs when it stops, with `session_id` and `reason` (`success` or `error`).

### `Setup`

Runs once when a headless session starts, before `SessionStart`, with
`session_id`. Exit code 2 aborts the run. This is the place for one-time
environment checks.

### `UserPromptExpansion`

Runs after a `.claude/commands` template is expanded and before the model
request, with `original_prompt` and `prompt`. It can block or append context.

### `StopFailure`

Runs after a failed turn with `error` and `last_assistant_message`.
`additionalContext` is appended to the error shown to the user.

### `PostCompact`

Runs after automatic or manual compaction with `trigger`, `before` and `after`.
Its context is appended to the stored compaction summary.

### `Notification`

Runs when the desktop app finishes or fails a turn, with `message` and
`notification_type`. It is observational; a block reason is ignored.

### `PostToolUseFailure`

Runs after a tool result that looks like a failure. It receives `error` as well
as `tool_name` and `tool_input`. `additionalContext` and a block reason are
appended to the tool result as `[hook] ...`.

### `PostToolBatch`

Runs once after a batch of tool results. Its input has `tool_results`, an array
of `{tool_name, tool_use_id, is_error}`. `additionalContext` is added to the
conversation as a user message before the next model round.

### `PermissionRequest`

Runs before Portside asks the user to approve a write, command, browser action
or subagent. The input has `tool_name`, `tool_input` and
`permission_request: {title, body}`. Exit code 2 or `decision: "block"` denies
without showing the dialog; `additionalContext` is appended to the prompt body.

### `SubagentStart` and `SubagentStop`

`SubagentStart` runs before a subagent is spawned and can block it with exit
code 2. `SubagentStop` runs when it finishes, with `agent_id`, `agent_type`,
`status` and `last_assistant_message`; its `additionalContext` is appended to
the report.

## Limits

- `command` and `http` hooks run. MCP tool, prompt and agent hook types are
  skipped.
- `SessionStart`, `SessionEnd`, `Setup`, `UserPromptSubmit`,
  `UserPromptExpansion`, `PreToolUse`, `PermissionRequest`, `PostToolUse`,
  `PostToolUseFailure`, `PostToolBatch`, `Stop`, `StopFailure`, `PreCompact`,
  `PostCompact`, `Notification`, `SubagentStart` and `SubagentStop` are wired.
  Rare Claude lifecycle events not listed above are ignored.
- Stop hooks are observational: they append feedback but cannot force another
  round.
- Timeouts are enforced per hook (default 60s); a timeout blocks the tool or
  turn. There is still no streaming output while a hook runs, so a slow hook
  slows the turn.
- No workspace-trust dialog. Committed project hooks need
  `.portside/trust-hooks`; use `/trust` or `/untrust` in the composer. A
  personal `settings.local.json` and global settings are trusted. Hooks still
  run with your user permissions.
- Matchers are exact names, `*`, `A|B`, `A,B` and `prefix.*`; there is no regex
  matcher and no exact `if`-condition field yet.

## Verification

- `PreToolUse` JSON decision denies `Bash` and does not touch `Read`.
- `PostToolUse` appends `additionalContext` to the tool result.
- `PostToolUseFailure` appends retry context after a failed tool.
- `PostToolBatch` appends one note after a batch.
- `PermissionRequest` blocks or annotates the approval prompt.
- `SubagentStart` and `SubagentStop` run around subagents.
- Exit code 2 blocks with stderr as the reason.
- `UserPromptSubmit` denies a prompt by JSON decision.
- `Stop` appends `additionalContext`.
- `PreCompact` blocks compaction by exit code 2.
- `SessionStart` and `SessionEnd` add context in headless mode.
- `Setup` runs once before a headless session.
- `UserPromptExpansion`, `StopFailure`, `PostCompact` and `Notification` are
  wired to their real call sites.
- An HTTP hook parses a JSON deny decision.
- A hook that runs past its timeout is killed and blocks.
- `${CLAUDE_PROJECT_DIR}` expands in commands and arguments.
- Committed project hooks stay inert until `.portside/trust-hooks` exists;
  `/trust` and `/untrust` manage the marker.
- A wrapper around the real `run_tool` runs the tool events for every call.
- Claude `permissions.allow/ask/deny` merge into the Portside permission model,
  and deny prefixes win over allow rules.
- `cargo test`: **212 passed, 5 ignored, 0 failed** (2026-12-03).
