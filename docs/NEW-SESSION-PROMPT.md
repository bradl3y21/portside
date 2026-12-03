The Edge0 engine work is done and committed — see `git log --oneline`
(a49cafb, 506f0b1, 702f728, 1f6145a) and `docs/PROMPT-ux-overhaul.md`.
Do not re-verify the old work; treat it as shipped.

Your task is the brief below. Start with section 2 (design tokens), then P0.
Commit small and often — you compact, and I want the work on disk.

=====================================================================

# Task: make llm-client look designed, and fill its feature gaps

You are working on `C:\src\portside` — a
native Rust + Slint desktop client that supervises inference servers and chats
with them. It works. It does not look or feel like a product yet.

Two jobs, in this order: **make it look good**, then **add the missing features**.
A feature that lands in an ugly shell is not done.

Read this whole file first. Sections 3 and 7 are measurements from this machine;
they are not opinions to re-litigate.

---

## 1. What exists

| piece | state |
|---|---|
| `ui/app.slint` | **one 781-line file**, 3 pages: Chat (`page == 0`), Models (`1`), Settings (`2`) |
| `src/gui.rs` | 2,000+ lines, all handlers; `apply_server_info` pushes `/health` into the UI |
| `src/server.rs` | llama.cpp + Edge0 lifecycle: spawn, adopt, `Job` object, `HealthInfo` |
| `src/edge0.rs` | Edge0 pack discovery + template rewrite (`model.json` args), 12 tests |
| `src/chat.rs` | streaming chat against `/v1/chat/completions`, tool calls |
| tests | 15 passing (`cargo test --release --offline`) |

Existing callbacks: `send`, `start-server`, `stop-server`, `pick-model`,
`refresh-models`, `clear-image`, `toggle-thought`, `toggle-web`, `new-chat`,
`open-chat`.

Existing palette (keep the accent, build a system around it):

```
bg          #0b0b0e     surface   #101014     raised #17171b / #1a1a1f
border      #1e1e24     muted     #85878e     text   #e7e8ec / #a9abb2
accent      #7c8cff     accent-hover #6a7bff
```

## 2. Design direction

The current UI reads as "developer tool with colours". Fix that without
becoming a toy.

- **One accent.** `#7c8cff` for primary action and selection only. Nothing else
  is coloured; status uses words plus a small dot, not rainbow pills.
- **Type scale, three sizes only:** 13 (body), 15 (title), 11 (meta, uppercase
  tracked +0.04em). No 12/14/16/17 mixtures.
- **Spacing on a 4 px grid:** 4 / 8 / 12 / 16 / 24. Components get 10–12 px
  padding; sections 24 px apart.
- **Radii:** 8 for inputs/buttons, 12 for cards/panels, 999 for pills.
- **States are designed, not defaulted:** hover, active, focus (2 px accent ring,
  offset 2), disabled (40% opacity, no hover), busy (spinner in the control, not
  over the content).
- **Motion budget: ≤120 ms ease-out,** and only for hover/press and
  expand/collapse. No layout animation, no parallax, no fade-ins on load.
- **No emoji as icons.** Use a glyph set drawn in Slint (the existing
  `RailButton` letters are fine if they become real icons) or short words.
- **Empty states are written, not blank.** Every panel that can be empty says
  what it is for and what to do next.
- **Density:** this is a tool used for hours. 13 px body, 32 px row height,
  1 px separators, no giant hero blocks.

Deliver a **`ui/tokens.slint`** with colours, spacing, radii and type as globals,
and consume it everywhere. A second hardcoded `#17171b` in a component is a bug.

## 3. Features, prioritised

### P0 — the client is annoying without these

1. **Stop generation.** A visible Stop while streaming; `Esc` also stops. Must
   cancel the HTTP stream, not just hide the text.
2. **Per-turn stats.** Under each answer: tokens, tok/s, time-to-first-token,
   and context used as `used / max (xx%)`. The engine already returns
   `usage`; `/health` gives `max_context`.
3. **Context meter.** A thin bar in the composer showing fill relative to
   `max_context`, turning accent → amber at 70% and red at 90%, with the
   compaction note. This is the single most useful thing in the whole app: Edge0
   costs minutes per turn past ~50k, and users currently cannot see why.
4. **Server strip.** Always visible: engine (`llama.cpp` / `edge0` / `strata`),
   model id, context, `spawned` or `adopted`, free VRAM, and Start/Stop. Nothing
   guessed: all of it comes from `/health` and the process table.
5. **Errors are events, not silence.** Any non-2xx, timeout or engine death shows
   a dismissible row in the transcript with the status, the first line of the
   body, and a Retry that re-sends the same turn.
6. **Keyboard:** `Enter` send, `Shift+Enter` newline, `Esc` stop, `Ctrl+K` model
   picker, `Ctrl+N` new chat, `Ctrl+L` clear transcript.

### P1 — what makes it feel finished

