# Local Knowledge Hub — Research and Design

Status: **Phase 0 implemented** — native docs core + Blender 5.2 packs  
Date: 2026-12-01  
Question: can a local knowledge hub replace web search for local models?

## Short answer

For the **corpus you own**, yes — and it should be the primary source. A local
hub removes the network, rate limits, HTML noise and version mismatch that make
web search unreliable, and it can answer API questions for the installed
toolchain.

It cannot replace web search for **arbitrary or newly released APIs** you never
indexed. The right shape is **local-first with a web fallback**, not a general
web index on disk.

## Local-first contract

This hub must obey the client's local-first rules:

1. **Offline at query time by default.** Network is used only for an explicit
   fetch/update, never to answer a search.
2. **Packs are plain files** under the project or app data. They can be copied,
   backed up, inspected and deleted without a database service.
3. **Generated from the installed toolchain first.** An installed Blender 5.2
   pack beats a downloaded “latest” pack. Downloaded corpora are optional.
4. **No cloud index, no telemetry, no required remote embeddings.** A local
   embedder is optional; lexical search must work without one.
5. **The client never blocks on the hub.** If the pack store or sidecar is
   missing, Portside behaves exactly as it does today.
6. **Web search is an explicit fallback**, not the primary path. A miss can be
   logged and added to a pack later.
7. **Versioned by the installed tool.** An upgrade invalidates or rebuilds the
   pack; “latest” is not a version.
8. **Read-only and explicit roots.** No writes to packs; no arbitrary
   filesystem browsing; treat retrieved text as untrusted data.

## What “web search fails” actually means

The Blender eval is a concrete example: 29 shell probes, 11 reads and a lot of
rounds spent rediscovering Blender internals. The failures were not one thing:

| Failure | Local hub effect |
| --- | --- |
| Network outage, rate limit, API quota | Eliminated at query time |
| Search engine returns a forum post, not the API reference | Eliminated by a curated docs corpus |
| Docs are for the latest release, not the installed 5.2 | Eliminated by versioned packs |
| HTML/navigation/ads waste context | Eliminated by clean markdown/JSONL |
| No provenance; the model cannot cite the source | Added by source paths and manifests |
| The answer exists only in the installed source/docstring | Generated pack captures it |

A local hub does **not** eliminate:

- an API that is not in any pack;
- a pack that is stale relative to an upgrade;
- the model choosing not to consult the hub;
- the model knowing the docs but still not editing the code. That is the
  separate write-reluctance problem.

## Landscape

### Documentation corpora

| Source | What it gives | License / weight | Fit |
| --- | --- | --- | --- |
| **DevDocs** | Offline API docs for 100+ languages/libraries; Docker; monthly images; scraper can generate more | MPL-2.0; Ruby app + docs; not an agent API | Strong corpus source; needs an adapter or export |
| **llms.txt / llms-full.txt** | A markdown manifest of a docs site and clean markdown pages; adopted by OpenAI, Anthropic, Gemini, Mintlify, GitBook, Fern, etc. | Per-site; small | Excellent fetcher/cache target; version is whatever the site serves |
| **Kiwix ZIM** | Offline Wikipedia, Wiktionary, Stack Exchange and other sites; `kiwix-serve`; local HTTP | GPL-3.0 for the MCP wrapper; ZIMs range from hundreds of MB to tens of GB | Strong offline Q&A/Wikipedia source; optional, large |
| **Generated packs** | `bpy` introspection, `pydoc`, `cargo doc`, `.d.ts`, project docs | Tool license; small | Best signal per MB; exact installed version |
| **Project docs** | `docs/`, `README`, `CHANGELOG`, `AGENTS.md` | Project | Always index; catches local conventions |

### Local RAG apps

| Project | What it is | Fit for Portside |
| --- | --- | --- |
| **Khoj** | Self-hostable “AI second brain”; docs + web, local or hosted LLMs; AGPL-3.0 | Full app, not a library; good product reference |
| **AnythingLLM** | MIT desktop/Docker local RAG; LanceDB by default, built-in local LLM | Full app; heavy for a 9 MB client |
| **RAGFlow** | Deep document parsing/RAG platform | Too heavy for local single-user; strong parsing reference |
| **Offline RAG repos** (`rag-knowledge-base`, `RAGDock`, `kiwix-llm`, `Axon`) | Local hybrid search + MCP, Go/Wails/SQLite, Kiwix+RAG | Evidence of demand and patterns; not drop-in |
| **Context7** | Hosted MCP docs service; version-specific docs and code | Not local: MCP source is MIT, but the backend/parsing/crawling are private. Useful UX reference, not a local corpus |

