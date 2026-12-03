# Hindsight — Evaluation for Portside

Status: **research only, not adopted**  
Date: 2026-11-29  
Repo: <https://github.com/vectorize-io/hindsight>  
Docs: <https://hindsight.vectorize.io>  
Paper: <https://arxiv.org/abs/2512.12818>

## Short version

Hindsight is a serious, well-designed **agent memory system**, not just a
vector store. It is directly relevant to the problems this session exposed:
long chats, lossy compaction, project memory across sessions, and an agent that
should learn from past work instead of rediscovering it.

It is **not a drop-in lightweight component** for Portside. The server is
Python + PostgreSQL/pgvector + an LLM extraction pipeline. The full image is
~4.5 GB on disk (~2.2 GB download) and wants ~1.5-2 GB RAM; the slim image is
~1.4 GB (~600 MB download) and ~512 MB-1 GB RAM, but needs external embedding
and reranker providers. Embedded `pg0` is convenient for development but is
still PostgreSQL.

Portside itself can stay at 9 MB if it only talks to Hindsight over HTTP. The
total system then has a memory sidecar. That is an acceptable **optional**
architecture, not something to bundle into the native client.

**Recommendation:** do not adopt or bundle it now. Treat it as an optional
external memory backend, and first run a small spike against the actual
Blender/addon chat to see whether `recall`/`pages` beat the current compaction
on correctness, latency and tokens. The most compelling piece for Portside is
**pages / mental models** as durable project briefs, not the whole memory stack.

## What it is

From the README and paper:

- **Agent memory that learns**, rather than only recalling chat history.
- Memories are organized into four networks: **world facts**, **agent
  experiences**, **synthesized entity summaries**, and **evolving beliefs**.
- Three operations:
  - **Retain** — LLM extracts facts, entities, relationships and time, then
    normalizes and indexes them.
  - **Recall** — runs semantic, BM25 keyword, graph and temporal retrieval in
    parallel, merges with reciprocal rank fusion, reranks with a cross-encoder,
    and trims to a token budget.
  - **Reflect** — reasons over the bank to answer deeper questions and update
    beliefs.
- **Observations** consolidate related facts into evidence-backed beliefs with
  proof counts; new evidence refines a belief instead of overwriting it.
- **Mental models / pages** are standing answers to questions, rewritten in the
  background as the bank learns. Reading one is a database read, not a
  retrieval + LLM call. Pages are the wiki-like form: folders, markdown export,
  living project documents.
- **Decision models** (`hs-decide-1-flash` 0.8B, `hs-rerank-1` 114M,
  `hs-embed-1` 112M) handle the small judgments inside recall, consolidation,
  reflect and pages, reducing LLM calls.
- **Banks** are isolated stores, one per user/agent/project. Per-bank
  disposition traits shape reflection. **Memory Defense** can scan retains for
  secrets/PII against 45 patterns and redact or block.
- **MCP server** is built in, one endpoint per bank:
  `http://localhost:8888/mcp/{bank_id}/`. It exposes `retain`, `recall`,
  `reflect`, mental models, pages, documents, tags and bank management. MCP is
  open by default unless a tenant/auth extension is enabled.
- **Coding-agent integration**: a package wires long-term project memory into
  Claude Code, Codex, OpenCode, Cursor, Copilot, Cline, and others. It builds a
  per-repo bank from git history and past conversations and injects a project
  brief at session start.

## Deployment and footprint

| Mode | What runs | Notes |
| --- | --- | --- |
| Docker full | API + control plane + embedded PostgreSQL + local embedder/reranker | ~4.5 GB image, ~2.2 GB download, 1.5-2 GB RAM |
| Docker slim | API + control plane + DB | ~1.4 GB image, ~600 MB download, 512 MB-1 GB RAM; needs external embed/rerank |
| Bare metal `pip install hindsight-api` | Python API + `pg0` | Windows supported; external PostgreSQL recommended for production |
| Embedded `hindsight-all` | Server in a Python process/thread or daemon | Still a Python/Postgres stack; not a Rust library |
| Hindsight Cloud | Hosted | Easiest, but code/conversations leave the machine |

Storage is PostgreSQL 14+ with pgvector (or pgvectorscale/vchord/ScaNN).
Production wants an external database, migrations, a worker identity and
monitoring. This is infrastructure, not a single executable.

LLM support is broad: 25+ providers, including OpenAI-compatible endpoints,
Ollama, LM Studio and llama.cpp. The built-in Docker image does not bundle
llama.cpp, but it can point at an external server. Edge0's OpenAI-compatible
server at `:8000` could serve extraction calls, but that competes with the main
chat for the same GPU/VRAM and adds latency.

## Evidence

The paper reports strong long-horizon memory results:

- LongMemEval: 39% -> **83.6%** with an open 20B backbone over full context;
  up to **91.4%** when scaled.
- LoCoMo: up to **89.61%**, vs. 75.78% for the strongest prior open system.
- Claims to outperform full-context GPT-4o on LongMemEval.

The coding-agent benchmark (AMB `sdebench`, their reported results) is the more
relevant evidence for Portside:

| Agent | Corrections/task | Cost/task |
| --- | --- | --- |
| Claude Code | 0.85 -> **0.36** | $0.445 -> **$0.338** |
| Codex CLI | 1.34 -> **0.47** | $0.577 -> **$0.276** |
| OpenCode | 1.20 -> **0.80** | $0.634 -> **$0.553** |

Accuracy stayed at 60-61 of 61 for every run; the improvement is fewer
corrections and lower token cost. That is exactly the metric a coding harness
should care about.

