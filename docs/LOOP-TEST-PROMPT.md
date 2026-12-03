# Loop test — scout gathers, Edge builds

This session proves the two-model loop on one GPU. Read all of it before acting.

## The setup

| role | model | endpoint | speed |
|---|---|---|---|
| **scout** | `qwen3.6-35b-a3b` (Q2, 3B active) | `:8080`, provider `lfm` | ~157 tok/s |
| **worker** | `edge0_145b` | `:8000`, provider `edge0` | ~30 tok/s |

They cannot be loaded at the same time (16.3 GB VRAM). So the loop is sequential:
**scout gathers → operator swaps the servers → Edge implements.**

Repo: `C:\src\portside`.
It already has a token layer: `ui/tokens.slint` with `export global Tokens`
(line 10), referenced 85 times from `ui/app.slint`. Use it; do not invent colours.

## Phase 1 — scout (this session starts on the scout model)

Use the `explore` subagent, which runs on the scout model. Ask it for **exact
insertion points only** — no design opinions, no code.

> Scout task: find where a context-fill meter would go in the llm-client UI.
> Report, with `path:line` for each:
> 1. The composer/input row in `ui/app.slint` — the container a meter would sit
>    inside, and the surrounding properties.
> 2. The existing context plumbing: the property carrying the engine's real
>    context window (`ctx_max` or similar), and the property carrying tokens
>    used in the current session.
> 3. In `src/gui.rs`: the function and line where those two values are updated
>    after each streamed turn.
> 4. The colour tokens in `ui/tokens.slint` that already exist for accent, warn
>    and error states — the names, not the hex values.
> 5. Whether any meter/progress element already exists in `app.slint`.
> Cap: 10 tool calls. Read only the regions you need. Output the findings as
> plain markdown text; do not edit anything.

Then write that report to `docs/SCOUT-BRIEF.md` yourself (the scout cannot
write). It must contain the five answers with line numbers.

**Stop after Phase 1.** Do not start implementing.

## Phase 2 — the swap (operator)

```powershell
Get-Process llama-server | Stop-Process -Force           # free 13 GB
& "%USERPROFILE%\Documents\src\moe-tier-mixed\tools\edge0_watch_start.ps1"
# wait for http://127.0.0.1:8000/health to report loaded=true (~60 s)
```

Then switch this session's model to **`edge0/edge0_145b`** in the model picker.

## Phase 3 — worker (after the swap)

> Read `docs/SCOUT-BRIEF.md` and `docs/CONTEXT-BRIEF.md`. Implement the context
> meter:
> - sits in the composer row, full width, 2–3 px tall;
> - fill = session tokens / engine context window, clamped to 0–100%;
> - colour from the token layer: accent below 70%, warn at 70–90%, error above;
> - it updates as tokens stream, not only at the end of a turn;
> - no hardcoded colours anywhere — use the `Tokens` global;
> - it must not move the layout when it appears or changes colour.
>
> Then: `cargo build --release --offline`, `cargo test --release --offline`
> (15 tests must still pass), and commit with a message that names the meter.

## Acceptance

- `cargo build --release --offline` succeeds.
- `cargo test --release --offline` shows 15 passed.
- The meter is visible in the composer and changes tone at 70% / 90%.
- `git diff` contains no new hex literals outside `ui/tokens.slint`.
- One commit, message names the feature.

## Rules

- Do not read `gui.rs` whole (2,700 lines). The brief gives you the lines.
- Verify the two or three line numbers you actually touch; the tree has changed
  today. If a line reference is wrong, correct the brief rather than guessing.
- If the scout's brief is unusable, say so in one line and gather the five facts
  yourself — do not silently proceed on a bad brief.
