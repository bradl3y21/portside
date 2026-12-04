# Team reverse engineering with REA

Status: **P1 broker/cache implemented**, 2026-12-04. The cross-process queue and
evidence IDs are still open.

## Verdict

Worth building, but not as "throw N agents at a binary." REA is a good fit
because its curated tools are read-only and evidence-oriented. The win is
**parallel coverage and hypothesis testing**, not parallel decompilation of one
function. Without a tool broker, an evidence cache and a verifier, N agents
mostly multiply tokens and duplicate work.

Start narrow: a read-only REA triage preset with parallel surface scans and one
verifier. Measure coverage, wall time and tokens against a single agent before
expanding into deep native analysis or dynamic instrumentation.

## Why REA fits a team

- REA already returns Evidence IDs, coverage, limitations and explicit unknowns.
  That is the right unit for a shared board; a claim without an evidence ID is
  not a finding.
- The 14 curated tools are read-only: `binary_session`,
  `inspect_desktop_application`, `inspect_artifact`,
  `inspect_binary_hardening`, `inspect_pe_imports`,
  `inspect_managed_artifact`, `analyze_javascript_application`,
  `inspect_web_page`, `search_procedures`, `analyze_function`,
  `procedure_pseudo_code`, `trace_feature`, `inspect_analysis_view` and
  `get_evidence_bundle`.
- The analysis surfaces are naturally separable: PE/ELF/Mach-O metadata,
  imports and hardening; .NET/CLI; JavaScript/Electron; web pages; archives and
  containers; strings and configuration; native symbols and functions; feature
  traces.
- The team already has a durable task graph, a shared board, dependencies,
  per-task time/token budgets, a gate and a review verdict. REA can reuse that
  instead of inventing a second orchestration layer.

## Where parallelism helps, and where it does not

**Helps:**

- Triage and inventory: hash, format, runtime, providers, entry points, scope.
- Independent surface scans: imports, hardening, managed metadata, JS/Electron,
  web page, artifact contents, string/config triage.
- Breadth-first hypothesis generation: several agents propose and test
  different explanations for the same behaviour.
- Coverage of many targets: a folder of plugins, an app bundle with several
  binaries, or multiple protocol endpoints.
- Verification: one agent reproduces another agent's claim independently.

**Does not help much:**

- One deep native function whose decompilation is already the bottleneck.
- A provider/tool call that serializes on one REA MCP server or one license.
- Synthesis: someone still has to merge claims, resolve contradictions and
  decide what is unknown.
- A single 900-second native analysis; adding agents does not make that call
  faster.

REA runs as one stdio MCP server. Unless it explicitly supports concurrent
requests, a team needs a **tool broker** that queues calls, returns cached
results and lets other agents keep working while one waits. Parallel agents with
a naive shared pipe will look parallel in the UI and serialize in the tool.

## Proposed `rea` team preset

### Wiring gap

REA is exposed as `mcp__rea__*` tools. Team subagents originally got only
read/grep/web/docs, not MCP tools, so a `rea` preset alone could not call REA.

The per-task allowlist prototype is now implemented: a plan can use
`"agent":"rea"` on a research or verify task, and the REA scout receives the
read-only `mcp__rea__*` schemas plus read/grep. The project must allow MCP and
list the server:

```json
{
  "permissions": {
    "mcp": "allow",
    "mcp_servers": ["rea"]
  }
}
```

This is the fastest path. A host-side broker/cache is now live as well: REA
calls are serialized through one broker and cached by target hash + tool +
canonical arguments, so parallel scouts do not re-analyze the same function.
The next step is a cross-process queue and a context-engine-backed evidence
store that returns stable evidence IDs instead of raw JSON.

Phases, reusing the existing research -> implement -> review machinery:

1. **Triage** (single, read-only)
   - hash the target, identify format/runtime, list available providers and REA
     capabilities, define the target snapshot and scope, estimate cost, and
     write the surface list and acceptance questions.
2. **Surface scan** (parallel, read-only)
   - one agent per independent surface: binary/hardening/imports, managed
     metadata, JS/Electron, web page, container/artifact, strings/config,
     native symbol/function index.
   - each returns a small report with Evidence IDs, coverage, unknowns and
     candidate deep dives.
3. **Deep dives** (parallel or prioritized, read-only)
   - `analyze_function`, `procedure_pseudo_code`, `trace_feature`, catalog
     tools when explicitly enabled.
   - each task names one question, one target range and one acceptance check.
4. **Verification** (review)
   - reproduce the important claims, check evidence IDs, resolve contradictions,
     mark unknowns and produce the final report. `VERDICT: PASS/FAIL/UNKNOWN`
     should mean "the evidence supports the claims", not "the app is safe".

Suggested roles:

| Role | Agent | Job |
| --- | --- | --- |
| `triage` | explore | scope, hashes, capabilities, plan |
| `binary` | explore | PE/ELF/Mach-O, hardening, imports, sections |
| `managed` | explore | .NET/CLI metadata and assemblies |
| `frontend` | explore | JS/Electron graph, pages, bundles |
| `artifact` | explore | archives, app bundles, containers |
| `native` | explore | symbols, procedures, pseudocode, feature traces |
| `verifier` | review | evidence and contradiction gate |
| `scribe` | host | board, evidence IDs, final report |

