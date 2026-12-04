# Missions, verification and unattended work

Status: **implemented**, 2026-12-02.

A mission is the durable contract for one chat: the goal, the plan, the
acceptance criteria and the evidence. It survives compaction, restarts and the
tool-round cap. The harness uses it to decide when a turn may finish.

## The mission file

```text
%LOCALAPPDATA%\llm-client\projects\<project-id>\missions\<chat-id>.json
```

```json
{
  "goal": "ship the security portal",
  "steps": [
    {"text": "fix the CSRF check", "status": "in_progress"},
    {"text": "run the gate", "status": "pending"}
  ],
  "acceptance": ["python test_security.py prints SECURITY_PASS"],
  "evidence": ["GATE FAIL: FOREIGN KEY constraint failed"],
  "updated": 1796230000
}
```

The `mission` tool sets or updates it:

- `goal` replaces the goal;
- `steps` replaces the plan (one `in_progress` at most);
- `acceptance` replaces the criteria;
- `evidence` appends verified results;
- no arguments reads the current mission.

The goal is initialized from the first user message when a chat starts. The
mission block is injected into every request, next to the todo list.

## Verification contract

When a project has a `.portside.json` gate and the model tries to finish after a
successful write:

1. The harness runs the gate itself.
2. The result is appended as an `Automatic gate after your writes:` message and
   added to mission evidence.
3. A failure continues the turn; the model must fix an implicated file.
4. A pass clears the gate state and moves on to the quality step.
5. If the gate still fails after the bounded repair attempts, the turn stops
   with an error and a checkpoint instead of claiming success.

The model can still call `run_gate` explicitly. The automatic run only covers
the finish boundary, so a long edit sequence does not run a slow gate after
every tool call.

## Auto-continue

Settings → Mission → **auto-continue** (default on) keeps an unfinished mission
moving without another user message:

- only applies to code mode, not plan mode;
- only when the mission has a `pending` or `in_progress` step, or a failing
  feature;
- only when the last turn made file, gate, quality, process or subagent
  progress; a turn that only read or talked pauses with a checkpoint;
- at most 32 automatic continuations per turn;
- the model is told the next unfinished step and to update the mission;
- an answer starting with `BLOCKED:` stops the loop for the user;
- a tool-level loop guard stops the turn when a file returns to a recent
  content hash, the same failing call repeats four times, or the same
  compatibility error returns after a version change;
- the limit leaves a checkpoint and a note in the final answer.

This is the unattended mode. With approvals on `allow`, a mission can run
without the user sitting at the machine.

## Resume after restart

When the app boots into a chat whose mission is unfinished and auto-continue is
on, the harness sends a resume prompt through the normal composer:

```text
Mission mode: resume the unfinished mission. Goal: ...
Unfinished features: F2 ...
Next unfinished step: ...
```

The normal turn then reads the current files, updates the mission, runs the
gate and requests the independent review. This is what makes a mission survive
a restart or a closed laptop, not just one long turn. It only starts when the
model server is ready and the current chat has a non-empty goal.

## Mission queue

Settings → Mission → **Mission queue** lists every unfinished mission across the
project list. **run queue** resumes them one at a time:

- it opens each project/chat and sends the same resume prompt used by boot/chat
  open;
- it waits for the turn to finish, then moves to the next mission;
- the chat you started from is left idle;
- **stop after current** stops scheduling new missions but lets the active turn
  finish;
- a mission that is still unfinished after its turn is counted as skipped and
  is left visible for the next queue run.

The queue is UI-driven: it uses the open app and the same model server, so it
does not run after the app is closed. Team chats are skipped because durable
team runs have their own resume path.

## Notifications

Settings → Mission → **notify when done** (default on) flashes the taskbar and
plays the system information beep when a turn finishes or fails. It is native
`FlashWindowEx` + `MessageBeep`; there is no toast service or extra runtime.

## Limits

- Auto-continue trusts the model to mark steps completed. A stale plan can keep
  the loop going for up to 32 continuations; it cannot loop forever.
- The gate is the only automatic acceptance command. Mission `acceptance`
  strings are context for the model and the user, not an arbitrary command
  runner.
- A project with no gate still gets the mission, quality nudge and auto-continue,
  but no automatic gate evidence.
- Auto-continue uses the same model slot as the parent; it does not run a
  background model.