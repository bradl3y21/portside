# Installing Portside

Portside ships as a per-user Windows installer with a standard wizard. It
installs the client under `%LOCALAPPDATA%\Portside` and needs no administrator
rights. The optional engines and the knowledge-hub tooling are downloaded from
GitHub during the same wizard.

## Quick start

1. Run `PortsideSetup.exe` (built to `dist\PortsideSetup.exe`).
2. Accept the Apache-2.0 license.
3. Choose **Full installation** (the default) or clear the optional components.
4. Pick an install folder if the default is not what you want.
5. Finish the wizard. The optional setup runs in a console window; the wizard
   waits for it.
6. Launch **Portside** from the Start Menu and choose a GGUF model in
   **Models**.

The installer does **not** bundle a model. Portside is a client for local GGUF
files; point it at a model you already have, or tick **Download a starter
model** to fetch Qwen2.5-Coder 3B (~2 GB) during setup.

## What each component does

| Component | Installed | Requirements |
| --- | --- | --- |
| Portside client | The client exe, launcher, Start Menu shortcut and uninstaller | Windows 10/11 x64 and the WebView2 runtime (already present on current Windows) |
| llama.cpp MoE-Tier | Prebuilt `llama-server` with the `--moe-pack` expert cache; CUDA lite engine plus the CUDA 13.5 runtime when the GPU is supported, full CUDA build fallback, CPU otherwise | An NVIDIA GPU with a current driver for the CUDA engine; no CUDA toolkit needed (the runtime DLLs are bundled) |
| Edge0/Strata | Source clone; built with CUDA when the toolchain is present | CUDA 13, Visual Studio, CMake, Ninja, Python 3.10+ and uv for the automatic build |
| Knowledge hub | Importers, manifests and the license audit; the starter DevDocs core set is built locally | Python 3.10+ to run the tooling; no packs are published |
| Starter model (task) | Qwen2.5-Coder 3B GGUF under `%USERPROFILE%\models` | ~2 GB download; needs network access |

The llama.cpp engine is downloaded from the `llama-moe-tier` release. For
Turing, Ampere, Ada and Blackwell GPUs the installer downloads the lite CUDA
engine plus the official CUDA 13.5 runtime (`cublas64_13.dll`,
`cublasLt64_13.dll`, `cudart64_13.dll`) and copies the DLLs next to
`llama-server.exe`. Other NVIDIA GPUs fall back to the full CUDA engine, then to
the CPU engine. A CUDA toolkit install is not required. If every download
fails, the installer clones the source and builds it when Visual Studio C++
Build Tools, CMake and Ninja are available.

Edge0/Strata is cloned, and built with CUDA when the toolchain is found. The
build uses the pinned ggml source, creates the `.venv` and builds
`edge0-strata\build\strata.exe`. CUDA is found through `CUDA_PATH`, the standard
NVIDIA toolkit folder, or the `-CudaDir` switch. Without CUDA 13 or the
C++/Python toolchain, the installer leaves the source and the instructions in
`engines\edge0-strata\edge0-strata\EDGE0.md`.

The knowledge hub is tooling, not content. Generated documentation packs are
not published or committed. The starter component builds the 13-pack DevDocs
core set locally (about 50 MB on disk). To rebuild or finish a partial set later:

```powershell
& "$env:LOCALAPPDATA\Portside\knowledge-hub\tools\build-starter-packs.ps1"
```

The importer retries slow packs and skips packs that are already built. See
`docs/PACK-LICENSES.md` for the license gate and the five restricted packs that
must never be redistributed.

## Repositories

The repositories are public. The installer uses Git when it is present; if Git
is not installed, it downloads the repository zip from GitHub instead. No
GitHub CLI is needed. The wizard checks access before starting and offers a
client-only install when the optional repositories cannot be reached.

## Install locations

| What | Where |
| --- | --- |
| Program | `%LOCALAPPDATA%\Portside` |
| Client exe | `%LOCALAPPDATA%\Portside\bin\llm-client.exe` |
| Launcher | `%LOCALAPPDATA%\Portside\Portside.vbs` |
| Engines | `%LOCALAPPDATA%\Portside\engines\` |
| Knowledge hub | `%LOCALAPPDATA%\Portside\knowledge-hub\` |
| Settings, chats, packs | `%LOCALAPPDATA%\llm-client\` (kept on uninstall) |

The settings folder keeps the historical `llm-client` name so existing chats
and settings survive the rename.

## Uninstall

Use **Settings > Apps > Portside > Uninstall** or
`%LOCALAPPDATA%\Portside\unins000.exe`.

The uninstaller removes the program, engines and hub tooling. It asks whether
to delete `%LOCALAPPDATA%\llm-client` (settings, chats and local packs) and
defaults to **No**. Silent uninstall (`/VERYSILENT /SUPPRESSMSGBOXES`) also
keeps the data.

## Scripted install

The wizard runs `install.ps1` from its payload. The same script can be used
directly:

```powershell
.\install.ps1 -Engines all -BuildEngines -KnowledgeHub
.\install.ps1 -ClientSource "C:\src\portside" -SkipBuild -NoShortcut
.\install.ps1 -Prefix "$env:LOCALAPPDATA\Portside" -Engines llama
```

Useful switches: `-Prefix`, `-ClientSource`, `-Engines none|llama|edge0|all`,
`-BuildEngines`, `-BuildEdge0`, `-CudaDir`, `-KnowledgeHub`, `-Model`,
`-NoShortcut`, `-NoRegistry`, `-NoSettings`, `-SkipBuild`, `-DryRun`, `-Force`.

Silent installer example:

```powershell
.\PortsideSetup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART `
  /DIR="$env:LOCALAPPDATA\Portside" /COMPONENTS="client,engine_llama,knowledge"
```

## Building the installer

Install Inno Setup 6, then:

```powershell
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\Portside.iss
```

The result is `dist\PortsideSetup.exe`. The client exe must already be built at
`target\release\llm-client.exe`; run `cargo build --release` first.

## Troubleshooting

- **"Git was not found, and GitHub CLI (gh) is not installed or signed in"** —
  install Git, or install GitHub CLI and run `gh auth login`. The public
  repositories only need network access.
- **llama.cpp engine download fails** — the installer falls back to source.
  Install the Visual Studio "Desktop development with C++" workload, CMake and
  Ninja, then re-run the installer or build from
  `engines\llama-moe-tier\MOE-TIER.md`.
- **CUDA engine does not start** — update the NVIDIA driver. The engine bundles
  the CUDA runtime, but the driver must support CUDA 13. Re-run the installer
  on a machine without a usable NVIDIA GPU to get the CPU asset.
- **No engine found** — check `%LOCALAPPDATA%\Portside\engines`, or set
  `PORTSIDE_SERVER_EXE` to a `llama-server.exe` path.
- **Edge0 does not start** — it is source-only for now; follow
  `engines\edge0-strata\EDGE0.md` and set `PORTSIDE_EDGE0_PY` and
  `PORTSIDE_EDGE0_SERVER` if the venv is elsewhere.
- **Uninstall kept my data** — that is intentional. Delete
  `%LOCALAPPDATA%\llm-client` manually to remove settings, chats and packs.
