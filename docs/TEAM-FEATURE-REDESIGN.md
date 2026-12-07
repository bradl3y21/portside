# Team feature redesign — spec, builder, verifier, evaluator

**Status:** proposal; Phase 0/1 implemented on 2026-12-06 - see
`docs/TEAM-PHASE-0-1.md`. The four deferred items (typed events, full write
lease, workbench, eval baseline) landed the same day - see
`docs/TEAM-DEFERRED-ITEMS.md`. Phase 4+ (sprint contract, separate evaluator,
vector memory) is still proposal only.
**Date:** 2026-12-06.
**Scope:** the Portside team feature (`src/team.rs`, the team runner in
`src/web/app.rs`, the Team tab, the `team` CLI, and the team settings).

---

## 0. TL;DR

The current team feature is a **role-split multi-agent pipeline**: a planner
writes a 4–24 task plan, several research agents inspect the repo, one writer
applies a broad fix, and the same model reviews its own work. The frontier
evidence says that is the fragile pattern for coding:

- Anthropic's own 2026 guidance is to **start with one agent**, use multiple
  agents only for context isolation, real parallelism, or tool specialization,
  and decompose by **context**, not by job title. Role-split
  planner/implementer/tester/reviewer handoffs lose context and spend more
  tokens coordinating than working.
- Cognition's "Don't Build Multi-Agents" says the same from the production
  side: share full traces, actions carry implicit decisions, and the reliable
  default is a single-threaded builder. Claude Code's subagents are read-only
  and sequential for exactly this reason.
- Anthropic's 2026 long-running harness gets quality from a **planner →
  builder → evaluator** loop, a **sprint contract** agreed before code, a
  separate skeptical evaluator that drives the live app, and files as the
  handoff medium — not from a crowd of writers.
- The coding-agent products that ship (Codex, Copilot, Jules, Cursor) all
  converge on: isolated environment, short well-scoped task, tests/evidence,
  independent review, human sign-off.
- The evaluation literature is unambiguous: 20–50 real tasks beat a giant
  suite, deterministic tests + LLM rubric + human spot checks, read the
  transcripts, and grade the outcome, not the prose.

The redesign therefore is:

```
goal
  -> spec + acceptance tests + feature ledger          (spec agent)
  -> sprint plan, one feature per sprint               (planner)
  -> human approves the spec/plan
  -> for each sprint:
       builder owns code + tests in a worktree
       builder and evaluator agree a sprint contract
       builder implements, commits
       verifier runs build/tests/lint/UI smoke/screenshots
       independent evaluator (different model) exercises the app,
         reads the screenshots, and returns PASS/FAIL/UNKNOWN with evidence
       PASS -> merge/commit, update progress/feature ledger
  -> final independent review + all screenshots + security checklist
  -> human final sign-off
```

The first change is not architectural: **a task may never be marked done on a
budget/empty/no-report string**. Then the architecture moves from
problem-centric roles to context-centric sprints.

---

## 1. What actually failed in the last runs

These are observed, not hypothetical.

### 1.1 A no-report task was marked done

The blocked run's `t1` finished with:

```
TASK BUDGET REACHED: time budget 2400s reached

No report text was produced before the budget was reached.
```

It was stored as `status: done`. The code path explains it:

- `team_process_result` (`src/web/app.rs`, around line 6870) fails only
  reports that start with `subagent failed` / `team member failed`.
- The budget wrapper emits `TASK BUDGET REACHED` (the review wrapper adds
  `VERDICT: UNKNOWN`), which does **not** match that prefix.
- `team_degenerate_report` (`src/web/app.rs`, around line 8264) only catches
  repeated lines/sentences; it does not catch empty, budget, or no-report
  text.
- `team_unverified_claims` (around line 8393) only checks **writer** claims.
- The report then falls through to the success path and
  `team::finish_task` (`src/team.rs`, around line 755) unconditionally sets
  `TaskStatus::Done`.

This is a feature bug, not a model limitation. The same run also lost `t2` to
`stream read: An existing connection was forcibly closed` and was recorded as
`interrupted by app exit` — a durability/retry failure.

### 1.2 The plan was allowed to be half-baked

The blocked plan's `t8` was:

> "Apply proven security fixes" — a single writer owning 10 files:
> `SettingsDialog.cs`, `MainWindow.xaml.cs`, `PathSafety.cs`,
> `DownloadManagerService.cs`, `SegmentedDownloader.cs`,
> `ArchiveExtractor.cs`, `MultipartPackage.cs`, `NativeMessagingHost.cs`,
> `AppReceiver.cs`, `EXTENSION-README.md`.

The planner prompt (`src/team.rs`, `planner_prompt`, around line 1613) asks
for 4–24 tasks and says "every implement task must produce real edits", but it
has **no per-task scope cap** and no sprint contract. `parse_plan` /
`apply_extension` (`src/team.rs`, around lines 1641 and 1191) validate ids,
dependencies, and file overlap; they do **not** reject a 10-file writer.

The writer no-op gate does exist (`owned_changed` in `team_process_result`,
around line 7101), so the failure is not "the writer can pass with no edits".
The failure is that a 10-file task is too broad to do well, and the plan shape
encourages six research tasks followed by one mega-fix.

### 1.3 Research can be "done" on prose

The research tasks have acceptance text like "Return exact file paths and
findings. Do not edit." There is no evidence schema or file:line gate for
research. A plan-shaped report can be marked done. The only evidence check is
for writer claims.

### 1.4 The review is self-review

The final review is the same model that planned and wrote. The vision gate
(`team_vision_attestation`) checks a hash-bound attestation or inline `VISUAL`
lines; it does not guarantee an independent reviewer read the screenshots.
Anthropic's 2026 harness work is explicit: agents reliably praise their own
work; a separate evaluator with hard thresholds and a live app is the lever.

### 1.5 Budgets are too small for the local model

The read/writer budgets are 600 s / 15k tokens and 1200 s / 30k tokens. The
blocked `t1` ran ~40 minutes and produced nothing. On a 35 tok/s local model,
a six-document read task is not a 10-minute task. The feature must either
split the read or fail the task honestly and retry narrower — not mark it
done.

### 1.6 The team is problem-centric, not context-centric

The plan splits work by job title: research, research, research, test, fix,
review. Anthropic's January 2026 article calls this out directly: agents
specialized by software-development role spend more tokens coordinating than
working, and each handoff loses the context of why a decision was made. The
verification-subagent pattern is the exception that works, because it needs
almost no implementation context.

---

## 2. What the frontier actually says

### 2.1 Start simple; add agents only for a real constraint

Anthropic's *Building effective agents* (Dec 2024) recommends the simplest
solution first and only adding complexity when it demonstrably improves
outcomes. It names the patterns that matter here: prompt chaining with
programmatic gates, routing, parallelization, orchestrator-workers, and
evaluator-optimizer. It also says the agent-computer interface (ACI) deserves
as much design effort as the human interface.

