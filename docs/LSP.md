# LSP bridge

Status: **read + gated edits, verified against a fake stdio server**
Date: 2026-12-04

## What it does

Portside starts an external language server lazily for the current workspace and
language:

- `lsp_status` — configured servers, auto-detected tools and running instances.
- `lsp_diagnostics` — compiler/type diagnostics for one file.
- `lsp_definition` — definition at a 1-based line/column.
- `lsp_references` — references at a 1-based line/column.
- `lsp_hover` — type, signature or docs.
- `lsp_symbols` — workspace symbol search.
- `lsp_rename` — rename the symbol at a 1-based line/column.
- `lsp_format` — format one file with the server's formatting provider.
- `lsp_code_actions` — list code actions at a position/range and optionally
  apply one that carries an edit.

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

## Rename, format and code actions

These three tools ask the server for a `WorkspaceEdit` and then use the same
review path as `apply_patch`:

- the edit is validated against the workspace root;
- text edits are applied from the end, with LSP UTF-16 positions mapped to
  UTF-8 byte offsets (CRLF is normalized while applying);
- project `permissions.writes` decides allow/ask/deny; an ask shows one diff
  for the whole edit;
- Python files must pass the syntax sensor before anything is written;
- every changed file gets an undo record and a unified diff in the result.

`lsp_rename` and `lsp_format` apply by default. Pass `preview=true` to get the
diff without writing. `lsp_code_actions` lists actions first; pass `apply=true`
and the 1-based `index` to apply one. Actions are resolved with
`codeAction/resolve` when the server defers the edit.

The server never writes files itself. File create/rename/delete operations in a
`WorkspaceEdit` are reported as unsupported instead of being partially applied,
and command-only code actions are listed but not executed.

## Semantic repo map

When `repo_map` has a query and an LSP server is available, the handler asks
`workspace/symbol` for each query term, maps each location back to a workspace
file, and ranks files by symbol hits. The output says `Workspace map
symbol-ranked for ...`; files not found by the term walk are added from their
metadata. If the server is absent or returns nothing, it falls back silently to
the term-ranked map.

This is the first step from a lexical map to a symbol map. It still uses the
existing path/body ranker for files without symbols.

## Verification — 2026-12-04

A fake stdio LSP server (`tools/fake_lsp.py`) returns fixed diagnostics,
definition, two references, hover text, one workspace symbol, a rename edit, a
formatting edit and two code actions (one editable, one command-only). Through
the release UI, `LSPTEST` completed the read tools; the edit tools are covered
by an integration test that starts the same fake server through the real stdio
client and applies its `WorkspaceEdit`s:

| Tool | Result |
| --- | --- |
| `lsp_status` | configured `rust` server detected |
| `lsp_diagnostics` | `error 2:5 the fake server found an error [fake-lsp E001]` |
| `lsp_definition` | `src/main.rs:3:1` |
| `lsp_references` | two locations |
| `lsp_hover` | `fake_hover` text |
| `lsp_symbols` | `fake_symbol (kind 12)` |
| `lsp_rename` | `fn old()` -> `fn renamed()` |
| `lsp_format` | `// formatted` header inserted |
| `lsp_code_actions` | lists the editable action and the command-only action; applying index 1 inserts `// header` |
| semantic `repo_map` | `Workspace map symbol-ranked for "fake_symbol"` with `src/main.rs` first |

`cargo test`: **331 passed, 5 ignored, 0 failed**. Release:
**14,988,800 bytes (14.29 MiB of 30 MB)**, 0 warnings.

## Limits

- Rename applies text edits, not file rename/create/delete operations. A server
  that wants those operations gets a clear rejection instead of a partial edit.
- Command-only code actions are listed but not executed; no signature help,
  range formatting or organize-imports command yet.
- A server can take several seconds to index on first use.
- Diagnostics wait up to 8 s by default; a clean file may return before a slow
  server has finished analyzing it.
- One server process per workspace root + language; no per-file projects.
- LSP servers execute as normal local tools. Only configure servers you trust.