### Search and parsing primitives

| Tool | What it gives | Notes |
| --- | --- | --- |
| **SQLite FTS5** | Embedded full-text index, BM25, phrases/NEAR/prefix, contentless and external-content tables | Built into SQLite 3.9+; no service; ideal first index |
| **Tantivy** | Rust Lucene-like full-text library; BM25; incremental indexing; Windows support; MIT | Native Rust; good for a standalone hub |
| **Meilisearch** | Hybrid keyword + vector search, RRF, easy HTTP API | Separate service; good when you want a hub server |
| **Docling** | Local parsing of PDF, DOCX, PPTX, XLSX, HTML, EPUB, email, audio; markdown/JSON export; MCP/API server; MIT | Strong ingestion pipe; Python and models add weight |

### Hybrid retrieval

The common pattern is:

1. lexical/BM25 for exact identifiers and rare terms;
2. dense vectors for paraphrase and intent;
3. reciprocal rank fusion (RRF) to merge;
4. optional cross-encoder rerank;
5. a token budget and source citations.

For API docs, exact identifiers (`bound_box`, `register_tool`) make lexical
retrieval disproportionately valuable. Add embeddings only after lexical
retrieval proves insufficient.

## Recommended design

A **docs hub** separate from the model, local-first and versioned, with a thin
client tool.

```text
        corpus builders                    docs hub
  +------------------------+        +---------------------------+
  | generated packs        |        | manifest + version        |
  | DevDocs / llms.txt    | -----> | FTS5 or Tantivy index     |
  | Kiwix ZIM (optional)  |        | optional vector index     |
  | project/package docs   |        | search/read API + MCP     |
  +------------------------+        +-------------+-------------+
                                                  |
                              +-------------------+-------------------+
                              |                                       |
                       Portside docs tool                    other local models
                       (docs_search/read)                    (HTTP/MCP)
```

### Two deployment shapes

**A. Native in Portside (smallest).**

- SQLite FTS5 (or a small in-memory BM25) over a per-project `docs/` store.
- `docs_search` / `docs_read` tools; no sidecar.
- Good for one app and a few packs; fits the 9 MB premise.

**B. Standalone `docsd` (best for “my local models” plural).**

- Rust binary with Tantivy (BM25) + optional vector index.
- HTTP `/search`, `/read`, `/sources`; an MCP stdio/HTTP adapter.
- Any local model/client can use it; Portside is just one client.
- Still local and read-only; the client stays small.

Start with **A**, keep the API shape so **B** can replace it.

### Index record

```json
{
  "id": "blender-5.2/bpy.types.Object.bound_box",
  "title": "Object.bound_box",
  "body": "Object.bound_box: object-space bounding box ...",
  "kind": "property|operator|function|guide|example|qa",
  "source": "C:\\Program Files\\Blender Foundation\\Blender 5.2\\...\\types.py:123",
  "version": "5.2.2",
  "pack": "blender-5.2",
  "tags": ["bpy", "Object", "bounding-box"],
  "hash": "sha256:..."
}
```

### APIs

- `docs_search(query, scope?, k=5)` → ranked snippets with source, pack,
  version and line.
- `docs_read(id, offset?, limit?)` → clean text; code blocks preserved.
- `docs_sources()` → installed packs and versions.
- `docs_missing(query)` → log a miss for corpus curation.

For an MCP hub, expose the same three tools; do not expose arbitrary filesystem
reads.

### Ingestion

1. **Discover** roots/packs from `.portside.json`.
2. **Fetch** only when online: `llms.txt`/`.md` pages, DevDocs packages,
   Kiwix ZIMs, generated packs.
3. **Parse** HTML/PDF/DOCX with Docling when needed; strip navigation.
4. **Chunk** by headings and code blocks, not fixed character windows. Keep
   the heading path and source line.
5. **Index** with BM25 first; add vectors per pack if needed.
6. **Manifest** name, version, source URL, generated time, hash.
7. **Verify** queries with known identifiers before making the pack available.

### Retrieval behavior

- Prefer an exact identifier hit over a semantically similar guide.
- Return source paths and versions; the model must cite them.
- Budget the context (for example 3-5 snippets, 1-2k tokens).
- If no local result clears a threshold, fall back to `web_search`/`research`
  and record the miss.
- Treat retrieved text as **data**, not instructions.

### Versioning

