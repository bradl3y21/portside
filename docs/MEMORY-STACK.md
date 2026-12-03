# Memory Stack — Hindsight + MemPalace + MemRL

Status: **research / design proposal, not adopted**  
Date: 2026-11-29  
Sources:

- Hindsight — <https://github.com/vectorize-io/hindsight> (MIT)
- MemPalace — <https://github.com/mempalace/mempalace> (MIT)
- MemRL — <https://arxiv.org/abs/2601.03192> (v2, 12 Feb 2026)

## Short version

These are not three competing memory stores. They answer three different
questions:

| Layer | Project | Question it answers | Shape |
| --- | --- | --- | --- |
| Episodic | **MemPalace** | What exactly happened? | Verbatim text, scoped search, temporal graph |
| Semantic | **Hindsight** | What does it mean, and what do we believe now? | Facts, observations, pages, mental models |
| Policy | **MemRL** | Which memory is worth retrieving for this task? | Utility Q over experiences; non-parametric RL |

The proposed composition is a closed loop:

```text
verbatim episode  ->  consolidated belief / page  ->  candidate set
       ^                                                   |
       |                                                   v
   write-back  <-  reward  <-  action  <-  utility-ranked context
```

Hindsight alone can synthesize a confident brief, but it does not keep the
verbatim trace as the source of truth; extraction is lossy by design. MemPalace
alone can return the exact traceback but has no beliefs, no summary, and no
notion of which memory helped. MemRL alone is a ranking rule with nothing to
rank. Together they cover storage, synthesis and selection.

This is a **proposed architecture**, not a shipped integration. None of the
three projects implements the other two, and no combined benchmark exists.

## 1. What each one is

### 1.1 Hindsight — semantic memory that learns

Hindsight is a Python service for "agent memory that learns". It is not a
vector store with a chat wrapper.

- **Memory model:** world facts, agent experiences, observations (consolidated,
  evidence-backed beliefs with proof counts), and mental models.
- **Three operations:**
  - **Retain** — an LLM extracts facts, entities, relationships and time, then
    normalizes and indexes them.
  - **Recall** — semantic, BM25, graph and temporal retrieval in parallel;
    reciprocal rank fusion; cross-encoder rerank; token-budget trim.
  - **Reflect** — reasons over the bank and can refine beliefs, rather than
    only looking facts up.
- **Pages / mental models:** a standing answer to a question, rewritten in the
  background as the bank learns. Reading a page is a database read, not a
  retrieval plus LLM call. Pages are the closest thing to a durable project
  brief.
- **Banks:** isolated per user/agent/project, with disposition traits and
  templates. **Memory Defense** scans retains against 45 secret/PII patterns
  and can redact or block.
- **Decision models:** `hs-decide-1-flash` (0.8B), `hs-rerank-1` (114M),
  `hs-embed-1` (112M), all open weights; they reduce how many small judgments
  are sent to the main LLM.
- **Integration:** REST, Python/Node/Go clients, a built-in MCP endpoint per
  bank, and a coding-agent package that builds a per-repo bank from git history
  and past sessions.
- **Evidence:** the project reports LongMemEval QA accuracy of 83.6% with an
  open 20B backbone (up to 91.4% scaled), and coding-agent gains in corrections
  per task and cost per task. These are the project's own benchmarks; the
  benchmark results are reported as independently reproduced by Virginia Tech
  and The Washington Post. I have not reproduced them locally.
- **Cost:** PostgreSQL + pgvector (or Oracle), a Python service, and an LLM on
  the retain path. Full image ~4.5 GB / 1.5–2 GB RAM; slim ~1.4 GB / 512 MB–1
  GB but needs external embedding and reranking. It can point at a local
  OpenAI-compatible server, but retain competes with the chat model for VRAM.

**What it is not:** a verbatim archive. Extraction is lossy by design. It is
also not a Rust library and not a single small executable.

### 1.2 MemPalace — verbatim episodic memory

MemPalace is a local-first memory system that stores conversation and project
history as **verbatim text** and retrieves it with semantic search. It does not
summarize, extract or paraphrase.

- **Palace structure:** people and projects become *wings*, topics become
  *rooms*, and original content lives in *drawers*. Search can be scoped to a
  wing or room instead of hitting a flat corpus.
- **Backends:** ChromaDB by default; also `sqlite_exact`, a native `rust_exact`
  adapter over the same SQLite file, Milvus, Qdrant, and pgvector.
- **Temporal graph:** a local SQLite entity-relationship graph with validity
  windows (add, query, invalidate, timeline).
