# Claude Code parity target

Status: **Phase 1, Phase 2 lifecycle hooks, Phase 3 headless tool loop and Phase 4 checkpoints/settings/plugins implemented**, 2026-12-03.

Claude Code is the second reference harness after OpenCode V2. Portside is not
trying to clone the terminal UI; it is pulling the parts that make Claude Code
good at working in a repository: hierarchical memory, project commands and
agents, hooks, a permissions model, and a headless surface.

Sources:

- <https://code.claude.com/docs/en/memory>
- <https://code.claude.com/docs/en/slash-commands>
- <https://code.claude.com/docs/en/sub-agents>
- <https://code.claude.com/docs/en/hooks>
- <https://code.claude.com/docs/en/hooks-guide>
- <https://code.claude.com/docs/en/settings>
- <https://code.claude.com/docs/en/cli-reference>
- <https://code.claude.com/docs/en/headless>
- <https://code.claude.com/docs/en/checkpointing>
- <https://code.claude.com/docs/en/skills>
- <https://code.claude.com/docs/en/plugins/overview>

## What Claude Code does well

### Memory: CLAUDE.md hierarchy

- Loads `~/.claude/CLAUDE.md`, then `CLAUDE.md` and `.claude/CLAUDE.md` from the
  working directory and its parents, then `CLAUDE.local.md` for personal,
  gitignored notes.
- Subdirectory `CLAUDE.md` files load on demand when Claude reads or edits a
  file there.
- `@path/to/file` imports expand into the same context. Imports can nest four
  hops, resolve relative to the importing file, support `\ ` escaped spaces and
  `~`, and skip Markdown code spans and fenced blocks.
- `AGENTS.md` works as the project instructions when no `CLAUDE.md` or
  `CLAUDE.local.md` exists. A `CLAUDE.md` can `@AGENTS.md` to share one file
  with other tools.
- `/init` scans the repository and writes a starting `CLAUDE.md`; `/memory`
  lists and edits the loaded files.
- CLAUDE.md is context, not enforcement. Hooks are the enforcement layer.

### Commands

- Markdown files under `.claude/commands/` and `~/.claude/commands/`. Nested
  folders become `/team/review`-style names.
- Frontmatter: `description`, `argument-hint`, `allowed-tools`, `model`.
- `$ARGUMENTS` is the full argument string; `$1`..`$9` are positional.
- `!` + backtick runs a shell command before the prompt is submitted; `@file`
  attaches a file; the body never enters the system prompt.

### Subagents

- Markdown files under `.claude/agents/` and `~/.claude/agents/`.
- Frontmatter: `name`, `description`, `tools`, `disallowedTools`, `model`,
  `permissionMode`, `maxTurns`, `memory`, `skills`, `hooks`, `isolation`,
  `background`, `color`.
- Each subagent runs in its own context window with its own tool pool and
  permission mode. Claude delegates automatically from the description, or the
  user invokes it explicitly.
- Project and user agents merge by name; managed agents win. Plugin agents are
  namespaced.

### Hooks

- Lifecycle events: `SessionStart`, `Setup`, `UserPromptSubmit`,
  `UserPromptExpansion`, `PreToolUse`, `PermissionRequest`, `PostToolUse`,
  `PostToolUseFailure`, `PostToolBatch`, `Notification`, `SubagentStart`,
  `SubagentStop`, `Stop`, `StopFailure`, `PreCompact`, `PostCompact`,
  `SessionEnd`, and more.
- Hooks are defined in `.claude/settings.json`, `.claude/settings.local.json`,
  `~/.claude/settings.json`, managed policy, plugins, skills and agent
  frontmatter.
- Command hooks receive event JSON on stdin. Exit code 2 blocks; stdout can
  return `permissionDecision`, `decision`, `reason`, `additionalContext`, or
  `updatedInput`.
- Matchers narrow by tool name (`Bash`, `Edit|Write`, `mcp__github__.*`).
- Hooks are the deterministic gate; CLAUDE.md is guidance.

### Settings and permissions

- Settings merge from managed policy, user (`~/.claude/settings.json`), project
  (`.claude/settings.json`) and local (`.claude/settings.local.json`).
- `permissions.allow`, `permissions.deny` and `permissions.ask` accept ordered
  tool rules such as `Bash(git *)`, `Edit(src/**)` and `mcp__github`.
- Permission modes: `default`, `acceptEdits`, `plan`, `bypassPermissions`, plus
  newer auto/dontAsk modes.

### Headless and checkpoints

- `claude -p` runs non-interactively with `--output-format text|json|stream-json`,
  `--input-format text|stream-json`, `--allowedTools`, `--disallowedTools`,
  `--permission-mode`, `--continue`, `--resume`, `--max-turns`, `--model`,
  `--json-schema` and `--include-partial-messages`.
- Automatic checkpoints, `/rewind` and Esc Esc restore the conversation, the
  code, or both.
- `/context`, `/compact`, `/cost` and auto-compaction keep long sessions usable.
- Skills are progressive-disclosure `SKILL.md` folders; plugins package
  commands, agents, skills, hooks, MCP servers and panels.

