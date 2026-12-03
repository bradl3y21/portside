# Checkpoints and resume

Status: **implemented (P0 slice B)**, 2026-11-29

A checkpoint is a small, deterministic brief for one chat. It is not an LLM
summary and it does not replace the transcript. It exists so a stopped or
round-capped run can continue from its actual state instead of re-deriving it.

## When it is written

- After every agent turn, successful or failed.
- At the hard 64-tool-round cap, before the final no-tools answer. The assistant
  message then says a checkpoint was written and `/resume` continues from it.
- On demand with `/checkpoint`.

The write is local app data and does not need approval:

```text
%LOCALAPPDATA%\llm-client\projects\<project-id>\checkpoints\<chat-id>.md
```

## What it contains

- the project, chat, workspace and time;
- the current goal (last visible user message);
- the last `run_gate` result and the configured gate command;
- the files touched by write/edit tools;
- the last commands run;
- the last assistant note;
- the last tool error or traceback;
- a next-step instruction chosen from the gate state.

No model call is made, so writing a checkpoint is fast and cannot fail because
the server is busy. If the gate result is a failure, the next step is to fix it
and run the gate again; if the gate is configured but was never run, the next
step is to run it.

## Commands

| Command | Effect |
| --- | --- |
| `/checkpoint` | Write or replace the checkpoint for the current chat. |
| `/resume` | Inject the checkpoint into the current chat and continue. |
| `/resume new` | Start a new chat whose first context is the checkpoint; the old transcript is not carried over. |

`/resume` adds the checkpoint as a hidden context message, so the visible user
turn is only “Resume from checkpoint.” The model sees the brief, the current
gate state, the files and the last error.

## Example

```text
Goal: finish the Blender addon gate.
Gate: FAIL — exit 0, traceback at test_headless.py:20 (bounding_box).
Files: boxcutter/__init__.py, test_headless.py
Last command: blender --background --factory-startup --python test_headless.py
Next step: fix the gate failure, then call run_gate again.
```

## Current limits

- The turn has a 1024-round absolute ceiling (384 for small) and a progress
  budget that stops after 32 no-progress rounds. The checkpoint makes a stop
  resumable; `/resume` is the explicit continuation.
- A repeated file hash, repeated failing call or repeated compatibility error
  also stops with a checkpoint; the final answer names the loop.
- There is no UI button yet; use the commands.
- The checkpoint is derived from message shapes. If a tool result was
  truncated for the model, the checkpoint gets the truncated form too.
- A new chat from `/resume new` starts a fresh transcript; the old chat keeps
  its own checkpoint.
- Checkpoints are per chat, not a shared project brief yet. The next memory
  slice can promote the stable parts (gate, conventions, decisions) into a
  project brief.

## Compaction audit

The last compaction result for each chat is kept beside the chat at:

```text
%LOCALAPPDATA%\llm-client\projects\<project-id>\compaction\<chat-id>.json
```

It records `status` (`compacted`, `nothing to compact`, or `failed`), before and
after message counts, duration, detail and a summary preview. The composer's
meter row shows `last compact: 152→26 · 2m 10s`, `last compact: no change`, or
`last compact: failed` in the warning color; hover shows the detail and summary.
The record loads when the chat is opened, so a failed compaction does not
disappear after a restart. Both manual `/compact` and automatic compaction write
it.

## Verification

```text
cargo test        # 80 passed
cargo build --release
```
