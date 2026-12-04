# Subagents and Task State

Status: **implemented and validated on the mock server**  
Date: 2026-12-02

## What is in this slice

Portside can now:

- keep a per-chat **todo list** with the `todo` tool;
- prune old tool results from the model request while keeping the full
  transcript on disk and in the UI;
- launch a **read-only `explore` subagent** with the `task` tool;
- run up to **eight** `task` children in parallel (default 4, configurable in
  Settings);
- launch a **write-capable `general` child in an isolated git worktree**,
  including several general children in parallel;
- start a child with `"background": true` and keep working in the parent;
- inspect, wait for and cancel background children with `task_status`,
  `task_wait` and `task_cancel`;
- return only the child's compact report to the parent context, automatically
  injecting a finished background report at the next round.

A general child is isolated by its worktree, not by containerisation: its shell
can still reach the machine. Background children are still children of the
same process and model server, so the real parallelism is bounded by the
server's slots.

## The `todo` tool

The model replaces the whole list:

```json
{
  "items": [
    {"text": "inspect the failing assertion", "status": "in_progress"},
    {"text": "edit the test", "status": "pending"}
  ]
}
```

Rules enforced by the harness:

- status is `pending`, `in_progress` or `completed`;
- at most one item may be `in_progress`;
- the list is capped at 12 items;
- the current list is appended to the system message on every request, so it
  does not disappear when the model stops calling the tool;
- the list is saved at `projects/<id>/todos/<chat>.json` and reloaded when the
  chat is reopened.

The system prompt tells the model to put a failed gate repair `in_progress`
and make an edit before more research. The gate-failure nudge is still a
separate, future guardrail.

## The `task` tool

```json
{
  "agent": "explore",
  "description": "Blender 5.2 keymap shape",
  "prompt": "Find the exact shape expected by addon_keymap_register ... return signatures and file:line sources. Do not edit files."
}
```

Set `"background": true` to start the child and return immediately with an
`sa-...` id. Without it, the call blocks and returns the report in the same
tool result.

The child gets:

- a fresh message list and the `SUBAGENT_SYSTEM` prompt;
- `read` and `grep` inside the workspace;
- `web_search`, `web_fetch` and `research` when web tools are on;
- no `write`, `edit`, `shell`, `run_gate`, `todo` or nested `task`;
- no practical round cap for default subagents; custom agents may still set
  `steps`. Runaway work is stopped by a 4 hour wall-clock safety limit, a
  repeated-tool-call guard, a no-progress stall guard (six read-only rounds
  with no new evidence; ten writer rounds with no edit) and Stop. The answer
  cap is 4k (a 4k thinking budget when the parent profile supports thinking).

Only the child's final text is inserted as the `task` tool result. The child's
reads and tool outputs never enter the parent transcript.

## The `general` child

```json
{
  "agent": "general",
  "description": "add the export path",
  "prompt": "Implement the export path in the worktree, run the narrowest test, and report the diff."
}
```

- Requires the project root to be a git repository.
- Creates a detached worktree at
  `%LOCALAPPDATA%\llm-client\worktrees\<project-id>\wt-<millis>` from `HEAD`.
- The child gets `read`, `grep`, `glob`, `repo_map`, `write`, `edit`,
  `create_file`, `apply_patch`, `apply_patches` and `shell`.
- Writes and shell are forced to `allow` inside the child; the worktree is the
  isolation boundary. Project deny prefixes still apply.
- The parent receives `GENERAL SUBAGENT REPORT`, the worktree path,
  `git status --short`, `git diff --stat` and the child's report.
- General children can run concurrently; each gets a unique
  `wt-<millis>-<sequence>` directory. The worktree limit is the same
  `subagents.parallel` setting, so lower it if the machine is short on CPU or
  disk.
- The worktree is left for review. Merge or remove it manually; it is never
  merged automatically.

Limits: the worktree starts at `HEAD`, so uncommitted changes in the main tree
are not carried into it. A dirty project should be committed first if the child
needs the current state.

## Background children

```json
{
  "agent": "explore",
  "description": "map the auth flow",
  "prompt": "Trace the login and refresh paths and return file:line evidence.",
  "background": true
}
```

The tool result is immediate:

```text
BACKGROUND SUBAGENT STARTED
id: sa-1796241396-0
agent: explore
description: map the auth flow
```

The parent turn keeps going. A child report is delivered in two ways:

1. at the start of the parent's next model round, every finished, unconsumed
   child report is inserted as a `subagent` conversation message;
2. if the parent is idle when the child finishes, the report is appended to the
   chat immediately and shown with the `subagent>` role.

The parent can also collect explicitly:

- `task_status` — list ids, agents, descriptions, status, age and worktree;
- `task_wait` — block up to `timeout_secs` (default 120, max 600) for one id or
  any finished child, then return the report(s);
- `task_cancel` — stop one child by id, or all background children in the chat.

Stop and New chat cancel every background child in the current chat.

## Persisted transcripts and the Agents panel

Every child, blocking or background, writes two files:

```text
%LOCALAPPDATA%\llm-client\projects\<project>\subagents\<chat>\<id>.json
%LOCALAPPDATA%\llm-client\projects\<project>\subagents\<chat>\<id>.msgs.json
```

The first is metadata (agent, prompt, status, report, worktree, model, port,
timestamps, cumulative prompt/completion tokens and rounds); the second is the
full child conversation, updated after every tool round. The metadata file is
separate so the panel can poll status without reading transcripts.

`Ctrl+Alt+A` opens the **Agents** panel (also in the palette):

- the list shows status, agent, description, age, cumulative tokens/rounds and
  the model:port that ran it;
