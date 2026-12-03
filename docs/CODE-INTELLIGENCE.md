# Code Intelligence — Quality, Security, Design and Bloat

Status: **research and design proposal**, 2026-12-01  
Related: `docs/QUALITY-GATE.md`, `docs/LOCAL-KNOWLEDGE-HUB.md`, `docs/LANGUAGE-PACKS.md`

## The point

A passing test only proves the code did the requested thing once. It does not
prove that it is safe to run, pleasant to use, or cheap to keep. Code
intelligence is the layer that judges the second question with evidence:

1. **Correctness** — does it do the job? (`run_gate`)
2. **Security** — can it be abused, leak data, or pull in a vulnerable dependency?
3. **Design** — is it clear, consistent, accessible and usable?
4. **Bloat** — binary/bundle size, dependencies, memory, startup, context cost.
5. **Maintainability** — can the next change be made without archaeology?

The gate must be **additive**: a quality failure never hides a functional
failure.

## What can be pulled locally

“As much knowledge as possible” here means a **quality corpus**, not a giant
web index. Prefer downloadable, versioned, openly licensed sources. Keep
copyrighted books as metadata/link or in a private `personal` pack.

### Security

| Source | What it gives | License / use |
| --- | --- | --- |
| [OWASP ASVS 5.0](https://github.com/OWASP/ASVS) | Verification requirements by level | CC BY-SA 4.0 |
| [OWASP Top 10](https://owasp.org/www-project-top-ten/) | Risk categories and examples | CC BY-SA 4.0 |
| [OWASP Cheat Sheet Series](https://github.com/OWASP/CheatSheetSeries) | Concrete secure patterns per topic | CC BY-SA 4.0 |
| [CWE](https://cwe.mitre.org/) | Weakness taxonomy and descriptions | MITRE terms; free use with attribution |
| [NIST SSDF SP 800-218](https://csrc.nist.gov/projects/ssdf) | Secure development practices | NIST public/fair use |
| [CERT Secure Coding](https://wiki.sei.cmu.edu/confluence/display/seccode) | Language-specific rules | Link/metadata unless terms allow |
| [Semgrep rules](https://github.com/semgrep/semgrep-rules) | Executable security patterns | Semgrep Rules License v1.0: internal use, **no redistribution** |
| [Opengrep community rules](https://github.com/Software-Improvement-Group/opengrep-community-rules) | Open rule alternative | LGPL 2.1 (check per rule) |
| [CodeQL queries](https://github.com/github/codeql) | Semantic security queries | MIT (CLI separate) |
| [OSV](https://osv.dev/) | Vulnerability data for dependency audits | Check OSV terms; use API or local cache |

### Design and accessibility

| Source | What it gives | License / use |
| --- | --- | --- |
| [WCAG 2.2](https://www.w3.org/TR/WCAG22/) | Success criteria and techniques | W3C Document License |
| [WAI-ARIA Authoring Practices](https://www.w3.org/WAI/ARIA/apg/) | Accessible widget patterns | W3C Document License |
| [MDN Accessibility](https://developer.mozilla.org/en-US/docs/Web/Accessibility) | Practical web guidance | CC BY-SA (MDN content) |
| [web.dev / Core Web Vitals](https://web.dev/explore/learn-core-web-vitals) | Performance and UX thresholds | CC BY 4.0; code Apache 2.0 |
| [GOV.UK Design System](https://design-system.service.gov.uk/) | Patterns, content and components | OGL v3; code MIT |
| Material / Carbon / Fluent / Apple HIG | Design-system guidance | Licenses vary; many are link/metadata |
| [Inclusive Design Principles](https://inclusivedesignprinciples.info/) | Design heuristics | Check source license |

### Code quality and architecture

| Source | What it gives | License / use |
| --- | --- | --- |
| [Google Style Guides](https://google.github.io/styleguide/) | Language style rules | CC BY 3.0 |
| [Microsoft .NET docs](https://github.com/dotnet/docs) | C#/.NET guidance | CC BY 4.0 |
| [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/) | API design rules | MIT/Apache 2.0 |
| [Effective Go](https://go.dev/doc/effective_go) | Go style and design | BSD |
| [PEP 8](https://peps.python.org/pep-0008/) | Python style | PSF license |
| [Google Code Review](https://google.github.io/eng-practices/review/) | Review practice | CC BY 3.0 |
| [12-Factor App](https://12factor.net/) | Service design | Check site license |
| [C4 model](https://c4model.com/) | Architecture diagrams | CC BY 4.0 (check) |
| [ADR](https://adr.github.io/) | Decision records | Check source |

### Bloat and performance

| Source / tool | What it measures | License / use |
| --- | --- | --- |
| `cargo bloat`, `cargo tree`, `cargo udeps` | Rust binary/dependency size | MIT/Apache |
| `cargo audit`, `npm audit`, `pip-audit` | Dependency vulnerabilities | Tool licenses |
| [Lighthouse](https://github.com/GoogleChrome/lighthouse) | Web performance, a11y, best practices | Apache 2.0 |
| [axe-core](https://github.com/dequelabs/axe-core) | Automated accessibility rules | MPL 2.0 |
| `size-limit`, `source-map-explorer`, `bundlephobia` | JS bundle size | MIT / online |
| `depcheck`, `knip` | Unused dependencies/files | MIT |
| [web.dev performance budgets](https://web.dev/articles/performance-budgets-101) | Budget practice | CC BY 4.0 |

### Books and papers

- **Books:** metadata/link by default. A book the user owns can be parsed into a
  private `personal` pack with Docling; never synced or redistributed.
- **Papers:** arXiv, USENIX and ACM OpenTOC where the paper license allows
  local use; otherwise metadata/link.
- The quality corpus does not need books to start: OWASP, WCAG, style guides
  and web.dev cover most of the practical rules.

## Architecture

```text
 quality packs                 quality gate                 reviewer
+---------------+          +------------------+        +---------------+
| OWASP ASVS    |          | quality_report   |        | read-only     |
| WCAG / APG    |  cites   | secrets          |  diff  | reviewer      |
| style guides  | -------> | deps / bloat     | -----> | + rubric      |
| web.dev       |          | a11y / contrast  |        | + screenshots |
| project docs  |          | lint / warnings  |        | + citations   |
+---------------+          +------------------+        +---------------+
        |                          |                          |
        +----------- local docs_search / docs_read -----------+
```

### 1. Quality packs

- `quality-core`: OWASP ASVS/Top 10/Cheat Sheets, WCAG 2.2, APG, web.dev,
  Google style guides, Rust API guidelines, Effective Go, 12-Factor.
- `quality-web-design`: MDN accessibility, GOV.UK patterns, web.dev, selected
  open design-system guidance.
- `project-quality`: the project's own `docs/`, `README`, `AGENTS.md`,
  `CONTRIBUTING`, ADRs and style config.
- `personal-quality`: user-owned books/papers, local only.

Every finding in a quality report should cite a pack id and source path, so the
review is explainable rather than taste.

### 2. `quality_report`

A tool that returns a scorecard, not prose:

```json
{
  "ok": false,
  "checks": [
    {"name": "secrets", "status": "pass", "evidence": "0 findings"},
    {"name": "dependency_audit", "status": "pass", "evidence": "no advisories"},
    {"name": "binary_size", "status": "fail",
     "evidence": "31.2 MB > 30 MB budget"},
    {"name": "contrast", "status": "fail",
     "evidence": "secondary text 3.1:1, needs 4.5:1"},
    {"name": "states", "status": "unknown",
     "evidence": "no empty-state screenshot"}
  ]
}
```

Checks:

- **Security:** secret scan, dependency audit, forbidden patterns, auth/trust
  boundary checklist; optional Semgrep/CodeQL if installed locally.
- **Bloat:** release binary, web bundle, dependency count/delta, startup, peak
  memory; compare to `.portside.json` budgets.
- **Design:** axe/Lighthouse, contrast, keyboard/focus, empty/loading/error/
  disabled states, responsive screenshots.
- **Maintainability:** lint, warnings, tests, dead code, complexity.

`pass`, `fail`, `unknown`, `n/a`. **`unknown` is not a pass.** Waivers are
explicit and recorded.

### 3. Reviewer subagent

- A separate read-only `review` agent, not the writer.
- Inputs: diff, quality report, screenshots, project rubric, relevant quality
  packs.
- Output: findings with file/line, severity, source citation, and a verdict.
- Taste is a review, not a numeric pass. Mechanical design checks can fail the
  gate; taste is `unknown` for the human when no reviewer is available.

### 4. UI

- A Quality card in the transcript and checkpoint.
- Budgets shown before/after, not just absolute numbers.
- The final answer must cite the quality result; “done” requires no unwaived
  quality failure.
- A docs panel later can browse the quality packs and show citations.

## What we can package first

1. **`quality-core`** from OWASP ASVS 5.0, Top 10, Cheat Sheets, WCAG 2.2, APG,
   Google style guides, Rust API guidelines, Effective Go, web.dev and
   12-Factor. Use the existing Markdown/HTML importers.
2. **`quality-web-design`** from MDN accessibility, GOV.UK design system and
   web.dev. Keep Material/Carbon/HIG as link/metadata unless the license review
   clears them.
3. **Project docs** importer (`project:<path>`) for `docs/`, `README`,
   `AGENTS.md`, ADRs and style configs.
4. **`personal-quality`** loader for user-owned PDF/EPUB books via Docling,
   local-only.

## Build sequence

### Phase A — corpus and citations

Status: **done**.

- [x] `quality-core` installed: 1,947 docs / 6.9 MB from OWASP ASVS 5.0, Top 10,
  Cheat Sheets, WCAG 2.2, APG, Google style guides, Rust API guidelines,
  Effective Go, web.dev and 12-Factor.
- [x] `quality-web-design` installed: 2,901 docs / 4.8 MB from MDN accessibility
  (guides and learning path), GOV.UK Design System components/patterns and
  web.dev accessibility/design courses.
- [x] `docs_search` retrieval smoke queries for SQL injection, XSS, focus
  visible, performance budgets, accessible names, skip links, media queries and
  button components.
- [ ] Project docs pack (`project:<path>`) for local `docs/`, README, AGENTS.md,
  ADRs and style configs.

### Phase B — `quality_report` and budgets

Status: **implemented**.

- [x] `.portside.json` `quality` config: artifact and workspace budgets,
  forbidden patterns, dependency budget, lint/test/audit, perf probe,
  accessibility command and command timeout.
- [x] `quality_report` tool with secrets, forbidden patterns, size budgets,
  executed lint/test/audit commands, dependency count/delta and
  startup/memory budgets; `pass`/`fail`/`unknown`/`n/a` evidence and a verdict.
- [x] Accessibility command parses axe or Lighthouse JSON and counts contrast
  violations.
- [x] System prompt, one bounded final-answer nudge, Quality card and checkpoint
  field.
- [ ] Dependency delta trend history (only the last baseline is kept).
- [ ] Startup/memory self-measurement without a project probe command.

### Phase C — web design and reviewer

Status: **partial**.

- [x] Read-only `task(agent="review")` subagent with the rubric and local docs.
- [x] Vision review path: the reviewer accepts up to two browser captures via
  `task(agent="review", images=[...])` and judges layout, contrast and states.
- [x] axe/Lighthouse/contrast through the configured `quality.a11y` command.
- [x] Embedded browser panel with agent navigation, DOM refs, clicks, typing,
  console capture and PNG screenshots (`docs/BROWSER-TAB.md`).
- [x] `quality_report` captures desktop 1440x900 and mobile 375x800 screenshots
  for web projects, then fails on console or resource errors.
- The human remains the final judge for taste; a reviewer PASS is evidence, not
  a guarantee.

### Phase D — code graph (optional)

- Repo map/symbol index (tree-sitter or LSP) for navigation and impact analysis.
- Keep it local and optional; do not block the core client.

## Guardrails

- A quality gate never replaces correctness; it is additive.
- Prefer evidence over model opinion.
- Do not bundle non-redistributable rules or books.
- Semgrep community rules are internal-use only; keep them user-installed and
  out of any public pack.
- Keep the client light: scanners are optional local tools; packs are plain
  files.
- “Looks good” splits into mechanical checks (testable) and taste (reviewed).
- Budgets are per project and measured before/after, not guessed.
