# Quality Gate — Secure, Designed, Lean

Status: **first slice implemented; source catalog in `docs/CODE-INTELLIGENCE.md`**  
Date: 2026-12-01

## The point

A passing test proves the code does the requested thing once. It does not prove
that it is safe to run, pleasant to use, or cheap to keep. Those are separate
acceptance criteria:

1. **Correctness** — does it do the job? (the existing `run_gate`)
2. **Security** — can it be abused, leak data, or pull in a vulnerable dependency?
3. **Design** — is it clear, consistent, accessible and usable?
4. **Bloat** — binary/bundle size, dependencies, memory, startup, context cost.
5. **Maintainability** — can the next change be made without archaeology?

The Quality Gate is a **second gate** after correctness, with evidence. It is
not a vibe check and not another prompt paragraph.

The full source catalog, licenses and phased build plan are in
`docs/CODE-INTELLIGENCE.md`. In short: OWASP ASVS/Top 10/Cheat Sheets and
WCAG/APG for security and accessibility, style guides and web.dev for quality
and performance, open tooling (Lighthouse, axe-core, cargo audit/bloat, CodeQL
queries) for evidence, and metadata/link or personal packs for copyrighted
books and papers.

## What is measurable

| Dimension | Evidence | Automatable? |
| --- | --- | --- |
| Secrets / credentials | secret scan, .env and key patterns | Yes |
| Dependency security | `cargo audit`, `npm audit`, `pip-audit`, OSV | Yes |
| Dangerous patterns | `eval`, `innerHTML`, `unsafe`, shell interpolation, weak crypto | Partly |
| Auth / trust boundaries | threat model checklist, route/auth diff review | Reviewer + tests |
| Binary / bundle size | file size, `cargo bloat`, bundle analyzer, image sizes | Yes |
| Dependency bloat | new dependency count and transitive size | Yes |
| Startup / memory | measured start, peak RSS | Yes |
| Accessibility | axe/Lighthouse, contrast, keyboard, focus order | Yes (web) |
| Responsive / states | breakpoints, empty/loading/error/disabled states | Screenshot + rubric |
| Visual quality | screenshot against a rubric, design tokens | Vision reviewer + human |
| Maintainability | lint, warnings, dead code, complexity, tests | Yes |

“Looks good” is the least automatable. Split it:

- **Mechanical design:** contrast, spacing scale, alignment, tokens, responsive
  breakpoints, focus states, empty/error/loading coverage. These can fail a gate.
- **Taste:** hierarchy, restraint, brand fit. This needs a screenshot review by a
  different model and, for important work, a human. Treat it as a review, not a
  numeric pass.

## Project configuration

```json
"quality": {
  "kind": "web",
  "security": {
    "secrets": true,
    "dependency_audit": "cargo audit",
    "forbidden": ["eval(", "innerHTML =", "unsafe {", "Command::new(\"cmd\")"]
  },
  "bloat": {
    "binary_mb": 30,
    "bundle_kb": 500,
    "startup_ms": 500,
    "max_new_dependencies": 2
  },
  "design": {
    "rubric": ["hierarchy", "spacing", "contrast", "states", "responsive"],
    "axe": true,
    "screenshots": ["home", "empty", "error"]
  },
  "maintainability": {
    "lint": "cargo clippy -- -D warnings",
    "warnings": 0,
    "tests": true
  }
}
```

`kind` is `web`, `desktop`, `mobile`, `api` or `library`; the rubric and checks
change with it. Pure libraries skip visual design; APIs add schema/auth/error
shape; mobile adds touch targets and safe areas.

## Quality report

The agent runs `quality_report` (a tool, not a prose promise). It returns a
scorecard:

```json
{
  "ok": false,
  "checks": [
    {"name": "secrets", "status": "pass", "evidence": "0 findings"},
    {"name": "dependency_audit", "status": "pass", "evidence": "no advisories"},
    {"name": "binary_size", "status": "fail",
     "evidence": "31.2 MB > 30 MB budget; +2.1 MB from dependency X"},
    {"name": "contrast", "status": "fail",
     "evidence": "secondary text 3.1:1, needs 4.5:1"},
    {"name": "states", "status": "unknown",
     "evidence": "no empty-state screenshot"}
  ]
}
```

