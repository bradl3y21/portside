# Team chats

Status: **implemented**, 2026-12-03.

A team chat is a normal Portside chat marked as a team. All of its team
interaction lives in the **Team** tab: the chat transcript and composer, the
start form, the live member board and per-member reports. The Chat tab remains
for ordinary coding and conversation.

## Start one

Open the **Team** tab and type a goal in the start form, or send:

```text
/team Build a landing page for a coffee shop in this folder
```

The start form creates a fresh chat and sends `/team <preset> <goal>`. `web` is
the default preset; `app` and `review` are also selectable.

`/team` switches the chat to code mode, marks it as a team chat, and sends a
mission prompt that tells the lead agent to:

1. initialize the mission and acceptance criteria;
2. call `team(goal=..., preset="web")` or `preset="app"`;
3. inspect and fix the combined result;
4. run the gate and `quality_report`;
5. ask `task(agent="review")` for an independent review;
6. continue autonomously until the gate and review pass.

The sidebar shows team chats as a team marker plus the title. Opening a team chat switches to the Team tab. The Team tab streams the same conversation you would see in Chat, so the team chat is the view of what the members are doing, not a separate panel.

## Team presets

| Preset | Members |
| --- | --- |
| `web` | architect (explore), implementer (general), frontend (general) |
| `app` | architect, implementer, backend, tester |
| `review` | architect (explore), reviewer (review) |

The host builds the role prompts, so the model only supplies a one-line goal.
Members share a live team board of earlier reports. Read-only members run
concurrently; general writers are serialized against each other so they cannot
corrupt the shared workspace. Every member appears in the subagent card list and
in the Team view.

## Team view

The **Team** tab in the main shell lists the current chat's members. Select a
member to see its report and transcript, stop it, inspect its worktree diff, or
apply its worktree. The composer at the bottom of the Team tab sends into the
same chat. While a team is running, **Enter steers the team**: the note is queued
and folded into the next model or member round, and a new member sees it in its
prompt. The Stop button cancels the running turn.

Team chats do not open detached chat windows; open them in the main window so
the board and steering stay together.

## Limits

- Read-only team members run concurrently. General writers are serialized one at
  a time because they share the workspace; a second writer waits for the first
  to finish.
- The board updates from saved member metadata; it does not stream every token
  from every member live.
- There is no separate team process or remote worker pool. The team uses the
  existing subagent runner, worktrees and gate.
- The lead model still chooses whether to call `team`; `/team` strongly shapes
  that choice but does not fake a team result.

## Verification

- `/team` from the Team tab started a team chat and switched to the Team view.
- A steering note sent through the Team composer while the team was running
  reached the team and added `steering-ok` to the generated footer.
- Two explore members and one general member appeared in the Team board.
- The general member wrote `index.html` in the shared workspace.
- `cargo test`: **212 passed, 5 ignored, 0 failed** (2026-12-03).
