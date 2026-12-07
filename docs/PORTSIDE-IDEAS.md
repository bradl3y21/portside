# Portside / harness ideas — 2026-12-06

Status: **captured; Mission Control v1 complete 2026-12-06.** This is the idea
pile from the "shoot the shit" session. The three headline picks are **Agent
black box**, **Local CI for agents**, and **Model fight club**. The visual team
workstream is recorded in `docs/TEAM-STAGE.md`.

Related docs:

- `docs/TEAM-ACTIVITY-VIEW.md` — the original request for a live activity view
  (2026-12-05, not started). This file folds it in as the lead visual project.
- `docs/RADICAL-HARNESS-IDEAS.md` — older, more radical harness directions
  (forked missions, flight recorder, typed plan IR, agent OS). The flight
  recorder there is the same seed as the black box here.
- `docs/TEAM-FEATURE-REDESIGN.md` — the team architecture this builds on.
- `docs/TEAM-DEFERRED-ITEMS.md` — what just landed: typed events, full write
  lease, workbench, 32-case eval baseline.

---

## 1. Agent black box

**One line:** every run is a flight recorder you can scrub, inspect and replay.

The workbench already shows the audit trail. The black box is the next layer:
record enough that a failure can be reconstructed exactly, then replay it
without the model.

### What to record

- **Causal IDs:** `run / task / attempt / round / tool_call`. Every event and
  artifact points at its parent.
- **Model requests:** model, profile, prompt hash, prompt size, sampling
  parameters, response hash, token counts, latency, finish reason.
- **Tool calls:** name, arguments hash, result hash, exit code, duration,
  truncation/cap flags.
- **Harness decisions:** which batch was selected, why a task was skipped,
  which gate ran, which retry code fired, why a run blocked.
- **Artifacts:** large prompts/responses/diffs/gate logs live as
  content-addressed files; the event stores the SHA and a short excerpt.
- **Environment:** workspace commit, dirty state, server port/model, context
  size, KV setting, drafts/MTP setting.

### What it enables

- **Scrub:** drag a timeline and reconstruct the run state at that moment.
- **Focus:** click a task, see prompt -> tool calls -> diff -> gate -> verdict.
- **Diff two attempts:** why did attempt 2 pass when attempt 1 failed?
- **Counterfactual replay:** change one variable (profile, prompt, temperature,
  model, gate) and re-run from the recorded point.
- **Regression mining:** turn a real failure into a seeded eval case.
- **Cost/latency accounting:** time to first tool, idle time, retries, token
  burn per task.

### Storage rules

- Local only. Capped per run. Redact secrets before writing.
- Large bodies by reference, not inline in SQLite.
- A "record trace" toggle for very chatty runs, default on for team runs and
  off for normal chat.
- Export a bundle without model weights or secrets.

### MVP

1. Add `agent_round` and `tool_call` events around the subagent loop.
2. Store prompt/response bodies as artifacts with SHA-256.
3. Add a workbench "trace" view per task.
4. Add replay/scrub over the event timeline.
5. Counterfactual replay last; it needs a resume-from-checkpoint path.

**Risk:** storage noise and accidental secret capture. Bound it and redact.

---

## 2. Local CI for agents

**One line:** prompt, harness and model changes get tested like code.

`llm-client team-eval` already runs 32 deterministic gate cases in seconds.
The product idea is to make that normal, not a one-off command.

### Modes

- **Fast (default):** 32 seeded cases, no model, ~2 s. Runs in `cargo test`
  and on every pre-push.
- **Real:** a small fixture repo suite against a live local model. Slower,
  opt-in, recorded in `evals`.
- **Changed-only:** if only a prompt changed, run the cases tagged with that
  prompt/gate; if only the workbench changed, run the replay/evidence cases.
- **Full:** all cases, all configured models, for a nightly baseline.

### What it reports

- `pass@1`, `pass@k`, fake-done rate, evidence-complete rate.
- Cost (tokens, wall time) and flake count.
- Delta against the last baseline: new failures, fixed failures, new cases.
- A short "why this failed" excerpt and a transcript path.

### Product shape

- `llm-client eval --suite fast|real|full --baseline <file>`.
- Git hook installer: `llm-client eval --install-hook pre-push`.
- A badge in the Team tab: "harness: 32/32, 0 fake-done".
- CI-friendly exit codes and JSON output.
- "Prompt change review": show the prompt diff next to the eval delta.

### The real differentiator

Most agent tooling has no regression suite. The pitch is not "we have evals";
it is "your agent's harness has tests, and it refuses to call a fake success a
success." That is the trust layer.

### MVP

1. Add `--baseline`, `--changed-only`, `--json`, and a nonzero exit on any
   regression.