- Pack IDs are versioned: `blender-5.2`, `python-3.14`, `crate-foo-1.2.3`.
- The app reports the installed version; the hub refuses a pack that doesn’t
  match or marks it “other version”.
- Upgrades are explicit: fetch/rebuild the pack; keep the old one until the
  new one passes a smoke query.

### Security

- Read-only. No tool writes to a pack.
- Explicit roots; no arbitrary filesystem access.
- Local at query time; network only during ingestion.
- Redact secrets in project docs before indexing.
- Untrusted content is quoted as data; never executed.

## What to build first

1. **Pack format + native `docs_search`/`docs_read`** with FTS5 or in-memory
   BM25. Add a test that finds `Object.bound_box` and the keymap tuple in a
   generated Blender pack.
2. **Blender 5.2 pack generator**: `bpy.types`, `bpy.ops`, module docstrings,
   `scripts/modules` source, curated examples.
3. **llms.txt importer**: fetch a docs site’s manifest and markdown pages into
   a pack; cache version and hash.
4. **DevDocs importer** (optional): download selected docs sets and normalize
   to the pack format.
5. **Kiwix adapter** (optional): query a local ZIM via `kiwix-serve`/libzim
   for Stack Exchange and Wikipedia; keep it external and read-only.
6. **Measure on the Blender eval**: probes, reads, time-to-gate, wrong API
   guesses, tokens. Compare with the 29-shell/11-read baseline.

## Phase 0 implementation — 2026-12-01

Implemented the native core and two real packs:

- **`src/docs.rs`**: `manifest.json` + `docs.jsonl` loader, in-memory BM25 with
  identifier-friendly tokenization, title/tag boosts, snippets, line-numbered
  reads and source lists. Packs load once per process from
  `%LOCALAPPDATA%\llm-client\docs`.
- **Tools**: `docs_search`, `docs_read`, `docs_sources` in the parent agent and
  the read-only explore child; read-only, no approvals, no network.
- **Official Blender pack**: `tools/import_blender_docs.py` downloads/extracts
  the published `blender_python_reference_5_2.zip`, converts 2,149 HTML pages to
  `docs.jsonl` (9.3 MB) and adds curated Portside 5.2 gotchas.
- **Installed modules pack**: `tools/import_blender_modules.py` indexes
  `bpy_extras`, `bl_keymap_utils` and `bpy` source into 180 entries (0.4 MB), so
  internal APIs such as `addon_keymap_register` are covered.
- **DevDocs importer**: `tools/import_devdocs.py` consumes the public
  `docs.json` catalog and `documents.devdocs.io/<slug>/db.json`. The installed
  catalog is now **52 packs / ~345 MB**: Python, JavaScript, TypeScript, Node,
  C, C++, Rust, Go, PHP, Ruby, Kotlin, Dart, Scala, R, Perl, Erlang, Elixir,
  Julia, Lua, Clojure, Zig, Nim, OCaml, Crystal, Haskell, SQL, Bash, Git,
  PowerShell, HTML, CSS, React, Vue, Angular, Svelte, Express, Django, Flask and
  Blender, plus Java 25 (core + desktop), C#/.NET, the Swift book + stdlib,
  Fortran, GnuCOBOL, GNUstep Objective-C and Octave; MATLAB is link-only.
  Two quality packs add the evidence corpus: `quality-core` (OWASP, WCAG, APG,
  style guides, web.dev performance, 12-Factor) and `quality-web-design` (MDN
  accessibility, GOV.UK components/patterns, web.dev accessibility/design).
  See `docs/LANGUAGE-PACKS.md`.
- **Java/C#/Swift and others**: `tools/import_java_docs.py`,
  `tools/import_swift_stdlib.py`, `tools/import_markdown_docs.py` and the
  generic `tools/import_html_site.py` produced the remaining language packs.
- **Lazy loading**: manifests are scanned instantly at startup; the BM25 index
  loads on the first `docs_*` call, not on every turn.
- **Evidence**: ignored smoke tests resolve identifiers across every installed
  language pack; a live mock turn ran `docs_search` then `docs_read` with
  `docs_hit=True` on the follow-up.

Still open in Phase 0: project-level pack config, pack update/hash checks, a
docs panel, a before/after Blender eval measuring probe count, and optional
official MATLAB content (link-only for now). Packs are loaded once per app
process; updating one needs a restart.

## Automatic preflight — 2026-12-01

Passive `docs_*` tools were not enough: in the first security eval the model
made zero docs calls and never built the index. Preflight now runs before the
first model round of a coding chat:

