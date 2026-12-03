# Team chats

Status: **implemented**, 2026-12-03.

A team chat is a normal Portside chat marked as a team. It adds a live team
board in the conversation and a Team view that shows every member, its role,
status and transcript while the team runs.

## Start one

```text
/team Build a landing page for a coffee shop in this folder
```

`/team` switches the chat to code mode, marks it as a team chat, and sends a
mission prompt that tells the lead agent to:

1. initialize the mission and acceptance criteria;
2. call `team(goal=..., preset="web")` or `preset="app"`;
3. inspect and fix the combined result;
4. run the gate and `quality_report`;
5. ask `task(agent="review")` for an independent review;
6. continue autonomously until the gate and review pass.

The sidebar shows team chats as `team · <title>`. The chat view includes a team
board with one card per member, updated while the turn runs.

## Team presets

| Preset | Members |
| --- | --- |
| `web` | architect (explore), implementer (general), frontend (general) |
| `app` | architect, implementer, backend, tester |
| `review` | architect (explore), reviewer (review) |

The host builds the role prompts, so the model only supplies a one-line goal.
Members work in the shared workspace, one writer at a time, and later members
see the shared team board of earlier reports. Every member appears in the
subagent card list and in the Team view.

## Team view

The **Team** tab in the main shell lists the current chat's members. Select a
member to see its report and transcript, stop it, inspect its worktree diff, or
apply its worktree. The same information is available as `team · ...` cards in
the subagent panel.

## Limits

- Team runs are sequential when a general writer is present, to avoid write
  conflicts in the shared workspace.
- The board updates from saved member metadata; it does not stream every token
  from every member live.
- There is no separate team process or remote worker pool. The team uses the
  existing subagent runner, worktrees and gate.
- The lead model still chooses whether to call `team`; `/team` strongly shapes
  that choice but does not fake a team result.

## Verification

- `/team` on Tiel created a team chat and ran the `web` preset.
- Two explore members and one general member appeared in the Team board.
- The general member wrote `index.html` in the shared workspace.
- `cargo test`: **212 passed, 5 ignored, 0 failed** (2026-12-03).
