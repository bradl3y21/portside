# UI pass - Portside (Edge implements + judges)

Project: `C:\src\portside`

You have image input. Vision costs ~16 s per screenshot — use it to judge what changed, not to guess. Do not describe the UI as good/clean/improved unless you looked at a screenshot in that turn. If a screenshot comes out black or shows another window, say so, retry once, and do not pretend it worked.

This is a **visual pass, not a feature pass**. Do not change callbacks, chat behaviour, server code, `model.json`, or anything under `src/` unless a property is genuinely missing. Do not delete saved chats.

## What already exists — do not rebuild

- Token system: `ui/tokens.slint:10` exports `Tokens` (22 colours) plus `Space`, `Radius`, `Type`. `ui/app.slint` has **0 raw hex colours** and 109 `Tokens.*` references. Keep it that way.
- Context meter, session stats line, sidebar, chat list all exist and work.
- `ui/app.slint` is ~930 lines; `ui/tokens.slint` is ~86 lines.

## Changes, in order

### 1. Delete the duplicate Start/Stop
`ui/app.slint:512-513` is a second Start/Stop row in the top centre. The real one is the session footer at `ui/app.slint:589-594`. Delete the top row and the status text that sits beside it; keep the footer one untouched.

### 2. Empty state into the column
`ui/app.slint:608-621` centres "No conversation yet" in the whole window. Put it on the same 860 px axis as the composer: headline 20 px, one supporting line at 13 px in `Tokens.text-secondary`. Add `headline: 20px` to the `Type` global in `ui/tokens.slint`.

### 3. Composer as a card
`ui/app.slint:713-769`. Width capped at 860 px, background `Tokens.surface`, 1 px `Tokens.border-input`, `Radius.card`, padding `Space.x12`, placeholder in `Tokens.text-secondary`. Send button: `Tokens.accent` fill, `Tokens.accent-hover` on hover, `Tokens.accent-on` for the glyph. Keep the `ctx-fill` bar under it where it is; do not move it.

### 4. Sidebar hierarchy
Section labels at `ui/app.slint:462` and `:468` use `Tokens.muted-strong` (#6a6c73) at 11 px — barely readable on `Tokens.bg`. Switch to `Tokens.text-secondary` (#a9abb2). Chat rows (`:476`): 32 px tall, `Tokens.hover` on hover, `Tokens.active` when selected, mark the open chat with `Tokens.accent`.

### 5. Contrast floor
No text may use `Tokens.faint` (#4f5158, ~2.6:1 on background). The darkest colour allowed for text is `Tokens.muted` (#85878e); faint stays for hairlines only.

### 6. Spacing rhythm
Padding and gaps only from `Space.x4`, `Space.x8`, `Space.x12`, `Space.x16`, `Space.x24`. Replace ad-hoc px values you touch. Keep composer, empty state, and message column on one 860 px axis.

## Loop

Close the app before building (the exe is locked):

    Get-Process llm-client -ErrorAction SilentlyContinue | Stop-Process -Force
    cargo build --release --offline

Edit `ui/tokens.slint` first, then `ui/app.slint`. **Build after each of the six changes**, not once at the end, so a break is easy to place.

Launch:

    wscript Portside.vbs

Capture what you will judge:

    powershell -NoProfile -ExecutionPolicy Bypass -File tools\shot.ps1 -Out docs\shots\edge-1.png

Read `docs\shots\edge-1.png` and answer honestly:
- is the composer visually separated from the message area?
- does the sidebar read as navigation?
- is the empty state aligned with the composer?
- is anything cramped or clipped?
- does any text disappear into the background?

Fix the three worst things, build, shoot `docs\shots\edge-2.png`, look again. Two iterations minimum. One screenshot per round.

If the app opens a saved conversation, also capture `docs\shots\edge-chat.png` so the message layout is visible.

## Done when

- `cargo build --release --offline` passes
- `cargo test --release --offline` passes (15 tests)
- `Select-String -Path ui\app.slint -Pattern '#[0-9a-fA-F]{6}'` returns nothing
- `docs/shots/edge-1.png` and `edge-2.png` exist and are not black
- One commit: `ui: <what changed>`

## Final reply

Send a table of the six changes: `file:line | what you did | anything you had to improvise`. Then state:

1. What you saw wrong in `edge-1.png`
2. What you changed because of it
3. What still looks wrong (if anything) in `edge-2.png`

Do not summarise the UI as "polished" or "improved" unless you read a screenshot that turn.