OpenAI's *A practical guide to building agents* (Jan 2026) says the same:
maximize a single agent first; split into a manager or handoff pattern only
when prompts become too complex or tools overlap; use model routing; keep
guardrails and human intervention; rate tool risk.

Agentless (2024) is the strongest simplicity data point: a three-phase
**localization → repair → patch validation** pipeline beat complex open-source
agents on SWE-bench Lite at 32.00% for $0.70. The lesson is not "never use
agents"; it is "do not pay for coordination you do not need."

**Borrow:** a deterministic pipeline for known work; add an agent only where
open-ended exploration is required.

### 2.2 Multi-agent is for context, parallelism, and specialization — not role-play

Anthropic's *Building multi-agent systems: When and how to use them*
(Jan 23, 2026) is the clearest current statement:

- Multi-agent systems typically use **3–10× more tokens** than a single agent
  for equivalent tasks.
- They pay off in three cases only: **context pollution** (a subtask would
  flood the main context), **parallelizable independent work**, and
  **specialization** where a focused toolset/prompt wins.
- Decompose by **context**, not by problem type. A feature agent should own
  its tests too, because it already has the context; a separate test agent
  lacks the "why".
- The verification subagent is the pattern that consistently works: it needs
  only the artifact and the success criteria, not the implementation history.
- The **early victory problem**: verifiers mark work passing after one or two
  tests. Require the full suite, edge cases, and negative tests.

Cognition's *Don't Build Multi-Agents* (Jun 2025) says the same from the
production side:

- Share context and full agent traces, not individual messages.
- Actions carry implicit decisions; conflicting decisions produce bad results.
- The reliable default is a **single-threaded linear agent**.
- Claude Code's subagents are read-only and sequential; they answer questions,
  not write code in parallel.
- Multi-agent collaboration in 2025 was still fragile because cross-agent
  context passing is unsolved.

Anthropic's *How we built our multi-agent research system* (Jun 2025) is the
counterexample that proves the rule: orchestrator-worker is excellent for
**breadth-first research** where independent paths can run in parallel. The
same article notes that **most coding tasks involve fewer truly parallelizable
tasks** and that multi-agent systems use ~15× the tokens of chat.

**Borrow:** one builder with full context; parallel only for read-only
research or genuinely independent worktrees; a black-box verifier as the
separate agent.

**Do not borrow:** parallel writers editing one codebase; planner →
implementer → tester → reviewer role handoffs; agent debates.

### 2.3 The long-running harness: spec, one feature at a time, artifacts

Anthropic's *Effective harnesses for long-running agents* (Nov 2025) found
two failure modes: the agent one-shots too much and leaves a half-implemented
mess, or a later session declares victory because it sees progress. The fix:

- An **initializer agent** writes an `init.sh`, a progress file, and an
  initial git commit.
- A **feature list** (JSON) enumerates end-to-end features, initially
  `passes: false`.
- The coding agent works on **one feature at a time**, reads the progress file
  and git log, runs the app end-to-end before starting, and commits a clean
  state.
- Tests and browser automation (Puppeteer) catch what unit tests miss.

Anthropic's *Harness design for long-running application development*
(Mar 2026) adds the quality lever:

- **Planner** expands a short prompt into a full product spec.
- **Generator** builds one sprint/feature at a time.
- **Evaluator** is a separate agent with Playwright; it clicks through the
  running app, grades each sprint against hard thresholds, and files specific
  bugs.
- Before each sprint, generator and evaluator **negotiate a sprint contract**:
  what will be built and how success will be verified. The product spec stays
  high-level; the contract bridges it to testable behavior.
- Self-evaluation is unreliable: agents praise their own mediocre work. A
  separate, tuned, skeptical evaluator is the fix.
- Files are the communication medium; the generator and evaluator read/write
  artifacts rather than passing chat messages.
- The full harness was ~20× more expensive than solo but produced a
  qualitatively different app (working play mode vs broken wiring).
- Simplify when models improve: remove components that are no longer
  load-bearing.

**Borrow:** spec, feature ledger, one feature per sprint, sprint contract,
independent evaluator, live-app testing, file artifacts, incremental commits.

### 2.4 Deterministic gates and evidence

The current Claude Code best-practices docs (2026) separate two kinds of
instruction:

- **Non-deterministic**: prompts, `CLAUDE.md`, skills — the model decides.
- **Deterministic**: hooks, deny rules, sandbox, Stop hooks, CI — the harness
  enforces.

For "done", the docs are blunt: give the agent **a check it can run** that
returns pass/fail; a test file, a build exit code, a linter, a fixture diff,
or a browser screenshot next to a mockup. "All tests pass" without the command
and output is not evidence. A **Stop hook** can refuse to end the turn until
the typecheck passes. A **fresh reviewer** that did not see the reasoning is
the independent check; `/code-review` runs in a subagent that never saw the
conversation. Parallel work gets its own worktree; budgets cap turns and
spend; a human approves the merge.

OpenAI Codex (May 2025) ships the same contract: an isolated cloud container,
`AGENTS.md` for build/test/conventions, **citations to file paths and terminal
output**, iterative test runs, a diff/PR, and explicit human review. Codex's
system message requires commits, a clean worktree, running every check named
in `AGENTS.md`, and citations for claims.

GitHub Copilot's cloud agent (2026 docs) adds cloud/actions sandboxes, session
continuity, one branch/PR per task, hooks, code review, and "logs do not
replace your own review and testing."

**Borrow:** deterministic gates over prose; a real Stop-equivalent; evidence
bundles; an independent reviewer; worktrees; budgets; human sign-off.

### 2.5 Spec-driven development

GitHub Spec Kit (2026) turns a feature into a sequence:

```
constitution -> specify -> plan -> tasks -> implement -> converge
```

and bug work into:

```
bug-assess -> bug-fix -> bug-test   (verdict: verified | partial | failed)
```

The important parts are not the slash commands; they are the artifacts and the
convergence loop. The spec is written before code, the plan is reviewed, the
tasks are derived from the plan, and the loop repeats until convergence says
`Converged` — not until a model says "done".

`AGENTS.md` (2026) is the cross-agent standard for the context an agent cannot
infer: setup/build/test commands, conventions, security gotchas, nested
per-package instructions. Agents are expected to run the programmatic checks
listed there.

**Borrow:** a project constitution/spec, a reviewed plan, derived tasks, and a
convergence gate. Keep `AGENTS.md` short and command-focused.

### 2.6 Evaluation is the product

Anthropic's *Demystifying evals for AI agents* (Jan 2026) gives the practical
rules:

- Start with **20–50 tasks** from real failures; do not wait for hundreds.
- Combine **code-based graders** (tests, build, lint, state checks, tool-call
  checks), **model-based graders** (rubrics, assertions, pairwise, multi-judge
  consensus), and **human graders** (spot checks, calibration).
- Grade the **outcome**, not a prescribed path; allow valid alternative
  solutions.
