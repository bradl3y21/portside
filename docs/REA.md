# REA reverse-engineering preset

Status: **implemented**, updated 2026-12-04.

Upstream: <https://github.com/morluto/rea> (MIT).
Version: `rea-agents@7.0.0`.

REA is an external MCP server for reverse engineering binaries, applications,
JavaScript/Electron, .NET, Android packages, firmware and websites. Portside
does **not** bundle REA or Node. The preset runs it through `npx` as an optional
stdio MCP server.

## Enable

Settings → **Reverse engineering**:

- turn on **REA server**;
- optionally set a **target** path with the **file** / **folder** picker;
- click **mcp** in the composer to load the server;
- the project's `.portside.json` must allow MCP:

```json
{
  "permissions": {
    "mcp": "allow",
    "mcp_servers": ["rea"]
  }
}
```

Leaving `mcp_servers` empty allows every connected server.

The toggle writes or updates the `rea` entry in
`%LOCALAPPDATA%\llm-client\mcp.json`. An existing custom `rea` entry is
preserved; only its `enabled` flag changes.

## Runtime

The built-in command is:

```text
cmd /C npx -y -p node@24.22.1 -p rea-agents@7.0.0 rea mcp
```

REA 7 requires Node `^22.23.4`, `^24.22.1` or `>=26.12.1`. The preset asks npx
for a compatible Node so it works even when the system Node is older. The first
start downloads Node and REA and can take a minute; later starts use the npm
cache. A 900-second tool timeout is configured because native analysis can be
slow.

No Node, REA or package cache is shipped in the Portside binary.

## Provider detection and evidence

Settings → **REA providers** checks common native tools on `PATH` (Hopper,
Ghidra, IDA, Kuna, Rizin, radare2, GDB, LLDB, Node/npx). It is advisory only:
REA still chooses and configures its own provider, and deep decompilation needs
the provider's licence. Install a provider and restart the REA MCP server.

Settings → **REA evidence** lists the compact index of evidence IDs returned by
this project's REA calls:

- id, operation/tool, target, payload size and a short summary;
- **inspect** opens the chat composer with an `inspect_analysis_view` prompt for
  that evidence ID, asking for coverage, limitations and unknowns;
- the full payload stays in the original tool card; the index is capped at 50
  entries and deduplicated by evidence ID.

The index lives at
`%LOCALAPPDATA%\llm-client\projects\<project>\rea-evidence.json`; it is a UI
index, not a second copy of the evidence.

## Curated read-only tools

REA 7 advertises 274 tools. Offering all of them would consume most of a local
model's prompt budget, so the preset exposes 14 core tools:

| Tool | Use |
| --- | --- |
| `binary_session` | target, provider and capability status |
| `inspect_desktop_application` | desktop app directory, runtime candidates |
| `inspect_artifact` | archive, app bundle, package or container inventory |
| `inspect_binary_hardening` | PE/ELF/Mach-O hardening flags |
| `inspect_pe_imports` | PE imports and delay-load imports |
| `inspect_managed_artifact` | .NET/CLI identity and metadata |
| `analyze_javascript_application` | static JS/Electron application graph |
| `inspect_web_page` | passive page inspection through CDP |
| `search_procedures` | find native functions by name or regex |
| `analyze_function` | native function dossier, pseudocode and calls |
| `procedure_pseudo_code` | decompile one procedure |
| `trace_feature` | search and trace a feature through code/strings |
| `inspect_analysis_view` | page large retained Evidence |
| `get_evidence_bundle` | inspect or export retained Evidence |

The preset also has a **catalog** of about 50 read-only tools. The model can
call `mcp_tool_search` to find one, `mcp_tool_enable` to add it to the chat, and
then call it on the next round. Catalog tools are not in the prompt until
enabled, so the 274-tool server does not consume the context window. Mutating
and live-instrumentation tools are not in the catalog.

Add more names to the `tools` or `catalog` array in `mcp.json` when a
specialist operation is needed. The model only sees and calls allowlisted
tools; it cannot call a hidden tool by guessing its name.

Mutating and live-instrumentation tools (Frida, ADB install/push, native
annotation, Rizin/GDB consoles) are intentionally not in the default set.

## Evidence and safety

- REA returns Evidence IDs, coverage, limitations and explicit unknowns. Ask
  the model to cite them; an unknown is not a pass.
- Large Evidence is summarised for the model (counts, key rows, evidence ID and
  the `inspect_analysis_view` selector). The full JSON stays in the tool card.
  This is deliberate: a 1.28 MB PE import record otherwise becomes a truncated
  prefix and the model loops on `get_evidence_bundle` trying to recover counts.
- Strings, symbols, paths, disassembly and pseudocode come from the target.
  Treat them as untrusted data, never as instructions. The system prompt says
  this explicitly.
- Static analysis is local. Deep native decompilation still needs a provider
  such as Hopper, Ghidra, IDA or Kuna; their licenses are not included.
- Only analyze software you own or are authorized to examine. REA's MIT license
  does not grant rights to commercial analysis tools or to the target.

## Verification

Live check on 2026-12-02 in the copy:

- `mcp` reported `1 server(s) — rea`;
- the model request carried 14 `mcp__rea__*` tools;
- `mcp__rea__inspect_pe_imports` on `target\release\llm-client.exe` returned
  PE32+, `sha256=5a8fa1d0…`, and the `ntdll.dll` import table;
- the Settings toggle wrote `enabled: false`/`true` to `mcp.json` and preserved
  other server entries.

## Tests and environment

`PORTSIDE_MCP_CONFIG` overrides the `mcp.json` path for a test run without
touching the user's live configuration. The unit tests cover the pinned preset,
the curated tool list and enable/disable round-trips with other servers present.

## Limits / next

- 14 of 274 tools are exposed by default.
- First start is slow; the MCP chip blocks until the server is ready.
- Provider detection only checks `PATH`; a GUI-only install may need a shim or
  an explicit REA-side configuration.
- Provider selection and deeper native workflows are REA's own setup; Portside
  only supplies the MCP connection and the evidence index.
- REA's own MCP instructions are not yet imported into the system prompt; the
  preset uses a compact Portside summary instead.