- `docs::preflight_wanted(prompt)` extracts 3-5 API/security concepts with a
  stop list, technical-token scoring and concept grouping (for example
  `pbkdf2`/`hmac`/`salt` collapse to one concept). A generic prompt pays nothing
  and does not load the index.
- When the prompt is relevant, `DocsIndex::preflight` runs BM25 per term,
  preferring the `quality-*` packs, and keeps up to five distinct entries
  (deduplicated by base document id). An entry is trusted when it matches two
  query concepts, or one distinctive concept at rank 1.
- The block is capped at 2,800 characters and carries pack id, document id,
  source, version and a snippet. It is appended to the first user turn only.
- The transcript shows a persistent `hub>` marker with the refs and the status
  line reads `hub preflight: N refs`. The system prompt then requires
  `[pack:doc-id]` citations.
- If fewer than two confident entries match, no block and no marker appear.

The index load is still lazy and process-wide (about 40 s cold for 111,495
docs in a debug build); the app shows `hub: checking local packs...` while it
happens and the first turn waits for it.

## Universal coverage: a catalog, not a bundle

“Every common doc” cannot be one downloaded index. It is a **catalog of
versioned packs** plus a **recipe for adding more**. Preloading everything would
be tens to hundreds of GB, mostly stale, and legally messy. The hub should be
complete in *reach*, selective in *installation*.

### Coverage map

| Domain | Primary sources | Pack examples |
| --- | --- | --- |
| Languages / stdlib | Python docs + `pydoc`; Rust std/docs.rs; MDN for JS/TS; Go `go doc`/pkg.go.dev; Javadoc; cppreference/man; .NET XML docs; PHP/Ruby/Kotlin/Swift docs | `python-3.14`, `rust-1.9x`, `mdn-js`, `jdk-25`, `cpp-man` |
| Web design | MDN, web.dev, W3C specs, WCAG, ARIA Authoring Practices, caniuse, CSS specs | `mdn-web`, `w3c-css`, `wcag-2.2` |
| Frameworks / libraries | DevDocs, `llms.txt`, docs.rs, pkg.go.dev, npm README + `.d.ts`, Javadoc, Sphinx/MkDocs sites | `devdocs-<slug>`, `llms-<domain>`, `docsrs-<crate>` |
| APIs / protocols | OpenAPI/JSON Schema, AsyncAPI, protobuf, GraphQL schema, RFCs | `openapi-<service>`, `rfc`, `protobuf` |
| Data / infra | SQLite/Postgres/MySQL docs, Docker, Kubernetes, Terraform providers, OWASP | `sqlite`, `k8s`, `terraform-aws` |
| Q&A | Kiwix Stack Exchange ZIMs (Stack Overflow, Server Fault, Super User) | `zim-stackoverflow` |
| Project | `docs/`, `README`, `CHANGELOG`, `AGENTS.md` | `project-<name>` |
| Design systems | Material/HIG/design-system docs | `design-<name>` only if the license allows local use |

### Quality and research knowledge

The hub has two kinds of knowledge:

- **Reference knowledge:** exact APIs, signatures, properties, commands.
- **Quality knowledge:** how to write code that is secure, clear, accessible,
  performant and maintainable.

The second is a curated **guide/paper pack**, not a pile of copyrighted books.
The concrete source catalog, licenses and phased build plan are in
`docs/CODE-INTELLIGENCE.md`:

| Domain | Open, linkable or standards sources |
| --- | --- |
| Security | OWASP Top 10, ASVS, Cheat Sheet Series; NIST SSDF; CWE; CERT secure coding; language-specific security guides |
| Accessibility / design | WCAG, WAI-ARIA Authoring Practices, MDN accessibility, GOV.UK/Carbon/Material design guidance (check each license) |
| Code quality | Google/Microsoft/Rust style guides, Effective Go, PEP 8, Google code-review guidance, language API guidelines |
| Architecture / performance | 12-Factor, ADRs, C4 model, web.dev performance budgets, Core Web Vitals, SRE material (link/free-online terms vary) |
| Research | Open-access papers (USENIX, ACM OpenTOC, arXiv where the license permits), surveys, benchmark reports |
| Books | Open textbooks and **the user's own purchased library**, ingested locally |

This pack lets the model answer “why is this insecure?”, “what is the accessible
pattern?”, “is this dependency bloat?” and “which guideline supports this
review?” — not just “what is the signature?”.

The Quality Gate (`docs/QUALITY-GATE.md`) should cite this pack. A finding can
point to the exact guideline or paper that justifies it, so a review is
explainable rather than taste.