- Every check has a status (`pass`, `fail`, `unknown`, `n/a`) and evidence.
- The full output goes to a log/card; the model gets a compact summary.
- `unknown` is not a pass. A missing screenshot is a missing check.
- `n/a` means the check does not apply to this project or is not configured.
- Waivers are explicit and recorded in the checkpoint, never silent.

## Implemented first slice (2026-12-01)

`quality_report` is a real tool in code mode. It loads `quality` from the
project's `.portside.json` at call time, so a budget or pattern change needs no
restart:

```json
"quality": {
  "artifact": "target/release/app.exe",
  "max_artifact_mb": 30,
  "max_workspace_mb": 200,
  "forbidden": ["eval(", "innerHTML =", "unsafe {"],
  "max_dependencies": 40,
  "lint": "cargo clippy -- -D warnings",
  "test": "cargo test",
  "audit": "cargo audit",
  "perf": "target/release/perf-probe.exe",
  "startup_ms": 500,
  "max_rss_mb": 256,
  "a11y": "node tools/a11y.js --json",
  "command_timeout": 180
}
```

| Check | Evidence now | Status |
| --- | --- | --- |
| secrets | AWS/GitHub/Google/`sk-` tokens and private-key markers in text files up to 512 KB (first 2,000 files), skipping build/vendor dirs | `pass` or `fail` |
| forbidden | case-insensitive patterns; the config file that declares them is skipped | `pass`, `fail` or `n/a` |
| artifact_size | file size against `max_artifact_mb` | `pass`, `fail`, `unknown` or `n/a` |
| workspace_size | scanned source size against `max_workspace_mb` | `pass`, `fail` or `n/a` |
| dependencies | direct count from `Cargo.toml`, `package.json`, `pyproject.toml`, `requirements.txt` or `go.mod`, compared with a local baseline and `max_dependencies` | `pass`, `fail` or `n/a` |
| lint / tests / audit | the configured command runs in the workspace; exit code and last output line are evidence | `pass`, `fail` or `n/a` |
| performance | `perf` prints `STARTUP_MS=...` and `RSS_MB=...`; values compare with `startup_ms` and `max_rss_mb` | `pass`, `fail`, `unknown` or `n/a` |
| accessibility | `a11y` prints axe/Lighthouse JSON (`violations`, `categories.accessibility.score`) or `A11Y_VIOLATIONS=n`; contrast is counted from axe | `pass`, `fail`, `unknown` or `n/a` |
| visual | for a web UI open in the browser: desktop 1440x900 and mobile 375x800 screenshots, console errors and failed resources (favicon 404 ignored) | `pass`, `fail`, `unknown` or `n/a` |

Verdict: `FAIL` if any check fails; `INCOMPLETE` if any check is `unknown`;
otherwise `PASS`. A `PASS` means every applicable check produced passing
evidence. `n/a` means the check does not apply or was not configured, not that
it passed.

Quality commands are read from `.portside.json`, the same trust boundary as the
project gate, and run without a per-call prompt. They time out after
`command_timeout` (default 180 s). The dependency baseline lives in
`%LOCALAPPDATA%\llm-client\quality\<workspace-hash>.json`, outside the project.

The visual check only runs when the project has web UI files and a page is open
in the browser panel. It captures both sizes, clears the emulation, then counts
console errors and resources with status >= 400. Missing screenshots or an
unapproved external origin is `unknown`; console/resource failures are `fail`.
It is mechanical evidence, not a judgment of taste.

![Quality card with desktop and mobile evidence](shots/quality-visual.png)

The tool is offered in non-plan code mode, capped at 6,000 characters for the
model, and the system prompt says: after `run_gate` passes, call
`quality_report`, never present `unknown` as a pass, and use
`task(agent="review")` for a read-only second opinion. If the model tries to
finish after a gate pass without running the report, the harness injects one
bounded nudge. The checkpoint records the last `## Quality` result and the next
step. The transcript renders a Quality card with a PASS/FAIL/INCOMPLETE badge.

Two packs support citations:

- `quality-core` (1,947 docs): OWASP ASVS/Top 10/Cheat Sheets, WCAG 2.2,
  WAI-ARIA APG, Google style guides, Rust API guidelines, Effective Go,
  web.dev performance and 12-Factor.