Caveats: these are the project's own benchmarks and docs; the README says the
LongMemEval result was independently reproduced by Virginia Tech and The
Washington Post, but I have not reproduced any of it locally. The system is
new (paper December 2025, docs 1.3), so production maturity should be tested,
not assumed.

## Fit for Portside

### What maps well

- **Project-scoped banks** fit Portside's project model. One bank per project
  folder; tags for chats, files, decisions.
- **Pages / mental models** are the strongest fit for the gap this session
  exposed: a durable project brief (architecture, conventions, current goal,
  known failures, next steps) that survives compaction and new sessions. This
  is better than a lossy one-shot summary because it is refreshed from evidence
  and can be read without an LLM call.
- **Retain after a turn / recall at turn start** fits the existing agent loop.
  It could replace or supplement the current compaction path without changing
  the model's tool schema.
- **Memory Defense** is relevant for code: redact tokens, keys, `.env` values
  before they reach a bank. It is a safety layer, not a complete boundary.
- **MCP** would give a standard tool surface later, after Portside has an MCP
  client. Direct HTTP is simpler for a first integration.
- The coding-agent integration's **hooks pattern** (session start injection,
  prompt recall, stop write-back) is a useful design reference even though
  Portside is not one of its supported harnesses.

### What does not fit

- **Weight.** A Python/Postgres sidecar is a second runtime and database.
  Portside's premise is one small native exe and WebView2. Bundling Hindsight
  would break that premise; an optional connection does not.
- **LLM extraction cost.** Retain is not free: it calls an LLM to extract facts.
  On a local Edge0 setup, every session write-back could compete with the chat
  model for VRAM and add minutes. The small decision/rerank/embed models reduce
  this, but do not remove the service.
- **Custom transcript format.** Portside's tool calls, diffs, approvals and
  images are not a standard chat transcript. A first integration needs a
  deliberate "what to retain" policy, or the bank fills with noise.
- **MCP is not implemented in Portside yet.** It is on the roadmap, not in the
  current client. Direct HTTP is the shorter path.
- **Cloud default.** The coding-agent installer defaults to Hindsight Cloud.
  For a local coding client, self-hosted or local daemon should be the default;
  cloud should be an explicit opt-in.
- **Operational surface.** Postgres, migrations, worker IDs, backups, auth and
  upgrades are real work. A single-user local app should not have to run a
  database just to remember a project.

### Lighter alternative

Keep the current in-process compaction fixes as the default. Add a small
SQLite/FTS "project brief" store inside Portside (or a markdown page in the
project) for durable decisions and next steps. That gives 80% of the useful
memory with no sidecar. Hindsight can remain the heavy option for users who
want semantic recall across many sessions and repos.

## If we pursue it: a bounded spike

Do not start with an integration. Start with a measurement:

1. Run Hindsight locally with the **slim** image or `pip install hindsight-api`,
   external embeddings/reranker, and an LLM endpoint. Prefer a local endpoint
   for privacy; use Edge0 only if contention is acceptable.
2. Create one bank for the `blender-addon` project.
3. Retain the current addon chat (or a cleaned transcript) and the git history
   of the addon workspace.
4. Create two pages:
   - "Project brief" — goal, architecture, current blocker, next test.
   - "Blender 5.2 API notes" — the registration/import/cut findings.
5. Start a fresh chat, inject the two pages at session start, and ask Edge0 to
   fix the current blocker. Compare against the current recovery chat on:
   - time to first correct patch;
   - number of wrong API guesses;
   - tokens and wall time;
   - whether it remembers the exact errors and decisions;
   - recall latency and added VRAM.
6. Only if it wins clearly, add an **optional** `memory` provider to Portside:
   - settings: endpoint, bank ID, enable/disable, retain policy, recall budget;
   - turn start: `recall` or read the project page, inject a compact block;
   - turn end: `retain` a session summary and tool outcomes;
   - failure mode: if Hindsight is down, proceed exactly as today;
   - privacy: self-hosted/local only by default; Memory Defense on; no secrets.
7. Keep the existing compaction as the fallback. Hindsight should be additive,
   not a hard dependency.

## Open questions

- Does extraction work well on **tool-call transcripts and diffs**, not just
  conversational text? The coding-agent integration suggests yes, but
  Portside's format is custom.
- Can it run alongside Edge0 on a 16 GB card without unacceptable contention?
  The small decision/embed/rerank models may run on CPU, but retain still needs
  an LLM.
- Is `pg0` reliable on Windows for daily use, or is external PostgreSQL
  required in practice?
- What is the real recall latency at a useful bank size on this machine?
- Do pages stay accurate when the agent changes architecture mid-project?
- Is the benchmark advantage reproducible with Edge0 and this workload?
- What is the upgrade/maintenance burden of a 1.3-era Python service?

## Verdict

Hindsight is one of the most credible "agent memory that learns" projects for
this problem, and its pages/mental-model design maps almost directly onto
Portside's missing durable project brief. But it is a service, not a library,
and its footprint is an order of magnitude larger than the client.

So: **worth a focused spike, not adoption today.** Keep Portside light; make
memory an optional external capability; prove the value on the Blender chat
before writing an integration.

## Related

- `docs/MEMORY-STACK.md` — MemPalace and MemRL, and how the three might compose.
- `docs/HANDOFF.md` — current session state and next moves.
- `docs/ROADMAP.md` — Portside phases, including compaction and project context.
- `docs/BROWSER-TAB.md` — the other deferred capability.