- **Agents and hooks:** 47 MCP tools, per-agent wings and diaries, logstream
  events and artifact handoffs. Auto-save hooks for Claude Code, Codex CLI and
  Cursor save periodically and **before context compression**; Cursor also gets
  session-start recall and a transcript snapshot before compaction.
- **Evidence:** LongMemEval **retrieval recall** R@5 of 96.6% raw (no LLM, no
  API key), 98.4% for the hybrid v4 pipeline on a held-out 450-question split,
  and ≥99% with an LLM reranker. LoCoMo R@10 60.3% raw / 88.9% hybrid;
  ConvoMem 92.9%; MemBench R@5 80.3%. These are retrieval numbers, not
  end-to-end QA accuracy, so they are **not directly comparable** to Hindsight's
  LongMemEval QA scores.
- **Cost:** Python 3.10+, ChromaDB (or another backend), and a local embedding
  model (~300 MB for the recommended EmbeddingGemma; ~30 MB for MiniLM).
  Optional OpenAI-compatible embedding endpoint. A Docker image and a native
  Rust CLI exist, but the normal path is still a Python sidecar.

**What it is not:** a synthesizer. It returns raw drawers; the model must reason
over them. It has no observations, beliefs, pages or utility learning.

### 1.3 MemRL — a policy for which memory to retrieve

MemRL is a research method, not a storage product. Its claim is that retrieval
should be a value-based decision, not passive semantic matching. The backbone
LLM stays frozen; only the retrieval policy learns.

- **Intent–Experience–Utility triplet:** memory is
  `M = {(z_i, e_i, Q_i)}`, where `z_i` is the intent, `e_i` is the raw
  experience (for example a successful solution trace), and `Q_i` is the learned
  expected utility of using that experience for similar intents.
- **Two-phase retrieval:**
  - **Phase A — similarity recall:** cosine similarity with a threshold
    `delta`, take top `k1` candidates.
  - **Phase B — value-aware selection:** score each candidate with
    `(1 - lambda) * sim_hat + lambda * Q_hat`, take top `k2`. The paper finds
    `lambda = 0.5` best; `k1 = 5, k2 = 3` was the best density in its ablation.
- **Utility update:** for memories actually injected into the context, update
  the Q-value with a Monte Carlo rule,
  `Q_new = Q_old + alpha * (r - Q_old)`, or a TD variant. A new trajectory is
  summarized into an experience and written back with an initial Q.
- **Evidence:** across BigCodeBench, Lifelong Agent Bench, ALFWorld and HLE,
  the paper reports average last-epoch success / cumulative success of
  0.772 / 0.798 versus 0.736 / 0.760 for the strongest baseline (MemP), and a
  transfer average of 0.794 versus 0.766. Q-values correlate with empirical
  success at Pearson `r = 0.861`; the forgetting rate is 0.041 versus 0.051.
  These results are on the paper's benchmarks and backbones (GPT-4o,
  GPT-4o-mini, GPT-5-mini, Gemini-3-pro) and have not been reproduced on this
  workload.
- **Limits the paper names:** high variance in long-horizon credit assignment;
  ambiguity when several memories are injected at once; gains shrink when task
  similarity is low (HLE), because the cross-task experience base does not
  transfer.
- **Code:** <https://github.com/MemTensor/MemRL>. License not verified here.

**What it is not:** a store, an extractor, or a consolidation engine. It needs a
memory substrate and a reward signal. There is no built-in page, belief,
provenance or secret-redaction layer.

## 2. Why the three are complementary

A coding agent needs three things that pull in different directions:

| Need | Best served by | Why the others fall short |
| --- | --- | --- |
| The exact error, command, file hash, test output | MemPalace | Hindsight may summarize it away; MemRL does not store content |
| A project brief, conventions, current blocker, "what we believe" | Hindsight pages | MemPalace has no synthesis; MemRL only ranks |
| Knowing which note actually helped last time | MemRL | Hindsight and MemPalace retrieve by similarity/recency; neither learns retrieval utility from task outcomes |
| Provenance and audit | MemPalace + IDs in Hindsight/MemRL | A page without a source is hard to trust; a Q without a memory ID is meaningless |
| Safe local operation | All three have local paths; Hindsight and MemPalace are the heavy ones | MemRL is a method, not a service |

The important split is **evidence versus synthesis**:

- MemPalace is the evidence of record. If a page and a drawer disagree, the
  drawer wins.
- Hindsight is the interpretation layer. It may compress, connect and revise,
  but every observation/page should point back to evidence IDs.
- MemRL is the selection layer. It never rewrites content; it only decides what
  is worth putting in the context window.

