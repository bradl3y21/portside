# Publishing Portside

Portside is Apache-2.0; see `LICENSE` and `NOTICE`.

## Repositories

- Client: <https://github.com/bradl3y21/portside>
- Edge0/Strata fork: <https://github.com/bradl3y21/edge0-strata>
- llama.cpp MoE-Tier fork: <https://github.com/bradl3y21/llama-moe-tier>
- Knowledge-hub tooling and license audit: <https://github.com/bradl3y21/portside-knowledge-hub>

The client, the Edge0/Strata fork and the llama.cpp fork are public. The
knowledge hub contains importers, manifests and the license audit; it never
contains generated packs.

## Engine assets

The `engine-v0.1.0` release in `llama-moe-tier` carries the prebuilt Windows
engines:

- `llama-moe-tier-win-x64-cuda13.zip` - lite CUDA engine for Turing, Ampere,
  Ada and Blackwell;
- `llama-moe-tier-win-x64-cuda13-full.zip` - full CUDA engine for the older
  NVIDIA architectures;
- `cudart-llama-bin-win-cuda-13.5-x64.zip` - official CUDA 13.5 runtime DLLs;
- `llama-moe-tier-win-x64-cpu.zip` - CPU fallback.

The installer copies the CUDA DLLs next to `llama-server.exe`; users do not need
the CUDA toolkit. Source builds remain the last fallback.

## Knowledge packs

Generated documentation packs are **not** published or committed. They are
local, versioned derivatives built from official sources, and several upstream
licenses do not permit redistribution. The knowledge hub ships the importers,
the catalog and the audit only. Build the starter set locally with:

```powershell
.\tools\build-starter-packs.ps1
```

Restricted packs are listed in `docs/PACK-LICENSES.md` and are never imported
by the starter builder.

## Releases

The Windows installer is attached to the client release:

<https://github.com/bradl3y21/portside/releases/latest>