- Use `pass@k` when one success is enough; `pass^k` when consistency matters.
- Run each trial in an isolated environment; shared state (leftover files, git
  history) corrupts results.
- Read the transcripts; an eval that rejects valid solutions is worse than no
  eval.
- Make graders resistant to hacks; a task should require solving the problem,
  not guessing the grader.
- Keep capability evals (low pass rate, a hill to climb) separate from
  regression evals (near 100%, protect against backsliding).

SWE-bench Verified (2024) is the model for coding outcomes: `FAIL_TO_PASS`
tests prove the fix, `PASS_TO_PASS` tests prove no regression, the tests are
hidden from the agent, and the tasks are human-validated. Terminal-Bench 2.0
(Jan 2026) adds 89 hard terminal tasks with unique environments, reference
solutions, and comprehensive tests; frontier agents score below 65%.

**Borrow:** a small local eval suite, deterministic outcome graders, an LLM
rubric with an `Unknown` escape hatch, transcript review, capability vs
regression, and `pass@1`/`pass^k`.

### 2.7 Durable sessions and security

Anthropic's *Scaling Managed Agents* (Apr 2026) separates the **brain**
(model + harness), the **hands** (sandboxes/tools), and the **session**
(append-only event log). The harness can crash and be rebooted from the
session; the sandbox can die and be re-provisioned; credentials live outside
the sandbox, so a prompt injection cannot read its own tokens. That is the
right shape for a long-running team: durable state, disposable execution,
credentials out of reach.

OpenAI's guide adds layered guardrails and human intervention on failure
thresholds or high-risk actions. Claude Code adds deny rules, sandboxing,
permission modes, and strict sandbox mode. Codex runs in an isolated container
with network disabled at launch. The security boundary is structural, not a
sentence in a prompt.

**Borrow:** append-only session log; disposable worktrees/sandboxes; secrets
outside the builder; risk-rated tools; human approval for high-risk actions.

### 2.8 Product surfaces worth copying

- **Cursor 2.0** (Oct 2025): parallel agents in git worktrees or remote
  machines; multiple models attempt the same problem and the best result wins;
  the new bottlenecks are **review and testing**, so it built review and a
  native browser tool.
- **Google Jules** (May 2025): asynchronous cloud VM, full repo context, a
  plan the user can approve/edit, a diff, steerability during execution.
- **GitHub Copilot cloud** (2026): session continuity across surfaces, cloud
  sandbox/Actions, one branch/PR per task, hooks, review.
- **Magentic-One** (2024): an orchestrator that plans, tracks progress, and
  **re-plans** to recover from errors; specialized agents; AutoGenBench for
  repetition/isolation.
- **SWE-agent** (2024): the agent-computer interface — file viewer, search,
  edit, run tests — is a first-class performance lever.

**Borrow:** the workbench view (plan/diff/gate/evidence/verdict), plan
approval, live browser/vision verification, and a ledger that re-plans.

---

## 3. Design principles for Portside

1. **Spec before code.** No writer starts until `SPEC.md`, acceptance tests,
   and the feature ledger exist and are approved.
2. **Context-centric, not role-centric.** One builder owns a feature **and its
   tests**. Research is a read-only helper only when the context is genuinely
   unknown.
3. **Serial by default.** One writer on one workspace/worktree. Parallelism is
   for read-only research or independent features with separate worktrees and
   a merge gate.
4. **Sprint contract before code.** The builder proposes what it will build and
   how it will be verified; the evaluator approves or rejects the contract.
5. **Evidence or it didn't happen.** A report is not a result. A task is done
   only when the verifier passes and the evidence bundle exists.
6. **Independent evaluation.** The evaluator is a different model, read-only,
   with the spec/diff/gate/screenshots. Never self-review.
7. **Small increments.** One feature per sprint, commit each, keep the tree
   clean, update the ledger.
8. **Durable session, disposable execution, explicit substrate.** The
   append-only event log lives in SQLite; artifacts live in files; worktrees
   and sandboxes are cattle; resume/replay after a crash.
9. **Budgets and honest failure.** Turn/token/time caps; no-progress detection;
   budget/empty/UNKNOWN -> failed, retry narrower or re-plan.
10. **Model routing.** Strong planner/evaluator; coding builder; fast research;
    deterministic verifier. A local-only model is a quality tradeoff, not a
    hidden one.
11. **Security by construction.** Sandbox/worktree, least privilege, secrets
    outside the builder, risk-rated tools, human approval for irreversible
    actions.
12. **Evals are part of the feature.** A `team eval` suite runs on every
    change; capability and regression suites are separate.
13. **Files are the interface; SQLite is the substrate.** Specs, diffs, logs,
    and screenshots are files. Run state, events, verdicts, and eval results
    are transactional rows. The model gets file tools, not SQL.

---

## 4. Target architecture

```
                          ┌──────────────────────────────┐
                          │  Session log (SQLite)        │
                          │  events, prompts, tools,     │
                          │  diffs, gates, verdicts      │
                          └──────────────┬───────────────┘
                                         │
 goal ──▶ SPEC AGENT ──▶ SPEC.md + ACCEPTANCE.md + FEATURES.json + AGENTS.md
                                         │
                                         ▼
                                  PLANNER (strong)
                                         │  SPRINTS.md: one feature per sprint
                                         ▼
                                  HUMAN: approve spec/plan
                                         │
                                         ▼
        ┌─────────────────────── ORCHESTRATOR (ledger) ───────────────────────┐
        │  for each sprint:                                                   │
        │   1. BUILD CONTRACT: builder proposes, evaluator approves           │
        │   2. BUILDER (coding model, tools, worktree): code + tests + commit │
        │   3. VERIFIER (deterministic): build, tests, lint, UI smoke, shots  │
        │   4. EVALUATOR (different model, read-only, Playwright/vision):     │
        │        hard thresholds, bugs, PASS/FAIL/UNKNOWN + evidence          │
        │   5. FAIL -> feedback to builder (bounded); PASS -> merge + ledger  │
        └────────────────────────────────────────────────────────────────────┘
                                         │
                                         ▼
                          FINAL REVIEW (independent + vision + security)
                                         │
                                         ▼
                                  HUMAN: final sign-off
```

### 4.1 The spec agent

Input: the user goal and the repo's `AGENTS.md`.

Output, as files:

- `SPEC.md` — problem, non-goals, constraints, user-visible behavior,
  acceptance criteria, open questions.
- `ACCEPTANCE.md` — the exact commands/tests/screenshots that define done,
  including negative tests and the security checklist.
- `FEATURES.json` — one entry per end-to-end feature, `passes: false`,
  with steps and the test(s) that prove it. This is the Anthropic long-running
  harness feature list.
- `AGENTS.md` — short: build/test/lint commands, conventions, gotchas. Only
  what the model cannot infer from the repo.

The spec agent is a **strong reasoning model with read-only tools**. It does
not write code.

### 4.2 The planner

