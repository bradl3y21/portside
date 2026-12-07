# Team stage v1 — "Mission Control"

Status: **Mission Control v1 complete 2026-12-06.** This is the visual team
workstream in `docs/PORTSIDE-IDEAS.md`: emblem backdrop, live stage, tool-level
drawer, files heat map, screenshot wall, gate console, replay and targeted
steering.

## What changed

The Team tab centre pane now has two layers:

- the **emblem** stays as the idle view and as the full-size backdrop while a
  run is active; the stage panel is translucent so it reads through;
- the **stage** is an overlay with live agent/task cards, a run strip, and an
  optional trace.

A `chat`/`stage` button in the run actions switches between the live stage and
the normal team chat. The composer stays visible in both.

## Stage cards

One card per task, ordered running -> queued -> blocked/interrupted ->
done/skipped. Each card shows:

- state chip; stopped/blocked runs do not keep pretending a task is running;
- phase + title;
- owner, agent, model, attempt;
- current action: round, elapsed, live prompt+completion tokens, or the
  interruption reason;
- last report line or latest typed event;
- a time/token budget bar;
- owned files, with test files marked in red.

Clicking a card selects the matching team member in the right-hand transcript
panel. If one owner has several tasks, cards try to consume different subagent
records instead of all pointing at the same one.

## Run strip

- run status, done/total, running, blocked, interrupted;
- aggregate tokens and elapsed;
- slot count, isolated writers, Edge0 planner, long-run flag;
- gate state and the block reason when there is one.

## Trace

`trace` toggles a compact chronological feed of the typed events from
`team.db` (`task_started`, `task_finished`, `gate`, `verdict`, `artifact`,
`cost`, `run_finished`). `recent_activity` excludes the large `state` saves.
Imported runs show "no typed activity yet"; new runs populate it from the first
save.

## Data path

- `team_db::recent_activity(dir, run_id, limit)` returns the last typed events
  in chronological order.
- `team_db::task_events(dir, run_id, task_id, limit)` scopes the drawer to one
  task.
- `team_status` includes `activity` for the current run.
- `team_task_detail` returns the task, prompt packet, events, diff, gate,
  evidence, artifacts and screenshots.
- The stage polls the existing 2-second team refresh; no new dependency.
- Subagent round/token data comes from the existing `subagents` command.

No model calls and no new headless path were added.

## Trace and task drawer

The subagent loop now records three more event kinds for team tasks:

- `agent_round` — round, model, prompt/completion tokens, tool count, elapsed;
- `tool_call` — tool, target, ok/fail, duration, round, result excerpt;
- `file_write` — path, bytes, tool, test-file flag, round.

Non-team subagents pass no trace context and pay nothing extra. Team tasks
carry a `TeamTrace` (run, task, model) into the blocking subagent call.

Clicking a stage card opens the **task detail drawer**:

- tool calls and rounds first, expandable to the result excerpt;
- report;
- the prompt packet the task actually ran with;
- task-scoped git diff for the owned files;
- gate output;
- task evidence plus content-addressed artifact buttons;
- screenshots.

`team_task_detail` scopes the data by run and task; `team_db::task_events`
returns only that task's typed rows.

## Stage visuals and replay

- **Files heat map:** every owned, read and written file is a chip. Writes glow,
  test files are red, and clicking a chip loads that file's diff.
- **Screenshot wall:** screenshots are fetched as data URLs and shown as real
  thumbnails; clicking one opens the full file.
- **Gate console:** the latest gate event or `run.gate` is shown in a fold-out,
  with pass/fail, source, command and output.
- **Replay scrubber:** the full typed-event timeline is loaded on demand, with
  play/pause, a range scrubber and a payload pane. Clicking a trace row jumps
  the scrubber to that event.
- **Targeted steering:** each active card has its own steer input. The note is
  stored against that task, injected only into that task's next prompt, shown
  as a pending count on the card, and cleared after the attempt.
- **Round artifacts:** each round writes a request/response JSON artifact
  (`prompt`, `response`, `reasoning`, tool calls, tokens). It appears in the
  task drawer and the artifact table.

## What remains beyond the stage

The Mission Control surface is complete for this pass. The wider product ideas
(agent black box beyond round artifacts, local CI baseline diffing, model fight
club, repo timeline, counterfactual replay) are tracked in
`docs/PORTSIDE-IDEAS.md`.

## Files

- `ui-web/index.html` - `team-center`, stage overlay, task drawer, chat/stage
  toggle.
- `ui-web/app.js` - `renderTeamStage`, card mapping, trace, task drawer, stage
  state.
- `ui-web/app.css` - centre emblem backdrop, stage panel, cards, trace, drawer.
- `src/team_db.rs` - `recent_activity`, `task_events`.
- `src/web/app.rs` - `TeamTrace`, `agent_round`/`tool_call`/`file_write`
  instrumentation, round artifacts, `team_task_detail`, `team_timeline`,
  `team_file_diff`, `team_screenshot`, targeted steer, `activity` and
  `screenshots` in `team_status`; stopped runs report zero running tasks.
- `src/team.rs` - `TaskSteering`, scoped steering prompt injection and clearing.

## Verification

- `cargo test`: **388 passed, 0 failed, 6 ignored**.
- Release binary: **16.10 MB** (`16,883,712` bytes), under the 30 MB cap.
- Visual smoke against the stopped production run: stage cards, interruption
  state, per-card steer inputs, Files section, trace button, chat/stage switch
  and the task drawer all render; the emblem remains the idle view and the
  translucent backdrop.
- Imported runs correctly show "no tool events yet" and "no file activity yet";
  new runs record `agent_round`, `tool_call` and `file_write` from the first
  round, which drive the heat map, drawer and replay.