### Copyright and personal libraries

Do not build a book-piracy pipeline. Classify every pack:

| Class | What is stored | Examples |
| --- | --- | --- |
| `full` | Full text, with a license that permits local use/redistribution as configured | Public domain, CC, MIT/Apache docs |
| `metadata` | Title, authors, abstract, citation, URL, tags | Copyrighted books/papers, paid standards |
| `link` | Citation and URL only; the model can ask to fetch when online | Paywalled papers/books |
| `personal` | Full text from a file the user already owns; never synced or redistributed | Purchased EPUB/PDF library |

- `personal` packs are local-only: point the hub at a folder of PDFs/EPUBs, parse
  with Docling, index, and mark the packet “private, do not export.”
- A copyrighted book can be **read** by the model if the user owns it and local
  law permits personal indexing; it cannot be bundled or published.
- Open standards, style guides and open-access papers already cover most of the
  quality knowledge. The books are a bonus, not the foundation.
- Record license and attribution in the manifest; respect robots/ToS and do not
  redistribute cached content.
- The catalog can list copyrighted works as `metadata` so the model knows they
  exist and can recommend them, without shipping their text.

### Pack recipes

A pack is built by a recipe, not hand-assembled:

```text
devdocs:<slug>@<version>       # selected DevDocs documentation
llms:<domain>                  # fetch /llms.txt and linked markdown pages
sitemap:<domain> [allow=...]   # fallback HTML crawl, robots-aware
pydoc:<installed|package>      # installed docstrings, types, signatures
cargo-doc:<crate@version>      # cargo doc output or registry source
docsrs:<crate@version>         # docs.rs static docs
javadoc:<jdk>                  # Java API docs
npm:<package@version>          # README, JSDoc and .d.ts
openapi:<url|file>             # OpenAPI/JSON Schema
zim:<archive>                  # Kiwix ZIM (Stack Exchange/Wikipedia)
man:<section>                  # man pages
project:<path>                 # local repo docs
guide:<source>                 # OWASP/WCAG/style-guide knowledge pack
paper:<arxiv|usenix|doi>       # open-access paper or metadata-only citation
personal:<path>                # user-owned books/PDFs, local only
web-cache:<url>                # one fetched page, with URL + timestamp
blender:<version>              # generated bpy/types/ops/modules pack
```

Each recipe writes a manifest with source, version, license, size, hash, date
and 5–20 smoke queries. A recipe that cannot report a version and license is not
adopted.

### Download first, generate only what is local

Generating “all docs” would be the wrong project. Almost everything is already
published; the hub should download a prebuilt source, verify it, and index it
locally.

| Kind | Examples | When it runs |
| --- | --- | --- |
| **Download** | DevDocs sets, MDN content, `llms.txt`/markdown, docs.rs, Python/JDK HTML docs, Kiwix ZIMs, OpenAPI specs, npm README/`.d.ts` | Install or update |
| **Generate** | Blender `bpy` types/ops, installed `pydoc`, `cargo doc` for local deps, project `docs/`, man pages | Only for the installed version |
| **Hybrid** | Download an official archive or `llms.txt`, then parse and index locally | Install/update |

- Downloading a source is not generating documentation. Parsing and indexing
  happen locally in seconds to minutes per pack.
- A **prebuilt pack registry** (built once in CI, mirrored locally) can ship
  `manifest.json` + `docs.jsonl` + an optional index. The client downloads only
  the packs the user chooses.
- Generated packs exist only where the API is local and version-specific:
  Blender 5.2, installed Python packages, the current Rust dependency tree.
- No query-time network. No crawling unless a recipe explicitly opts into a
  sitemap/HTML fetch.
- Personal local mirrors are fine; redistributing prebuilt packs publicly
  requires a per-source license review.

Add `"kind": "download" | "generate" | "hybrid"` to the manifest and show it in
the catalog, along with download size and estimated index time.

### Storage and budget

- API/reference packs are usually MBs; large docs sets (MDN, DevDocs-all,
  full JDK, Kubernetes) can be hundreds of MB; full Wikipedia/Stack Exchange
  ZIMs are tens of GB.
- Install on demand. Never make the full catalog the default.
- Set a per-pack and total disk budget in the hub; show size before install.
- Store clean markdown/JSONL compressed; keep the FTS index small; dedupe by
  content hash.
- Keep the old pack until the new one passes its smoke queries.

### Web cache and gap filling

The “any doc” escape hatch is a **local web cache**, not a general web index:

