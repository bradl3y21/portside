# Headless `-p`

Status: **Phase 3 one-shot implemented**, 2026-12-03.

`llm-client -p "prompt"` sends one prompt to an already-running local server,
prints the answer, and exits. It is the scripting path for the same chat
endpoint the GUI uses.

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
```

Flags:

| Flag | Behavior |
| --- | --- |
| `-p`, `--print` | One-shot prompt. Must be the first argument. |
| `--output-format text` | Plain text, then a token/speed line. Default. |
| `--output-format json` | One result object at the end. |
| `--output-format stream-json` | `assistant_delta` objects while streaming, then one result object. |
| `--port N` | Server port. Default `8080`. |
| `--system TEXT` | Extra system prompt. Project instructions are appended after it. |
| `--temperature F` | Sampling temperature. Default `0.7`. |
| `--no-reasoning` | Accepted; the one-shot path prints answer text only. |

Project memory still loads: `AGENTS.md`, `.portside/rules`, `CLAUDE.md`,
`CLAUDE.local.md` and `@imports` are added to the system prompt for the working
directory.

## JSON

`json` prints one object:

```json
{
  "type": "result",
  "subtype": "success",
  "is_error": false,
  "duration_ms": 842,
  "result": "The answer text.",
  "usage": {
    "input_tokens": 36,
    "output_tokens": 12
  },
  "session_id": "portside-12345"
}
```

`stream-json` first prints one object per answer chunk:

```json
{"type":"assistant_delta","text":"Hello","reasoning":false}
{"type":"assistant_delta","text":", world!","reasoning":false}
```

then the same result object.

Errors go to stderr and exit non-zero. A missing server gives:

```text
error: no server answering on :8081; run `llm-client serve <model.gguf>` first
```

## Limits

This is the one-shot surface, not the full agent loop yet:

- **No tool execution.** The model is asked once; `read`, `write`, `shell`,
  MCP, browser, task and the rest are not offered on this path.
- **No session persistence.** `--continue`, `--resume`, `--session-id` and
  `--max-turns` are not implemented.
- **No permission flags.** `--allowedTools`, `--disallowedTools` and
  `--permission-mode` are not implemented.
- **No JSON Schema or partial-message controls.**
- It requires an already-running server; it does not start one.
- The result `session_id` is per-process, not a resumable chat.

The next headless step is the shared tool loop: `-p` should run the same
`run_tool` path, permission checks and hooks as the GUI, then emit tool events
inside `stream-json`.

## Verification

- `-p "Say hello in exactly five words." --port 8095 --output-format json`
  returns one result object with `result` and `usage`.
- `stream-json` emits `assistant_delta` rows and a final result row.
- `text` emits the answer and token/speed line.
- Project `CLAUDE.md` / `AGENTS.md` content is in the request.
- `cargo test`: **194 passed, 5 ignored, 0 failed** (2026-12-03).
