# Custom commands and agents

Status: **implemented**, 2026-12-03.

OpenCode-style Markdown commands and agents are discovered from the project and
from the global config directory. Commands are user-invoked and cost no idle
prompt tokens. Agent bodies load only when the agent runs.

## Commands

Locations, lowest to highest precedence:

```text
%USERPROFILE%\.config\opencode\commands\
<project>\.opencode\commands\
<project>\.portside\commands\
```

Files are `.md`. Nested paths become `/`-separated command names:

```text
.opencode/commands/team/review.md  ->  /team/review
```

Example:

```md title=".opencode/commands/review.md"
---
description: Review code for correctness
agent: plan
model: coder
---

Review $ARGUMENTS. Report bugs first.
```

Frontmatter:

| Field | Behavior |
| --- | --- |
| `description` | Shown in the slash menu; defaults to the first body line |
| `agent` | `plan`, `build`, or a primary/all-mode project agent ID |
| `model` | Profile ID: `edge0`, `coder`, `small` or `default` |
| `subagent` | Parsed; background commands are not supported yet |

Arguments:

- `$ARGUMENTS` is the complete argument string.
- `$1`..`$9` are positional arguments; quotes group words.
- If the template has no placeholder, non-empty arguments are appended after a
  blank line.
- `!` + backtick runs a shell block before the prompt is submitted. The project
  `permissions.shell` must be `allow`; otherwise the command fails with a clear
  error.

The command body never enters the system prompt. The slash menu lists only
`name` and `description`.

## Agents

Locations, lowest to highest precedence:

```text
%USERPROFILE%\.config\opencode\agents\
<project>\.opencode\agents\
<project>\.portside\agents\
```

Files are `.md`; nested paths become `/`-separated IDs. The body is the agent's
instructions.

```md title=".opencode/agents/reviewer.md"
---
description: Reviews changes for correctness
mode: subagent
model: coder
steps: 3
---

Review only. Do not edit files. Return findings in severity order.
```

Frontmatter:

| Field | Behavior |
| --- | --- |
| `description` | Shown by `/agents` and in the task tool listing |
| `mode` | `primary`, `subagent`, or `all`; default `primary` |
| `model` | Profile ID for this agent's turns |
| `steps` | Maximum model rounds for the agent |
| `hidden` | Hide from `/agents` and the task tool |
| `permissions` | Ordered allow/ask/deny rules for this agent |

Subagent-capable, non-hidden agents are added to the `task` tool's agent enum.
They run read-only with `read`, `grep`, `glob`, `repo_map`, web and docs tools.
Built-in `general` remains the write-capable worktree worker.

Primary agents are selected with:

```text
/agents
/agent planner
```

The selected agent's instructions are appended to the harness system prompt for
its turns. This is an overlay, not a full replacement of the harness prompt;
tools, project instructions, skills, mission and the gate still apply.

## Agent permissions

```md
---
description: Locked agent
mode: primary
permissions:
  - action: edit
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: shell
    resource: "git status *"
    effect: allow
---
You are locked except for read-only git inspection.
```

Rules are ordered and the **last matching rule wins**. Actions and resources
accept `*` and `?` wildcards; `git status *` also matches `git status`.

Enforced today:

| Action | Resource | Enforced in |
| --- | --- | --- |
| `edit` / `write` | Target path | `write`, `edit`, `apply_patch`, `create_file`, `multi_edit` |
| `shell` | Command text | shell, `run_command`, `process_start`, command tools |
| `mcp` | Tool name | `mcp__<server>__<tool>` |
| `*` | Any | All of the above |

Not enforced yet: `read`, `glob`, `grep`, `webfetch`, `websearch`, `skill` and
`subagent` rules. Project permissions still apply underneath the agent rules;
a rule can narrow or widen the mode, but a tool the harness does not offer
cannot be granted. Custom subagents remain read-only.

## Limits

- `subagent: true` on a command returns a clear error for now. Put a
  `task(agent="...")` call in the template instead.
- Only `edit`/`write`, `shell`, `mcp` and `*` agent rules are enforced so far.
  `read`, `glob`, `grep`, `webfetch`, `websearch`, `skill` and `subagent` rules
  are parsed but not yet enforced; custom subagents remain read-only.
- `model` is a Portside profile ID, not OpenCode's `provider/model` form.
- Commands cannot override built-in slash commands; built-ins win.
- Bodies are capped: commands 24,000 characters, agents 8,000 characters.
- The agent body is only sent when that agent runs, so the idle prefill budget
  is unchanged.

## Verification

- `cargo test`: **191 passed, 5 ignored**.
- Live mock: `/echo hello world` submitted `ECHO: hello world`.
- Live mock: `/agents` listed `planner` and `reviewer`; `/agent planner` then
  `AGENTPING` returned `PLANNER_SEEN`.
- Live mock: `AGENTTASK` delegated to `reviewer`, the child returned
  `AGENT_REVIEWER_CHILD_OK`, and the parent returned `PARENT_AGENT_OK`.
- Live mock: `/agent locked` with `edit: deny` and `shell: deny` returned
  `write denied by project policy` and `command denied by project policy`, then
  `PERM_DENIED_OK`.
