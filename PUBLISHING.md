# Publishing Portside

Status: **published publicly**, 2026-12-03. A public repository does not grant
redistribution rights; the license checks below still apply.

## Repositories

| Repository | Content | Visibility | State |
| --- | --- | --- | --- |
| `bradl3y21/portside` | Clean public client snapshot | public | Apache-2.0 + NOTICE; no machine-specific launch/config files |
| `bradl3y21/edge0-strata` | Edge0/Strata serving-knobs snapshot | public | Apache-2.0/MIT + NOTICE; 37.5 MB source tar and model backups excluded |
| `bradl3y21/llama-moe-tier` | Full llama.cpp tree with `--moe-pack` applied | public | based on upstream `b1b770d`; self-contained CUDA + CPU engine assets |
| `bradl3y21/portside-knowledge-hub` | Importers, manifests and license audit only | public | no generated packs or third-party documentation |
| `bradl3y21/portside-archive` | Old client history | private | kept for reference; do not publish |

The public client snapshot lives at
`C:\Users\magnu\Documents\Default Project\portside-public`. The knowledge hub
contains tooling and the license gate only; generated packs stay local.

## Client audit

- 345 tracked files; **Apache-2.0** `LICENSE` and `NOTICE` added.
- Secret scan: **0 hits** across tracked files.
- Machine-specific files removed from tracking and ignored locally:
  - `server-145b.json` (absolute model and CUDA paths)
  - `launch_145b.py`, `launch_edge0_infer.py` (local paths)
- `docs/HANDOFF-CURRENT.md` remains tracked because it was already in history;
  it is private project context. Keep the repository private.
- **History note:** the old client commits still contain `server-145b.json`,
  the launch scripts and `docs/HANDOFF-CURRENT.md`. They are removed from the
  current tree, not from history. A history rewrite is required before the
  client repository can ever be made public.
- `target/`, logs, `tmp/`, `eval/runs/`, `__pycache__/` are ignored.
- `ui-web/cat-clips.js` is 5.5 MB but generated locally by
  `tools/framepack_behavior.py`; it is not a third-party asset.
- `docs/shots/*.png` are local screenshots; no external assets found.
- `Cargo.lock` is committed. No vendored Rust source is present.
- Remote: `https://github.com/bradl3y21/portside` (private).

## Edge0 / Strata audit

- Upstream: `https://github.com/Edge0-AI/Edge0`.
- License: **Apache-2.0**; `NOTICE` already credits GGML (MIT), the llama.cpp
  tokenizer (MIT) and cpp-httplib (MIT).
- Local branch: `local/serving-knobs`; six modified files:
  `make_assets.py`, `models/edge0-145b.json`, `serving_knobs.hpp`,
  `session.cpp`, `verify.cpp`, `generate.cpp`.
- Untracked and **must not be committed**:
  - `edge0-strata/third_party/llama-source.tar.gz` (37.5 MB)
  - `edge0-strata/edge0/models.bak-before-flashnext/`
- Add those paths to `.gitignore`, commit the six intentional files, then push
  the branch to the private fork. Do not push the public upstream remote.

## llama.cpp fork audit

- The client builds against `moe-tier-mixed/build-mixed/.../llama-server.exe`.
- `moe-tier-mixed` is **not a git repository**; `vendor/llama.cpp` is missing,
  though the CMake cache records it as the source directory.
- The reproducible source is `patches/moe-pack.patch` for llama.cpp **b12210**
  (commit **b65bf6921**), plus `src/llama-moe-pack.{h,cpp}` and `src/moe_tier.cpp`.
- The exact b12210/b65bf6921 tree was not available. The patch applies cleanly
  to the available upstream `llama-v1` tree at **b1b770d**, and the patched
  `llama-server` builds with `LLAMA_BUILD_UI=OFF` (CPU verification).
- Published `bradl3y21/llama-moe-tier` as a full source snapshot with the patch
  already applied and `patches/moe-pack.patch` retained. The snapshot is based
  on `b1b770d`, not the unavailable b12210 commit; document that difference in
  the repo README.
- Do not commit `build-mixed/`, `build-native/`, DLLs, model files or logs.

## Knowledge hub audit

The local store has **52 packs / ~345 MB**. `tools/audit_packs.py` classifies
each manifest; the full table is in `docs/PACK-LICENSES.md`.

| Class | Count | Meaning |
| --- | ---: | --- |
| OK | 43 | license text present; keep attribution if published |
| VERIFY | 7 | "see source", "mixed" or missing coverage; resolve before publishing |
| RESTRICTED | 5 | must never be published |
| MISSING | 2 | no license text; resolve before publishing |