- `quality-web-design` (2,901 docs): MDN accessibility, the MDN accessibility
  learning path, GOV.UK Design System components and patterns, and web.dev
  accessibility/design courses.

## Agent loop

- `run_gate` remains correctness.
- `quality_report` is a separate tool, offered after a gate pass and before the
  final answer.
- The final answer must cite the quality report: what passed, what failed, what
  is unknown.
- If the model tries to finish after a gate pass without calling
  `quality_report`, the harness injects one bounded nudge. A failing report is
  returned as evidence; the model must fix it or explain why it does not apply.
- The checkpoint records the quality verdict and the next step.

## Reviewer pass

For design and maintainability, a second model reviews:

- the diff, not the chat;
- the quality report;
- the screenshots;
- the project rubric.

It returns issues with file/line and a verdict. The reviewer is a different
local model from the writer. This is a Portside feature, not the OpenCode Tandem
plugin; do not run Tandem reviews in this workspace.

Implemented as `task(agent="review")`: a fresh-context child with `read`, `grep`
and the local docs packs. It cannot edit, run commands or browse the web. Its
prompt asks for `VERDICT: PASS|FAIL|UNKNOWN` followed by
`path:line severity: finding (rule/source)`. The parent supplies the diff
summary, the quality verdict and the rubric. The reviewer can receive up to two
browser captures with `task(agent="review", images=[...])`, so it can judge
hierarchy, spacing, contrast and responsive composition. Without images, visual
taste remains for the human. The reviewer is still read-only and cannot edit,
run commands or browse.

If no reviewer is available, the quality report still gates the mechanical
checks, and visual taste is marked `unknown` for the human.

## Design review by target

### Web / web app

- Contrast ≥ 4.5:1 body, 3:1 large text.
- Visible focus; keyboard reachable; no keyboard traps.
- Empty, loading, error, disabled and long-content states.
- Responsive at named breakpoints; no horizontal scroll.
- Spacing scale and type scale are consistent tokens.
- Screenshots at desktop and mobile; axe/Lighthouse evidence.

### Desktop app

- Startup time and peak memory against budget.
- Binary size and dependency delta.
- Native conventions, DPI/scaling, dark mode, window minimums.
- No blocking work on the UI thread.

### API

- OpenAPI/schema matches implementation.
- Auth and authorization on every route; no secrets in logs.
- Input validation, error shape, rate limits, idempotency.
- Dependency audit; no debug endpoints in release.

### Library

- Public API names and docs; no accidental exports.
- No new dependency unless it earns its weight.
- Tests and lint; no warnings.

## Bloat policy

- A new dependency needs a reason, a size, and an alternative considered.
- Budgets are per project: binary, bundle, startup, memory, context tokens.
- Measure before and after, not at the end.
- Prefer the standard library and the platform first.
- Images/fonts are assets with budgets too.
- The harness reports the delta, not just the absolute number.

## First slice

1. **`quality_report` with security + bloat + maintainability checks.**
   Secrets, dependency audit, forbidden patterns, binary/bundle size,
   dependency delta, lint/warnings, tests.
2. **A Quality card** in the UI: pass/fail/unknown per check with evidence.
3. **A checkpoint field** and a final-answer requirement: no “done” with an
   unwaived quality `fail`.
4. **Web design checks (phase 2):** the embedded browser and PNG capture are
   in (`browser_screenshot`); wire automated screenshots/contrast into
   `quality_report`, then add vision review for taste.
5. **Eval metrics:** correctness plus quality. A fast pass that adds 20 MB of
   dependencies is not a win.

## Why this matters for local models

Local models can write working code that is insecure, visually rough, or
dependency-heavy. A quality gate gives the harness a way to say “not done yet”
with evidence, instead of teaching the model a longer prompt. It also keeps the
client itself honest: the same gate applies to Portside's own changes.

## Risks

- “Looks good” can become an unbounded reviewer loop; cap it and mark taste
  `unknown` for the human.
- Scanners produce false positives; every finding needs a path, line and a
  waiver mechanism.
- Budgets can be gamed by moving code or deleting tests; review the diff.
- A second model costs time/VRAM; make the reviewer optional and local.
- A quality gate can hide functional failures if it replaces the correctness
  gate. It must be additive.
