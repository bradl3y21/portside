# UI pass - Portside (implement and look at it)

Project: `C:\src\portside`

Read `docs/EDGE-HANDOFF.md` first. It has the file map, the UI anchors and the
build commands. Do not explore the rest of the project.

You have image input. Use it: after every change, screenshot the running app,
read the PNG, and judge what you see. Do not describe the UI as good, clean or
improved unless you looked at the screenshot in that turn. If a screenshot comes
out black or shows another window, say so, retry once, and do not pretend.

## Do not rebuild what exists

The token system, the context meter, the session stats line, the sidebar and the
chat list all exist and work. `ui/app.slint` has zero raw hex colours and 109
`Tokens.*` references. This is a visual pass, not a feature pass.

## Changes, in order

1. **Delete the duplicate Start/Stop.**
   `ui/app.slint:512-513` is a second Start/Stop row in the top centre. The real
   one is the session footer at `ui/app.slint:589-594`. Delete the top row and
   the status text beside it; keep the footer one.

2. **Empty state into the column.**
   `ui/app.slint:608-621` centres "No conversation yet" in the whole window.
   Put it on the same 860 px axis as the composer: headline 20 px, one
   supporting line at 13 px in `Tokens.text-secondary`. Add `headline: 20px` to
   the `Type` global in `ui/tokens.slint`.

3. **Composer as a card.**
   `ui/app.slint:713-769`. Cap at 860 px, background `Tokens.surface`, 1 px
   `Tokens.border-input`, `Radius.card`, padding `Space.x12`, placeholder in
   `Tokens.text-secondary`. Send button `Tokens.accent`, hover
   `Tokens.accent-hover`, glyph `Tokens.accent-on`. Keep the `ctx-fill` bar
   under it where it is.

4. **Sidebar hierarchy.**
   Section labels at `:462` and `:468` use `Tokens.muted-strong` at 11 px and
   barely read: switch to `Tokens.text-secondary`. Chat rows (`:476`): 32 px,
   `Tokens.hover` on hover, `Tokens.active` when selected, open chat marked
   with `Tokens.accent`.

5. **Contrast floor.**
   No text in `Tokens.faint` (#4f5158, about 2.6:1). Darkest allowed text is
   `Tokens.muted` (#85878e); faint is for hairlines only.

6. **Spacing rhythm.**
   Padding and gaps only from `Space.x4/x8/x12/x16/x24`. Keep composer, empty
   state and message column on one 860 px axis.

Do not change callbacks, chat behaviour, server code, `model.json`, or anything
under `src/` except a property in `src/gui.rs` if one is genuinely missing. Do
not delete saved chats.

## Loop

Close the app before building, the exe is locked:

    Get-Process llm-client -ErrorAction SilentlyContinue | Stop-Process -Force
    cargo build --release --offline

Edit `ui/tokens.slint` first, then `ui/app.slint`. Build after each of the six
changes, not once at the end.

Launch, then screenshot:

    wscript Portside.vbs
    powershell -NoProfile -ExecutionPolicy Bypass -File tools\shot.ps1 -Out docs\shots\after-1.png

Read `docs\shots\after-1.png` and answer honestly: is the composer visually
separated from the message area, does the sidebar read as navigation, is the
empty state aligned with the composer, is anything cramped or clipped, does any
text disappear into the background. Fix the three worst things, build, shoot
`after-2.png`, look again. Two iterations minimum. One screenshot per round.

If the app opens a saved conversation, also capture `docs\shots\after-chat.png`
so the message layout is visible.

## Done when

- `cargo build --release --offline` passes
- `cargo test --release --offline` passes (15 tests)
- `Select-String -Path ui\app.slint -Pattern '#[0-9a-fA-F]{6}'` returns nothing
- `docs/shots/after-1.png` and `after-2.png` exist and are not black
- One commit: `ui: <what changed>`
- Your final reply: the six changes as a table (file:line, what, anything
  improvised), then **what you saw wrong in after-1, what you changed, and what
  still looks wrong in after-2**.
