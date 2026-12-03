# LSP bridge

Status: **read-only v1 implemented and verified against a fake stdio server**  
Date: 2026-12-02

## What it does

Portside starts an external language server lazily for the current workspace and
language. The first slice is read-only:

- `lsp_status` — configured servers, auto-detected tools and running instances.
- `lsp_diagnostics` — compiler/type diagnostics for one file.
- `lsp_definition` — definition at a 1-based line/column.
- `lsp_references` — references at a 1-based line/column.
- `lsp_hover` — type, signature or docs.
- `lsp_symbols` — workspace symbol search.

Servers are ordinary stdio processes. Nothing is bundled; install the server
you want (`rust-analyzer`, `clangd`, `pyright-langserver`,
`typescript-language-server`, `gopls`, `kotlin-language-server`, `dart`, …)
and either put it on `PATH` or name it in `.portside.json`.

## Configuration

```json
{
  "lsp": {
    "rust": {
      "command": "rust-analyzer",
      "args": []
    },
    "typescript": {
      "command": "typescript-language-server",
      "args": ["--stdio"]
    },
    "python": {
      "command": "pyright-langserver",
      "args": ["--stdio"]
    }
  }
}
```

Keys are language ids: `rust`, `kotlin`, `typescript`, `javascript`, `python`,
`go`, `c`, `cpp`, `csharp`, `dart`, `swift`. JavaScript uses the `typescript`
entry when present. A single configured entry is used for every source file.

## Auto-detection

With no `lsp` section, a server is used only if its executable is on `PATH` and
the project marker exists:

| Marker | Server |
| --- | --- |
| `Cargo.toml` | `rust-analyzer` |
| `settings.gradle(.kts)` | `kotlin-language-server` |
| `pyproject.toml`, `requirements.txt`, `setup.py` | `pyright-langserver --stdio` |
| `package.json` + `tsconfig.json` / `jsconfig.json` | `typescript-language-server --stdio` |
| `go.mod` | `gopls` |
| `compile_commands.json` or `CMakeLists.txt` | `clangd` |
| `pubspec.yaml` | `dart language-server` |

`PORTSIDE_<NAME>` can point at a custom executable, for example
`PORTSIDE_RUST_ANALYZER`.

## Loop

1. The model edits a file.
2. It calls `lsp_diagnostics` on that file before the full check/gate.
3. It uses `lsp_definition`, `lsp_references`, `lsp_hover` and `lsp_symbols`
   instead of a broad grep when it needs code structure.
4. The language server keeps the document open and receives full-text
   `didChange` updates on the next call.

The system prompt tells the model that an LSP result is authoritative for types
and errors.

## Semantic repo map

When `repo_map` has a query and an LSP server is available, the handler asks
`workspace/symbol` for each query term, maps each location back to a workspace
file, and ranks files by symbol hits. The output says `Workspace map
symbol-ranked for ...`; files not found by the term walk are added from their
metadata. If the server is absent or returns nothing, it falls back silently to
the term-ranked map.

This is the first step from a lexical map to a symbol map. It still uses the
existing path/body ranker for files without symbols.

## Verification — 2026-12-02

A fake stdio LSP server (`tools/fake_lsp.py`) returned fixed diagnostics,
definition, two references, hover text and one workspace symbol. Through the
release UI, `LSPTEST` completed all six tools:

| Tool | Result |
| --- | --- |
| `lsp_status` | configured `rust` server detected |
| `lsp_diagnostics` | `error 2:5 the fake server found an error [fake-lsp E001]` |
| `lsp_definition` | `src/main.rs:3:1` |
| `lsp_references` | two locations |
| `lsp_hover` | `fake_hover` text |
| `lsp_symbols` | `fake_symbol (kind 12)` |
| semantic `repo_map` | `Workspace map symbol-ranked for "fake_symbol"` with `src/main.rs` first |

`cargo test`: **186 passed, 5 ignored, 0 failed**. Release:
**13,208,576 bytes (12.60 MiB of 30 MB)**, 0 warnings.

## Limits

- Read-only. No rename, formatting, code actions or signature help yet.
- No semantic repo map yet; the map is still the term-ranked v1.
- A server can take several seconds to index on first use.
- Diagnostics wait up to 8 s by default; a clean file may return before a slow
  server has finished analyzing it.
- One server process per workspace root + language; no per-file projects.
- LSP servers execute as normal local tools. Only configure servers you trust.
