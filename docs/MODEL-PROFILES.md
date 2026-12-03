# Model profiles

Status: **Phase 2 slice A implemented; Tiel coder smoke pass**, 2026-12-01

One harness cannot serve a 145B reasoning model, a coder model and a 3B model
with the same sampling, thinking, round budget and output cap. A profile changes
only harness-visible behavior; it does not change the model choice, the server
parameters or the tool schema.

## Selection

The profile is auto-selected from the loaded model label and engine:

| Profile | Selected when | Temperature | Thinking | Tool rounds | Output cap | Soft context cap |
| --- | --- | --- | --- | --- | --- | --- |
| `edge0` | the Edge0 pack | model default | yes | 64 | 32768 | server |
| `coder` | name contains coder/codestral/devstral/deepseek | 0.2 | yes | 48 | 32768 | server |
| `small` | name contains mini/small/1b/2b/3b/4b | 0.2 | **no** | 24 | 8192 | 32768 |
| `default` | anything else | 0.7 | yes | 48 | 32768 | server |

Edge0 is checked first: its label also contains `145b` and `flash`.

An explicit override is available in **Settings â†’ Model profile**: `auto`,
`edge0`, `coder`, `small` or `default`. The override wins even when the label
would select another profile. The profile is updated when the model or setting
changes and is shown in the server detail as `profile <label>`.

## What each field does

- **Temperature** is sent per request. `model default` (Edge0) sends no
  temperature.
- **Thinking** false forces `enable_thinking: false` in code mode even if the
  user has `/think` on. The user can turn thinking off on any profile.
- **Tool rounds** is a high absolute safety ceiling (1024 for edge0/coder/default,
  384 for small). The normal stop is the progress budget: 32 rounds without a
  write, gate, mission, quality or process change. A file rewritten back to a
  recent hash, four repeats of the same failing call, or a repeated
  compatibility error stops immediately, even far below the ceiling.
  Checkpoints make a stop resumable.
- **Output cap** is `max_tokens` for a code turn.
- **Soft context cap** triggers compaction earlier than the server's real
  context. For `small`, compaction starts around 82% of 32k rather than 82% of
  the server maximum.
- **Verify nudge** is the "you changed files, run a test" reminder. It is on for
  all four profiles today.
- **Prompt appendix** is a small family-specific instruction. Only `small` has
  one: work in small steps, one file at a time, keep answers short and run the
  gate.

## What it deliberately does not do

- The override is app-wide, not saved per model path. Switching back to `auto`
  restores label detection.
- Tiel-Coder passed `python-fix` once on the `coder` profile. Its Blender
  attempt stalled at 65 messages before running the gate or editing; the
  pre-gate research guard is now in place. Repeated runs, a real small model and
  a fresh Tiel Blender run remain open; the current values are not tuned.
- It does not change approvals, permissions, memory or rollback.
- It does not change the server's real context window, VRAM settings or
  sampling defaults in the model file.

## Real-model evidence

| Model | Profile | Task | Result | Calls | Errors | Tokens |
| --- | --- | --- | --- | ---: | ---: | ---: |
| Tiel-Coder-35B-A3B | coder | python-fix | GATE PASS | 4 | 0 | ~856 |

One run, 65,536 context, temp fixture, writes/shell allowed. Tiel read both
files, changed only `calc.py`, ran the gate and stopped with the evidence. The
task is too easy to separate profiles on correctness; it confirms the coder
profile works on an actual coder model.

A second run on the original failing Blender addon stalled at 65 messages with
no gate run and no edits, then went idle. The gate-repair and post-write nudges
could not fire because neither a gate failure nor a write existed; this
produced the pre-gate research guard.

A fresh attempt with that guard fired the eight-round nudge, but Tiel wrote
`probe*.py` files and looped until stopped. Scratch writes no longer count as
progress; the guard now has two warnings and a checkpoint stop.

## Verification

```text
cargo test        # 97 passed
cargo build --release
```

Tests cover Edge0 precedence, coder/small/default selection, forced no-think for
`small`, and the smaller round/output/context budgets.
