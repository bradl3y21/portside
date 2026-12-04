# Improving Portside teams: research and redesign

Status: **research + design note**, 2026-12-03. No team run is being launched
from this document.

## P0 implementation status (2026-12-03)

Implemented in the working tree:

- **Tool-free planner with a bounded brief** — the planner no longer reads the
  repository; it gets a workspace map and a 20k-character brief.
- **Patch-first ACI** — `apply_patch` is now offered to writers (multi-hunk
  exact edits, atomic), `write` over 20,000 characters is rejected with a
  split-the-file message, and Python edits that fail `ast.parse` are rolled
  back instead of kept.
- **No-op writer failure** — a worktree or shared-workspace writer that changes
  none of its owned files is a failed task and retries, not Done.
- **Test-integrity guard** — writers are rejected before apply if they change
  `test_*`, `*_test`, `tests/`, `__tests__/`, `*.test.*` or `*.spec.*`; the
  planner may not assign a test file to a writer.
- **Per-writer acceptance** — the project gate is captured on the run and run
  after each isolated writer. A failing acceptance command fails and retries the
  task with the gate output in its prompt.
- **Feature/progress ledger** — `feature_list.json` and `progress.json` are
  written beside the durable run state on every save; a compact ledger summary
  is injected into each task prompt.
- **Contract prompt** — writers are told their owned files, the acceptance
  command and the locked-test rule before they start. The task contract is
  documented at `docs/team-task.schema.json`; semantic validation covers ids,
  dependencies, cycles, writer test ownership and the task ceiling.
- **Failure taxonomy** — `no_patch`, `test_integrity`, `acceptance_failed`,
  `budget`, `tool_loop`, `empty_report`, `subagent_failed`, `worktree_error` and
  `acceptance_error` are recorded and shown on task rows and the completion
  summary.
- **Adaptive retry budgets** — a retry gets 1.5× time/tokens, up to two retries.
- **Headless runner** — `llm-client team <project> <workspace> <preset>
  <goal...> --port N` runs the same durable scheduler against an already-running
  server. Live smoke: shared-workspace fixture **34s, 6/6 tasks, gate PASS,
  review PASS**; worktree fixture **49s, 6/6, gate PASS, review PASS**.
- **Tests**: `cargo test` is **289 passed, 5 ignored** serially.

Still open in P0:

- an automated validator generated from `docs/team-task.schema.json` (the
  current semantic validator covers ids, dependencies, cycles, writer test
  ownership and the task ceiling);
- `models` was rerun with skip-on-green-gate: **PASS** in 69.4s, writer skipped;
- `render`/`double` still need a rerun after the local llama-server crash; the
  eval runner now aborts on an unhealthy server instead of recording a false
  failure.

## P1 implementation status

- **Clean-context reviewer** — review tasks no longer receive the writers'
  board or dependency reports. They get the goal, acceptance command, gate and
  a git diff packet from the run's base commit, capped at 14k characters.
- **Ranked repo map** — every non-review task prompt includes a ranked file map
  for its task terms (path, size, hit count), capped at ~1.8k characters.
- **Per-writer and clean reviewer model routing** — the existing Edge0
  planner/reviewer routing remains; writers stay on Tiel.
- **Failure taxonomy UI** — task rows show the host failure code and the
  completion summary lists failed tasks.
- **Shared-workspace no-op/test guards** — the runner snapshots the workspace
  before a shared writer and rejects no-op or test-file changes after it.
- **No-op after a green gate** — if the acceptance gate already passed and a
  writer changes nothing, the task is Skipped with the reason instead of
  blocking a redundant plan. A no-op with a red gate is still `no_patch`.
- **Parallel peers note** — a writer running beside another isolated writer is
  told which files the peers own and to keep its side of the interface stable.
- **Eval** — see `docs/TEAM-EVAL.md` for the implemented harness scenarios and
  the plan for the real-model 10-task eval.

## P2 implementation status

- **Adaptive retry budgets** — a retry gets 1.5× time/tokens, up to two retries.
- **Semantic-merge UI** — a conflicted worktree shows a Team-tab card with
  **take theirs**, **keep ours**, **write markers**, **commit resolved** and
  **discard**. The backend does a real `git apply --3way`, resolves per-file
  with ours/theirs, or leaves diff3 markers in the main tree for the
  user/agent to finish. A successful resolution commits and resumes the run.
