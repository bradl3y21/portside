# REA on Blender 5.2 — evidence

Date: 2026-12-02  
Target: `C:\Program Files\Blender Foundation\Blender 5.2\blender.exe`  
Size: **113,022,936 bytes** (~107.8 MiB)  
SHA-256: `f141a3c5754500e6f84361099a4cd53f0bb7662b6a0d2cfaaa8fbb63e92234a0`  
Server: `rea-agents@7.0.0` (same pinned MCP server as the Portside preset), run through
`npx -p node@24.22.1`.

Blender is GPL software with source available; this was static analysis only. No
Blender process was attached to or modified.

## 1. `inspect_pe_imports`

Evidence ID: `ev_6448138a791db0aca5036d4d3cb0f331c098d6f0c7b7e0d384e1ce4ea5073123`  
Provider: `rea-pe-imports` v1

| Fact | Value |
| --- | --- |
| Format | `pe32-plus` |
| Machine | `34404` (x86-64) |
| Bits | 64 |
| Architecture | `amd64` |
| Image base | `0x140000000` |
| Imported DLLs | **67** |
| Imported functions | **3,950** |

Largest import groups observed:

| DLL | Functions |
| --- | ---: |
| `epoxy-0.dll` | 218 |
| `openvdb.dll` | 188 |
| `MSVCP140.dll` | 180 |
| `KERNEL32.dll` | 167 |
| `USER32.dll` | 102 |
| `OpenImageIO_Util.dll` | 61 |
| `avutil-60.dll` | 39 |
| `tbb12.dll` | 36 |
| `gmp-10.dll` | 24 |
| `SHELL32.dll` | 14 |
| `blender_cpu_check.dll` | 1 |

This establishes the PE import/delay-load directory contents. It does **not**
prove that an import is bound, forwarded or reachable at runtime; bound imports
and the loaded IAT remain unobserved.

Full evidence:
`%TEMP%\opencode\rea-blender-inspect_pe_imports.json` (1,281,421 bytes).

## 2. `inspect_binary_hardening` (PE-safe substitute for `inspect_binary_layout`)

Evidence ID: `ev_144fbaa9f9a38d4d516cb60f18bd9c5a5cd3b53834474922d94bfa52a7d05ed0`  
Provider: `rea-binary-hardening` v1

| Property | State | Confidence | Basis |
| --- | --- | --- | --- |
| `dynamic_base` | enabled | observed | DllCharacteristics bit 0x40 |
| `high_entropy_va` | enabled | observed | DllCharacteristics bit 0x20 |
| `nx_compat` | enabled | observed | DllCharacteristics bit 0x100 |
| `force_integrity` | disabled | observed | DllCharacteristics bit 0x80 clear |
| `no_seh` | disabled | observed | DllCharacteristics bit 0x400 clear |
| `guard_cf` | disabled | observed | DllCharacteristics bit 0x4000 clear |
| `cfg_instrumented` | enabled | observed | GuardFlags `IMAGE_GUARD_CF_INSTRUMENTED` |
| `authenticode_present` | enabled | observed | Security directory address and size nonzero — presence, not validity |
| `debug_record_present` | enabled | observed | Debug directory address and size nonzero — presence, not validity |

Full evidence:
`%TEMP%\opencode\rea-blender-inspect_binary_hardening.json` (7,532 bytes).

## 3. `inspect_binary_layout` — refused on Windows PE

The requested tool returned:

```json
{
  "error": {
    "code": "capability_unavailable",
    "category": "unsupported_provider",
    "message": "The real-verified pwntools artifact profile runs only on a Linux x64 host; this host is win32/x64. The selected target was not read."
  }
}
```

REA's `inspect_binary_layout` is backed by a Linux-only pwntools profile. It is
not a PE layout tool on Windows. `inspect_binary_hardening` is the no-provider
PE substitute used above; `inspect_pe_imports` covers the import surface.

## 4. Client-driven run

Portside itself drove the same checks with Tiel-Coder-35B-A3B on `:8081`:

- Project: `pixel-art` with MCP allowed.
- REA connected; 14 `mcp__rea__*` tools offered.
- Prompt asked for PE format, architecture, DLL/function counts and hardening
  flags from `blender.exe`.
- The model called `mcp__rea__inspect_pe_imports` and
  `mcp__rea__inspect_binary_hardening`, then answered without looping.

Model-reported evidence IDs from that session:
`ev_745be04560190e36348c89bcb91d743887fecb3d25f49b897e3aee8a45b6bcfa`
(pe_imports) and
`ev_292e1b9021525fa5db654ebc21643cd39c2815f506c264e9e9bfffdb75c8407f`
(hardening).

The answer reported **67 DLLs, 3,950 functions**, and the same hardening table
above. Largest groups in that run: `usd_ms.dll` 1,375, `python313.dll` 306,
`epoxy-0.dll` 218, `openvdb.dll` 188, `MSVCP140.dll` 180.

The first attempt exposed a harness bug: the 1.28 MB import Evidence was
truncated for the model, which then called `get_evidence_bundle` repeatedly
trying to recover the counts. `model_tool_result` now summarises REA Evidence
for the model (counts, key rows, evidence ID, paging selector); the full JSON
stays in the tool card.

## Limits

- Static evidence only; the image was not executed and exploitability was not assessed.
- Authenticode/debug rows report table presence, not signature validity.
- GuardFlags is a linker claim; it does not prove every CFG check runs.
- Deep decompilation still needs Hopper, Ghidra, IDA or Kuna.