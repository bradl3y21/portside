# Task: make Edge0 a first-class engine in llm-client

You are working on `llm-client`, a Rust + Slint desktop client at
`C:\src\portside`. Today it is a **llama.cpp
supervisor**. It can also talk to an Edge0 server, but only by accident: it
adopts anything that answers `GET /health` on its configured port. Make Edge0 a
supported engine, fill the gaps that costs, and then tell us what else you think
is wrong with the client.

Read this whole file before touching code. The "Facts" and "Traps" sections are
hard-won measurements from this machine, not guesses — do not re-derive them, and
do not "fix" them by changing the engine's math.

---

## 1. What exists now

Two inference stacks run on this box, and they are not interchangeable:

| stack | binary | what it serves | notes |
|---|---|---|---|
| llama.cpp fork | `moe-tier-mixed\build-mixed\bin\llama-server.exe` | Ornith-1.5-122B, Qwen3.8-Flash-Next 125B, GLM-5.3 | our patched fork; GGUF + `.moe` pack |
| Edge0 engine | `edge0\edge0-strata\build\strata.exe` + `edge0\edge0-infer\build\windows\bin\edge0-infer.exe` | Edge0-145B | vendor engine (branch `local/serving-knobs`), OpenAI-compatible API |

Edge0-145B is a **directory**, not a `.gguf`:
`%USERPROFILE%\models\Edge0-145B-q3k\` containing `model.json`, `experts.bin`,
`ple-fp8.gguf`, `model-skeleton.gguf`, `latent_dense_q8.bin`, `mtp/`, `tokenizer/`.

Live right now (verify before you start):
`http://127.0.0.1:8000/health` →
`{"status":"ok","max_context":131072,"model":"edge0_145b","images":false,...}`

## 2. Why it is not "working" today

Each of these is a real gap, in the order a user hits them:

1. **It is not in the model list.** `gui.rs::scan_models` walks `%USERPROFILE%\models`
   for `.gguf` files only. An Edge0 pack is a folder, so it never appears; the GUI
   shows whichever GGUF happens to be largest. Users must select an unrelated GGUF
   and press Start before adoption happens.
2. **Start/Stop cannot start it.** `server.rs` only knows how to spawn
   `llama-server.exe` (`find_server_exe`). Edge0 must be launched from a script
   first; the client's Start button can only *adopt* an existing server.
3. **The settings panel is llama.cpp-shaped.** `settings.json` holds
   `ctx, cache, port, pack, hot, mmproj, web` — there is no notion of engine type
   and no Edge0 knob (conversation cache, KV cells, expert slots, VRAM reserve,
   verify timeout).
4. **Nothing shows what the engine is.** No engine name, no real context limit
   from `/health`, no engine log. The log directory only fills when the client
   itself spawned `llama-server`.
5. **Capabilities are assumed, not read.** `/health` reports `images:false` for
   Edge0; the client still offers paste/drag-drop images and will fail late.

## 3. Facts you can rely on (measured)

- **Adoption works** because `server::health(port)` is just `GET /health == 200`,
  and Edge0 answers it. Adoption happens in `gui.rs` in the `on_start_server`
  handler, before any spawn, and requires a model to be selected.
- **Edge0 accepts any model id**, including the `"model": "local"` that
  `chat.rs` sends.
- **Streaming and tool calls both work**, including tool-call deltas in SSE
  (`finish_reason: tool_calls`). Vision does not.
- **`edge0-infer` defaults to a fixed `:8000`** (configurable with `--port`) and
  prints `Listening: http://127.0.0.1:8000 model=edge0_145b`. It also starts the
  real API (`serve/server.py`) on a **dynamic** port and proxies it.
- **The engine's own stderr is discarded** by `edge0-infer` (it hands
  `server.py` a reduced config with no `log`). Engine lines only appear when the
  engine is launched directly, or when `server.py` is given a `log`. This is why
  the client has no engine log to show — it is a gap on both sides.
- **Context is 131072**, not the 16k an earlier config used. The setting that
  decides this is `--max-context` in the pack's `model.json` (plus `--context` on
  the front end); `--conversation-cache-mib 1024` is what makes 128k affordable.

## 4. Traps (each cost hours; do not rediscover)

- `edge0-infer` refuses `--strata-arg` for any flag the pack's `model.json`
  already sets: `invalid_argument: --strata-arg --expert-cache: set by the launch
  template`. The template is the only lever, so anything that edits config must
  rewrite `model.json` and keep a pristine copy of the vendor args (see
  `moe-tier-mixed\tools\edge0-145b-vendor-args.json`).
- An **empty string** in `model.json` `args` is fatal when `serve/server.py`
  passes argv through (the engine prints usage and exits 1), but harmless through
  `edge0-infer`. Never emit a bare flag with no value.