- **Host-side REA broker/cache** — REA calls are serialized through one broker
  and cached by target hash + tool + canonical arguments in
  `%LOCALAPPDATA%\llm-client\rea-cache`; cache hits/misses are reported in the
  server payload. The broker still needs a cross-process queue and a
  context-engine backed evidence store.
- **Multi-model debate** — the Team start form has **dual review**: the primary
  clean-context review uses Edge0 and a second independent clean-context review
  (`review_local`) runs on Tiel. The host merges verdicts deterministically:
  PASS only if both pass, FAIL if either fails, otherwise UNKNOWN.
- **Parallel interface note** — peers and owned files are injected into the
  writer prompt; a formal interface-contract synthesis pass is still open.
- **REA scout allowlist** — a plan can request `"agent":"rea"` on a research or
  verify task; the scout receives the read-only `mcp__rea__*` schemas when the
  project allows MCP and lists the rea server.
- **Larger hidden-test eval** — `tools/team_eval.py` now appends an unseen
  `test_hidden_*` suite after each public gate and records it separately; the
  hidden tests are never visible to the team or baseline.


## Executive summary

The current team is a durable task graph that calls free-form subagents. It has
real strengths — persistence, pause/resume, budgets, a gate, a reviewer — but it
is still mostly a serial task organizer. The recent context-engine runs exposed
the same failures the literature warns about:

- the planner read the whole repository and accumulated a 22,488-token prompt;
- writers tried to write a 465-line file in one 4,096-token tool call, were cut
  off, and produced no edits;
- the no-change worktrees were accepted as Done;
- after ten read-only rounds the stall guard forced "return your report", so a
  writer that was about to write was told to stop;
- a verify task could not run tests because its agent was read-only;
- a writer was allowed to own the acceptance test file.

None of these are model-quality problems. They are harness problems. The
research points to a different shape:

> **A team is not N coders. It is one accountable writer with a clean context, a
> staff of read-only scouts, a deterministic verifier, and a clean-context
> reviewer, coordinated by a durable manager.**

Parallelism is valuable for *reading and checking*, not for several agents
making conflicting write decisions in the same codebase. That is also the
pragmatic conclusion of the strongest current practitioners.

## What the research says

### 1. Context is the product; sharing it is the hard part

Cognition's original "Don't Build Multi-Agents" argues two principles:

1. **Share context**, including the full agent trace, not just a task sentence.
2. **Actions carry implicit decisions.** Two agents writing different parts of
   the same feature make conflicting style, edge-case and API choices that a
   merger cannot reconcile reliably.

Their recommendation is a single-threaded linear agent, with compression for
long horizons:
<https://cognition.com/blog/dont-build-multi-agents>

Ten months later, Cognition updated the position with what actually works:
**writes stay single-threaded**, while additional agents contribute intelligence
around the writer. Their production patterns are:

- a **clean-context reviewer** that sees only the diff and re-discovers context;
  it catches an average of two bugs per PR, ~58% severe;
- a **smart friend** model consulted for hard decisions, with full context
  forked to it;
- a **manager** that splits work into pieces, children execute, manager
  synthesizes. Communication and context transfer are the bottleneck.
  <https://cognition.com/blog/multi-agents-working>

Anthropic's context-engineering guidance reaches the same place from the other
direction: find the **smallest set of high-signal tokens**, expect context rot,
compact, keep structured notes, and let subagents return 1-2k-token summaries
instead of their whole trace:
<https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents>

Anthropic's multi-agent research system is the counterexample that proves the
rule: multi-agent research beat a single agent by 90.2% on an internal eval, but
research is breadth-first and read-only. They explicitly note that **most coding
tasks have fewer truly parallelizable tasks**, and multi-agent systems use ~15×
the tokens of chat:
<https://www.anthropic.com/engineering/multi-agent-research-system>

### 2. Long-running agents need an environment, not a bigger prompt

Anthropic's long-running harness work is directly applicable to durable teams.
Their failures:

- trying to one-shot the whole app and running out of context mid-feature;
- a later session seeing partial progress and declaring the project done;
- marking features complete without end-to-end testing;
- leaving the environment broken and undocumented for the next session.

Their fixes:

- an **initializer** that writes a `feature_list.json` with every feature marked
  `passes: false`, plus `init.sh` and a progress file;
- a **coding agent** that reads the feature list, progress notes and git log,
  picks **one feature**, implements it, tests it end to end, commits, and
  updates progress;
