# Headless `-p`

Status: **Phase 3 tool loop implemented**, 2026-12-03.

`llm-client -p "prompt"` runs the shared Portside tool loop without a window. It
streams one assistant turn, executes the tool calls through the same
`run_tool` path as the GUI, appends the results, and repeats until the model
answers or `--max-turns` is reached.

## Usage

Start a server first:

```powershell
llm-client serve .\model.gguf --port 8081
```

Then:

```powershell
llm-client -p "Summarize this repository" --output-format text
llm-client -p "List the risky parts of the diff" --output-format json
llm-client -p "Explain the failing test" --output-format stream-json
llm-client -p "Continue the refactor" --continue
llm-client -p "Apply the fix" --permission-mode acceptEdits
```

Flags:

| Flag | Behavior |
| --- | --- |
| `-p`, `--print` | One prompt through the tool loop. Must be the first argument. |
| `--output-format text` | Plain text, then a token/speed line. Default. |
| `--output-format json` | One result object at the end. |
| `--output-format stream-json` | Assistant deltas, tool events, then one result object. |
| `--port N` | Server port. Default `8080`. |
| `--system TEXT` | Extra system prompt. Project instructions are appended after it. |
| `--temperature F` | Sampling temperature. Default `0.7`. |
| `--no-reasoning` | Hide reasoning deltas; they still count toward tokens. |
| `--max-turns N` | Model rounds before stopping. Default 24, or 6 in plan mode. |
| `--permission-mode M` | `default`, `acceptEdits`, `plan` or `bypassPermissions`. |
| `--allowedTools A,B` | Only offer these tools. A specific `Bash(...)`, `Edit(...)` or `Write(...)` pattern grants that pattern. |
| `--disallowedTools A,B` | Remove these tools and deny matching patterns. |
| `--continue` | Resume the most recent session for the current directory. |
| `--resume ID` | Resume a specific session. |
| `--web` / `--no-web` | Enable or disable web tools for this run. Defaults to the GUI Settings toggle. |

Project memory still loads: `AGENTS.md`, `.portside/rules`, `CLAUDE.md`,
`CLAUDE.local.md` and `@imports` are added to the system prompt for the working
directory. Claude permission rules are merged into the same permission model.

## Permission modes

| Mode | Writes | Shell | MCP |
| --- | --- | --- | --- |
| `default` | ask, denied in headless | ask, denied in headless | deny |
| `acceptEdits` | allow | ask, denied in headless | deny |
| `plan` | deny | deny | deny |
| `bypassPermissions` | allow | allow | allow |

Headless has no approval dialog. An `ask` therefore becomes a deny. Explicit
allow rules from `.claude/settings.local.json`, trusted project settings and
global settings still apply. Use `--allowedTools` for a one-run grant such as
`--allowedTools "Bash(git status),Read"`.

## Tools

Offered when available:

`read`, `grep`, `glob`, `repo_map`, `write`, `edit`, `create_file`,
`apply_patch`, `apply_patches`, `shell`, `run_gate`, `quality_report`,
`request_render`, `web_search`, `web_fetch`, `research`, `torrent_search`,
`docs_search`, `docs_read`, `docs_sources`, `process_*`, `lsp_*`, `skill`,
`mcp_tool_search`, `mcp_tool_enable` and connected `mcp__*` tools.

`plan` mode offers only read-only tools. Headless does **not** offer the GUI's
`todo`, `mission`, `task`, browser, mobile or Blender tools; those still run in
the desktop app.

## JSON

`json` prints one object:

```json
{
  "type": "result",
  "subtype": "success",
  "is_error": false,
  "duration_ms": 842,
  "num_turns": 2,
  "result": "The answer text.",
  "usage": {
    "input_tokens": 36,
    "output_tokens": 12
  },
  "session_id": "portside-12345-1796295578422"
}
```

`stream-json` prints:

```json
{"type":"assistant_delta","text":"Hello","reasoning":false}
{"type":"tool_use","id":"call_1","name":"read","input":{"path":"Cargo.toml"}}
{"type":"tool_result","tool_use_id":"call_1","name":"read","content":"...","is_error":false}
{"type":"result","subtype":"success","is_error":false,"duration_ms":842,"num_turns":2,"result":"...","usage":{"input_tokens":36,"output_tokens":12},"session_id":"..."}
```

When the turn cap is reached the result has `subtype: "error_max_turns"` and
`is_error: true`, and the process exits non-zero. A missing server gives:

```text
error: no server answering on :8081; run `llm-client serve <model.gguf>` first
```

## Sessions

Sessions are JSON under:

```text
%LOCALAPPDATA%\llm-client\headless\<session-id>.json
```

`--continue` picks the newest session whose working directory matches the
current one. `--resume ID` loads that exact file. The transcript is saved after
each tool batch, so a crash keeps the work up to the last completed batch.
Sessions are separate from the GUI chat list.

## Limits

- It requires an already-running server; it does not start one.
- The loop is linear (`model -> tools -> model`), not the GUI's full guard set.
  There is no todo/mission enforcement, subagent delegation, browser control or
  plan review gate on this path.
- `stream-json` emits tool events; `json` emits only the final result.
- There is no `--session-id`, JSON Schema, partial-message control or SDK yet.
- `--allowedTools` with a bare `Bash` or `Write` grants the whole tool. Prefer a
  pattern such as `Bash(git status)`.
- Automatic compaction uses the shared GUI compactor when the transcript grows
  past roughly 24k tokens.
- The engine still runs under the same local-server supervision and permission
  policy as the desktop app.

## Verification

- Mock streaming server: `read` tool call executes, its result returns to the
  model, and the final answer arrives in one `stream-json` run.
- `--continue` reuses the session file and adds the new prompt.
- `--max-turns 1` returns `error_max_turns` and exits non-zero.
- `--permission-mode default` denies a write; `acceptEdits` writes the file.
- Project `CLAUDE.md` / `AGENTS.md` content is in the request.
- `cargo test`: **204 passed, 5 ignored, 0 failed** (2026-12-03).
