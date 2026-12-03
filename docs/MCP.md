# MCP in Portside

Status: implemented and verified in the shipped exe (2026-12-02).

Portside exposes tools from local MCP servers to the model. The feature lives
in `src/mcp.rs` (client) and `src/web/app.rs` (schemas, policy, call handling).
It was missing from the README and the other docs, which is why it looked like
it did not exist.

## Servers

Configured in `%LOCALAPPDATA%\llm-client\mcp.json`:

```json
{
  "servers": {
    "raea": {
      "command": "C:\\...\\python.exe",
      "args": ["C:\\...\\raea_mcp.py"],
      "env": { "PYTHONUTF8": "1" },
      "enabled": true,
      "timeout_s": 300,
      "tools": ["raea_context", "raea_skill"]
    }
  }
}
```

- `command`/`args`/`env` start a stdio MCP server; `enabled` false hides it.
- `url` starts a **streamable HTTP** MCP server instead of a child process.
- `headers` adds HTTP headers, for example `Authorization`.
- `tools` is the default set offered to the model.
- `catalog` is a larger set discoverable through `mcp_tool_search` and
  enableable per chat. Catalog tools are not in the prompt until enabled.
- Servers start with the app. A server that fails to start contributes no tools.
- The current configuration includes `blender`, `blender-assets`, `sozai`,
  `raea`, `texture`, `assetforge` and `trellis`.
- **REA** is an optional built-in preset, not enabled by default. Settings →
  Reverse engineering writes a curated `rea` entry; see `docs/REA.md`.
- A leading UTF-8 BOM is tolerated (PowerShell writes one). A parse error is
  reported on stderr instead of silently disabling every server.

HTTP example:

```json
{
  "servers": {
    "x64dbg": {
      "url": "http://127.0.0.1:9094/mcp",
      "headers": { "Authorization": "Bearer <token>" },
      "enabled": true,
      "timeout_s": 300,
      "tools": ["get_registers"],
      "catalog": ["set_breakpoint", "read_memory"]
    }
  }
}
```

## Transports

- **stdio** (default): JSON-RPC lines over the child's stdin/stdout.
- **streamable HTTP**: POST to `url`; responses may be JSON or `text/event-stream`.
  The client sends `Accept: application/json, text/event-stream`, tracks the
  `Mcp-Session-Id` response header, and forwards `headers`.
- Legacy GET-SSE transport is not implemented yet.

## Tool names

Every tool is exposed as `mcp__<server>__<tool>`, for example
`mcp__blender__execute_blender_code`, `mcp__raea__raea_request_render`,
`mcp__assetforge__asset_forge_build`.

Portside translates the model's call back to the server's own tool name and
feeds the result into the same turn.

## Tool catalog and lazy tools

A server with a `catalog` list exposes two harness tools:

- `mcp_tool_search({query, limit})` searches the visible **and** catalog tools
  across allowed servers. It returns exposed names, descriptions and required
  arguments.
- `mcp_tool_enable({tools: [...]})` adds catalog tools to the chat session. The
  full schema is offered on the next round; the tool is then callable like any
  other `mcp__<server>__<tool>`.

This keeps large servers out of the prompt. REA has 274 upstream tools; 14 are
defaults and about 50 read-only tools are discoverable. Mutating/live tools are
not in the REA catalog. A model call to a hidden tool is refused even if the
name is guessed.

## Permissions

`.portside.json` in the project root controls it:

```json
{
  "permissions": {
    "mcp": "allow",
    "mcp_servers": ["blender", "raea", "assetforge"]
  }
}
```

- `permissions.mcp`: `allow`, `ask` or `deny`. **Default is deny.**
  A project with no `mcp` key denies every MCP call.
- `permissions.mcp_servers`: optional allowlist. Empty means every enabled
  server.
- Deny is deliberate: an MCP server can run code in another app (Blender).

## The UI toggle

A **`mcp` chip** sits beside `code` and `web` in the composer.

- It sets the session permission to allow/deny and reports the server count.
- It does not rewrite `.portside.json`; the next project open/restart resets to
  the project's own policy.
- Schemas are offered in **both chat and code** when the permission is allow.
  Before this change they were attached only in code mode while the system
  prompt still claimed the servers were connected — the model saw no callable
  tools and said so.

## Requirements and caveats

- `trellis` needs TRELLIS-Studio running on `127.0.0.1:7860`; its MCP process is
  `.mcp-venv\Scripts\python.exe trellis_mcp.py` from the Studio folder.
- `blender` needs Blender open with the MCP addon's server started.
- GPU-heavy generators cannot share the card with the 145B model comfortably;
  run one at a time.
- Tool calls are policy-checked per call as well as at schema time.

## Verification

1. Restart Portside after a rebuild.
2. Open the project and click **mcp**.
3. Ask: "list the MCP tools you can call." The answer should name
   `mcp__blender__*`, `mcp__raea__*`, `mcp__assetforge__*` rather than deny them.
4. For a real check, call `mcp__blender__get_scene_info` and expect the live
   Blender version and scene back.

Verified on 2026-12-02 in the release exe with the-return's policy
(`blender`, `raea`, `texture`, `assetforge`, `trellis`): the chip reported
**7 connected servers**, the model saw **83 `mcp__*` tools** in both chat and
code mode, and `tools/mock_openai.py MCPTEST` echoed the names back. The
project allowlist still hid `blender-assets` and `sozai` from the request.

HTTP and catalog verified on 2026-12-02 with a local streamable-HTTP MCP server:

- `initialize`, `notifications/initialized` and `tools/list` carried the
  `Authorization` header; the client echoed `Mcp-Session-Id`.
- `mcp__httptest__echo` returned `HTTP MCP echo: hello-http` from an SSE
  response.
- `mcp_tool_search "hidden"` found the catalog-only tool,
  `mcp_tool_enable` enabled it, and the next round called it successfully. The
  tool was absent from the prompt before enablement.
