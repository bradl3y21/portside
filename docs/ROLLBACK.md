# Turn rollback and git status

Status: **P1 slice C implemented**, 2026-11-30

Portside can undo a whole user turn: the files it changed and the conversation
it added, back to the state before that request.

## Turn records

Before a turn adds its context and user message, Portside records:

- `history_before` — the model history length before the turn
- `undo_before` — the session undo length at that point (kept for diagnostics)
- `user` — the visible request
- `edits` — every applied write/edit in the turn

Turn records live at:

```text
%LOCALAPPDATA%\llm-client\projects\<project-id>\turns\<chat-id>.json
```

Each applied edit is self-contained: path, old text, applied sha256, whether it
created the file, and its snapshot path. The record is saved on every write, so
it survives a restart and does not depend on the session undo list being
complete.

## Commands

| Command | Effect |
| --- | --- |
| `/revert` | Revert the last user turn. |
| `/revert N` | Revert the last N user turns. |
| `/redo` | Restore the last revert. |
| `/turns` | List turns for the rollback picker. |
| `/undo` | Undo one applied edit (the existing behavior). |
| `/git` | Show `git status --short --branch` and `git diff --stat`. |

`/revert` restores the turn's files in reverse order, removes those edits from
the session undo list, truncates the model history to `history_before`, rebuilds
the transcript, saves the chat, removes the stale checkpoint and writes a fresh
one.

`/git` is read-only and does not require approval. It is a convenience view, not
a substitute for a review.

## Redo

`/revert` writes a single redo slot per chat at:

```text
%LOCALAPPDATA%\llm-client\projects\<project-id>\redo\<chat-id>.json
```

It captures:

- the removed history suffix;
- the removed turn records;
- the current content of every touched file before the revert;
- the file hashes after the revert (`post_hash`, empty when a created file is
  removed);
- the memory digests the revert removed.

`/redo` refuses to run if:

- the current history length is not the reverted length;
- a file changed since the revert;
- a file the turn created exists again.

Otherwise it restores the files, history, turns, memory digests and undo
entries, rewrites the checkpoint and deletes the redo slot. A new send,
`/clear`, another revert or a successful redo invalidates the slot.

`/turns` lists the user turns with their edit counts so you can choose a
`/revert N`; there is no click-on-a-message picker yet.

## Guards

- Before restoring an edit, Portside checks the current file hash against the
  hash recorded when the edit was applied. If the file changed outside the
  agent, the revert stops rather than overwriting it.
- A created file is removed. If it is already missing, that part is treated as
  already reverted.
- If an edit in the middle of a chain fails the hash check, the revert stops
  after restoring the later edits. The status reports how many files were
  restored; inspect the workspace before retrying.
- Compaction rewrites message indices, so it clears the per-turn rollback
  records. `/undo` still works for file edits after a compaction.
- `/undo` also removes that edit from its turn record, so a later `/revert`
  does not try to restore it twice.

## Limits

- No click-on-a-message picker; `/turns` and `/revert N` are the picker.
- Redo is a single slot. A second revert overwrites the first redo.
- Redo restores the files captured at revert time, not the whole workspace.
- No project-switch dirty guard. `/git` shows the status; it does not block a
  switch.
- Reverting a turn after external edits can stop partway. The hash guard is
  deliberate: Portside will not silently overwrite your work.
- The `/git` card is a transcript entry, not part of the saved model history.

## Verification

```text
cargo test        # 80 passed
cargo build --release
```

Tests cover turn-record persistence, the revert plan (clamping and history
bounds), and hash-checked file restoration.