- explicit instructions that editing or removing tests is unacceptable;
- JSON rather than Markdown for the feature list, because models are less likely
  to rewrite it.
  <https://www.anthropic.com/research/effective-harnesses-for-long-running-agents>

Our board is prose and its summaries are truncated. A durable feature/progress
ledger is a better source of truth.

### 3. Most multi-agent failures are coordination and verification failures

MAST annotated 1,600+ traces across seven multi-agent frameworks and found 14
failure modes in three categories:

- **system design** (roles, prompts, tool contracts);
- **inter-agent misalignment** (information loss, conflicting assumptions,
  derailment);
- **task verification** (missing or superficial checks, premature termination).

Failure rates in the studied systems ranged from 41% to 86.7%. The lesson is not
"use fewer agents"; it is that **verification and explicit contracts are first
class**:
<https://arxiv.org/abs/2503.13657>

This is exactly where our runs failed: no-op writes counted as Done, a verify
task had no executable check, and the only real gate was at the end.

### 4. The agent-computer interface matters as much as the model

SWE-agent showed that a tuned ACI — a linter on edits, a 100-line file viewer,
concise search results, explicit empty-output messages — substantially changes
results:
<https://swe-agent.com/0.7/background/aci/>

Anthropic's tool-design appendix adds: give the model enough tokens before it
writes itself into a corner, keep formats close to natural text, avoid escaping
overhead, and poka-yoke the arguments. They spent more time on tools than on the
overall prompt for SWE-bench:
<https://www.anthropic.com/engineering/building-effective-agents>

Our `write` tool asks a model to reproduce an entire 465-line file inside JSON.
That is a high-overhead format with a hard output cap. It predictably failed.

### 5. Repository maps and just-in-time retrieval beat whole-repo reads

Aider's repo map sends a concise tree-sitter/symbol map of the repository, ranked
by a graph over file dependencies, within a ~1k-token budget. The agent uses it
to decide which files to open:
<https://aider.chat/docs/repomap.html>

Anthropic's context guidance calls this hybrid strategy "just in time": keep
lightweight references (paths, symbol names, queries), load detail on demand,
and clear old tool results:
<https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents>

Our planner had no map and read every file. Our writers then re-read the same
files for ten rounds. The fix is not a bigger context window; it is a smaller,
better-indexed starting context.

### 6. Worktrees isolate files; they do not isolate decisions

Claude Code subagents run in their own context with their own tool permissions
and can opt into a git worktree for isolation. The main agent does not see the
subagent's context; it sees the result.
<https://docs.claude.com/en/docs/claude-code/subagents>

That is a good primitive, but Claude Code is deliberately conservative about
parallel writes. Cognition's 2025 note observed that Claude Code subagents were
used for questions, not parallel code writing, for exactly the context-sharing
reason above.

OpenHands is a useful architecture reference for the other half: an event stream,
a sandboxed runtime, and reproducible evaluation. Durable state should be an
append-only event log with derived views, not a mutable JSON blob alone:
<https://arxiv.org/abs/2407.16741>

## Why our current team fails, mapped to the research

| Failure | Research category | Root cause in Portside |
| --- | --- | --- |
| 22k planner prompt | context rot / ACI | planner had read tools and no context budget |
| writers never edit | ACI + verification | whole-file write, 4k cap, no patch ACI |
| no-change marked Done | task verification | success = report text, not file/test evidence |
| stall guard forces report | system design | "no edit for 10 rounds" treated as "give up" |
| verify task can't run tests | system design | verify mapped to read-only explore |
| writer owns acceptance test | inter-agent misalignment | no test-integrity contract |
| one big file, serial writers | actions carry implicit decisions | correct serialization, but planner over-splits one file |
| board is prose | structured notes | no feature/progress ledger or event log |
| no baseline | evaluation | no way to know if the team beats one agent |

## Recommended redesign: one writer, many scouts

### The shape

```text
User goal
  -> Spec + feature_list.json + acceptance tests (host + planner)
  -> Manager (single-threaded, durable, full context)
       -> Scouts (parallel, read-only, 1-2k structured findings)
       -> Writer (one at a time per module, patch-only ACI)
       -> Verifier (host-run tests; model cannot self-certify)
       -> Reviewer (clean context: diff + spec + test output only)
       -> Integrator (apply patch, commit, update progress)
  -> next feature
```

