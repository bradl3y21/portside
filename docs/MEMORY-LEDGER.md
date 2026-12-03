# Native memory ledger

Status: **P1 slice D implemented**, 2026-11-30

This is the in-client memory layer from `docs/MEMORY-STACK.md` without the
sidecars: a durable project brief, a per-project ledger of turn digests and
notes, lexical retrieval, and a utility score learned from gate outcomes. No
model call, no Python, no database.

## Files

```text
%LOCALAPPDATA%\llm-client\projects\<project-id>\memory\memory.json
%LOCALAPPDATA%\llm-client\projects\<project-id>\memory\brief.md
```

- `memory.json` holds items with `id`, `kind`, `text`, `source`, `q`, `uses`,
  `last_used` and `last_reward`.
- `brief.md` is the durable project brief. It is always included in the hidden
  context when non-empty.

The ledger is capped at 500 items; the lowest-Q, oldest item is dropped first.

## What fills it

- **Turn digests** after every completed turn: task, outcome, last gate result
  and the files changed. The id is `turn-<chat>-<turn>`, so it is idempotent.
- **Manual notes** with `/remember <text>`.
- A gate result is part of the digest, not a separate item.

Reverting a turn removes its digest. Other memories stay.

## Retrieval

Before a send, Portside tokenizes the prompt (or the resume checkpoint) and
scores every item with any lexical overlap:

```text
score = 0.5 * lexical_overlap + 0.5 * q
```

The top four are injected as a hidden context message with the project brief.
That message is **ephemeral**: it is stripped from the saved history when the
turn completes, so repeated briefs do not accumulate. The IDs actually injected
are stored in the turn record.

This is lexical, not embedding-based. It is cheap and deterministic; it will miss
paraphrases that share no words.

## Utility

Only a gate outcome changes `q`:

| Outcome | Reward |
| --- | --- |
| `GATE PASS` | 1.0 |
| `GATE FAIL` | 0.2 |
| `GATE UNKNOWN` / not run | no update |

`q = q + 0.2 * (reward - q)`, clamped to 0..1. `uses`, `last_used` and
`last_reward` are updated for the memories that were injected. New items start
at 0.5.

## Commands

| Command | Effect |
| --- | --- |
| `/memory` | Show item count, brief path and the top items by Q |
| `/brief` | Show the project brief and its path |
| `/brief set <text>` | Replace the brief (single line; edit the file for more) |
| `/remember <text>` | Add a manual note to the ledger |

## Limits

- Per project only. No cross-project transfer.
- Lexical retrieval only; no embeddings yet.
- Q learns only from a configured project gate. Projects without a gate still
  get retrieval and digests, but not utility changes.
- Turn digests are deterministic, not model-written. They are shorter and less
  insightful than a Hindsight page.
- The brief is manual. There is no automatic brief synthesis yet.
- The ledger is capped; old low-Q memories are dropped.

## Verification

```text
cargo test        # 80 passed
cargo build --release
```

Tests cover lexical ranking, Q ties, the Q update, idempotent turn digests,
digest removal on revert, context construction and ledger persistence.
