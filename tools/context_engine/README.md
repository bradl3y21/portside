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

- `context_engine.py` — content-addressed blob store, token-budgeted context
  selection, compact team-board rendering, JSONL persistence and deterministic
  extractive summaries.
- `test_context_engine.py` — 12 acceptance tests.
- `SPEC.md` — the contract the team implemented.

This is a Python prototype for the app's context layer. The Rust runtime still
owns its own context assembly; this module is the reference design and test
fixture for porting the selection/storage rules into Rust.
