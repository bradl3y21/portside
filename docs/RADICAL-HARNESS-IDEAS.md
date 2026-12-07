# Radical harness ideas — parked

Status: **parked / not adopted**  
Date: 2026-12-02  
Scope: the Portside harness only. This file records directions that would change
what the harness *is*, not incremental tool additions.

2026-12-06: the product-facing follow-ups (agent black box, local CI, model
fight club, Mission Control) are in `docs/PORTSIDE-IDEAS.md`. The flight
recorder and adversarial verification ideas here are the seeds for those.

Current base: mission contract, automatic gate, worktree `general` child,
mission auto-continue, regex/glob/repo_map, MCP, approvals controlled in
Settings, and native finish notification. The ideas below assume that base.

## Why these are radical

They change one of the harness's core assumptions:

- the unit of work is one linear chat;
- the model reasons in free-form text and calls tools one turn at a time;
- verification happens after the fact;
- the agent works only when prompted;
- the workspace is the real filesystem;
- all reasoning uses the big model.

Each idea breaks at least one of those.

---

## 1. Forked missions

Run 2–3 independent attempts of the same mission in separate worktrees, each
with a different plan, prompt or temperature. Run the gate on each. Compare:

- gate result;
- diff size and risk;
- test coverage;
- corrections and reverts;
- time and tokens.

Pick the winner, or have a reviewer child merge the best parts.

**Why it matters:** turns the agent from one trajectory into a branch-and-bound
search. A strong local model may do better on its second or third try.

**Builds on:** mission contract, worktrees, gates, subagents.

**Risk:** VRAM and time multiply. Start with two attempts and one model slot
each.

---

## 2. Flight recorder and counterfactual replay

Record every request body, response, tool call, gate result, timing and harness
decision with causal IDs. Then:

- replay any turn from disk;
- change one variable (profile, prompt, nudge, model) and replay;
- diff two trajectories of the same mission;
- answer "would this have passed with the coder profile?"

**Why it matters:** makes the harness debuggable and comparable. Every later
change becomes measurable instead of anecdotal.

**Builds on:** transcripts, turn records, checkpoints, gate logs.

**Risk:** storage and privacy. Keep it local, capped, and redact secrets.

---

## 3. Adversarial verification

After the gate passes, spawn a red-team child whose only job is to break the
change:

- write a failing test;
- try a malicious input;
- probe a concurrency or boundary case;
- challenge the design against the original requirement.

If it succeeds, the mission is not done. If it fails to break it, record that
evidence.

**Why it matters:** changes "tests pass" into "someone tried to break it and
failed." This is the strongest trust signal for unattended work.

**Builds on:** gate, reviewer child, quality gate.

**Risk:** red-team children can be noisy or wrong. Bound their rounds and treat
their findings as evidence, not authority.

---

## 4. Self-forging tools

The agent can write a small tool or script, test it in a worktree, and register
it for the session.

Examples: a project-specific test runner, a Blender export wrapper, a log
parser, a migration checker, a screenshot workflow.

The harness reviews the tool like any other diff, runs its tests, then exposes
it as a normal tool.

**Why it matters:** turns a fixed tool list into an extensible toolchain. The
agent adapts to the project instead of asking the user to build integrations.

**Builds on:** worktrees, gate, tool registry, mission contract.

**Risk:** tool trust and sandboxing. Never auto-register an unreviewed tool;
keep it worktree-local until promoted.

---

## 5. Conversation as a git branch

Make each chat a real branch:

- every turn is a commit;
- fork a chat and try a different approach;
- cherry-pick a turn into another chat;
- merge two trajectories;
- diff what the agent believed between branches.

**Why it matters:** shifts the mental model from chat history to versioned work.
It makes exploration safe and reversible.

**Builds on:** `/revert`, `/redo`, `/turns`, turn records, worktrees.

**Risk:** UI complexity and merge conflicts in conversation history.

---

## 6. Resident shadow engineer

Portside becomes an always-on local agent that watches the workspace for:

- failing tests;
- new TODOs;
- a gate that regressed;
- a branch that drifted;
- a dependency or build warning.

It works in a worktree, opens a candidate change, and leaves a morning brief.
The user approves or rejects from a queue, not a chat.

**Why it matters:** the agent stops waiting for a prompt and starts waiting for
events. This is the radical version of unattended mode.

**Builds on:** mission auto-continue, worktrees, notifications, gates.

**Risk:** background resource use, surprise changes, and notification fatigue.
Make it opt-in and quiet by default.

---

## 7. Typed plan IR

The model emits a structured plan: steps, dependencies, tools, expected
evidence, rollback points. The harness validates it, schedules independent
steps in parallel, detects cycles, and refuses a plan with no acceptance test.

**Why it matters:** the mission becomes executable, not just prose. The model is
the planner; the harness is the scheduler.

**Builds on:** mission steps, tool schemas, subagents.

**Risk:** over-formalising coding work. Keep the IR small and allow free-form
recovery when it fails.

---

## 8. Transactional workspace overlay

Every change goes into an overlay, not the real tree. The harness runs tests
against the overlay, computes the diff, then promotes atomically or discards.

- branch per attempt;
- conflict detection;
- instant rollback;
- "try this patch without touching my files."

**Why it matters:** makes the workspace transactional, like a database.

**Builds on:** worktrees, undo, diffs, gates.

**Risk:** filesystem/runtime complexity on Windows. Worktrees are the first
version of this.

---

## 9. Small-model router plus big-model reasoner

Use the small local models for cheap judgments:

- which files to read;
- which tool to call;
- whether a diff is risky;
- whether a gate failure is environmental.

The big model only reasons about the hard parts. The harness allocates the
expensive model to the steps that need it.

**Why it matters:** a compute market for local models. It can make Edge0 feel
faster and leave more VRAM for the actual work.

**Builds on:** profiles, local models, gate evidence.

**Risk:** router errors silently degrade quality. Measure routing accuracy
before trusting it.

---

## 10. Codebase digital twin

Give the agent a live environment, not just static files:

- run the app/tests in a persistent sandbox;
- inspect runtime state, logs and DOM;
- attach a debugger or LSP;
- reproduce a failure, then bisect it automatically.

**Why it matters:** lets the agent verify behavior, not just compilation. The
browser panel is a start; the general version covers servers, CLIs, games and
native apps.

**Builds on:** browser panel, shell, gate, worktrees.

**Risk:** process and resource management. Never let a runaway child take the
machine.

---

## The unifying idea: Portside as an agent OS

Treat the harness as an operating system for missions, not a chat client:

- missions are processes;
- worktrees are address spaces;
- tools are syscalls;
- gates are integrity checks;
- subagents are threads;
- approvals are signals;
- checkpoints are snapshots;
- the flight recorder is the kernel log.

Every idea above becomes a scheduler primitive. This is the biggest conceptual
shift, and it fits the one-small-exe philosophy surprisingly well.

---

## If this is picked up later, start here

1. **Forked missions** — uses everything already built; likely the highest
   outcome gain.
2. **Flight recorder/replay** — cheap, low blast radius, and makes every later
   change measurable.
3. **Adversarial verification** — the highest trust payoff for unattended work.

Wildcard: **self-forging tools** — the most radical and the most likely to
surprise.

## Constraints to keep

- One small Rust exe and WebView2; no Electron, Node sidecar, Playwright or
  bundled Chromium.
- Keep the binary under 30 MB.
- Local-first and fail-open: a missing feature must not block normal work.
- Every write and command stays reviewable; undo stays.
- `blender-addon` is a separate product. Do not touch it.