Restricted: `roadside-picnic-private`, `the-return`, `java-25`,
`swift-stdlib`, `matlab-links`.

Published at `https://github.com/bradl3y21/portside-knowledge-hub` (private).
That repository contains importers, the manifest catalog and
`docs/PACK-LICENSES.md` only. It contains no generated packs.

Decision: **publish importers, manifests and the audit, not the generated
packs.** They are large third-party derivatives and several are explicitly
non-redistributable. A private repo does not change that. If packs are ever
published, each pack needs its upstream license text and attribution, and the
restricted set must be excluded.

## Installer

`dist\PortsideSetup.exe` is the Inno Setup 6 wizard; the source is
`installer\Portside.iss` and the setup logic is `install.ps1`. It installs the
client under `%LOCALAPPDATA%\Portside` with no admin rights and offers:

- **client** (required, bundled exe);
- **llama.cpp MoE-Tier** - download the prebuilt CUDA engine when an NVIDIA GPU
  is present, otherwise the CPU engine. The CUDA runtime DLLs are bundled, so
  no toolkit is needed. Source clone and build are the fallback;
- **Edge0/Strata** - clone, then build `strata.exe` with CUDA when the
  C++/Python toolchain is present; source and the build guide otherwise;
- **knowledge hub** - importers and the license audit; no packs are downloaded.

While the repositories are private, the wizard needs `gh auth login` or cached
Git credentials. When they are public, plain Git works, and the installer falls
back to a GitHub zip download when Git is absent. The wizard checks access and
offers a client-only install when GitHub cannot be reached.

Verified: silent client-only install, uninstall with
`%LOCALAPPDATA%\llm-client` preserved, knowledge-hub clone plus audit, the
prebuilt CUDA engine download (22 s end to end, RTX 5080 visible), the CPU
fallback, and the Edge0/Strata CUDA build plus `.venv`. The client exe is
bundled, so no Rust toolchain is needed on the target machine.

The engine release is `engine-v0.1.0` in `bradl3y21/llama-moe-tier`:

- `llama-moe-tier-win-x64-cuda13.zip` - CUDA build for compute 7.5 through 12.0
  with the CUDA 13 runtime DLLs;
- `llama-moe-tier-win-x64-cpu.zip` - CPU fallback for machines without an
  NVIDIA GPU.

## Published state

1. [x] Client Apache-2.0 `LICENSE` + `NOTICE`.
2. [x] Machine-specific launch/config files untracked and ignored.
3. [x] `python tools/audit_packs.py --fail-on-restricted` returns 1 for the
   restricted set; generated packs are excluded.
4. [x] Edge0 `.gitignore` excludes the 37.5 MB tar and model backup; private
   snapshot pushed.
5. [x] llama.cpp full tree with the patch applied and CPU server build verified
   at `b1b770d`; exact b12210 source still missing.
6. [x] All four repositories created private:
   - `https://github.com/bradl3y21/portside`
   - `https://github.com/bradl3y21/edge0-strata`
   - `https://github.com/bradl3y21/llama-moe-tier`
   - `https://github.com/bradl3y21/portside-knowledge-hub`
7. [x] `cargo test` **191 tests: 186 passed, 5 ignored**; release
   **13,226,496 bytes (12.61 MiB)**; 0 warnings.
8. [x] `engine-v0.1.0` release in `llama-moe-tier` with the self-contained CUDA
   and CPU engines; CUDA asset verified on an RTX 5080.
9. [x] `v0.1.3` client installer release with the prebuilt engine, Edge0 vision,
   starter packs, starter model and download progress.
10. [x] All four repositories public; no `gh auth login` needed. The no-gh/no-git
    HTTP zip path was verified.

## Remaining

- Confirm whether the exact b12210 source (`b65bf6921`) must replace the
  `b1b770d`-based llama snapshot.
- Resolve the 7 `VERIFY` and 2 `MISSING` packs before any pack publication.
- Add a CI job that rebuilds the engine assets from the tagged source and
  checks the zip hashes.
- The old private history remains at `bradl3y21/portside-archive`; keep it
  private or delete it after a final review.

## Verification

- `gh repo view <owner>/<repo> --json visibility` returns `PUBLIC` for all
  four repos.
- `git ls-files` contains no `target/`, model, log, `.env`, secret, generated
  pack, or 37.5 MB tar.
- `python tools/audit_packs.py --fail-on-restricted` exits non-zero when a
  restricted pack is present and is documented as the knowledge-hub gate.
