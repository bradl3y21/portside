# Harness — instructions, skills, checks, features and the evaluator

Status: **implemented and verified in the release exe**, 2026-12-02.

This slice adds the project context layer, a ranked repo map, a fast check after
writes, and a mission feature list with an independent review gate. It is
deliberately small and local-first: no Node sidecar, no cloud service, no new
runtime.

## 1. Project instructions and skills

Loaded from the active project root:

- `AGENTS.md` — stable project instructions, capped at 6,000 characters;
- `.portside/rules/*.md` — project rules, concatenated and capped at 5,000
  characters;
- `.portside/skills/*/SKILL.md`, `.claude/skills/*/SKILL.md`,
  `.agents/skills/*/SKILL.md` — discoverable skills.

Skill frontmatter is optional:

```markdown
---
name: deploy
description: Ship the app safely after the gate passes
---
1. Read the diff.
2. Run the gate.
3. Commit only after the gate passes.
```

The prompt carries only `name` + `description`; the body is loaded on demand:

```json
{"type":"function","function":{"name":"skill","parameters":{
  "type":"object","properties":{"name":{"type":"string"}},"required":["name"]
}}}
```

This is progressive disclosure: a 50-skill library costs a short line per skill,
not 50 full bodies. Duplicate names are resolved first by `.portside`, then
`.claude`, then `.agents`. A leading UTF-8 BOM is tolerated.

## 1a. Context-bounded requests

The app reads the running server's real context (`/props`
`default_generation_settings.n_ctx`, or `max_context` from `/health`) and uses
the smaller of that and the configured context. Before every streaming request,
`chat::stream_turn` fits the message list to `ctx - max_tokens - 2048`:

- the system prompt, the task request and the newest assistant/tool round are
  always kept;
- older rounds are dropped from the middle;
- any single message is capped at 12k characters (head + tail with a truncation
  marker);
- an assistant tool call and its tool results stay grouped, so chat templates
  never see an orphan tool result.

This is the last line of defence for long team runs. Without it a 65k server can
receive a 106k prompt after enough tool rounds and crash.

## 2. Ranked repo map and fast check

### Ranked repo map

`repo_map` accepts an optional `query` and `limit`:

```json
{"query": "login token refresh", "limit": 40}
```

Files are ranked by path matches (weighted heavily), body term hits, and an
import-graph **PageRank** boost. The graph is built from lightweight regex
edges for Rust (`mod`, `use crate/self/super`), JS/TS relative imports,
Python relative/absolute imports and C/C++ `#include`. LSP workspace symbols
add a semantic boost when a language server is available. The result shows each
file's size and combined hit count; the model reads the top files and does not
receive a repository dump.

This is the **v2 ranker**. It stays tree-sitter-free so the binary and the map
remain fast; a full symbol graph can replace the regex edges later without
changing the tool contract.

### Fast check

`.portside.json` can define a trusted, fast command:

```json
{
  "check": "cargo check --message-format=short"
}
```

After a round with a successful write, and when no gate ran in that round, the
harness runs the check automatically. The result is shown as a `check` card and
fed back before the full gate:

```text
Fast check after your writes:
exit 1
stderr:
src/web/app.rs:120:9: mismatched types
```

The check is trusted project config, so it does not ask for shell approval.
It has a 180-second cap. A failing check keeps the turn open; the model must
fix it before the finish boundary. The gate remains the final acceptance
evidence and is still run automatically at the finish boundary.

## 3. Initializer, feature list and independent evaluator

### Feature list

`mission` now accepts:

```json
{
  "goal": "ship the portal",
  "acceptance": ["cargo test"],
  "features": [
    {"id": "F1", "text": "CSRF token enforced", "passes": true, "evidence": "GATE PASS"},
    {"id": "F2", "text": "audit log written", "passes": false}
  ],
  "progress": "gate green; audit log open",
  "baseline": "abc123"
}
```