2. Store each run's summary and per-case results.
3. Add a "compare to baseline" view.
4. Add the git hook installer.
5. Only then add real-model fixtures.

**Risk:** an eval that rejects valid solutions is worse than no eval. Keep the
capability suite separate from the regression suite.

---

## 3. Model fight club

**One line:** a local league where models and configs fight on your tasks.

This is the entertainment layer on top of the eval suite, but it produces real
routing data.

### Format

- Same hidden task suite for every contender.
- Contenders are **model + config**: Tiel, Edge0, Qwen, quant, context size, KV
  type, drafts/MTP, vision on/off.
- Deterministic gates are the referee. A reviewer model is a second judge, not
  the only judge.
- Categories: planning, patch, review, docs, security, UI, long-horizon.
- Elo per category, plus time and tokens as separate axes.
- Blind labels during judging; reveal after.

### UI

- A fight card: tale of the tape (model, quant, context, speed), rounds, gate
  results, verdict.
- Bracket view for a tournament; leaderboard for the ongoing league.
- "Upset of the week" and "fastest finish" are fun but must not replace
  correctness.
- A "why did it lose" panel links to the black-box trace.

### Use

- Nightly or weekly local run.
- Pick the router profile from the leaderboard, not vibes.
- Test a new quant before trusting it with a real project.
- Publish results if you want; keep the hidden suite hidden.

### MVP

1. Reuse the eval suite and a fixture set.
2. Store contender config + per-task result in `evals`.
3. Compute Elo per category.
4. Render a leaderboard in the Team tab or a separate "Arena" tab.
5. Tournament mode later.

**Risk:** benchmark overfitting and model-judging-model bias. Keep a held-out
set; prefer deterministic outcomes.

---

## 4. The visual team workstream — "Mission Control"

This is the "I want to see them work" request. The current Team tab says what
the run is doing in text, but the centre pane is mostly empty while agents are
actually working. The user wants detail, motion and focus.

### The problem

- The centre pane shows an emblem when idle and little when active.
- Task list and member board are narrow columns; raw tool output is a wall of
  text.
- You cannot tell which agent is doing what right now, which tool it is using,
  which file it is touching, or how much budget is actually spent.
- Steering is anonymous: one box for the whole run.
- The workbench is historical; there is no live "stage".

### Shape: replace the idle emblem with a live stage

When a run is active, the centre pane becomes **Mission Control**. The emblem
returns only when the run is idle/stopped.

**Top strip:** run status, goal, elapsed, spent/budget, current batch, queue.

**Agent cards** (one per active or recently active task):

- agent + role, task title, model/profile, state chip
  (`planning`, `reading`, `writing`, `testing`, `reviewing`, `waiting`,
  `done`, `failed`);
- current action: `shell: dotnet build`, `read: src/auth.rs 40-120`,
  `edit: src/App.tsx`, `browser: screenshot`;
- elapsed for the task and the current round;
- live tokens for the round, spent vs budget;
- files touched this round, from ownership/events;
- last output line, one line only;
- a small "focus" action and a per-agent steer box.

**Detail drawer** for the focused task:

- the full prompt and dependency reports (collapsed by default);
- every round and tool call, expandable;
- diff for the files this task touched;
- gate output, parsed to `file:line` where possible;
- evidence bundle and verdict;
- spend.

**Timeline lanes:**

- one lane per agent, time on the x-axis;
- tool calls as ticks, writes as wider blocks, gate runs as markers;
- errors in red; filter by agent/task/errors;
- click a tick to open the detail drawer at that moment.

**Repo heat map:**

- a compact file tree where files light up when read/written;
- size/color by change volume; test files get a lock badge;
- click a file to open its diff.

**Gate console:** the command, pass/fail, first failing lines, timestamp, and
which task triggered it.

**Screenshot wall:** actual thumbnails, the `VISUAL` lines, SHA, and a "stale"
badge when the source is newer than the capture.

**Cost meter:** tokens and wall time per task, with remaining budget; no fake
precision.

### Two detail levels

- **Calm:** cards + last line + gate status. Good for leaving open.
- **Trace:** tool calls, file reads/writes, raw output. Good for debugging.

Default to Calm; remember the choice per run.

### How it gets data

The missing piece is granular live events. Current events are per task, not per
round. Add:

- `agent_round` — round number, model, prompt/response token counts, elapsed.
- `tool_call` — tool, target, result, exit code, duration, truncated output.
- `file_write` — path, bytes, diff stat, test-file flag.
- `gate` — already exists.
- `verdict` — already exists.
- `cost` — already exists.

The subagent loop already sees the tool calls and round stats; instrument that
path, cap/redact payloads, and append the events. The UI can poll
`team_activity` every 1-2 s; no SSE dependency and no Node sidecar.

