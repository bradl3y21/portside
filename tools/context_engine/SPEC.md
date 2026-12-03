# Context engine spec

Build a small, dependency-free Python context management/storage engine for
local agent runs. The goal is to keep useful context while using far fewer
tokens, without losing evidence or quality.

All code lives in `context_engine.py`; tests live in `test_context_engine.py`.
Use only the Python standard library. Python 3.10+.

## Required API

### `token_estimate(text: str) -> int`

Cheap deterministic estimate: at least 1, roughly `ceil(len(text) / 4)`.

### `class BlobStore`

`BlobStore(root)` stores arbitrary bytes by SHA-256.

- `put(data: bytes) -> str` returns the lowercase hex digest. The same bytes
  stored twice must produce the same digest and one blob on disk.
- `get(digest: str) -> bytes` returns the bytes; missing digest raises
  `KeyError`.
- `has(digest: str) -> bool`
- `size(digest: str) -> int`
- Writes must be atomic (write a temporary file, then replace) and safe to call
  from one process.

### `@dataclass ContextItem`

Fields: `id: str`, `role: str`, `text: str`, `importance: int = 0`,
`tags: tuple[str, ...] = ()`, `created: int = 0`, `tokens: int = 0`.

`ContextItem.tokens` is filled with `token_estimate(text)` when 0, via
`__post_init__` or a helper.

### `select_context(items, max_tokens, pinned_ids=()) -> list[ContextItem]`

Choose a subset for a model request.

- Never exceed `max_tokens` (sum of item tokens).
- Pinned items are included first when they fit.
- Then choose by highest importance, then newest `created`, then stable input
  order.
- Do not include two items with identical `text`; keep the first chosen.
- Return the chosen items in their original input order.
- If a single item is larger than `max_tokens`, skip it (do not truncate text in
  this function).

### `@dataclass TeamBoardEntry`

Fields: `task: str`, `owner: str`, `phase: str`, `summary: str`,
`files: tuple[str, ...] = ()`, `evidence: tuple[str, ...] = ()`,
`created: int = 0`.

### `render_board(entries, task=None, dependencies=(), max_tokens=...) -> str`

Render a compact shared board for one task prompt.

- Entries whose `task` is in `dependencies` come first, then entries that share
  a file with `task`, then the newest entries.
- Always include the dependency summaries before recent ones.
- Deduplicate identical summaries.
- Stay within `max_tokens` using `token_estimate` on the rendered text.
- Format each entry as:
  `## <task> (<owner>, <phase>)\n<summary>\nfiles: a, b`
  (omit the files line when empty). Separate entries with a blank line.
- If nothing fits, return `(no board context)`.

### `class ContextStore`

`ContextStore(root)` persists context items and board entries as JSON Lines.

- `append_item(item)` / `append_board(entry)` append one JSON object per line.
- `load_items()` / `load_board()` return lists, skipping malformed lines.
- `compact_items()` deduplicates by exact `text`, keeps the newest item for each
  text, rewrites the file atomically, and returns how many entries were removed.
- `stats()` returns `{"items": n, "board": n, "bytes": total_file_bytes}`.
- File names: `items.jsonl` and `board.jsonl` under `root`.

### `summarize_text(text: str, max_chars: int = 240) -> str`

A deterministic extractive summary: first non-empty lines/headings, trimmed to
`max_chars`, ending with `...` when shortened. No model call.

## Acceptance

`python -m unittest discover -v` passes. Keep the implementation readable and
documented. Do not add dependencies.