7. **Conversation sidebar.** List, rename, delete, search; newest first; shows
   last-message time and model. Chats already persist (`store.rs`).
8. **Code blocks with copy.** Fenced blocks get a header with language and a copy
   button; monospace `ui/app.slint`-independent style; horizontal scroll rather
   than wrapping.
9. **Tool calls as cards.** Name + primary argument on one line, expandable body
   for arguments and result, status dot (running / ok / error). Currently tool
   calls are the weakest part of the transcript.
10. **Reasoning, collapsible with a count.** It exists; give it `Thought for N
    tokens · 4.2 s` and remember the collapsed state per conversation.
11. **Model picker with engine badges.** Group by engine, show context and params
    from the pack (`edge0.rs` already parses them), mark the one that is running,
    and make it searchable — the list is already ~20 entries.
12. **Settings grouped per engine**, with validation: numbers clamp, empty means
    "leave the template alone", and a note that changing them rewrites
    `model.json` (with the `.orig` snapshot as the undo).

### P2 — worth it if the rest is solid

13. **Log pane.** Show the front-end log the client already captures. Be honest
    about the engine's own stderr: `edge0-infer` discards it, so a pane labelled
    "engine log" that is empty is worse than no pane.
14. **Theme + font size**, persisted; a light theme only if it is genuinely
    designed, not inverted colours.
15. **Export conversation** as Markdown with the reasoning and tool calls
    included or excluded by a toggle.
16. **Drag-and-drop paths**: dropping a folder with `model.json` selects that
    pack; dropping a `.gguf` selects that model.

## 4. Screens to design

- **Chat:** rail or tabs (your call), transcript, composer with context meter,
  server strip, per-answer stats.
- **Models:** table or cards — name, engine, params, context, size on disk, and a
  single primary action. Search + filter by engine.
- **Settings:** sections per engine, the server lifecycle controls, and the
  workspace/tool paths. Each field says what it does, not just its name.

## 5. Acceptance tests

```powershell
cargo build --release --offline
cargo test  --release --offline          # 15 pass today; keep them passing

# Edge0 must still be adoptable, with nothing spawned
Get-Process llama-server                 # expect: none
Invoke-RestMethod http://127.0.0.1:8000/health
```

- Start a chat against Edge0, stop mid-stream with `Esc`, and the turn ends
  without leaving a spinner.
- The context meter tracks a real 20k-token conversation.
- Killing the engine mid-turn produces an error row with Retry, not a hang.
- Every interactive element has a visible focus ring and a hover state.
- No hardcoded colours outside `ui/tokens.slint`.

## 6. Then use your own judgement

After P0/P1, review the app as a designer would and tell us what is wrong with
it. You may disagree with this brief. For each idea: cost, payoff, and what you
would drop to pay for it. Rank them.

Candidate areas — or name something better:

- Is a left rail the right navigation for 3 pages, or is a single scrolling
  workspace with a command palette better?
- The transcript is the product. Should it carry more chrome (avatars, role
  labels, timestamps) or less?
- Should the composer be a single line that grows, or a fixed box?
- Where should model/engine switching live: a header control, or the sidebar?
- Is a per-message "regenerate" worth the state it costs?

## 7. Traps (measured on this machine)

- **Do not time HTTP with `Invoke-RestMethod`.** It stalls 10–20 s per call
  against `127.0.0.1:8000` (WinHTTP/proxy). Use `curl.exe`, or the app's own
  client. Every wall-clock number produced with `Invoke-RestMethod` is wrong.
- **Edge0's `/health` is richer than llama.cpp's:** `{status, max_context,
  model, images, loaded, service}`. `images:false` means no vision — gate the
  affordances rather than failing at send. Unknown must not be read as "no" for
  llama.cpp.
- **`edge0-infer` discards the engine's stderr.** Only the front-end log exists.
  Do not promise an engine log you cannot produce.
- **The pack's `model.json` is the launch template.** `--strata-arg` is refused
  for any flag the template already sets, so settings must be written into the
  file. Never emit a bare flag with no value: the engine prints usage and exits 1.
  Keep the `.orig` snapshot and preserve key order.
- **The engine reserves ~56 GB of commit at 128k context.** Do not raise the
  context default. The window is 131072 and the KV is int8 for a reason.
- **Edge0 leaves tokens on the table when told to "manage context".** It stops
  at "88% used" when it is at 20% and writes handoff reports. Do not put
  context-budget language in any prompt the client sends; compaction is the
  harness's job.

## 8. Rules

- Native Windows, Slint only. No webview, no Electron, no embedded browser.
- Keep the llama.cpp path working at every commit. It is the daily driver.
- One `app.slint` is the problem, not the goal: split into components under
  `ui/` (`tokens.slint`, `chat.slint`, `models.slint`, `settings.slint`,
  `components.slint`). Keep the build fast; Slint compile time is real.
- Small commits, each one buildable. State what you verified and what you only
  reasoned about.
- Do not touch model files, and do not move or copy the Edge0 pack.