This is the same stability/plasticity split the MemRL paper argues for:
stable reasoning in the frozen model, plastic experience in memory, and a
learned policy for choosing which experience to reuse. Hindsight and MemPalace
provide a much richer memory substrate than the paper's flat experience bank;
MemRL provides the utility signal that both lack.

## 3. Proposed architecture

### 3.1 Diagram

```text
                    user / task / tool result
                              |
                              v
                 +--------------------------+
                 |  Portside agent loop     |
                 |  (frozen model + tools)  |
                 +------------+-------------+
                              |
                     1. recall(intent)
                              v
        +---------------------------------------------+
        |  MemRL retrieval policy (utility ledger)    |
        |  A: scoped similarity recall -> candidates  |
        |  B: rerank by sim_hat and learned Q_hat     |
        +----------+-----------------------+----------+
                   |                       |
                   v                       v
      +----------------------+   +--------------------------+
      | MemPalace            |   | Hindsight                |
      | verbatim drawers     |   | facts, observations,     |
      | wings / rooms        |   | pages / mental models    |
      | temporal graph       |   | banks, proof counts      |
      +----------+-----------+   +------------+-------------+
                 |                            |
                 +-------------+--------------+
                               |
                    2. compact context block
                               v
                    +----------------------+
                    |  model acts / tools  |
                    +----------+-----------+
                               |
                    3. outcome / reward
                               v
      +--------------------------------------------------+
      | write-back                                       |
      |  MemPalace: verbatim turn, tool output, snapshot |
      |  Hindsight: curated retain + page refresh        |
      |  MemRL: Q update for the memory IDs used         |
      +--------------------------------------------------+
```

### 3.2 Data model

Keep one small record per memory item, whichever store owns the body:

| Field | Purpose |
| --- | --- |
| `id` | Stable memory ID used by the ledger and provenance links |
| `kind` | `verbatim`, `fact`, `observation`, `page`, `experience` |
| `source` | Drawer ID, file path + line, chat message, git commit, page ID |
| `intent` | The task/query embedding or a short normalized intent string |
| `text` | The content, or a pointer to the owning store |
| `valid_from` / `valid_to` | Temporal validity; MemPalace already models this in its graph |
| `q` | Learned utility, initially neutral (0.5) |
| `uses` | Number of times injected |
| `last_reward` | Last observed outcome score |
| `provenance` | IDs of supporting evidence; for a page, the drawers it summarizes |

The body stays in the owning store. The ledger only needs IDs, ranks and
outcomes. That keeps it cheap enough to live in the client.

### 3.3 Write path

1. **During a turn, before compaction:** MemPalace receives the verbatim turn
   or a pre-compaction snapshot. This is the loss-prevention step. The goal is
   that a bad `/compact` can never destroy the only copy again.
2. **After a turn:** Hindsight retains a *curated* outcome, not the raw stream:
   what changed, what passed or failed, the decision and its evidence. It
   refreshes the project page and the "current gate" page in the background.
3. **Always:** the utility ledger records which memory IDs were injected and
   what happened next.

Do not write every token to both stores. MemPalace gets the raw record;
Hindsight gets the distilled record with links back.

### 3.4 Read path

1. Build the intent from the current request, the project and the last failure.
2. **Phase A:** MemPalace search scoped to the project wing/room, plus a direct
   read of the Hindsight project page (a DB read, not an LLM call). Aim for
   `k1` around 5–10.
3. **Phase B:** rank candidates with
   `(1 - lambda) * sim_hat + lambda * Q_hat`, starting at `lambda = 0.5`.
   Enforce a token budget and a provenance requirement: no page without
   source IDs.
4. Inject a small block:
   - **Project brief** (Hindsight page, rewritten only when evidence changes).
   - **Relevant evidence** (MemPalace drawers: exact errors, commands, outputs).
   - **What worked before** (high-Q experiences for similar intents).

The model should see the current request first and the memory block second. The
memory is context, not a new instruction.

### 3.5 Feedback path

Define a small, auditable reward first. Do not start with an LLM judge.

| Outcome | Reward |
| --- | --- |
| Gate/test passes (`TEST_PASS`) | 1.0 |
| Build or command succeeds but gate not reached | 0.6 |
| User accepts the change | 0.6 |
| Partial progress, no new error | 0.3 |
| Same failure repeats / revert | 0.0 |

Update only the memories that were actually injected:
`q = q + alpha * (reward - q)`, with `alpha` around 0.2, and a slow decay for
unused items. This is MemRL's Monte Carlo rule in its simplest form. Store
`uses` and `last_reward` so a bad memory can be inspected and removed.

