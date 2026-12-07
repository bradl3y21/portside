# Team activity view — design note (requested 2026-12-05)

Status: **Mission Control v1 complete 2026-12-06.** The user asked to record
this while a `long_run` team was running, explicitly "for later, not now". On
2026-12-06 it was folded into `docs/PORTSIDE-IDEAS.md` as the lead "Mission
Control" visual workstream and implemented in `docs/TEAM-STAGE.md`: emblem
backdrop, live task cards, run strip, typed-event trace, chat/stage switch,
per-task drawer (rounds, tool calls, prompt, report, diff, gate, evidence,
screenshots), files heat map, screenshot wall, gate console, replay scrubber,
round request/response artifacts and per-task steering.

## The problem, as observed

The Team tab's centre pane is a framed emblem with "send a message to steer the
team" and otherwise empty space, even while a run is active. Everything that
says what is happening is squeezed into two narrow right-hand columns: a task
list with budgets, a member board, and an event feed that dumps raw tool output
(e.g. the full `dotnet build` error text) as one wrapping block.

Consequences:

- You cannot tell what the running agent is doing *right now* (which tool, which
  file, which round, how long).
- You cannot tell which agent a steer message would reach, so steering is blind.
- Budgets (`2.0h / 180k tok`) look like usage because nothing shows live spend.
- Real progress (transcript growth, `obj/` build artifacts, compiler errors
  being fixed) is invisible unless you inspect files on disk.

## Goal

The centre pane answers, at a glance: **who is working, on what, doing which
step, since when, and what happened last.** Steering becomes targeted and
legible instead of a single anonymous box.

## Proposed shape

### 1. Activity stage replaces the idle emblem

When a run is active, the centre pane shows one card per agent (architect,
implementer, backend, tester, reviewer — present and future). The emblem returns
only when the run is idle/stopped, so it stays as the empty state.

Each card shows:

- agent + role, task title, state chip (`planning`, `building`, `fixing`,
  `testing`, `waiting`, `done`, `failed`);
- current action: tool name + its first argument (`shell: dotnet build …`,
  `read: SegmentedDownloader.cs 160-218`), updated from the existing team-status
  event stream;
- elapsed for the task and for the current round, against the budget;
- live round token count once the first round closes (zeros before that are
  expected);
- files written this round, using the file-ownership data already shown as
  `t3` badges in the Code tab;
- last output line, truncated to one line.

### 2. Structured activity timeline

Replace the raw dump with a timeline grouped by task and round:

- one line per tool call: time, agent, tool, target, result (`ok` / `exit 1`);
- expandable full output, collapsed by default;
- errors highlighted and parsed to `file:line` where possible, never a wall of
  wrapped text;
- filters: by agent, by task, errors only;
- clicking a task in the right-hand list focuses that agent's card and filters
  the timeline to it.

### 3. Targeted steering

- A steer box on each agent card that addresses that child directly; the
  team-level box stays for the lead.
- Pending steer messages appear on the card until the child acknowledges them.
- A per-task `stop` remains available, separate from run-level Stop/Pause.

### 4. Honest budgets

- Task rows show spent/budget (time and tokens) with a bar, not just the
  ceiling.
- Completed tasks keep their final numbers; the live row moves as rounds close.
- The run header keeps `done / running / pending / blocked` but gains the
  current round's elapsed time.

## Constraints

- Vanilla JS in `ui-web/` — no new dependency, no framework, binary stays under
  30 MB.
- Reuse the existing team-status payload and ownership events; add fields to the
  payload rather than polling disk from the web layer.
- No change to what a steer message *means*; only to how it is addressed and
  displayed.

## Acceptance sketch

- With one implementer mid-`dotnet build`, its card shows the tool call within
  ~2 s of the call and updates when the error is read/fixed.
- Clicking `implement` in the task list focuses that card and filters the
  timeline; clearing the filter restores the run view.
- Sending a steer from a card writes into that child's thread, not the lead's;
  the message is visible on the card until handled.
- With the run stopped, the centre pane is the emblem again.
