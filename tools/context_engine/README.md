# Context engine (team-built)

A standalone, dependency-free Python context management/store engine built by a
Portside `project` team. It is the artifact from the context-engine run: the
team planned, implemented, verified and reviewed it.

Run the tests:

```powershell
cd tools\context_engine
python -m unittest discover -v
```

Contents:

- `context_engine.py` — v2: blob-backed item/board storage and GC, thread-safe
  appends, token-budgeted context selection with query/tag relevance, compact
  team-board rendering with explicit task-file relevance, JSONL persistence and
  deterministic extractive summaries.
- `test_context_engine.py` — the original 16 acceptance tests.
- `test_v2.py` — 7 v2 acceptance tests (23 total).
- `V2.md` — the v2 acceptance brief the second team run implemented.
- `SPEC.md` — the original v1 contract.

This is a Python prototype for the app's context layer. The Rust runtime still
owns its own context assembly; this module is the reference design and test
fixture for porting the selection/storage rules into Rust.