Two rules keep this honest:

- A high Q is not a license to skip evidence. The page still has to cite a
  drawer.
- A reward is per turn, not per token. Sparse outcomes are fine; false precision
  is not.

## 4. Worked example: the Blender addon session

This is the case that motivated the document. The 419 KB addon chat was
replaced by an empty summary, the recovery chat hit the tool-round limit, and a
new chat had to reconstruct the state from files.

What each layer would have held:

- **MemPalace:** the verbatim traceback
  (`ValueError: register_class(...): expected a subclass of a registerable RNA
  type`), the probe A–E output, the exact Blender command, the file hash, and
  the turn where `register_tool` replaced `register_class`.
- **Hindsight pages:**
  - *Blender 5.2 addon notes*: use `bpy.utils.register_tool`; pie `bl_idname`
    needs `_MT_`; keymap data is
    `("3D View", {"space_type": "VIEW_3D", "region_type": "WINDOW"},
    {"items": [("boxcutter.menu", {"type": "D", "value": "PRESS"}, None)]})`;
    objects expose `bound_box`, not `bounding_box`.
  - *Current gate*: import and registration pass; the cut assertion is next;
    `test_headless.py` needs the `try/except -> sys.exit(1)` wrapper because
    Blender exits 0 on uncaught exceptions.
- **MemRL ledger:** the keymap note earns a high Q when the test advances; the
  old `register_class` approach and the failed probe formats earn low Q. A fresh
  session retrieves the note that worked, not the three that did not.

The point is not that this stack would have prevented every wrong guess. It is
that the exact evidence and the distilled lesson would survive compaction, and
the next session would start with both instead of rediscovering them.

## 5. Fit for Portside

Portside is a 9.46 MB native Rust/WebView2 client. Memory must remain optional
and must fail open.

### 5.1 Native minimum (do this first)

Status: **implemented as `docs/MEMORY-LEDGER.md`** (lexical retrieval, Q rerank,
per-project brief and ledger). No sidecar. No Python. No Postgres.

- A per-project `brief.md` or a small SQLite table with the project brief,
  current gate, conventions and open questions.
- A `memory.jsonl`/SQLite ledger of memory items with `id`, `kind`, `source`,
  `q`, `uses`, `last_reward`.
- Retrieval by SQLite FTS/BM25 plus a simple recency prior; embeddings later if
  they earn their footprint.
- The same `(1-lambda)*sim + lambda*q` rerank with `lambda = 0.5`.
- Write the brief at compaction and at the end of a turn; write verbatim
  snapshots to a local chat archive that is never compacted away.
- Reward from the existing gates: test pass, build pass, user accept, revert.

This is MemRL's idea in miniature and it directly addresses the failure this
session hit: the summary was empty, the exact evidence was gone, and the next
chat had to reconstruct everything. It fits the client's size and has no
service to operate.

### 5.2 Optional MemPalace

Use it when verbatim recall across many sessions and projects is worth a
sidecar.

- One wing per project; rooms for `addon`, `tests`, `blender-api`, `decisions`.
- Pre-compaction snapshot hook and a periodic `sweep` of the transcript.
- Query through its CLI or MCP; inject the top drawers as evidence.
- The `rust_exact` backend and `mempalace-native` CLI are interesting for a
  lighter deployment, but the normal install is still Python + Chroma. Do not
  pretend it is a Rust library.
- Local-first, no cloud by default.

### 5.3 Optional Hindsight

Use it for the semantic layer, not as the source of truth.

- One bank per project.
- Retain curated turn outcomes and gate results, not the raw token stream.
- Two pages to start: *Project brief* and *Current gate / next test*.
- Read pages at session start; recall only when the page is insufficient.
- Memory Defense on; self-hosted or local endpoint by default; cloud explicit.
- Keep Postgres and upgrades outside the client. If it is down, fall back to
  the native brief and the current compaction.

### 5.4 MemRL as a native policy

The paper's core is small enough to implement directly in the client:

- Store `q` per item.
- At retrieval, z-score normalize similarity and Q, then combine with
  `lambda = 0.5`.
- On a gate outcome, update the Q of the items that were injected.

The research code is useful as a reference and for offline evaluation, but a
full RL stack is not required for the first version. The hard part is the
reward definition and credit assignment, not the update equation.

## 6. Bounded experiment

Do not integrate all three at once. Run four stages on the actual Blender
addon gate, each with a fresh chat and the same starting files.