### Implementation order

1. **Stage v1:** live cards + run strip + trace, using task and cost events.
   Landed 2026-12-06 — see `docs/TEAM-STAGE.md`.
2. **Trace v1:** `agent_round`, `tool_call` and `file_write` events, task
   drawer, round request/response artifacts, files heat map, screenshot wall,
   gate console, replay scrubber and targeted steering. Landed 2026-12-06 in
   the same doc. Mission Control v1 is complete; the next bets are the black
   box, local CI and fight club.
3. **Repo heat map + screenshot wall.**
4. **Replay scrubber** over the same stage.
5. **Targeted steering** per agent card.
6. **Black-box request/response artifacts.**

### Constraints

- Vanilla JS, no framework, no new dependency; binary stays under 30 MB.
- Reuse the existing team-status payload and `team.db`; do not have the web
  layer read files directly.
- Event volume capped; raw bodies by artifact hash.
- Keep the calm view genuinely calm.

### Acceptance sketch

- With one implementer mid-`dotnet build`, its card shows the tool call and
  target within ~2 s, then updates when the error is read and fixed.
- Clicking `implement` in the task list focuses its card, drawer and timeline.
- Gate output is parsed, not dumped as one wrapped block.
- A screenshot capture appears on the wall with its SHA and can be opened.
- With the run stopped, the centre pane is the emblem again.

---

## 5. The rest of the pile

These are lower priority or need more thought, but they are worth keeping.

- **Team of rivals.** Builder on Tiel, skeptic on Edge0, judge on a third model.
  Scoreboard per task type. This is the in-run sibling of fight club.
- **Learned model router.** Task type + repo + budget -> model/profile, updated
  from eval outcomes. Start with rules; only then a bandit.
- **Desktop memory palace.** `team.db` as a decision graph: what we tried, what
  failed, what fixed it, with citations. Not a generic chatbot over files.
- **Tiny company.** A long-horizon team with standups, sprint contracts and a
  fake kanban, running for days. Equal parts game and stress test.
- **Reverse evals.** The model writes the test it cannot pass, then attempts it;
  measures calibration, not just capability.
- **Visual critic loop.** Screenshot -> vision model annotates regions ->
  fix tasks -> re-screenshot. Spatial, iterative UI review.
- **Blender/3D agent loop.** Plan -> model -> render -> critique the render ->
  fix proportions. Uses the Blender MCP as a real-world eval.
- **AI murder mystery.** Local models play suspects, one lies, a detective
  solves it. A long-context and inconsistency benchmark disguised as a game.
- **Anti-slop layer as product.** "Your agent says done. We check." Evidence
  density, fake-done rate, test integrity, visual attestation. This is the
  commercial framing of the harness.
- **Adversarial verification.** A red-team child tries to break a passing
  change. Strongest trust signal for unattended work. Already sketched in
  `RADICAL-HARNESS-IDEAS.md`.
- **Forked missions.** Run 2-3 attempts in parallel worktrees, gate each, pick
  the winner. The highest outcome-gain idea in the radical doc.
- **Self-forging tools.** The agent writes and tests a project-specific tool,
  then the harness promotes it. Radical, fun, needs sandboxing.

---

## 6. Recommended order

1. **Stage v1 (visual team view).** Directly answers the current request and
   uses data we already have.
2. **Black box v1.** Add round/tool events, prompt/response artifacts, and a
   trace view. Makes every later failure debuggable.
3. **Local CI v1.** Add baseline diffing, changed-only, JSON output and a git
   hook around the existing 32-case suite.
4. **Fight club v1.** A leaderboard built on the eval runner once the suite has
   a held-out task set.
5. **Memory palace / team of rivals.** Higher-level product bets, later.

The compounding path is: **Stage -> Black box -> CI**. The stage makes work
visible; the black box makes it replayable; CI makes regressions preventable.
Fight club is the fun wrapper that makes the eval suite social.

---

## 7. Open questions

- Should Mission Control replace the centre pane, or be a full-width panel above
  the chat? Replacing the emblem is the stronger statement; a full-width panel
  is easier to read.
- Default detail level: Calm or Trace?
- Record every team run's full request/response bodies, or only on demand?
- Is the league local-only, or should cloud models be allowed as contenders?
- How often should the fast CI run: every save, every commit, or pre-push?
- Do we want a separate "Arena" tab for fight club, or a section in Team?

## 8. Constraints that still apply

- One small Rust exe + WebView2. No Node sidecar, no Electron, no bundled
  Chromium, no Playwright dependency in the product.
- Binary under 30 MB.
- Local-first and fail-open: a missing visual feature must not block a run.
- Every write and command stays reviewable; undo stays.
- Do not weaken tests or evals to make a demo look good.
