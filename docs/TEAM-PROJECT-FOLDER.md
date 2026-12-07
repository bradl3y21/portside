# Team project folders — design note (requested 2026-12-05)

Status: **requested, not started.** Recorded during the `long_run` team that
built a Windows download manager inside `portside-notes`.

## The problem, as observed

A team run inherits the workspace of the project that is currently open. The
goal here was "a Windows download manager", the open workspace was the Android
notes app, so the architect had to open its report with "the workspace is an
Android notes app, not a Windows app", and the implementer nested a whole .NET
module under `portside-notes\windows\`. It also spent several tool calls poking
at a stray empty `Project\` folder, unsure whether that was the intended home.

That is backwards: the deliverable's home should be decided by the work, not by
whichever folder happened to be open. A team should be able to create or select
a proper project folder when the goal does not belong in the current workspace —
and should not silently reuse an unrelated or random directory.

## Current mechanics (why this happens)

- `team_start` pins the run to `settings.workspace`; every task and child gets
  that as its root, and ownership/worktree guards are scoped to it.
- The project list is owned by the UI (`projects.json` must not be hand-edited),
  so a child cannot register a new project today.
- Nothing in the research phase is allowed to say "this needs a different
  workspace"; the architect can only recommend a subfolder.

## Proposed behaviour

### 1. A workspace policy per run

`team_start` takes an explicit policy:

- `in_place` (default): today's behaviour, writes stay in the open workspace.
- `new_project`: the run gets its own folder, chosen before any writer starts.
- `ask`: the architect proposes a root during research; the run waits for the
  human to approve or edit the path before the first write.

The Team tab shows the policy and the resolved root in the run header, next to
the goal, so it is obvious where output will land.

### 2. Research may propose a different root

The research task gains an explicit output: **does this goal belong in this
workspace?** If not, it proposes a project name, a parent directory and a
one-line rationale. In `ask` mode this becomes a banner in the Team tab
("This workspace is an Android app; create `download-manager`?"), with
approve / change path / stay here. `stay here` is allowed but recorded as an
explicit human choice, not a default.

### 3. Creation goes through the app, not the filesystem

When approved, the host — not a child — creates the folder, initialises it
(git init when the workspace convention asks for it), adds it to the project
list through the existing UI ownership path, and points the run at it. The run
records the root in its ledger so resume uses the same folder.

Name rules: derived from the goal, lower-case, hyphenated, sanitised, no
collision with an existing project; the human can always override the path.

### 4. Guardrails

- No writes outside the resolved run root; the existing deny list, secret-file
  refusal and worktree guard continue to apply inside it.
- Never pick an existing folder silently; a non-empty candidate needs an
  explicit confirmation.
- Never nest a new product inside an unrelated repository when the policy is
  `new_project`; `windows/`-style submodules remain valid only for `in_place`.
- Declining the proposal must leave the current workspace untouched.

## Acceptance sketch

- Start a team on an Android project with a Windows-app goal, policy `ask`:
  the architect proposes a sibling project folder, the run shows it, and no
  writer runs until it is approved.
- Approve: the folder is created, registered in the project list, the run
  writes only there, and resume after an app restart uses the same root.
- Decline: no files are created anywhere, and the run either stops or continues
  `in_place` with that choice recorded in the ledger.
- `in_place` runs behave exactly as today.
- Creating inside an unrelated repo, or reusing a non-empty folder, requires an
  explicit confirmation.