| Stage | Memory available | Question |
| --- | --- | --- |
| 0 | Current compaction only | Baseline: turns, wrong API guesses, tokens, time |
| 1 | Native brief + ledger + Q rerank | Does the in-client minimum close most of the gap? |
| 2 | Stage 1 + MemPalace snapshots | Does verbatim evidence reduce rediscovery? |
| 3 | Stage 2 + Hindsight pages | Does synthesized project memory reduce time-to-gate further? |

Metrics:

- turns and wall time to `TEST_PASS`;
- number of wrong API guesses or repeated failed probes;
- input/output tokens and prefill time;
- user corrections and reverts;
- recall latency and added RAM/VRAM;
- stale or contradicted memory hits.

Run each arm at least three times; coding sessions are noisy. Kill criteria:

- If the native brief does not beat baseline by a clear margin, do not add
  sidecars.
- If MemPalace adds more than ~10% latency or does not reduce rediscovery,
  keep the local archive only.
- If Hindsight pages are wrong or stale more than occasionally, keep it
  read-only and human-reviewed.
- If Q reranking does not beat pure similarity over ~20 turns, drop it.

## 7. Risks and open questions

- **Synthesis drift.** Hindsight can produce a confident page that is wrong.
  Require provenance, proof counts and an expiry/review path.
- **Verbatim noise.** MemPalace will store secrets, dead ends and duplicates
  unless scoped and retained deliberately. Redact before write; use rooms and
  validity windows.
- **Reward hacking.** A Q-learner will exploit a weak reward. Prefer gate
  outcomes over "the model said it worked"; audit high-Q items.
- **Credit assignment.** MemRL itself flags ambiguity when several memories are
  injected. Attribute to the smallest set or update a page-level Q first.
- **Non-stationarity.** A memory that helped on Blender 5.2 may be wrong on 5.3.
  Decay Q and expire pages.
- **Two sources of truth.** MemPalace and Hindsight can diverge. Make the
  drawer authoritative for facts; make pages explicitly derivative.
- **Operational weight.** Postgres, Chroma, embeddings and Python are real
  dependencies. The client must remain usable with all of them off.
- **Benchmark mismatch.** Hindsight measures QA accuracy, MemPalace measures
  retrieval recall, MemRL measures task success. None of them measures this
  combined stack on a coding agent.
- **Privacy.** Memory is a transcript by another name. Local-only defaults,
  secret redaction, and a delete path are mandatory.

Open questions:

- Does Hindsight's extraction preserve exact error strings and commands well
  enough for coding, or does it need MemPalace links to stay useful?
- Can MemPalace's scope (wing/room) replace most of the retrieval heuristics
  before embeddings are worth the footprint?
- Is a per-project Q ledger stable across model changes, or does it overfit to
  one model's failure modes?
- What is the smallest reward signal that correlates with `TEST_PASS` without
  inviting reward hacking?
- Can the native brief alone deliver most of the value at 9 MB total?

## 8. Recommendation

Adopt the **shape** now, the **services** later.

1. Build the native memory ledger and project brief in Portside. This is the
   part that fits the app, addresses the lost-context failure, and needs no
   new runtime.
2. Use MemRL's two-phase rerank in that ledger. It is a small amount of code
   and a measurable hypothesis.
3. Spike MemPalace for verbatim snapshots before compaction. It is the
   strongest fit for "never lose the exact evidence again".
4. Spike Hindsight pages for the Blender project. It is the strongest fit for
   "start a new session with the project already understood".
5. Keep all three optional and local-first. A memory sidecar must never be a
   hard dependency of the 9 MB client.

The combination is promising precisely because the layers are different:
MemPalace remembers, Hindsight understands, and MemRL decides what is worth
remembering. The risk is operational weight and unverified composition, not
conceptual overlap.

## 9. Related

- `docs/HINDSIGHT.md` — deeper Hindsight evaluation and footprint.
- `docs/HANDOFF.md` — current session state and the compaction failure.
- `docs/ROADMAP.md` — Portside phases and project-context work.

## Sources

- Hindsight README and docs: <https://github.com/vectorize-io/hindsight>,
  <https://hindsight.vectorize.io>
- Hindsight paper: <https://arxiv.org/abs/2512.12818>
- MemPalace README: <https://github.com/mempalace/mempalace>
- MemRL paper: <https://arxiv.org/abs/2601.03192> (v2, 12 Feb 2026)
- MemRL code: <https://github.com/MemTensor/MemRL>

All benchmark figures above are as reported by the respective projects on
2026-11-29. They use different datasets, metrics and backbones and should not be
compared side by side without re-running them on the same workload.