The manager is the only component with the full trajectory. Writers and
reviewers get clean, task-scoped contexts. Parallelism is allowed for scouts and
for writers on genuinely disjoint modules with a shared interface contract, but
never for two writers making decisions in the same file or API.

### Task contract

Every task is a schema, not a paragraph. The host validates it before scheduling:

```json
{
  "id": "t3",
  "kind": "write",
  "objective": "Add v3 evidence digests to ContextStore",
  "owned_files": ["context_engine.py"],
  "read_only_files": ["test_v3.py", "SPEC.md"],
  "required_interfaces": ["BlobStore", "ContextItem"],
  "provides_interfaces": ["EvidenceDigest"],
  "acceptance": [
    {"command": "python -m unittest test_v3.EvidenceTests -v", "expect_exit": 0}
  ],
  "context_refs": ["NEXT.md#6", "context_engine.py#ContextStore"],
  "max_output_tokens": 8192,
  "test_files_locked": true
}
```

The writer returns:

```json
{
  "status": "done",
  "patch": "unified diff or apply_patch calls",
  "files_changed": ["context_engine.py"],
  "tests_run": [{"command": "...", "exit": 0, "tail": "..."}],
  "evidence": ["..."],
  "risks": ["..."]
}
```

Host checks, in order:

1. every changed file is owned;
2. test files are unchanged unless the task is explicitly test-only;
3. the patch applies cleanly;
4. the acceptance command exits 0;
5. the test count did not drop and no test was skipped/renamed to hide a failure;
6. the diff is non-empty;
7. only then mark Done and commit.

A model saying "done" is not evidence. A passing command is.

### Agent-computer interface

Replace whole-file `write` for large files with a patch-first ACI:

- `apply_patch` with unified diff or structured hunks;
- `edit` with exact old/new strings and a file hash;
- `write` only for new/small files, capped;
- an edit linter that rejects syntax errors before applying;
- `read` pages 100-200 lines, never a whole large file by default;
- `grep` returns file names + line numbers, not full matches by default;
- `run_test` and `run_gate` are first-class, with exit code and tail output;
- explicit messages for empty output and truncated output.

This is the SWE-agent/Anthropic ACI lesson applied to our actual failures.

### Context pack

Each task gets a small, deterministic pack:

```text
spec + feature row
owned files (or relevant ranges)
interface contracts from neighbors
repo map (symbols only, ~1-2k tokens)
failing test output
dependency summaries (1-2k each, not full reports)
recent diff of the module
```

Rules:

- no planner tools; the planner gets the pack, not the repo;
- no raw tool dumps on the board; evidence IDs point to blobs;
- old tool results are cleared, not carried;
- stable prefix first for KV-cache reuse;
- summaries are structured (findings, decisions, evidence, unknowns), not prose.

### Long-run memory

Adopt the Anthropic harness artifacts:

- `feature_list.json` — one row per feature, `passes` and `evidence`; JSON
  because models respect it more;
- `progress.json` or `PROGRESS.md` — what changed, what is broken, next step;
- `init.sh` / `check.sh` — how to boot and verify the project;
- a `team:` git commit per accepted task;
- session bootstrap reads the feature list, progress, git log and runs the basic
  check before doing new work.

This is also what our context-engine v3 plan (`NEXT.md`) should become.

### Verification and review

- **Host verifier, not model verifier:** run the acceptance command, gate and
  test-integrity check in the host.
- **Clean-context reviewer:** sees diff + spec + test output, re-reads files as
  needed. It must not share the writer's context; that is the point.
- **Test-integrity guard:** hash test files before/after; a writer cannot modify
  them unless the task is test-only. If test count decreases or a test is
  skipped, fail.
- **Review loop:** `FAIL` becomes a fix task with the reviewer's findings;
  `UNKNOWN` becomes a diagnostic task; `PASS` requires a green gate.
- **No self-certification:** a task report can claim anything; only host-run
  commands count.

### Parallelism policy

- Parallel **read-only scouts**: repo map, tests, docs, failure triage, REA
  surfaces. They return compact findings and never write.
- Parallel **writers**: only for disjoint modules with an explicit interface
  contract, and one writer per file. The integrator applies patches in a fixed
  order.
- Everything else is serial. This is not a limitation; it is what makes the
  output coherent.