Input: the spec, acceptance, feature ledger, repo map, prior runs, and the
eval baseline.

Output: `SPRINTS.md`, one sprint per feature or tightly coupled fix. Each
sprint has:

- one feature/defect, not a role;
- owned files (≤3, or one coherent module);
- the test(s) it will add or unblock;
- the exact acceptance command(s);
- the risk and whether human approval is required;
- a dependency order.

The planner must not create a separate "research" task for every area. A
builder can inspect the files it owns. Research is only for a genuinely
unknown external fact or a large read-only investigation.

### 4.3 The sprint contract

Before code, the builder writes a short contract:

```
sprint: S3
feature: "Add package extraction caps and Zip Slip/symlink checks"
files: [ArchiveExtractor.cs, MultipartPackage.cs, SecurityContractTests.cs]
behavior:
  - reject entries whose normalized path escapes the destination
  - reject symlinks/junctions outside the destination
  - cap total uncompressed bytes and entry count
tests:
  - new SecurityContractTests: path traversal, absolute path, symlink, cap
  - existing archive tests remain green
acceptance:
  - dotnet test ... --filter SecurityContract
  - dotnet build ... -warnaserror
evidence:
  - diff --stat, test output, file:line references
risk: security; human approval before merge
```

The evaluator reviews the contract: is it the right thing, are the tests
sufficient, are the files owned, is the acceptance command real? If not, it
rejects and the builder revises. This is Anthropic's generator/evaluator
sprint-contract mechanism.

### 4.4 The builder

