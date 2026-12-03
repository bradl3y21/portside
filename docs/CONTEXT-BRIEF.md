# Context brief — llm-client (verified facts, 2026-11-25)

Produced by direct inspection, not by a model. Every line number was read from
the working tree at the time of writing. Verify before editing anything that
matters — the tree has changed twice today.

## 1. File map

| file | lines | owns |
|---|---:|---|
| `src/gui.rs` | 2713 | every callback handler, streaming updates, `apply_server_info` |
| `src/server.rs` | 638 | llama.cpp/Edge0 process lifecycle, `health()`, `HealthInfo`, job object |
| `src/chat.rs` | 529 | `Msg`, streamed chat, tool calls, reasoning, usage |
| `src/edge0.rs` | 449 | pack discovery + `model.json` template rewrite (12 tests) |
| `src/main.rs` | 693 | CLI, subcommands |
| `src/winimg.rs` | 361 | image paste/drag |
| `src/search.rs` | 321 | web search |
| `src/gguf.rs` | 316 | GGUF inspection |
| `src/torrent.rs` | 300 | torrent search |
| `src/dl.rs` | 213 | downloads |
| `src/hf.rs` | 102 | HF helpers |
| `src/store.rs` | 92 | chat persistence |
| `src/util.rs` | 63 | helpers |
| `src/settings.rs` | 52 | settings struct + load/save |
| `ui/app.slint` | 930 | the entire UI in one file |

## 2. Slint UI

Three pages by index: `0` chat, `1` models, `2` settings.

Callbacks and their handlers in `gui.rs`:

| callback | gui.rs |
|---|---:|
| `refresh-models` | 729 |
| `pick-model` | 736 |
| `start-server` | 796 |
| `stop-server` | 1120 |
| `new-chat` | 1182 |
| `open-chat` | 1203 |
| `send` | 1285 |
| `toggle-thought` | 2172 |
| `toggle-web` | 2189 |
| `clear-image` | 2202 |

Already present in the UI (do not rebuild these): a chats list
(`in-out property <[ChatRow]> chats`, app.slint:327), a streaming stop
affordance (app.slint:370), a stats line with `speed … tok/s`
(app.slint:508), and the real context denominator from `/health`
(app.slint:354).

**Broken reference:** app.slint:508 uses `Tokens.mu`, but there is **no
`global Tokens`** anywhere in the file. Confirm with a build before starting —
the tree may not compile.

## 3. Visual system as it exists

No token layer. Colours are literals spread through the file: a dark base
(`#0b0b0e`, `#101014`, `#17171b`, `#1a1a1f`), borders `#1e1e24`, muted text
`#85878e`/`#a9abb2`, primary text `#e7e8ec`, accent `#7c8cff` with hover
`#6a7bff`, disabled `#232329`. Font sizes in use: 13 and 15 (plus smaller meta
text). Radii and spacing are ad hoc.

## 4. Chat path

`chat.rs` defines `Msg` with `tool_calls: Option<serde_json::Value>` (line 29)
and a persisted `reasoning: String` (line 35); `assistant_tool_calls()` is at
line 72. Usage/timings arrive on the stream and feed the stats line.

## 5. Server / engine

`HealthInfo` at `server.rs:250`: `status`, `max_context`, `model`,
`images: Option<bool>`, `loaded`, `service`, `api_key`, `image_generation`.
`health(port)` at `server.rs:226`. `apply_server_info` at `gui.rs:181` pushes
those fields into the UI. Spawn-vs-adopt: `gui.rs:863` checks
`server::health(port)` and sets `adopted` (true at 864, false at 885).

## 6. Tests

15 total: 12 in `edge0.rs` (lines 306, 316, 324, 331, 343, 354, 361, 378, 390,
401, 418, 437) and 3 in `gui.rs` (2692, 2698, 2708 — the `vision_for` truth
table).

## 7. Gaps against the UX brief

| item | state |
|---|---|
| design tokens | **missing** — no `Tokens` global, and one reference to it is broken |
| context meter | to verify — context denominator exists, a fill bar does not |
| stop generation | affordance exists (app.slint:370); confirm it cancels the stream |
| per-turn token stats | partial — `stats: string` struct field exists |
| conversation sidebar | exists — `chats` list + `open-chat`/`new-chat` |
| code-block copy button | **missing** |
| tool-call cards | to verify — `tool_calls` is stored raw |
| model picker search | **missing** |
| error rows with retry | **missing** |

Start by running `cargo build --release --offline` and fixing whatever it
reports. Then do the token layer, then the missing rows.