## Portside today

| Area | Claude Code | Portside | Status |
| --- | --- | --- | --- |
| Project memory | `CLAUDE.md` hierarchy, `@imports`, `AGENTS.md` fallback | `AGENTS.md` + `.portside/rules`; now `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`, global `~/.claude/CLAUDE.md`, `@imports` | **Phase 1** |
| Commands | `.claude/commands`, `$ARGUMENTS`, `$1..$9`, `!` blocks, `allowed-tools` | `.opencode`/`.portside` commands + `$ARGUMENTS`, `$1..$9`, `!` blocks; now `.claude/commands` and `argument-hint` / `allowed-tools` parsing | **Phase 1** |
| Subagents | `.claude/agents`, tools, permissionMode, memory, auto-delegation | Markdown agents, modes, model/steps/hidden/permissions; now `.claude/agents` defaults to `subagent` and parses `tools`, `permissionMode`, `memory` | **Phase 1** |
| Team chats | Teams of bots with shared work | `/team <goal>`, live team board in the chat, Team tab, presets `web`/`app`/`review`, shared workspace writers and a team board of reports | **new** |
| Skills | `.claude/skills`, progressive disclosure, preloading | `.portside`/`.claude`/`.agents` skills, progressive disclosure, `skill` tool | **near parity** |
| Hooks | Full lifecycle, command/HTTP/MCP/prompt/agent hooks | `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch`, `UserPromptSubmit`, `UserPromptExpansion`, `Stop`, `StopFailure`, `PreCompact`, `PostCompact`, `SessionStart`, `SessionEnd`, `Setup`, `PermissionRequest`, `Notification`, `SubagentStart` and `SubagentStop` command/HTTP hooks with JSON stdin, exit code 2, timeouts and `${CLAUDE_PROJECT_DIR}`; MCP/prompt/agent hook types next | **Phase 2 partial** |
| Settings | Layered JSON, permissions allow/deny/ask | `settings.json` + `.portside.json`, client/project permission modes, deny prefixes, command scanner; Claude `permissions.allow/deny/ask` merge, deny wins, `/trust` and `/untrust` | **near parity** |
| Headless | `-p`, JSON/stream-JSON, SDK | `llm-client -p` with the shared tool loop, text/json/stream-json, tool events, `--max-turns`, tool filters, permission modes, sessions, `--session-id`, JSON Schema and partial messages; SDK and GUI-only tools next | **Phase 3 partial** |
| Checkpoints | Automatic snapshots, `/rewind` | Per-turn rollback/redo, checkpoints, git view and `/rewind both|code|chat` | **parity** |
| Plugins | Marketplaces, plugin components | Local `.portside/plugins` / `.claude/plugins` / `.claude-plugin` plugins: commands, agents, skills, hooks and MCP config files; `/plugins`, `/plugin enable|disable`; no plugin tools, panels or npm marketplaces yet | **partial** |
| References | Named local/Git directories, attach | `@file` pins and named local `references` from `.portside.json` (`@name`); Git-backed references next | **partial** |

## Phase 1 - implemented

1. **CLAUDE.md hierarchy and imports.**
   - Loads global `~/.claude/CLAUDE.md`.
   - Loads `CLAUDE.md`, `.claude/CLAUDE.md` and `CLAUDE.local.md` from the
     workspace and up to six parent directories, root first.
   - Expands `@path` imports recursively (max four hops), relative to the
     importing file, with `~` support, escaped spaces, and code-fence / inline
     code skipping.
   - Keeps `AGENTS.md` working alongside it.
2. **`.claude/commands`.**
   - Global `~/.claude/commands` and project `.claude/commands`.
   - Existing `$ARGUMENTS`, positional arguments and `!` shell blocks work.
   - Parses Claude's `argument-hint` and `allowed-tools` frontmatter into the
     command model. The body remains out of the system prompt.
3. **`.claude/agents`.**
   - Global `~/.claude/agents` and project `.claude/agents`.
   - Agents without a `mode` default to `subagent`, so Claude-style agents are
     offered through the `task` tool and `/agents`.
   - Parses `tools`, `permissionMode` and `memory`; the existing model, steps,
     hidden and permission fields still apply.

Acceptance tests added in `src/instructions.rs`, `src/commands.rs` and
`src/agents.rs`:

- `CLAUDE.md` plus `@docs/testing.md` expands into the project instructions.
- A `.claude/commands/team/audit.md` exposes `argument-hint` and
  `allowed-tools`.
- A `.claude/agents/reviewer.md` loads as a `subagent` with parsed tools,
  permission mode and memory.
- Existing `AGENTS.md`, OpenCode and `.portside` behavior still loads.

## Phase 2 - hooks

Implemented:

1. Command hooks from `.claude/settings.json`,
   `.claude/settings.local.json` and `~/.claude/settings.json` (or
   `$CLAUDE_CONFIG_DIR/settings.json`) for `PreToolUse`, `PostToolUse`,
   `PostToolUseFailure`, `PostToolBatch`, `UserPromptSubmit`, `Stop`,
   `PreCompact`, `SessionStart`, `SessionEnd`, `PermissionRequest`,
   `SubagentStart` and `SubagentStop`.