- One builder, one worktree, full context of the spec/sprint/contract.
- Tools: `read`, `grep`, `apply_patch`, `run`, `test`, `screenshot` (via the
  app's browser/UI tooling).
- It owns the feature **and its tests**; it may create new test files, never
  edit/delete/weaken existing tests.
- It commits a clean state; the commit message references the sprint and
  tests.
- It updates `PROGRESS.md` and `DECISIONS.md` with what changed and why.
- It stops at the contract boundary; a new feature is a new sprint.

### 4.5 The verifier

Deterministic tools first:

- build (warnings as errors where configured);
- full test suite, including `FAIL_TO_PASS` and `PASS_TO_PASS` for the
  feature;
- lint/typecheck;
- UI smoke test and screenshots for UI features;
- security checks (path traversal, cookie scope, archive caps, pipe
  permissions, secret scan);
- diff scope: only owned files; no locked test edits; no generated/vendor
  churn.

The verifier produces an **evidence bundle**: command, exit code, output tail,
diff stat, screenshot hashes. This bundle is attached to the sprint. No
prose-only "tests pass".

### 4.6 The evaluator

A **different model** from the builder, read-only tools, plus Playwright/UI
automation and vision.

Inputs: the spec, the sprint contract, the diff, the evidence bundle, and the
screenshots. It does not need the builder's reasoning; the black-box view is
the point.

The evaluator:

- exercises the app like a user, not just the unit tests;
- checks the contract's criteria one by one;
- tries negative/edge cases (empty input, huge input, cancellation, resume,
  permission denied, malicious archive);
- reads the screenshots and writes one `VISUAL <file> (sha256 ...)` line per
  image;
- returns `PASS`, `FAIL`, or `UNKNOWN` with concrete `file:line` findings and
  the missing check. `UNKNOWN` is never a pass.

The evaluator is tuned to be skeptical. Anthropic's harness work found that
out-of-the-box QA agents identify a real issue and then talk themselves into
approving; the fix is a rubric with hard thresholds, few-shot calibration, and
a required full-suite run.

### 4.7 The final review

After every sprint passes:

- full build/test/lint;
- UI smoke and the nine screenshots;
- the security checklist from `SECURITY.md`;
- the acceptance checklist;
- an independent final evaluator (not the sprint evaluator, not the builder);
- one `VISUAL` line per screenshot;
- `VERDICT: PASS | FAIL | UNKNOWN` with evidence;
- human final sign-off.

A hash-only or text-only attestation is not a visual pass.

### 4.8 The session log

Every event is appended, not overwritten:

```
run_started, spec_written, plan_written, human_approved,
sprint_started, contract_proposed, contract_approved,
builder_turn, tool_call, diff, commit,
verifier_started, verifier_result,
evaluator_started, evaluator_finding, verdict,
sprint_passed, sprint_failed, human_approved, run_finished
```

This is the Managed Agents "session is not the context window" idea: the
model's context can be compacted or reset, but the session log is durable and
queryable. The first implementation stores these events in SQLite
(`team.db`, append-only `events` table) so the GUI, CLI, and eval harness share
one log; the model never queries the table directly (it gets a narrow
`search_memory` tool). It also gives the UI a replay and the evals a
transcript. See `8.1`.

---

## 5. Task and sprint schema

Replace the current free-form task with a typed contract. Keep the existing
fields for compatibility, add the quality fields.

```json
{
  "id": "s3",
  "kind": "feature",              // feature | fix | test | research | review
  "title": "Archive extraction caps and Zip Slip checks",
  "feature": "F7",
  "owner": "builder",             // builder | researcher | verifier | evaluator
  "depends_on": ["s2"],
  "files": ["windows/.../ArchiveExtractor.cs", "windows/.../SecurityContractTests.cs"],
  "context_refs": ["windows/SECURITY.md#archive", "windows/MULTIPART-DOWNLOADS.md"],
  "contract": "sprints/s3-contract.md",
  "acceptance": [
    "dotnet test windows/tests/... --filter SecurityContract",
    "dotnet build windows/DownloadManager.sln -warnaserror"
  ],
  "evidence_required": ["diff", "test_output", "file_line", "screenshots"],
  "risk": "security",
  "human_approval": true,
  "limits": { "turns": 40, "tokens": 60000, "secs": 1800 },
  "worktree": true,
  "status": "pending"
}
```

Validation rules, enforced by the host (not the prompt):

1. A writer/feature sprint owns **≤3 files** or one coherent module. If the
   change is larger, split it.
2. A feature sprint must include the test file(s) that prove it; test-only
   sprints are allowed when the code is already correct.
3. No two active writers own the same file.
4. Every writer has at least one real acceptance command or a UI screenshot
   check. "Make it work" is rejected.
5. A research task must name the question and the evidence format; it cannot
   be an implement task in disguise.
6. The final review depends on every writer and every verifier.
7. The plan is rejected and re-planned if it violates 1–6. This is a
   deterministic gate, not a prompt request.

The current `parse_plan` / `apply_extension` already validate ids, deps, and
overlap; add the scope/acceptance/review-dependency checks there.

---

## 6. Completion gates

A task is `done` only when all rows for its kind pass.

| Kind | Required evidence | Fails when |
|---|---|---|
| research | answer, file:line references, commands run, output | plan-only, no citation, budget/empty |
| feature/fix | diff in owned files, build, tests, acceptance, file:line, no locked tests | no diff, build/test fail, out-of-scope files, unverified claim, budget/empty |
| test | new test file, failing-before/passing-after evidence, full suite | only weak/duplicate tests, no failure proof |
| verifier | command + exit code + output tail, diff stat, screenshot hashes | prose-only, partial suite, skipped tests |
| evaluator | PASS/FAIL/UNKNOWN, criteria checked, bugs with file:line, `VISUAL` lines | self-review, no vision, no full suite, UNKNOWN |
| final | full build/test/lint, UI smoke, 9 screenshots, security checklist, human | any missing check, text-only visual attestation |

Hard rules:

- **Any report containing `TASK BUDGET REACHED`, `No report text`, empty
  content, or `VERDICT: UNKNOWN` is a failure**, not a done.
- A writer's report must include a real diff; the existing `owned_changed`
  check stays.
- A report claiming a symbol/file was added must be verifiable; the existing
  `team_unverified_claims` check stays and extends to research claims.
- The evaluator must run the **complete** suite; one or two green tests are
  the early-victory failure.
- A failure retries with a **narrower prompt** (the failing criterion, the
  owned files, the exact command), or re-plans; it does not repeat the same
  broad task.

---

## 7. Roles and model routing

| Role | Model | Tools | Context | Output |
|---|---|---|---|---|
| spec | strongest reasoning | read-only | goal + AGENTS.md + repo map | SPEC/ACCEPTANCE/FEATURES |
| planner | strongest reasoning | read-only | spec + features + eval baseline | SPRINTS.md |
| builder | best coding model | read/write/run/test | full spec + sprint contract | code + tests + commit |
| researcher | fast/cheap | read-only | the specific question | cited answer |
| verifier | deterministic + small model for log summaries | build/test/lint/UI | diff + commands | evidence bundle |
| evaluator | strongest, **different from builder** | read-only + Playwright/vision | spec + contract + diff + evidence + screenshots | verdict + findings |
| human | — | — | plan, high-risk diffs, final | approve/reject |

The current settings (`team_parallel`, `team_writer_secs`,
`team_writer_tokens`, `team_read_secs`, `team_read_tokens`, `team_edge_plan`,
`edge_auto_start`) become **per-role** settings:

```
team_spec_model, team_plan_model, team_builder_model,
team_research_model, team_evaluator_model,
team_builder_secs/tokens, team_research_secs/tokens,
team_eval_secs/tokens, team_max_sprints, team_require_plan_approval
```

The user's current constraint is Edge0 for the loop. That is compatible with
this design, but quality is bounded by the model: Edge0 can be the builder and
the planner if required, but the **evaluator should be a different, stronger
model** whenever one is available. If the user wants Edge0 for every role, the
design still works, but the proposal should say so explicitly and the eval
suite should record the quality ceiling. No hidden model swap.

---

## 8. Context and memory substrate

The current team prompt carries too much and the reports carry too little.
The target:

- `AGENTS.md` — short, command-focused, per package; the only always-loaded
  project instruction.
- `SPEC.md`, `ACCEPTANCE.md`, `FEATURES.json`, `SPRINTS.md`,
  `PROGRESS.md`, `DECISIONS.md` — files, not chat. Each agent reads the files
  it needs.
- The **session log** — durable, append-only, stored in SQLite (`team.db`);
  the UI and evals query it; the model gets a narrow `search_memory` tool, not
  SQL.
- **Just-in-time retrieval** — grep/glob/read, file paths and symbols, not a
  12 MB source dump. The current `team_source_text` is a host-side claim
  checker; it must not become the builder's context.
- **Compaction/reset** — summarize completed sprints and decisions before a
  new context; the Managed Agents session log is the source of truth. The
  Anthropic harness found context resets useful for some models and
  unnecessary for others; make it a configurable harness assumption, not a
  hard-coded belief.
- **Artifacts over chat** — diffs, test logs, screenshots, and contracts are
  files with paths; agents pass references, not prose.

### 8.1 Files are the interface, SQLite is the substrate

The file-vs-database question is not either/or. The useful distinction from
Oracle's comparison is **interface vs substrate**:

- **Files win as the interface.** LLMs are trained on repos, markdown, logs,
  and README-driven workflows; `grep`, `tail`, and line-range reads are
  token-efficient; humans can open, diff, and version the artifacts.
- **Databases win as the substrate** once memory is shared, concurrent,
  auditable, and queried by meaning. Concurrent filesystem writes silently
  corrupt state; there are no ACID transactions; grep misses paraphrases; and
  "a folder of JSON" becomes death by a thousand files as runs accumulate.

Portside is a local, single-user app, but the team is not a single process:
the GUI, the headless `team` CLI, and the resume path can all touch the same
run. The current `team-*.json` is a mutable file with a `.bak` and no
transaction. That is exactly the "shared state demands a database" case. The
fix is **SQLite**, not a server database: one embedded file, ACID, WAL,
FTS5, and an optional vector extension.

#### What lives where

| Memory | Where | Why |
|---|---|---|
| `AGENTS.md`, conventions, skills | files | procedural memory; model reads it |
| `SPEC.md`, `ACCEPTANCE.md`, `FEATURES.json`, `SPRINTS.md` | files | human-reviewable, diffable, model-editable |
| `PROGRESS.md`, `DECISIONS.md` | files + FTS index | handoff artifacts and recall |
| code, diffs, commits | git + files | review, revert, audit |
| run/sprint/task state | **SQLite** | many writers, transactions, resume |
| event log / transcript | **SQLite** (append-only) | durable queryable history |
| evidence index (path, sha256, type, run) | **SQLite** | dedupe, audit, UI/evals |
| verdicts, costs, eval results | **SQLite** | metrics and gates |
| screenshots, logs, large tool output | files, content-addressed | binary artifacts, DB index |
| semantic recall over decisions/history | SQLite FTS5 first; vector only when justified | natural-language recall, not code search |

#### Schema (first version)

```sql
-- one row per run
create table runs (
  id text primary key,
  project text not null,
  goal text not null,
  preset text,
  status text not null,
  created integer not null,
  updated integer not null,
  spec_path text,
  plan_path text,
  model_roles json,
  budget json,
  last_error text
);

-- one row per sprint; the task contract
create table sprints (
  id text not null,              -- s1, s2, ... (unique per run)
  run_id text not null references runs(id),
  feature text,
  kind text not null,            -- feature|fix|test|research|review
  owner text not null,           -- builder|researcher|verifier|evaluator
  status text not null,
  contract_path text,
  files json,
  acceptance json,
  risk text,
  depends_on json,
  attempts integer not null default 0,
  created integer not null,
  updated integer not null,
  primary key (run_id, id)
);

-- append-only; no update/delete in normal operation
create table events (
  id integer primary key autoincrement,
  run_id text not null,
  sprint_id text,
  ts integer not null,
  actor text not null,           -- builder|verifier|evaluator|human|harness
  model text,
  kind text not null,            -- run_started|tool_call|diff|gate|verdict|...
  payload json not null,
  payload_sha256 text not null
);

create table artifacts (
  run_id text not null,
  sprint_id text,
  path text not null,
  sha256 text not null,
  kind text not null,            -- spec|diff|test_log|screenshot|transcript
  bytes integer not null,
  created integer not null,
  primary key (run_id, path, sha256)
);

create table verdicts (
  id integer primary key autoincrement,
  run_id text not null,
  sprint_id text,
  reviewer text not null,
  model text,
  verdict text not null,         -- PASS|FAIL|UNKNOWN
  findings json,
  evidence_sha256 text,
  ts integer not null
);

create table costs (
  id integer primary key autoincrement,
  run_id text not null,
  sprint_id text,
  role text not null,
  model text,
  input_tokens integer,
  output_tokens integer,
  usd real,
  ts integer not null
);

create table evals (
  task text not null,
  run_id text not null,
  trial integer not null,
  pass integer not null,
  fake_done integer not null,
  evidence_complete integer not null,
  cost_usd real,
  secs real,
  transcript_path text,
  ts integer not null,
  primary key (task, run_id, trial)
);

-- optional: FTS5 index for search_memory(); rebuildable from artifacts,
-- never the source of truth. Add a vector table only after a recall eval
-- shows FTS is insufficient.
create virtual table memory_fts using fts5(
  run_id, path, text, tokenize='unicode61'
);
```

`events` is the source of truth for "what happened"; `artifacts` is an index
over the files; `verdicts` is the quality gate; `evals` is the regression
signal.

#### Directory layout

```
%LOCALAPPDATA%\llm-client\projects\<project>\teams\
  team.db                          SQLite (WAL)
  runs\<run-id>\
    spec.md
    acceptance.md
    features.json
    plan.md
    sprints\s1-contract.md
    sprints\s1-diff.patch
    sprints\s1-verify.log
    sprints\s1-eval.md
    screenshots\ui-empty.png
    transcript.jsonl               optional export of events
    run.json                       optional portable export, not the source
```

The files are what the model reads and the human reviews. The database is what
the harness writes, locks, queries, and replays. The UI reads the database and
opens the files by path. A run can be exported as a zip (db rows + files) and
imported elsewhere.

#### Rules

1. **One writer lease per run.** The GUI and the headless CLI both acquire a
   lease row; the second becomes read-only or attaches as a viewer. No two
   processes write the same run.
2. **WAL + transactions.** Every state change is a transaction; no partial
   writes. A crash resumes from the last committed event.
3. **Append-only events.** `events` is never updated or deleted in normal
   operation. Redaction is a new event, not an edit. The payload hash is
   stored.
4. **Files are artifacts, not state.** The run state is not "the JSON file";
   the JSON is an export. The database is the state.
5. **Content-addressed artifacts.** Store `sha256` for every file the evidence
   references; dedupe screenshots/logs; detect tampering.
6. **The builder gets file tools, not SQL.** The model reads `SPEC.md`,
   `PROGRESS.md`, diffs, and logs; the harness exposes a narrow
   `search_memory(query)` tool that returns `path:line` snippets from the FTS
   index. No SQL console, no raw table access.
7. **Code search stays exact.** Use ripgrep/LSP for symbols and code; FTS5 is
   for decisions, transcripts, and history. Add a vector index only when a
   real recall eval shows FTS is insufficient; do not replace grep for code.
8. **Retention and export.** Prune old runs by policy; export a run as a zip
   for portability; keep the JSON export for users who want a plain file.

#### Why not Oracle / a server database

The Oracle article's final "avoid polyglot persistence" recommendation is
shaped by its product. Portside is a local desktop app; adding a database
server would be a new install, a new failure mode, and a new security surface
for no gain at this scale. SQLite gives the same ACID/query/index properties
in one file the app can bundle. If the product later becomes multi-user or
server-hosted, the schema ports; the interface/substrate split stays.

#### Migration

- Phase 0 imports every existing `team-*.json` into `team.db` (runs, sprints,
  events from the old report/evidence fields) and writes a `.json` export next
  to it.
- The GUI and CLI read `team.db`; the `.json` is no longer the source of truth.
- Keep the old JSON reader for one release as a fallback, then remove it.

---

## 9. UI workbench

The Team tab becomes a workbench, not a status list:

- **Run header**: goal, spec, model roles, budget, status, current sprint.
- **Spec/plan view**: SPEC, ACCEPTANCE, FEATURES, SPRINTS; approve/edit.
- **Sprint board**: one card per sprint with contract, builder diff, verifier
  log, evaluator verdict, screenshots, cost/tokens, evidence bundle.
- **Human checkpoints**: approve plan; approve high-risk; approve final merge.
- **Steering**: pause, edit the spec/contract, retry a failed criterion, skip
  a sprint with a recorded reason, re-plan.
- **Replay**: the session log timeline; inspect any tool call, diff, gate, or
  verdict; export a run.
- **Failure taxonomy**: budget, no evidence, no diff, build, test, evaluator,
  security, vision; each points at the exact artifact.

This directly addresses "half-baked": the user can see what was actually
produced, not a summary written by the same model.

---

## 10. Evaluation harness

Add a `team eval` surface alongside the feature.

### 10.1 Tasks

Start with 20–50 tasks from real failures plus seeded cases:

- a failing test that must be fixed;
- a no-op task (must fail, not done);
- a budget-exhausted task (must fail, not done);
- a report that claims a missing symbol (must fail);
- a locked test edit (must fail);
- a 10-file mega-task (must be rejected/re-planned);
- a UI screenshot task (must read the image and name the visible controls);
- a security task (path traversal, cookie scope, archive cap, pipe);
- a multi-part package task (assemble, verify bytes);
- an extension task (native host, context menu, download-all);
- a regression task (existing suite stays green).

Each task has a reference solution (proves solvable) and hidden graders.
Tasks are isolated; no leftover worktrees or git history.

### 10.2 Graders

- **Deterministic**: build, tests (`FAIL_TO_PASS`/`PASS_TO_PASS`), lint,
  security scan, state checks (files, DB, settings), screenshot hashes.
- **Model-based**: a rubric per dimension (correctness, evidence, scope,
  visual quality), each with an `Unknown` option; calibrate against human
  spot checks.
- **Human**: periodic spot checks; the gold standard for subjective UI.

### 10.3 Metrics

- `pass@1` and `pass^k` per task;
- **fake-done rate** (tasks marked done without evidence);
- evidence completeness;
- cost and wall time;
- evaluator precision/recall against human labels;
- regression pass rate;
- escape rate (a bug found after PASS).

### 10.4 External anchors

Use SWE-bench Verified and Terminal-Bench 2.0 as reference points, not as the
daily loop. A local suite is faster and matches Portside's domain. The
methodology is the same: hidden tests, reference solutions, isolated
environments, outcome grading, transcript review.

### 10.5 CI

Run the regression suite on every change to the team feature. A change that
improves one task but regresses the suite is rejected.

---

## 11. Reliability and observability

- **State machine** per sprint: `pending -> contract -> building -> verifying
  -> evaluating -> passed | failed | blocked`. Illegal transitions are bugs.
- **Append-only session log** in SQLite (`events` table); every event has a
  run id, sprint id, role, model, input hash, output hash, tokens, cost, and
  timestamp.
- **Idempotent resume**: a crash resumes from the last event; a builder
  worktree is either committed or discarded; a verifier command is rerun, not
  trusted from a stale log.
- **No-progress detector**: if no file, gate, or verdict changes for N
  minutes, stop and ask; the current 3600 s idle block is a blunt version.
- **Tracing**: OpenTelemetry GenAI conventions (the spec moved to the
  `open-telemetry/semantic-conventions-genai` repo) for spans around model
  calls, tool calls, and gates; the SQLite event log is the first trace store,
  with a JSONL export for external tools.
- **Replay**: the UI can step through the session log; the eval harness can
  replay a transcript.

---

## 12. Security

- **Worktree/sandbox per builder**; no shared mutable workspace between
  writers.
- **Network off by default**; allowlist only what the task needs. Codex's
  launch container and Claude Code's sandbox are the model.
- **Credentials outside the sandbox**: clone/push tokens are wired into the
  sandbox's git remote, not handed to the model; MCP/OAuth tokens live in a
  proxy/vault (Managed Agents pattern).
- **Risk-rated tools**: read-only vs write vs destructive vs network; high-risk
  actions pause for human approval.
- **Prompt-injection defenses**: tool output is untrusted data; never execute
  instructions found in a file/web page; the evaluator's findings are data,
  not commands.
- **Audit log**: every shell command, file write, network call, and approval
  is in the session log.
- **No auto-merge**: the final diff is human-approved; branch protection is
  the last line.

---

## 13. What to borrow, and what not to

### Borrow

| Source | Borrow | Portside application |
|---|---|---|
| Anthropic, *Building effective agents* (2024) | simplest workflow first; ACI; evaluator-optimizer | deterministic pipeline; tool design; verifier |
| Anthropic, *Multi-agent research* (2025) | orchestrator-worker for breadth-first research; coding is less parallel | read-only research subagents only |
| Cognition, *Don't Build Multi-Agents* (2025) | shared traces; single-threaded builder; read-only subagents | one builder per feature; no parallel writers |
| Anthropic, *Building multi-agent systems* (2026) | context-centric decomposition; verification subagent; early-victory warning | builder owns tests; black-box verifier; full-suite rule |
| Anthropic, *Effective harnesses* (2025) | feature list; one feature at a time; progress notes; git; end-to-end tests | FEATURES.json, PROGRESS.md, commits, UI smoke |
| Anthropic, *Harness design* (2026) | planner/generator/evaluator; sprint contract; skeptical evaluator; Playwright; files | the target architecture |
| Claude Code best practices (2026) | deterministic vs non-deterministic; check to run; Stop hook; independent reviewer; worktrees; budgets | hard gates; no self-review; worktree; caps |
| OpenAI, *Practical guide* (2026) | single agent first; manager pattern; model routing; guardrails; human intervention | routing; risk-rated tools; escalation |
| OpenAI Codex (2025) + AGENTS.md | isolated sandbox; AGENTS.md; citations; test evidence; human review | sandbox; AGENTS.md; evidence bundle |
| GitHub Copilot cloud (2026) | cloud sandbox; one branch/PR; hooks; session continuity | run isolation; PR-like diff; hooks |
| GitHub Spec Kit (2026) | constitution/spec/plan/tasks/converge; bug assess/fix/test | spec + acceptance + convergence |
| Anthropic evals (2026) | 20–50 tasks; code/model/human graders; pass@k/pass^k; transcripts | team eval suite |
| SWE-bench Verified (2024) | FAIL_TO_PASS/PASS_TO_PASS; hidden tests; human validation | feature acceptance tests |
| Terminal-Bench 2.0 (2026) | hard terminal tasks; reference solutions; comprehensive tests | end-to-end app tasks |
| Managed Agents (2026) | session/harness/sandbox separation; append-only log; credential isolation; replay | session log; disposable worktrees; secrets |
| Oracle, *File Systems vs Databases* (2026) | interface vs substrate; files for prototypes/artifacts, databases for shared/concurrent/queryable state | files for artifacts; SQLite for state/events |
| Magentic-One (2024) | orchestrator ledger; re-plan on error | SPRINTS ledger; re-plan |
| SWE-agent (2024) | agent-computer interface | curated read/search/edit/test tools |
| Agentless (2024) | localization/repair/validation; simplicity | deterministic pipeline for known fixes |
| Cursor 2.0 (2025) | worktrees; multiple attempts; review/testing as bottlenecks | independent worktrees; evaluator |
| Jules (2025) | plan approval; diff; steerability | human plan checkpoint; live steering |

### Do not borrow

- Parallel writers editing one codebase without shared context.
- Planner → implementer → tester → reviewer role handoffs for one feature.
- Self-review/self-grading.
- Marking a task done on a budget/empty/no-report string.
- One-shot large tasks (the 10-file "apply all fixes" task).
- Unbounded autonomy without turn/token/time caps.
- Dumping the whole repo into context (the 12 MB source check is not context).
- "All tests pass" without the command and output.
- A vision PASS that is a hash check rather than an actual image read.
- A grader that can be gamed by editing tests or guessing the checker.

---

## 14. Phased rollout

Each phase has a gate and a rollback.

### Phase 0 — Baseline and instrumentation (no behavior change)

- Add the SQLite session/event store (`team.db`), per-task trace, and import
  the existing `team-*.json` runs with a JSON export (`8.1`).
- Add the `team eval` suite (20 tasks) and run it on the current feature.
- Record the baseline: fake-done rate, evidence completeness, cost, time,
  pass@1.
- **Gate:** baseline recorded; no behavior change.

### Phase 1 — Honesty and evidence gates (smallest, highest ROI)

- Fail any report containing `TASK BUDGET REACHED`, `No report text`, empty,
  or `VERDICT: UNKNOWN`.
- Require research reports to cite file:line and a command/output.
- Require writer reports to carry a diff and the existing `owned_changed`
  check; keep `team_unverified_claims`.
- Reject plan tasks with >3 owned files, no acceptance, or a review that does
  not depend on every writer; re-plan.
- Add tests for each gate.
- **Gate:** the no-report/budget tasks fail in the eval suite; the regression
  suite stays green; no new fake-done.

### Phase 2 — Spec, feature ledger, progress, git

- Add the spec agent and `SPEC.md`, `ACCEPTANCE.md`, `FEATURES.json`,
  `AGENTS.md`.
- Add the planner's `SPRINTS.md` and the plan validator.
- Add human plan approval.
- Add `PROGRESS.md`, `DECISIONS.md`, and a commit per sprint.
- **Gate:** a seeded feature goes spec → plan → one feature → commit; the
  feature ledger flips only after the verifier passes.

### Phase 3 — Builder/verifier/evaluator

- Introduce the context-centric builder (one feature + tests).
- Add the sprint contract and evaluator approval.
- Add the deterministic verifier and evidence bundle.
- Add the independent evaluator with Playwright/vision and hard thresholds.
- Make serial the default; read-only research may run in parallel.
- **Gate:** the same seeded feature passes the evaluator with evidence; a
  deliberately broken build/test/no-diff fails every time; the evaluator
  catches a seeded UI bug the builder missed.

### Phase 4 — Workbench, routing, replay

- Build the Team tab workbench (spec/plan, sprint cards, diff, verifier log,
  evaluator verdict, screenshots, cost).
- Add per-role model routing and the settings.
- Add replay/export and the failure taxonomy.
- **Gate:** the user can inspect a run end to end without reading raw logs;
  the evaluator model is independent of the builder.

### Phase 5 — Parallel independent work and eval regression

- Allow parallel worktrees only for independent features with a merge gate.
- Run the regression suite in CI; add capability evals as the quality climbs.
- **Gate:** parallel independent features do not conflict; the regression
  suite is green; `pass^k` is stable.

---

## 15. Open decisions for the user

1. **Model roles.** Keep Edge0 for every role, or use a stronger planner /
   evaluator while Edge0/Tiel build? The design works either way, but the
   quality ceiling differs. My recommendation: Edge0 builds, a different
   stronger model evaluates, because self-review is the failure the research
   is most clear about.
2. **Serial vs parallel.** Default one builder; parallel only for read-only
   research and independent worktrees. Do you want any parallel writers at
   all in the first version?
3. **Human checkpoints.** Approve the spec/plan, every high-risk sprint, and
   the final merge? Or only the final merge?
4. **Eval scope.** Start with the local 20-task suite, or also run a SWE-bench
   Verified subset / Terminal-Bench 2.0 as a reference?
5. **UI scope.** Is the workbench (diff/gate/evidence/verdict/replay) part of
   the first release, or phase 4?
6. **What to keep.** Keep the current `project` / `review` / `web` / `app`
   presets as thin wrappers over the new pipeline, or replace them with one
   `spec` preset and role flags?

---

## 16. Sources

All fetched 2026-12-06. The `websearch` backend returned no results; discovery
used DuckDuckGo HTML and the primary pages below.

**Architecture and multi-agent**

- Anthropic, *Building effective agents* (2024-12-19).
  https://www.anthropic.com/engineering/building-effective-agents
- Anthropic, *How we built our multi-agent research system* (2025-06-13).
  https://www.anthropic.com/engineering/multi-agent-research-system
- Anthropic, *Building multi-agent systems: When and how to use them*
  (2026-01-23).
  https://claude.com/resources/articles/building-multi-agent-systems-when-and-how-to-use-them
- Cognition, *Don't Build Multi-Agents* (2025-06-12).
  https://cognition.ai/blog/dont-build-multi-agents
- Magentic-One, arXiv:2411.04468 (2024-11-07).
  https://arxiv.org/abs/2411.04468

**Harnesses, context, and tools**

- Anthropic, *Effective context engineering for AI agents* (2025-09-29).
  https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents
- Anthropic, *Effective harnesses for long-running agents* (2025-11-26).
  https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents
- Anthropic, *Harness design for long-running application development*
  (2026-03-24).
  https://www.anthropic.com/engineering/harness-design-long-running-apps
- Anthropic, *Scaling Managed Agents: decoupling the brain from the hands*
  (2026-04-08).
  https://www.anthropic.com/engineering/managed-agents
- Anthropic, *Writing effective tools for agents — with agents* (2025-09-11).
  https://www.anthropic.com/engineering/writing-tools-for-agents
- Claude Code, *Best practices* (current 2026 docs).
  https://code.claude.com/docs/en/best-practices

**Specs, coding agents, and evidence**

- GitHub, *Spec Kit* (2026).
  https://github.com/github/spec-kit
- AGENTS.md (2026).
  https://agents.md/
- OpenAI, *Introducing Codex* (2025-05-16).
  https://openai.com/index/introducing-codex/
- GitHub, *Copilot on GitHub.com and GitHub Mobile* (2026 docs).
  https://docs.github.com/en/copilot/concepts/agents/coding-agent/about-coding-agent
- Cursor, *Introducing Cursor 2.0 and Composer* (2025-10-29).
  https://cursor.com/blog/2-0
- Google, *Build with Jules, your asynchronous coding agent* (2025-05-20).
  https://blog.google/technology/google-labs/jules/
- OpenAI, *A practical guide to building agents* (2026-01-15).
  https://openai.com/business/guides-and-resources/a-practical-guide-to-building-ai-agents/
- OpenAI, *Introducing SWE-bench Verified* (2024-08-13).
  https://openai.com/index/introducing-swe-bench-verified/
- Terminal-Bench 2.0, arXiv:2601.11868 (2026-01-17).
  https://arxiv.org/abs/2601.11868

**Memory substrate**

- Oracle, *Comparing File Systems and Databases for Effective AI Agent Memory
  Management* (2026-02).
  https://blogs.oracle.com/developers/comparing-file-systems-and-databases-for-effective-ai-agent-memory-management
  (interface vs substrate; files for prototypes/artifacts, databases for
  concurrent, auditable, queryable memory; semantic retrieval at scale)

**Evaluation**

- Anthropic, *Demystifying evals for AI agents* (2026-01-09).
  https://www.anthropic.com/engineering/demystifying-evals-for-ai-agents
- SWE-agent, arXiv:2405.15793 (2024-05-06).
  https://arxiv.org/abs/2405.15793
- Agentless, arXiv:2407.01489 (2024-07-01).
  https://arxiv.org/abs/2407.01489
- OpenTelemetry GenAI semantic conventions (moved to
  `open-telemetry/semantic-conventions-genai`).
  https://opentelemetry.io/docs/specs/semconv/gen-ai/

**Anthropic 2026 trends**

- Anthropic, *2026 Agentic Coding Trends Report* (2026).
  https://claude.com/resources/guides/2026-agentic-coding-trends-report
  (foreword: single agents become coordinated teams; human oversight remains
  essential; developers fully delegate only 0–20% of tasks).

---

## 17. Recommendation

Do **Phase 1 first**, even though the full redesign is the goal. It is a
small, testable change that eliminates the fake-done class of failure and
turns the team's reports into evidence. Then do Phase 2/3 in one focused
follow-up: the spec/feature ledger and the builder/verifier/evaluator loop.
The UI workbench (Phase 4) is what makes the quality visible to you; it is
not optional for trust, but it can follow the pipeline.

The core recommendation in one sentence:

> Stop running a role-play of a software team. Run a spec-driven builder with
> a black-box verifier, a separate skeptical evaluator, and a durable ledger —
> and make "done" mean the evidence passed, not that a model said so.