- The UI must show the real slot budget, running writers, and whether a batch is
  read-only or write; no "4 agents" marketing when the server is one slot.

### Evaluation

Build a small local eval before adding more orchestration:

- 20 tasks across a Python and a Rust fixture repo, with hidden tests.
- Baseline: one strong agent with the same tools.
- Team: manager + scouts + one writer + verifier + reviewer.
- Metrics: success, patch apply rate, test pass rate, no-op rate, test-integrity
  violations, tokens, wall time, reviewer findings, human touches.
- Run the eval on every harness change; do not tune on one task.
- Add 5 Terminal-Bench-style tasks later. The point is a regression suite, not a
  leaderboard.

### Failure taxonomy in the UI

Record a failure code for every task:

- `no_patch`, `patch_conflict`, `tests_failed`, `test_integrity`,
  `context_overflow`, `tool_truncated`, `planner_invalid`, `budget`,
  `review_fail`, `blocked_external`.

Show the code, the evidence and the next action. This turns "the team failed"
into a debuggable event, and matches the MAST categories.

## Roadmap

### P0 — make one writer reliable (next)

1. Task contract schema + host validation.
2. Patch-first ACI; linter on edits; cap whole-file writes.
3. No-op writer = failure; retry with a write-first nudge.
4. Test-integrity guard; test files locked for writers.
5. Per-task acceptance command; host runs it before Done.
6. Tool-free planner with bounded brief (already implemented).
7. Writer-first stall nudge / no-edit retry (already implemented).
8. `feature_list.json` + `progress.json` + commit per accepted task.
9. Eval harness: 10 tasks, single-agent baseline.

### P1 — make the team coherent

10. Clean-context reviewer loop (diff + spec + tests only).
11. Context pack + repo map + symbol retrieval per task.
12. Model routing: planner on the best planner, writer on the best coder,
    reviewer on a clean-context reviewer; budgets per role.
13. Parallel read-only scouts; disjoint module writers with interface contracts.
14. Failure taxonomy + trace viewer in the Team tab.
15. Better long-horizon compaction and structured notes.

### P2 — scale and specialize

16. Interface contract synthesis for multi-module work.
17. Semantic merge/conflict UI for patches.
18. Adaptive effort/budgets based on task difficulty.
19. REA evidence broker and read-only REA scouts.
20. Multi-model debate only where it measurably helps (planning, review).

## What to stop doing

- Stop treating a model report as task completion.
- Stop letting the planner read the repository.
- Stop whole-file writes for large files.
- Stop turning a writer stall into "return your report".
- Stop letting writers edit acceptance tests.
- Stop running writers in parallel on the same file or API.
- Stop adding agents before the eval can show they help.
- Stop claiming a team is parallel when the server has one slot.

## Sources

- Cognition, "Don't Build Multi-Agents" (2025-06-12):
  <https://cognition.com/blog/dont-build-multi-agents>
- Cognition, "Multi-Agents: What's Actually Working" (2026-04-22):
  <https://cognition.com/blog/multi-agents-working>
- Anthropic, "Building effective agents" (2024-12-19):
  <https://www.anthropic.com/engineering/building-effective-agents>
- Anthropic, "Effective context engineering for AI agents" (2025-09-29):
  <https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents>
- Anthropic, "Effective harnesses for long-running agents" (2025-11-26):
  <https://www.anthropic.com/research/effective-harnesses-for-long-running-agents>
- Anthropic, "How we built our multi-agent research system" (2025-06-13):
  <https://www.anthropic.com/engineering/multi-agent-research-system>
- Cemri et al., "Why Do Multi-Agent LLM Systems Fail?" (MAST), arXiv:2503.13657:
  <https://arxiv.org/abs/2503.13657>
- Yang et al., "SWE-agent: Agent-Computer Interfaces Enable Automated Software
  Engineering", arXiv:2405.15793: <https://arxiv.org/abs/2405.15793>
- SWE-agent ACI docs: <https://swe-agent.com/0.7/background/aci/>
- Aider repository map: <https://aider.chat/docs/repomap.html>
- Claude Code subagents: <https://docs.claude.com/en/docs/claude-code/subagents>
- Wang et al., "OpenHands: An Open Platform for AI Software Developers as
  Generalist Agents", arXiv:2407.16741: <https://arxiv.org/abs/2407.16741>
- Chroma, "Context Rot": <https://research.trychroma.com/context-rot>
