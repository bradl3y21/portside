# Tool-call repair

Status: **P1 slice F implemented**, 2026-11-30

When a model writes a tool call the server cannot read, the round should not be
silently lost. Portside detects two cases and asks the model to retry once or
twice with the declared tool interface.

## Detection

- **Edge0 marker:** the last SSE chunk can carry
  `strata_rejected_tool_calls: [{"name": "shell", "reason": "undeclared"}]`.
  `chat::stream_turn` parses it into `Turn.rejected_tool_calls`.
- **Malformed XML:** the assistant text contains both `<tool_call>` and
  `<function`, and no tool call was parsed from it.

A text call that `chat::parse_text_tool_calls` did understand is executed
normally, so it does not trigger a repair.

## Repair

If there is no valid tool call and either signal is present, the agent:

1. records the assistant text in history;
2. appends a user message naming the rejected call and the **declared tool
   names**;
3. asks the model to retry the same action through the normal tool-call
   interface, not `<tool_call>` XML and not prose;
4. resets the visible answer and continues.

The status line shows `tool call rejected; retrying` with the rejected names.
At most two repair messages are sent per user turn. They do not count as tool
rounds; the 64-round budget is unchanged. If the retries also fail, the turn
ends with the model's text so the user can see it.

## What this does not do

- It does not parse arbitrary tool-call syntax. It only handles the Edge0
  marker and the `<tool_call><function...` form.
- It does not retry a rejected call in a round that also produced a valid call;
  the valid calls run and progress is preserved.
- It does not validate tool arguments against the schema; the tool itself
  returns the error.
- The repair is a harness nudge, not a change to the system prompt or sampling.

## Verification

```text
cargo test        # 80 passed
cargo build --release
```

Tests cover parsing `strata_rejected_tool_calls` from the last SSE chunk and the
repair prompt naming the declared tools.
