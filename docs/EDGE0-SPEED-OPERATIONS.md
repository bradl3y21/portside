# Edge0-145B speed operations — Portside notes

**Authoritative background:** the local `EDGE0-40TOKS-WITH-VISION.md` notes.
and the source session `GLM chat speed optimization`
(`ses_e110c7483ffeOgwLRy5IBlqK75`). Read this file before changing any Edge0
launch flag.

## The two servers (do not conflate them)

| path | launcher | health | measured warm 900-token probe |
|---|---|---|---|
| **text** | `edge0-infer` (`start_edge0.ps1`, **Portside daily default**) | `images:false`, model `edge0_145b`, service `strata` | **37.1 / 37.2 tok/s** (source: 36.5) |
| **vision** | `server.py` + `strata-vision` (`start_edge0_vision.ps1`, **required for UI review**) | `images:true`, model `edge0-145b`, service `strata` | **35.2 / 37.9 / 35.5 / 36.8 tok/s** on 2026-12-06; source best warm pair **40.4 / 41.3** |

- **The 40.4/41.3 table is the vision server's best warm pair from 2026-11-27,
  not a text-path number.** The source doc says so: vision server, pool 16,
  pcie 0.85, spec 6 effective, 131072 context, `--adapt-async 1`.
- **The 31.8 figure was one low vision run, not the path's ceiling.** With the
  measured `model-vision.json` template, warm vision measured 35.2–37.9 here.
  The source's old 29.3 (vision off) / 31.0 (vision on) A/B used the **pack's
  args** (`--pool-workers 12 --pcie-frac 0.1 --kv fp16 --expert-cache 3200`
  etc.), not the measured template. Do not quote 31.8 as the vision path's
  normal speed.
- **The regression:** after `find_edge0_strata` was fixed, `launch_edge0` began
  preferring `model-vision.json` for every launch, dropping text work from 37
  to the low-30s. Portside again defaults to **text** for daily work. The vision
  server is opt-in with `LLM_EDGE0_VISION=1` (or `start_edge0_vision.ps1`).
- **The final UI review must use the vision server.** Edge0 has to read the real
  screenshots; a text-only review or a hash-only attestation is not a visual
  PASS. The ~2–5 tok/s cost versus text is accepted for that review.

## The draft-window finding (why 40 is not reproduced every run)

The source's 40.4/41.3 runs offered **549 / 454 drafts** at **71.8 / 70.3%**
acceptance. Our 2026-12-06 warm runs on the same config offered **349–490
drafts** at **72.8–88.2%** acceptance. **Aggregate acceptance is not the
throughput lever; drafts offered is.** A higher acceptance with fewer drafts
offered is slower. The controller sizes the window from the per-position draft
confidence and its measured round cost: a high aggregate acceptance can still
mean the deeper positions fall below `--spec-min-p` early, so the window
shrinks.

Measured on 2026-12-06, vision server, all with `--spec 4 --spec-min-p 0.5
--pool-workers 16 --pcie-frac 0.85 --max-context 131072 --adapt-async 1`
unless noted:

| change | warm decode | drafts | acceptance |
|---|---:|---:|---:|
| measured baseline | 35.2 / 37.9 / 35.5 | 262 / 349 / 416 | 88.2 / 86.0 / 72.8% |
| baseline, clock sample | 35.6 | 468 | 72.4% |
| `--spec 5` (spec 7 effective) | 36.5 | 243 | 89.7% |
| `--spec-min-p 0.4` | 36.5 | 473 | 79.3% |
| process priority High | 36.8 | 490 | 79.8% |

None beat the measured baseline; `--spec 5` and `--spec-min-p 0.4` were
reverted to `spec 4 / min-p 0.5`. Also already rejected by the source:
`--spec-min-p 0.3` was **32.6 at 56.3%** and `--spec 10` was **32.6 at 79.5%**.
Do not force deeper drafts; the extra guesses are rejected and the round cost
rises.

**The 40.4/41.3 is a real high-end result, not a floor.** If a run is 20–30,
first check the **drafts offered**, acceptance, and machine state (free RAM,
VRAM, driver, GPU clocks, background apps) — not just acceptance. Do not "fix"
it by cutting context, changing pcie 0.85, or applying the text `e_*` overrides.

## Text path (Portside daily default)

`edge0-infer` uses the **edge0-strata template**
(`edge0/edge0-strata/edge0/models/edge0-145b.json`), not the pack's `model.json`
args. The measured template settings are:

