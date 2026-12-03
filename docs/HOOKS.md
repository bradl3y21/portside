# Claude Code hooks

Status: **Phase 2 implemented**, 2026-12-03. Portside runs
`PreToolUse`, `PostToolUse`, `UserPromptSubmit`, `Stop` and `PreCompact`
command hooks.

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
| `hooks[].type` | Only `command` runs today. Other types are skipped. |
| `hooks[].command` | A shell command, or an executable when `args` is set. |
| `hooks[].args` | Optional argument vector. When present, the command is spawned directly with no shell. |
| `hooks[].shell` | `powershell` runs the command through PowerShell. The default is `cmd /C` on Windows. |

`${CLAUDE_PROJECT_DIR}` and other placeholders are **not expanded yet** in
command hooks; use the workspace-relative path or an absolute path.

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

## Limits

- `PreToolUse`, `PostToolUse`, `UserPromptSubmit`, `Stop` and `PreCompact` run.
- `SessionStart`, `SessionEnd`, `PostToolUseFailure`, `PostToolBatch`,
  `PermissionRequest`, `SubagentStart`, `SubagentStop` and the remaining
  lifecycle events are not implemented yet.
- Only `command` hooks run; HTTP, MCP tool, prompt and agent hooks are skipped.
- Stop hooks are observational: they append feedback but cannot force another
  round. A slow hook slows the turn or tool call.
- No timeout enforcement. A slow hook slows the tool call.
- No workspace-trust dialog. Committed project hooks need
  `.portside/trust-hooks`; a personal `settings.local.json` and global settings
  are trusted. Hooks still run with your user permissions.
- No `$CLAUDE_PROJECT_DIR` substitution, no regex matchers and no exact
  `if`-condition field yet.

## Verification

- `PreToolUse` JSON decision denies `Bash` and does not touch `Read`.
- `PostToolUse` appends `additionalContext` to the tool result.
- Exit code 2 blocks with stderr as the reason.
- `UserPromptSubmit` denies a prompt by JSON decision.
- `Stop` appends `additionalContext`.
- `PreCompact` blocks compaction by exit code 2.
- Committed project hooks stay inert until `.portside/trust-hooks` exists.
- A wrapper around the real `run_tool` runs both tool events for every call.
- `cargo test`: **194 passed, 5 ignored, 0 failed** (2026-12-03).