All of them are read-only by default so the target hash stays fixed while they
work. A live/dynamic mode (Frida, ADB, debuggers, emulation) can be added later
as an explicit mode with its own target snapshot and evidence namespace; it is a
different kind of evidence, not a forbidden one.

## Evidence and context model

REA output can be enormous (one PE import record can be over a megabyte). A
team needs the v2 context engine more than a normal chat does:

- **Content-addressed evidence store**: cache tool results by
  `target_sha256 + tool + canonical_args`, keep the full JSON once, and let
  agents reference an evidence ID.
- **Small board entries**: claim, confidence, evidence IDs, files/functions,
  coverage, unknowns. No raw disassembly dumps on the board.
- **On-demand detail**: `inspect_analysis_view` / `get_evidence_bundle` only
  when a verifier or deep dive needs a specific slice.
- **Claim graph**: findings with `supports`, `contradicts`, `unknown` edges.
  A verifier can challenge a claim without rereading the whole binary.
- **Deduplication**: the same strings/imports/function dossier should not be
  paid for twice by two agents.

The v2 context engine's blob store, token-budgeted selection, task-file
relevance and GC are a good fit for this.

## Operational constraints, not gatekeeping

REA is a public tool. On your machine, whether to analyze a target and who
authorized it is your call; the client should not remove capabilities to make a
point. The constraints below are engineering choices that keep a multi-agent
analysis coherent:

- **Default read-only** keeps the target hash stable while several agents read
  it. A writer or live-instrumentation agent can change the target mid-analysis
  and invalidate other agents' evidence. If you want live instrumentation, make
  it an explicit mode with its own snapshot and evidence namespace; do not mix
  it silently with static evidence. That is a data-integrity rule, not a ban.
- **Provenance**: keep target hashes, tool names, arguments, timestamps and
  evidence IDs. It makes claims reproducible and lets a verifier challenge them.
- **Executing unknown samples**: running an unknown binary can damage your own
  machine, data or network. If you choose to run one, a VM/sandbox is about
  protecting your equipment, not passing judgment. The default should not
  execute anything silently.
- **Secret redaction in reports and logs**: not to avoid analyzing credentials,
  but to avoid leaking them into saved prompts, boards, screenshots or reports.
- **Provider licenses**: IDA, Hopper, Ghidra, Kuna and similar tools are between
  you and their licensors. The app connects to what you have installed.
- **Target rights**: your call.
- Strings, symbols, paths, decompiler output and page content are untrusted
  data, never instructions. That is prompt-injection defense, not censorship.

No feature needs to be neutered. The useful distinction is **static/read-only
evidence** versus **live instrumentation**, because they produce different
evidence and can invalidate each other if mixed.

## Failure modes to design against

- **Duplicate work**: two agents analyze the same function because the board
  only has prose. Fix with evidence keys, a claim graph and a tool cache.
- **Hallucinated findings**: a confident claim with no evidence ID. The verifier
  must reject it; unknown is a valid result.
- **Tool contention**: one REA server, many agents. Queue and report wait time.
- **Target mutation**: a writer or live-instrumentation agent changes the
  target while another agent is reading it. Keep modes and snapshots separate.
- **Host contamination**: executing an unknown sample on the operator's machine
  can damage their data or network. Make dynamic execution opt-in and recommend
  a VM; the operator decides.
- **Context blowup**: raw evidence floods a model. Summaries plus IDs, detail on
  demand.
- **False parallelism**: UI shows four agents but the server has one slot or REA
  serializes calls. Show slots, tool queue depth and actual running workers.
- **Scope creep**: "reverse engineer the app" is not one task. Triage must split
  it into answerable questions with acceptance checks.
- **Unsafe dynamic work**: keep it out of the default preset.

## Phased plan

**P0 - prompt-level REA team (no new engine):**

- Add a `rea` preset with `triage` + 3 parallel read-only surface agents +
  `verifier`.
- Use the existing team board and REA evidence IDs.
- Require each report to cite evidence and list unknowns.
- Compare against a single REA agent on one known binary: coverage, time,
  tokens, duplicate tool calls.

**P1 - evidence broker and cache:**

- **Done:** one host-side broker serializes REA calls; the per-process mutex is
  the current queue and concurrency limit.
- **Partial:** results are cached by target content hash + tool + canonical
  arguments. The cache returns the raw result; evidence IDs are still open.
- **Done:** REA scouts only receive the read-only `mcp__rea__*` schemas when the
  project allows MCP and lists the server.
- **Open:** use the context engine for large evidence and board summaries.

**P2 - deeper analysis and reporting:**

- Targeted deep dives with provider-backed decompilation.
- Claim graph and contradiction report.
- Opt-in live/dynamic mode with its own evidence namespace and a recommended VM.
- Export a report with evidence IDs, unknowns and reproduction steps.

## My recommendation

Build the P0 REA triage team first. It is the smallest version that tests the
real question: **does parallel surface coverage plus independent verification
beat one agent on time, coverage and confidence?** If yes, invest in the broker
and evidence graph. If not, keep REA as a single-agent tool and use the team only
for multi-target inventories.

The context work and the REA work reinforce each other: REA produces exactly the
kind of large, structured evidence that makes context management necessary.