2. Event JSON on stdin; exit code 2 blocks; `permissionDecision` deny/ask,
   `decision` block, `reason` and `additionalContext` are honored.
3. Tool-name matchers: `*`, exact, `A|B`, `A,B` and `prefix.*` (for example
   `mcp__.*`).
4. Hooks stay **off unless configured** and never enter the prompt. Hook output
   enters the turn only when a hook fires. Global hooks and
   `.claude/settings.local.json` are trusted; committed project
   `.claude/settings.json` hooks need `.portside/trust-hooks` (or
   `PORTSIDE_TRUST_PROJECT_HOOKS=1`).
5. Tool events run through a wrapper around the real `run_tool`, so GUI,
   subagents and headless calls use the same gate. `PermissionRequest` runs
   before every approval dialog, and subagent start/stop wrap the child.
6. Each hook has a timeout (default 60s, max 600s). A timed-out hook is killed
   and blocks. `${CLAUDE_PROJECT_DIR}` / `$CLAUDE_PROJECT_DIR` expand in the
   command and arguments.

Still next:

- `Notification`, `Subagent*` wiring for every UI path and the remaining
  Claude lifecycle events.
- HTTP, MCP tool, prompt and agent hook types.
- A workspace-trust dialog and regex/`if`-condition matchers.

Acceptance (verified): a `PreToolUse` hook matching `Bash` blocks a command by
exit code 2 and by JSON `permissionDecision: deny`; a `PostToolUse` hook adds
`additionalContext` after `Edit`; a non-matching matcher leaves the tool alone;
no hook configuration adds zero prompt tokens; timeouts and placeholder
expansion are covered; Claude permission rules merge into the Portside model.

## Phase 3 - headless tool loop

Implemented `llm-client -p "prompt"` with the shared tool loop:

- `--output-format text|json|stream-json`
- `--allowedTools` / `--disallowedTools`
- `--permission-mode default|acceptEdits|plan|bypassPermissions`
- `--continue` and `--resume <session>`
- `--max-turns`
- JSON result with `result`, `session_id`, `usage`, `num_turns` and, in
  `stream-json`, `tool_use` / `tool_result` events.

The loop reuses `web::app::run_tool`, its permission checks and the hook wrapper.
Sessions live under `%LOCALAPPDATA%\llm-client\headless`. Headless has no
approval dialog, so `ask` becomes `deny`; `acceptEdits` and
`bypassPermissions` grant the expected tools.

Still next:

- `--session-id`, JSON Schema, partial-message controls and an SDK.
- The GUI's todo/mission/subagent/browser tool set on the headless path.
- Auto-continue and plan review gates for long headless runs.

## Phase 4 - checkpoints, settings and plugins

Implemented:

1. **`/rewind`** over the existing undo/checkpoint records. `/rewind` restores
   both history and files, `/rewind code [n]` restores only file edits, and
   `/rewind chat [n]` truncates only the conversation. `/redo` replays the saved
   redo record.
2. **Settings and permissions.** Claude `permissions.allow/ask/deny` merge into
   the Portside rules. `Bash(...)`, `Edit(...)`, `Write(...)` and `mcp__...`
   patterns are honored. Deny wins over allow rules and deny prefixes. `/trust`
   and `/untrust` manage `.portside/trust-hooks` from the composer.
3. **Skill preloading and allowed-tools.** Command frontmatter `skills` and
   `allowed-tools` grant and preload for one turn. Agent frontmatter `skills`
   preload into the child system prompt, and `tools` / `disallowedTools` filter
   the child tool pool. Agent `permissionMode` is applied.
4. **Local plugins.** Discovery from global `~/.claude/plugins`, project
   `.claude/plugins`, `.portside/plugins` and a workspace-root
   `.claude-plugin/plugin.json`. Plugins are off until enabled. `/plugins` lists
   them, `/plugin enable|disable <id>` changes state in
   `.portside/plugins.json`. Enabled plugins contribute namespaced commands,
   agents, skills, hooks and MCP config files.
5. **`@reference` and `@file`.** `@file` pins already worked; named local
   references are now read from `.portside.json` `references` and attached as
   hidden context with a file tree and README body.

Acceptance (verified): `/rewind` modes, plugin enablement, namespaced plugin
commands, skill and allowed-tools grants, deny-over-allow precedence and
reference context are covered by tests and live runs.

Still next:

- MCP tool, prompt and agent hook types.
- Plugin tool schemas through the searchable catalog, plugin panels and npm
  marketplaces.
- Git-backed `@reference` directories.

## Prefill budget

Every phase must preserve the existing OpenCode rules:

- No always-on hook, command, agent or plugin schema.
- Agent and command lists are names plus short descriptions only.
- Hook definitions never enter the prompt; only their stdout on a matching
  event.
- Headless mode is a separate client, not extra GUI context.
- Keep system prompt + project instructions under 8,000 characters.