The first turn of a coding mission should initialize the goal, acceptance,
numbered features and baseline commit. A feature is `passes` only with
evidence. The harness refuses a finish while any feature is failing: one
bounded nudge names the feature list, then the turn stops with a checkpoint.

This is the shift-work protocol: the feature list is the contract, `progress`
is the handoff note, and the baseline makes the starting state explicit.

### Independent review

After a gate project has writes and the gate/quality steps are done, the
harness requires an independent read-only review:

```json
{"agent": "review", "prompt": "Review the diff, gate result, quality verdict and rubric."}
```

The reviewer is a fresh context with read-only tools. Its report is the
evaluator. It must contain `VERDICT: PASS`; `FAIL`, `UNKNOWN` or a missing
verdict blocks the finish. The harness gives one missing-review nudge and one
failed-review nudge, then stops with a checkpoint. A background review that is
still running is not a pass. The parent does not self-grade its own completion.

## Verification

Live checks in the copy on 2026-12-02 and 2026-12-03:

| Check | Evidence |
| --- | --- |
| `SKILLTEST` | `skill` card loaded the `deploy` body; answer contained `DEPLOY SKILL BODY: ...` |
| `CREATETEST` with `check` | `check` card ran `echo CHECK_PASS` after the write, exit 0 |
| finish boundary | `Automatic gate after your writes: GATE PASS (exit 0, 56 ms)` |
| independent review | first review returned `VERDICT: FAIL` and was blocked; after the fail nudge the second review returned `PASS` and the turn completed |
| `FEATURETEST` | failing feature blocked the finish; after evidence `F1` passed and the turn completed |
| long run | 1024-round ceiling, 32-round no-progress stop |
| loop guards | `BUILDLOOP` stopped after 3 writes with "kept rewriting ... between the same versions"; tests cover A -> B -> A, repeated failing calls and repeated compatibility errors |
| custom commands | `.opencode/commands/echo.md`; `/echo hello world` submitted `ECHO: hello world` |
| custom agents | `/agents` listed `planner` and `reviewer`; `/agent planner` + `AGENTPING` returned `PLANNER_SEEN`; `AGENTTASK` delegated to `reviewer` and returned `AGENT_REVIEWER_CHILD_OK` then `PARENT_AGENT_OK` |
| agent permissions | `locked` agent with `edit`/`shell` deny; `PERMTEST` write and shell were both denied by policy and returned `PERM_DENIED_OK` |
| JDK | mobile panel reports `java: true` from Microsoft JDK 17 |
| `cargo test` | **191 tests: 186 passed, 5 ignored, 0 failed** (`cargo test`) |
| release | **13,208,576 bytes (12.60 MiB of 30 MB)**; 0 warnings |
| eval runner | `python-fix` copied fixture, `GATE PASS`, hidden test, test unchanged, 4 tools / 9.1 s |
| processes | `PROCTEST`: start, list, logs, stop, list; process tree gone |
| LSP | fake stdio server: diagnostics, definition, references, hover, symbols all passed |
| shell stop | `SHELLSTOP` ran `ping -n 120`; the card Stop killed the tree and completed |
| polish | toast on copy/settings, copy button, Ctrl+N/Ctrl+L, Escape close, live ARIA state |
| icon | cat-face `.ico` embedded in the exe; 32x32 extraction and title-bar check |
| Android loop | fake adb emulator: detect, build, install, launch, UI dump, tap, screenshot and review all done |

## Limits

- No full LSP client yet. The fast `check` command is the feedback loop; LSP
  diagnostics are the next step.
- The repo map ranks files by term hits, import-graph PageRank and optional LSP
  symbols. It is not a full tree-sitter symbol graph yet.
- Features are model-maintained. The harness enforces the list, but a model can
  mark a feature `passes` with weak evidence; the independent reviewer is the
  check on that.
- The reviewer uses the current model in a fresh context, not a separately
  trained evaluator.
- `check` is trusted project config, like the gate. Do not put secrets in it;
  its output goes to the model.
- Progress is a mission field, not a separate versioned file yet.