- `edge0-infer` **does not forward the pack's `env` block** to the engine. Without
  `STRATA_LATENT_DENSE` / `STRATA_LATENT_A` / `STRATA_LATENT_LABELS` (absolute
  paths) the engine dies with `the latent layout needs
  STRATA_LATENT_DENSE=<latent_dense_q8.bin>`.
- Launching `serve/server.py` directly loads the model but every request then
  times out at `verify` on this box; only the `edge0-infer` path served reliably.
- Building the engine needs the **MSVC environment**, not just `CUDA_PATH`:
  `cmd /c "call "<VS>\VC\Auxiliary\Build\vcvars64.bat" >nul && cmake --build build --target strata"`,
  else `nvcc fatal: Cannot find compiler 'cl.exe'` and `C1083: 'cstdint'`.
- Do not `Start-Process` the launcher and pipe its output: the grandchild holds
  the handles and the call never returns. Launch detached and poll `/health`.

## 5. Deliverables

**D1 — Edge0 appears as a model.** Engine-aware discovery: a pack directory with
`model.json` is listed as a model (name, params, context, engine) next to the
GGUFs. Selecting it must be enough for Start to work. Do not scan 60 levels of
disk or load anything at scan time.

**D2 — Start/Stop owns the lifecycle.** Starting an Edge0 selection spawns
`edge0-infer serve --model <dir> --context <n>` detached, waits for `/health`,
and adopts it. Stopping ends the process tree. If a server already answers on the
port, adopt instead of spawning a second one — keep that behaviour, it is
correct.

**D3 — Settings are per engine.** Keep the llama.cpp fields. Add Edge0's:
context, conversation-cache MiB, KV cells resident, expert slots, VRAM reserve,
and the verify timeout (`STRATA_VERIFY_TIMEOUT_S`). Persist them; write them into
`model.json` (never via `--strata-arg`), and show the value the engine actually
reports rather than the value requested.

**D4 — Status tells the truth.** Show engine name, model id, real context from
`/health`, and whether the server was spawned or adopted. Surface the engine log;
if `edge0-infer` will not give you one, say so in the UI rather than showing an
empty pane, and file the gap as a known limitation.

**D5 — Capabilities come from the server.** Read `images` from `/health` and
disable/hide image affordances when false, instead of failing at send time.

## 6. Acceptance tests

Run these; paste the output in your report.

```powershell
# engine up, real context
Invoke-RestMethod http://127.0.0.1:8000/health

# chat through the client's own code path (not curl)
llm-client.exe chat --port 8000 --once "Reply with exactly: client-path-ok"

# the client must not spawn a second server when one is listening
Get-Process llama-server            # expect: none
```

- Selecting the Edge0 pack and pressing Start yields a working chat with no
  manual script run and no `llama-server` process.
- Switching from an Edge0 pack to a GGUF model and back works without editing
  JSON by hand.
- Stopping the server leaves no `strata.exe` / `edge0-infer.exe` behind.
- The context shown in the UI equals `/health`'s `max_context`.

## 7. Then use your own judgement

After the deliverables, review the client as a whole and tell us what you would
change, with reasoning. You are explicitly invited to disagree with this brief.
Candidate areas — pick what you think matters, or name something better:

- The adoption path is implicit (health + a selected model). Is an explicit
  "connect to endpoint" better than guessing?
- `chat.rs` sends `"model": "local"`. Harmless here, wrong for multi-model
  servers. Should the model id come from `/v1/models`?
- One `port` setting for two engines that listen differently (fixed `:8000` vs
  configurable) invites collisions. What is the right model?
- Compaction/limits: the client's `compaction.keep` assumptions in the sibling
  OpenCode config are sized for 100k. Should the client read `max_context` and
  derive its own budget instead of trusting settings?
- Startup UX: today a user must know the port and press Start. What would make
  this obvious to someone who has never read this file?
- Anything in the 14 modules (`gui.rs` 2044 lines is the hot spot) that you think
  is structurally wrong.

For each idea: what it costs, what it buys, and what you would drop to pay for
it. Rank them. Do not implement them in this pass unless they are trivial and
clearly correct.

## 8. Rules

- Windows only. Native tooling, no Electron/webview.
- Do not delete model files. `%USERPROFILE%\models\Edge0-145B-q3k` is 99 GB and
  hardlinked in places; nothing may move or copy it.
- Do not change the engine's numerics. It is a fork of a vendor engine; the only
  sanctioned local patch is `local/serving-knobs` (`STRATA_VERIFY_TIMEOUT_S`).
- Do not re-propose: prefix caching on the llama.cpp path, CPU-share tuning for
  Edge0, MTP for the llama.cpp models, or a llama.cpp port of Edge0's latent MoE
  (experts are 1792-dim with D/U projections plus a 51 GB PLE table — it is a
  port, not a loader change, and the base model already runs on llama.cpp).
- Keep the llama.cpp path working at every step. It is the daily driver.
- Prefer small, reviewable commits. State what you verified and what you only
  reasoned about.
