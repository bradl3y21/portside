# Handoff — Portside and The Quiet Reach

**Portside is the app.** It is the local desktop client in this folder
(`C:\src\portside`): Rust + WebView2, one
small exe. It starts and stops local model servers, owns projects and chats, and
is the only place where MCP tools are offered to a model. There is no separate
Portside service or daemon.

Written 2026-12-02 after reading `README.md`, `docs/PROJECT-CONFIG.md`,
`docs/MODEL-PROFILES.md`, `docs/HANDOFF.md` and `docs/EDGE-HANDOFF.md`.

## Launch

```powershell
cd "C:\src\portside"
.\target\release\llm-client.exe web
```

- Views: **Chat**, **Voice**, **Models**, **Settings**; the `panel` chip adds
  the Browser/Files/Network split pane.
- Default ports: llama.cpp `:8081`, Edge0 `:8000` (Settings stores `port` and
  `e_port`; the two engines are configured separately on purpose).
- Profiles (`docs/MODEL-PROFILES.md`): Edge0 is auto-selected by label, 64 tool
  rounds, 32768 output cap. Override in Settings → Model profile.
- Settings: `%LOCALAPPDATA%\llm-client\settings.json`.
- Chats: `%LOCALAPPDATA%\llm-client\projects\<id>\chats`.
- Server logs: `%LOCALAPPDATA%\llm-client\logs\server-<port>.log`; the exe
  cannot be rebuilt while the GUI holds it, so close Portside before
  `cargo build --release`.

## Projects

A project **is a folder**. Use **+ Open folder** in the sidebar; the project
path becomes the coding workspace and chats switch with it. Portside reads an
optional `.portside.json` from that folder (`docs/PROJECT-CONFIG.md`):

- `gate` — one command, a pass token, fail tokens, timeout.
- `permissions` — `shell`, `writes`, `mcp`, `mcp_servers`.
- `instructions` — project conventions.

Do not hand-edit `projects.json` as a normal workflow. The UI owns the list.

**Do not modify `blender-addon`.** It is a separate product with its own gate.

## MCP

MCP now has a real doc: **`docs/MCP.md`**. Read it before touching the feature.
Short version:

- Servers come from `%LOCALAPPDATA%\llm-client\mcp.json`; tools are exposed as
  `mcp__<server>__<tool>`.
- `.portside.json` `permissions.mcp` defaults to **deny**. That default, plus
  schemas only being attached in code mode, is why the model used to say it had
  no MCP tools.
- A new **`mcp` chip** in the composer enables MCP for the session and shows the
  server count. Schemas are now offered in chat and code when enabled.
- Change is built but **not loaded**: restart Portside to see the chip.
- Configured servers: `blender`, `blender-assets`, `sozai`, `raea`, `texture`,
  `assetforge`, `trellis`.

## Model

`settings.json` selects `%USERPROFILE%\models\Edge0-145B-q3k` (Edge0 145B,
Q3_K, ~40.8 GB weights). The engine streams experts from disk.

- Experts are 37.3 GB against 31 GB RAM. Expect paging; close other apps or use
  a smaller quant (`Q2_0` / `IQ2_XS`).
- No model is running at handoff. GPU ~1.6 / 16.3 GB.
- Tiel is not running. Use Edge0 through Portside.

## The Quiet Reach / The Return

Root: `%USERPROFILE%\Documents\raea\portside\projects\the-return`.

- `compositions/depot-stage.tsx` — look-dev still, 3/4 orthographic.
- `compositions/depot-game.tsx` — playable game.
- Look: per-material `<ToonMaterial>`, realistic colours. The global
  `<Look mode="cartoon" palette=...>` is gone; it caused the oil-slick look.
  Brief: `docs/STYLE-CEL.md`.

**Depot set** (Blender-authored, `tools/blender/build_depot.py`):

- `compositions/media/models/depot/depot-facade.glb` — plinth, steel facade,
  pilasters, roller door and slats, frame, sign, windows, vent, conduit,
  downpipes, parapet, roof, roof vent, wall lamp.
- `compositions/media/models/depot/yard-lamp.glb` — base, pole, arm, housing,
  emissive lens.
- Used by `components/DepotSet.tsx`; the old box wall, ribs, fake slats and box
  lamp are removed.

**Mara** — `compositions/media/models/characters/mara.glb`, TRELLIS.2, 27,067
tris, 1.70 m, 2048 texture, **static**. In both stage and game with
`<ToonMaterial steps={3}>`. Provenance: `out/forge/mara/`. Pipeline:
`docs/CHARACTER-TRELLIS.md`.

**TRELLIS-Studio** — `%USERPROFILE%\Documents\raea\tools\TRELLIS-Studio`
(MIT), native install `-SkipRig`; DINOv3 licence accepted by the owner. Start
`.\Open TRELLIS.cmd` or `.\Start-Studio.ps1 -SansNavigateur`. API `:7860`, MCP
57 tools. UniRig is **not** installed; it needs WSL2 Ubuntu 22.04.

**Checks / performance**

- `raea check` on both compositions: 0 errors, 0 warns.
- Game: **37.8 fps**, work p50 ~26.3 ms.
- Stills: `out/depot-stage.png`, `out/depot-play.png`.

**Weak points, in order**

1. The checkpoint booth is still raea boxes. Brief for Edge0 is at
   `%TEMP%\opencode\eval-run\edge0-booth.md`.
2. The game lighting is darker than the stage; it needs the same warm practical
   and a cool fill.
3. Mara is unrigged. UniRig/WSL is the remaining step for `idle` and `walk`.
4. The facade needs wear, signage and smaller props.

## Blender / tools

- Blender 5.2.2 is open; the MCP addon server is connected (protocol 17).
  Poly Haven, Sketchfab and paid generators are off.
- `assetforge`, `raea`, `texture`, `sozai` MCP servers are configured.
- No cloud asset generators in the production path. No Tandem reviews.

## Next step

Restart Portside, open the game folder, click **mcp**, and have Edge0 build the
booth through `mcp__blender__execute_blender_code` / `mcp__blender__look`.
Export to `compositions/media/models/depot/checkpoint-booth.glb`, then replace
the box booth in `components/DepotSet.tsx` with a `Model` + `ToonMaterial`.