- selecting a child shows its report and complete transcript;
- background children have Stop; every child with a worktree has Diff, Apply
  and Remove;
- the list refreshes every 2.5 s while visible.

A record left `running` by a previous process is shown as `interrupted`; a
restart does not pretend the child is still alive. Finished reports are also
normal messages in the parent chat, so they survive a restart.

## Worktree merge UI

`Diff` shows `git status --short` and the full binary-safe patch from the
worktree.

`Apply`:

1. refuses unless the main working tree is clean;
2. stages every file in the worktree (`git add -A`) and builds
   `git diff --cached --binary HEAD`;
3. applies the patch to the main tree with `git apply --index`;
4. reports the resulting main-tree status.

It does not commit. Review the staged change and commit it yourself. `Remove`
runs `git worktree remove --force` after a confirmation; anything not applied
is lost.

## Review enforcement

The independent reviewer is now a real finish gate, not a checkbox. After a
gate project has writes, the harness requires a review whose report contains:

```text
VERDICT: PASS
```

`FAIL` and `UNKNOWN` (and a missing verdict) block the finish. The harness
gives one missing-review nudge and one failed-review nudge with the verdict
name; a second failed finish attempt stops the turn with a checkpoint. A
background review that is still running is not a pass.

## Scheduling

- `subagents.parallel` in Settings chooses the worker count: 1–8, default 4.
- **Auto from server** is on by default. Portside asks `/props`, `/health` and
  `/slots` for the server's slot count and uses `slots - 1`, leaving one slot
  for the parent, capped at 8. If the server reports nothing, the configured
  number is used. Turn auto off to pin the number.
- Multiple `task` calls in one turn are pulled from one queue by a fixed pool
  of workers. There is no chunk barrier: a fast child does not wait for the
  slowest child in its batch.
- Background starts are capacity-checked per chat in the registry, so a burst
  of `background: true` calls cannot exceed the setting.
- Non-task calls in the same turn run sequentially afterwards.
- Stop cancels the parent and every child, including background children.
- The child uses the same HTTP port and model as the parent; the server's
  parallel slots and conversation cache determine the real throughput.

## Tool-result pruning

The persisted history is untouched. The main chat request keeps the newest
four tool results in full; every gate result stays in full. A subagent keeps
its newest ten results (twelve for a reviewer), because a child's whole job is
to inspect a file set and a two-result window made it re-read the same files
forever. Reviewers get a final no-tools round after eight tool rounds; a
read-only child with no new evidence for six rounds, or a writer with no edit
for ten, is nudged to report instead of burning the four hour wall clock. A
writer's timer only counts edits to files the task owns, so editing its own test
harness does not reset it. The forced report turn disables the thinking pass; if
the reviewer still returns nothing, it is recorded as `VERDICT: UNKNOWN`, never
a fake pass. A writer's first empty answer is retried with an explicit write
instruction, then a no-tools report turn.
Everything else is a one-line stub such as
  `[pruned tool result: read: old file header â€” 1200 chars]`.

The UI and checkpoints still contain the complete results.

## Security

- Explore children are read-only by construction: the tool list is filtered
  before the child starts.
- A child cannot approve writes or commands because it has neither tool.
- The workspace guard still applies to `read` and `grep`.
- The child's report is data, not instructions; the parent receives it as a
  tool result or a `subagent` message.

## Validation — 2026-12-02

Live run against the deterministic mock server:

| Check | Result |
| --- | --- |
| `PARTEST` | 3 `task` calls started within 2.5 ms, finished together; parent got 3 reports |
| `BGTEST` | background `task` returned `BACKGROUND SUBAGENT STARTED`; `task_wait` returned the child report |
| `BGTEST2` | parent kept working after spawn; the finished report was injected automatically at the next round |
| Agents panel | after a restart, the chat listed both review children as `done`; selecting one loaded the full persisted transcript |
| worktree UI | Diff showed the `proof.txt` patch; Apply wrote it into the clean main repo; Remove deleted the worktree |
| review gate | first review `VERDICT: FAIL` triggered the fail nudge; the second review returned `PASS` and the turn completed |
| slots | unit test covers llama.cpp `total_slots`, nested `n_parallel`, Edge0 `parallel` and a `/slots` array |
| task registry | 6 unit tests: take-once, per-chat capacity, cancel flag, wait, transcript round-trip, id guard |
| `cargo test` | **162 passed, 5 ignored, 0 failed** |

The earlier 2026-11-30 run remains valid for todo persistence, read-only child
tools and the general worktree:

| Check | Result |
| --- | --- |
| `TODOTEST` | todo card and result: `[>] inspect the failure`, `[ ] edit the test` |
| todo persistence | `projects/harness-validation/todos/chat-*.json` contains the list |
| todo reinjection | the follow-up request log shows `todo True` |
| `SUBTEST` | one `task` call; parent gets `SUBAGENT REPORT` only |
| child isolation | no child `read` result appears in the parent chat |
| `SUBTEST2` | two `task` calls; both children started within 1 ms and finished together |
| child tools | child request advertised tools and used a workspace `read` |

The test project, worktrees and mock were cleaned up after the run.

## Open work

- Per-child model/profile selection is still next; the panel already shows live
  cumulative tokens, rounds, status, duration, report and transcript.
- Merge conflict handling: Apply uses `git apply --index` and refuses a dirty
  main tree; a three-way UI is the next step.
- External read-only docs roots so explore can read installed toolchains
  without shell.
- A real-model comparison: same task with 1, 2 and 4 children; measure wall
  clock, tokens, gate outcome and KV pressure.
- Background mission scheduling is handled by the Settings mission queue; it
  resumes unfinished missions one chat at a time while the parent chat is idle.