```
--expert-cache auto --prefill auto --spec 4 --spec-min-p 0.5 --mtp ./mtp
--max-context 131072 --kv int8 --pcie-frac 0.85 --pool-workers 16 --adapt-async 1
```

`start_edge0.ps1 -Ctx 131072 -PoolWorkers 16` writes the text `model.json` and
starts `edge0-infer`. Its health **must** say `images:false`, model
`edge0_145b`, service `strata`. The text path does not accept images.

Warm probe:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File "<moe-tier-mixed>\tools\probe_edge0.ps1" `
  -Port 8000 -Label "text-check"
```

Expected: 36–40 tok/s, acceptance 70–85%, `spec=6`, `pcie_frac=0.85`. The first
probe after a start is cold (~32); the second/third warm runs are comparable.

## Vision path (required for UI review; images only)

`server.py --engine strata --config model-vision.json --port 8000` + CPU
`strata-vision.exe` (`vision.gpu=false`), health `images:true`. Required env:

```
STRATA_VERIFY_TIMEOUT_S=120
STRATA_WATCHDOG_S=300
```

The measured args are:

```
--pack . --native ./model-skeleton.gguf --native-dense-gguf ./model-skeleton.gguf
--ple-gguf ./ple-fp8.gguf --ple-io direct --expert-profile ./profile.bin
--expert-cache auto --prefill auto --spec 4 --spec-min-p 0.5 --mtp ./mtp
--max-context 131072 --kv int8 --pcie-frac 0.85 --pool-workers 16 --adapt-async 1
```

`vision.gpu` stays `false`. Do **not** apply the text `e_*` settings
(`expert-cache 3200`, `kv-resident 32768`, `vram-reserve 700`,
conversation-cache 1024) to `model-vision.json`; that left 0 MiB VRAM and 19.7
tok/s. The measured vision path is 35–38 warm on this box; the source's best
pair was 40.4/41.3. It is for images and the final visual review; use the text
path when images are not needed.

## Measurement rules

1. **Compare drafts offered first, then acceptance.** Only
   `probe_edge0.ps1`'s warm 900-token run is comparable. Ad-hoc short prompts
   and a first run after a different prompt are cold.
2. **Read `timings.predicted_per_second`/`decode_tok_s`, not prefill.**
3. **Do not cut context to improve speed.** 65k measured 25.8–32.7; 131k is the
   measured config. Do not change `pcie-frac` away from 0.85 for the template.
4. **One Edge0 server at a time.** A stray Python `serve/server.py` survives
   `Stop-Process strata`; check the listener owner before starting another.
5. **Repeated restarts under ~0.3–1.0 GB free RAM can wedge Windows.** Check free
   RAM; do not sweep configs in a loop.
6. **Start Portside with `llm-client web`**, not the bare exe. Do not start the
   GUI while a headless team is active — startup pauses the run. Long-lived
   servers/teams must be detached with `Start-Process`, not run in a background
   shell.

## Team / vision split

- Tiel writes the base app.
- Edge0 owns the plan → fix → review loop. The loop can run on the vision
  server; it costs ~2–5 tok/s versus text but keeps the final review honest.
- The final visual review **must** run with `images:true` and read the nine real
  screenshots (`windows/docs/screenshots/*.png`), writing one `VISUAL:` line per
  image before the verdict. The hash-bound `VISION-REVIEW.md` can record the
  review, but it is not a substitute for the model reading the images.
- `LLM_EDGE0_VISION=1` enables the vision server; `start_edge0_vision.ps1` starts
  it directly. Do not run the vision server for text-only work when speed is the
  priority; use the text path there.

## Provenance

- Source session `GLM chat speed optimization`
  (`ses_e110c7483ffeOgwLRy5IBlqK75`), messages around `msg_21b7dd2e7…`,
  `msg_21b809cca…`, `msg_21b812830…`, `msg_21b819209…`, `msg_21b82877c…`,
  `msg_21b8297aa…`.
- Source vision measurements: 40.4/41.3 warm, 549/454 drafts, 71.8/70.3%
  acceptance; 38.4 without `--adapt-async`; 35.0/34.6 before/after an image.
- Portside measurements 2026-12-06: text 37.1/37.2; vision 35.2–37.9 warm,
  drafts 349–490; `--spec 5` 36.5/243; `--spec-min-p 0.4` 36.5/473; priority
  High 36.8/490.
- Regression: `launch_edge0` preferred `model-vision.json` after the path fix;
  that is reverted. Authoritative doc and source messages as above.
