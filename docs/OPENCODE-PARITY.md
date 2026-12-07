# OpenCode V2 parity target

Status: planning, 2026-12-03.

OpenCode V2 is the reference for the harness surface: agents, commands, skills,
permissions, MCP, tools, sessions, snapshots, compaction, providers and a
headless API. Portside is already close on the core coding loop and ahead on
local model supervision, voice, Android and the browser split panel. This
document turns the remaining gap into a sequence instead of a feature list.

Source of truth: <https://opencode.ai/docs/>. The important pages are
[agents](https://opencode.ai/docs/agents/),
[commands](https://opencode.ai/docs/commands/),
[skills](https://opencode.ai/docs/skills/),
[plugins](https://opencode.ai/docs/plugins/),
[config](https://opencode.ai/docs/config/),
[permissions](https://opencode.ai/docs/permissions/) and
[references](https://opencode.ai/docs/references/).

## Prefill budget

Portside exists because the other clients make every token expensive to start.
Parity must not import that cost. These are hard rules for every feature:

- **Idle requests stay small.** No always-on tool schema, config dump, plugin
  catalog, agent list, command list or skill body. Lists are names plus short
  descriptions; bodies load on demand.
- **Lazy by default.** New tools, agents, commands, references, skills and
  plugins are advertised only when relevant or enabled for the chat. A tool the
  model cannot use must not be in the request.
- **Measure every change.** Capture `prompt_tokens` and first-token time for a
  fixed prompt before and after. A feature that adds more than **250 idle
  prompt tokens** needs an explicit opt-in and a documented reason.
- **Keep the absolute caps.** System prompt plus injected project instructions
  stay under **8,000 characters** before skills and tools. Tool schemas stay
  under **6,500 characters** unless a feature is explicitly enabled.
- **One small exe.** No Electron, Node sidecar, Playwright or bundled Chromium.
  Release stays **under 30 MB** and the shell idles near **24 MB**.
- **Lazy catalogs beat prompt growth.** MCP already does this with
  `mcp_tool_search` / `mcp_tool_enable`; use the same shape for plugins and
  optional tool groups. Code-mode `execute` should hide nested schemas rather
  than list them all.

Feature cost:

| Feature | Idle prefill cost | Rule |
| --- | --- | --- |
| Custom commands | **zero** | User-invoked; only the command list in the UI, never the model prompt |
| Custom agents | name + description | Body loads when the agent runs; listing is capped |
| Skills | already lazy | Cap descriptions; body only through `skill(name)` |
| References | alias + description | Directory listing or content only after attach/read |
| Plugins | **zero unless enabled** | Hooks and tools are opt-in; tool schemas go through a searchable catalog |
| Providers | **zero** | Config only; model catalogs are not injected |
| Policies | **zero** | Enforcement only |
| Formatters | **zero** | Run after writes, no prompt text |
| Themes/keybinds | **zero** | Client-only |
| Headless API/SDK | **zero** for the GUI | Separate client process; same permissions |
| `question` / `execute` | opt-in | `execute` hides nested tools; `question` only when enabled |

## Where Portside stands

| Area | OpenCode V2 | Portside today | Status |
| --- | --- | --- | --- |
| Core tools | read/glob/grep/edit/write/patch/shell, web, question, skill, subagent, execute, sessions, worktrees, browser | read/list/search/grep/glob/repo_map, write/edit/patch, shell, web, todo/mission, task, skill, browser, LSP, processes, mobile, docs, torrent | **near parity**; no `question`, no JS `execute`, no session/worktree tool namespace |
| Agents | Markdown/JSONC agents, primary/subagent/all, model, system, permissions, steps, hidden, color | Markdown agents, primary/subagent/all, model profile, system, steps, hidden, ordered edit/shell/mcp permissions; `/agents`, `/agent` | **A2 implemented**; read/web/skill/subagent rules and command background next |
| Commands | Markdown/JSONC slash commands, `$ARGUMENTS`, `$1`, shell blocks, agent/model, background | Markdown commands, `$ARGUMENTS`, `$1`..`$9`, shell blocks, agent/model; `subagent: true` deferred | **A1 implemented** |
| Skills | global/project `.opencode`, `.claude`, `.agents`, HTTP catalogs, `skill` permission | `.portside`/`.claude`/`.agents`, progressive disclosure, `skill` tool | **partial**; global/HTTP catalogs and permission rules |
| Config | JSONC schema, global/system/project merge, hot reload, variables | `settings.json` + `.portside.json`, no schema, no hot reload | **partial** |
| Permissions/policies | ordered allow/ask/deny, saved approvals, shell scanner, external directories, policies | client/project modes, deny prefixes, session approvals, command scanner | **partial**; saved patterns and policies |
| Providers/models | many providers, custom endpoints, model variants, per-agent model | local GGUF + OpenAI-compatible, model profiles | **partial**; remote providers and variants |
| Sessions | tabs, rename, move, export/import, share | chat sidebar, no tabs/rename/export | **gap** |
| Snapshots/undo | filesystem snapshots, revert/redo | per-turn rollback/redo, checkpoints, git view | **parity** |
| Compaction | auto/manual, provider-native, keep/buffer | auto/manual, single blocking summary, audit | **partial** |
| Formatters | built-in/custom after writes | none | **gap** |
| LSP | diagnostics, navigation, rename, code actions, formatting | diagnostics, definition, references, hover, symbols | **partial** |
| References | named local/Git directories, attach | `@file` pins | **gap: `@reference`** |
| Attachments | images and PDFs | images | **partial** |
| Themes/keybinds | configurable CLI settings | fixed theme, fixed shortcuts | **gap** |
| API/SDK/ACP | HTTP API, JS client, Effect SDK, ACP | none | **gap** |
| Plugins | npm/local packages, hooks, tools, commands, agents, TUI/GUI panels, RPC | none | **gap** |
| Console/cloud | workspaces, SSO, budgets, harnesses | local-first, none | **out of scope** |
| Local-first extras | desktop app, browser, local models | GGUF supervisor/expert cache, voice, Android, eval runner | **ahead** |

## Sequence

### Phase A - Config surface (recommended first)

This is the most visible OpenCode feature and it reuses the existing skill
loader, subagent runner, slash-command path and permission model. Commands are
user-invoked and cost **zero idle prompt tokens**; agents add only a name and
description until they run.

1. **A1 custom commands.** Discover `.opencode/commands/**/*.md` and
   `.portside/commands/**/*.md`, plus a `commands` object in `.portside.json`.
   Expand `$ARGUMENTS`, `$1`..`$n` and `!` shell blocks; support `agent`,
   `model`, `subagent` and `description`; list them in `/commands` only. Do not
   inject command bodies into the system prompt.
2. **A2 custom agents.** Discover `.opencode/agents/**/*.md` and
   `.portside/agents/**/*.md`, plus an `agents` object. Support `mode`,
   `description`, `system`, `model`, `permissions`, `steps`, `hidden` and
   `color`. Register primary and subagent IDs; `/agents` lists them. Advertise
   only the name and description; the body loads when the agent runs.
3. **A3 config merge.** Load global then project JSON/JSONC, keep the `$schema`,
   merge arrays in order, and reload on save. Config itself is not prompt text.
4. **A4 skills parity.** Add global and HTTP skill catalogs and the `skill`
   permission rule; cap descriptions and keep the existing progressive
   disclosure.

Prefill gates:

- A1 changes no request unless the user invokes a command.
- A2 adds at most one short listing line per visible agent, under the 8,000
  character instructions cap.
- A4 adds no body; only names and capped descriptions.

Acceptance:

- Drop `.opencode/commands/review.md` with `$ARGUMENTS`; `/review src/auth.ts`
  submits `Review src/auth.ts for bugs.` through the normal composer.
- Drop `.opencode/agents/reviewer.md` with `mode: subagent` and a denied edit;
  `task(agent="reviewer")` runs and cannot edit, and `/agents` lists it.
- A global config overridden by a project config produces the project value.
- A skill is hidden from the model when the `skill` permission denies it.
- A fixed hello prompt has the same `prompt_tokens` before and after A1, and at
  most 250 more after A2.

### Phase B - Headless API and SDK

Expose the same session runner the GUI uses:

- `/api/info`, sessions, messages, events (SSE), tools and approvals.
- A small JS client and an SDK surface; later an ACP adapter and a TUI.
- The server must enforce the same permissions and worktree boundaries.
- The GUI keeps its current request shape; the API is an alternate client, not
  an always-on tool surface. **Zero idle prefill cost.**

Acceptance: `curl` creates a session, streams a tool round and an approval, and
a Node client can do the same without the GUI.

### Phase C - Plugins

The largest architectural risk. Start with local plugins before npm:

- Hooks: `tool.execute.before/after`, `chat.message`, `permission.ask`.
- Extensions: custom tools, commands, agents and panels.
- Load from `.portside/plugins/` and configured package paths; show status and
  reload; never bypass permissions.
- Plugins are **off by default**. Enabled plugins advertise their tools through
  a searchable catalog, not every schema in every request. A plugin that cannot
  stay lazy is opt-in per chat.

Acceptance: a local plugin adds one tool and one hook, can be disabled, and a
failing plugin cannot take down the app. Idle `prompt_tokens` are unchanged
when no plugin is enabled.

### Phase D - Providers, sessions and UX

- Remote OpenAI-compatible providers, model variants and per-agent model.
- Session tabs, rename, move, export/import.
- `@reference` local/Git directories.
- Formatters after writes; LSP rename, code actions and formatting.
- Themes and configurable keybinds.
- `question` and JS `execute` tools.

Prefill gates: providers, sessions, references, formatters, themes and keybinds
are **zero idle cost**. A reference adds only an alias and description until it
is attached; `question` and `execute` are opt-in. `execute` hides nested tool
schemas instead of listing them.

### Phase E - Policies and safety

- Saved approval patterns, resource globs and external-directory policy.
- Managed/global deny rules that project config cannot override.
- Audit every policy decision in the checkpoint.

Prefill gate: **zero**. Policies are enforcement, never prompt text.

## Working agreements

- Stay local-first and one small exe: no Electron, Node sidecar, Playwright or
  bundled Chromium.
- Reuse the existing approval, checkpoint, mission and undo paths.
- Every new tool still follows the client Settings policy and project deny
  prefixes.
- Do not clone OpenCode's cloud console; it is not the target.
- Prefill is the product. A feature that cannot be lazy is not a feature yet.

## Prefill gate for every change

1. Capture `prompt_tokens` and first-token time for a fixed hello prompt.
2. Capture the idle system + tool schema size.
3. Land the feature; capture the same numbers.
4. If idle `prompt_tokens` grows by more than **250**, make the feature opt-in
   or do not ship it.
5. Run `cargo test`; keep the release under **30 MB** and at **0 warnings**.
6. Record the before/after numbers in the handoff.

## Implemented

**A1 custom commands** and **A2 custom agents** are in place (2026-12-03).
Commands load from `.opencode/commands` and `.portside/commands`; agents load
from `.opencode/agents` and `.portside/agents`. The task tool offers custom
subagent IDs, and `/agents` / `/agent` select a primary agent. Ordered agent
`permissions` arrays are enforced for edit/write, shell and MCP; read/web/skill
and subagent rules remain. See `docs/COMMANDS-AGENTS.md`.

**Composer modes** are in place (2026-12-07). The normal-chat composer carries
a Build/Plan picker that also lists project primary agents. `Shift+Tab` cycles
the enabled entries; Plan requires code mode and is read-only, and choosing
Build or a primary agent clears Plan. The picker is chrome only: it calls the
existing `set_plan` / `set_agent` paths, so no agent body is added to the
prompt. The interaction follows the common shape of OpenCode (primary agents),
Claude Code (plan as a read-only mode) and Codex (visible mode state).

## Next

Finish the config surface:

1. A2c read/glob/grep/webfetch/websearch/skill/subagent permission rules.
2. A1b command `subagent: true` through a background child.
3. A3 global/project JSONC merge, `$schema` and live reload.
4. A4 global/HTTP skill catalogs and the `skill` permission rule.

Then Phase B (headless API/SDK), keeping the GUI prefill unchanged.