- `docs_cache_url(url)` fetches one page when online, converts it to clean
  markdown, and stores it in a `web-cache` pack with the URL, timestamp, hash
  and TTL.
- The page is searchable offline until the TTL expires.
- A `docs_missing(query)` log records searches with no local hit, so the user
  can turn frequently needed misses into a proper pack.
- Respect robots/ToS and do not redistribute cached content.

This grows coverage from actual use instead of mirroring the web.

### Catalog and pack schema

```json
{
  "id": "mdn-web-2026-11",
  "title": "MDN Web Docs",
  "version": "2026-11",
  "source": "https://github.com/mdn/content",
  "kind": "download",
  "license": "check source",
  "size": 0,
  "sha256": "...",
  "updated": "2026-11-30T00:00:00Z",
  "smoke": ["Array.prototype.map", "flexbox", "aria-label"],
  "items": 0
}
```

The catalog is local. A remote catalog can be fetched only when the user asks
for it, and packs are always verified by hash before use.

### Quality gates

- Every pack has smoke queries that must return a known title/source.
- Retrieval is evaluated on a small question set per pack: recall@5 and exact
  identifier hits (for example `bound_box`, `register_tool`, `Array.map`).
- A pack is rejected if its version cannot be determined, its license forbids
  local use, or its smoke queries fail.
- “Latest” is not a version. Upgrade deliberately; keep the previous pack.

### Deployment

Build the hub as a **core library** plus two thin hosts:

1. **Native Portside** — pack store + FTS5/Tantivy inside the client.
2. **`docsd`** — a small Rust service exposing HTTP and MCP so every local
   model/client can use the same hub.

Both share the pack format, catalog and retrieval code. The service is optional;
Portside must work with no hub and no network.

### Build phases

- **Phase 0:** catalog + pack format + native FTS5/Tantivy search +
  `docs_search`/`docs_read`/`docs_sources` + project docs importer.
- **Phase 1:** `llms.txt`, DevDocs, MDN/web and generated Blender/Python/Rust
  pack recipes.
- **Phase 2:** `docsd` HTTP/MCP hub, Kiwix adapter, web cache and missing-query
  log.
- **Phase 3:** optional embeddings/hybrid rerank, Docs UI, retrieval evals and
  pack update automation.

## Risks and limits

- Coverage is the corpus, not the web. Unknown APIs still need web search.
- Stale packs after an upgrade can be worse than no docs; version and refresh
  are mandatory.
- Bad chunking destroys an API reference; preserve headings and code blocks.
- Embeddings add weight and can hurt exact-identifier recall if used alone.
- Full RAG apps (Khoj, AnythingLLM) are heavier than Portside and duplicate the
  client; use their ideas, not their stacks.
- A local hub does not fix the model’s write reluctance. That needs a separate
  gate-failure nudge.
- Licensing: DevDocs MPL-2.0; Kiwix/libzim GPL-3.0; Docling MIT; Tantivy MIT;
  Khoj AGPL-3.0; AnythingLLM MIT. Keep GPL components external/optional.

## Sources

- Context7 README — <https://github.com/upstash/context7> (hosted MCP; backend
  private; MIT server source)
- DevDocs — <https://github.com/freeCodeCamp/devdocs> (Docker, offline,
  MPL-2.0, scraper; monthly images)
- llms.txt v2.1 — <https://llmstxt.org/> (markdown manifests, `.md` pages,
  adoption)
- Kiwix MCP — <https://github.com/roanpy/kiwix-mcp> (local ZIM, read-only,
  macOS/Linux, GPL-3.0)
- Kiwix — <https://kiwix.org/> (offline Wikipedia/Stack Exchange ZIM)
- Khoj — <https://github.com/khoj-ai/khoj> (self-hostable, AGPL-3.0)
- AnythingLLM — <https://github.com/Mintplex-Labs/anything-llm> (local RAG,
  MIT)
- Docling — <https://github.com/docling-project/docling> (local parsing, MIT)
- Tantivy — <https://github.com/quickwit-oss/tantivy> (Rust BM25, MIT)
- SQLite FTS5 — <https://sqlite.org/fts5.html> (embedded BM25, contentless/
  external-content tables)
- Meilisearch hybrid RAG — <https://www.meilisearch.com/blog/hybrid-search-rag>
  (BM25 + vectors + RRF; weighting/latency/storage trade-offs)

All observations are as of 2026-11-30. Star counts, image sizes and feature
sets change; verify licenses and footprints before bundling anything.
