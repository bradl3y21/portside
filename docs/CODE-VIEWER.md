# Code viewer and editor

The **Code** tab is a workspace viewer and direct editor modelled on OpenCode's
file pane. It exists so a person can read what the agents are changing, and make
a quick fix, without leaving Portside.

## Features

- Workspace tree with collapsible folders, file-type badges and a filter box.
- **Changes view.** A `changes` toggle filters the tree to changed files and
  adds `M`/`A`/`D`/`R`/`?` badges. Changed files get a **diff** action (toolbar
  or tool card) showing a unified diff with old/new line numbers and green/red
  rows. Deleted files open their diff from the tree.
- **Live agent ownership.** While a team run is active, files owned by tasks
  show the task id (`t3`, `t4`, ...); a running task's badge is highlighted and
  the active file's status line says `t3 writing`. The tree updates as the run
  progresses.
- Tabs: a single click opens a preview tab (italic, replaced by the next
  preview); a double click pins it. The fixed **+** at the end of the strip
  opens quick open to add another pinned tab. Tabs and the active file are
  remembered per workspace in `localStorage`.
- Syntax highlighting for Rust, JS/TS, Python, Go, C/C++, Java/Kotlin, shell,
  SQL, JSON/JSONC, TOML, YAML, CSS, HTML/XML, Markdown, Dockerfile and Make.
  The highlighter is a small built-in tokenizer; there is no new dependency.
- Line numbers, horizontal scrolling, optional word wrap, and a status line with
  language, line count, size, short SHA-256 and a truncation warning.
- **Edit** turns the viewer into a textarea overlaid on the highlighted code, so
  colors and line numbers stay while typing. **Save** (`Ctrl+S`) writes the file;
  **cancel** (`Esc`) discards. The tab shows `*` while dirty, and the status line
  shows `modified`.
- Find in file (`Ctrl+F`) using the CSS Custom Highlight API, with match count
  and next/previous. In edit mode it selects the match in the textarea.
- Quick open (`Ctrl+P` on the Code tab, `Ctrl+Shift+P` from any tab) with fuzzy
  path ranking.
- Image previews (PNG, JPEG, GIF, WebP, BMP, ICO, SVG, AVIF) and a clear
  refusal for secret-looking files or binary files.
- Live refresh: the open file is polled with a cheap `workspace_stat` every
  2.5 s while the page is visible, refreshed on window focus, and refreshed
  immediately when a write/edit tool finishes. Refresh pauses while editing.
- Tool cards for `read`, `write`, `edit`, `create_file` and `apply_patch` get an
  **open** button that jumps to the file in the Code tab.
- **+ @** inserts `@path` into the chat draft; **open** hands the file to the
  default Windows application; **reload** re-reads it.

## Shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+P` | Quick open (Code tab) |
| `Ctrl+Shift+P` | Quick open from any tab |
| `Ctrl+F` | Find in the open file |
| `Enter` / `Shift+Enter` | Next / previous find match |
| `Ctrl+S` | Save while editing |
| `Esc` | Cancel editing (confirms when dirty) |
| `Tab` | Insert two spaces while editing |
| `Ctrl+W` | Close the active file tab |
| `Alt+Z` | Toggle word wrap |

## Layout

- `ui-web/code.js` — tree, tabs, viewer, editor overlay, highlighter, find,
  quick open and the live-refresh loop.
- `ui-web/index.html` — the Code page markup and the `code.js` script tag.
- `ui-web/app.css` — the `code-*`, `code-edit-*` and `tok-*` styles.
- `src/workspace.rs` — `Workspace::stat` (metadata only), `Workspace::asset`
  (bounded image bytes; sensitive paths refused), `Workspace::relative`
  (deleted-file paths) and `Workspace::write_document` (hash guard, line-ending
  preservation).
- `src/web/app.rs` — `workspace_stat`, `workspace_asset`, `workspace_open`,
  `workspace_write`, `workspace_status` and `workspace_diff` IPC handlers, plus
  the image MIME table and the git status/diff helpers.
- `src/web/assets.rs` — embeds `code.js` in the release binary.

## Changes and ownership

- `workspace_status` runs `git status --porcelain=v1 -z` and returns one entry
  per changed path. The changes toggle is remembered per workspace.
- `workspace_diff` compares `HEAD:<path>` with the working file and returns a
  unified diff. New and untracked files show as all additions; deletions show
  as all removals; binary files show a clear notice.
- Tool cards whose result already contains a unified diff get a **diff** button;
  it opens the same diff view without asking git again.
- Ownership comes from the active team run's `tasks[].files`. It is only shown
  when the run's workspace matches the Code tab's workspace. Running tasks are
  highlighted; finished tasks keep their badge as context.
- A non-git workspace disables the changes toggle and shows no badges.

## Editing

Human saves are direct. The **Save** action writes the file; there is no
approval dialog for the person who typed the change. The model-facing approval
modes are unchanged for agent tool calls.

The hard rails on a human save are:

- **Project deny still blocks.** If the project policy is `deny` for this path,
  the save is refused. An `ask` mode does not prompt the human; it is treated as
  allowed for a human-initiated save.
- **Workspace boundary and secret files.** `Workspace::document` refuses paths
  outside the root and sensitive names such as `.env` before any write.
- **Hash guard.** The read returns the file's SHA-256. The editor sends it back
  as `base_hash`; if the file changed since it was opened, the save is refused
  with a conflict and the UI offers to overwrite. This is what stops a save from
  silently clobbering an agent's write.
- **Line endings.** A CRLF file stays CRLF; the editor works on normalized
  `\n` text and the backend restores the original style.
- **No hidden snapshots.** The textarea's native undo covers the current edit;
  after a save, Git is the history. There is no separate Portside undo record for
  human edits.

Editing is disabled for images, binary files, secret files, read errors and
files truncated by the 240,000-character read cap, because saving a truncated
buffer would destroy the rest of the file.

## Limits

- `workspace_read` returns at most 240,000 characters to this tab (the Files
  panel keeps its 80,000-character default through the optional `limit`).
- Images are capped at 12 MiB.
- `workspace_files` lists at most 400 files and skips build folders; tabs are
  not pruned while the list is truncated.
- A unified diff is capped at 200,000 characters; the diff status line shows
  `truncated` when that happens.
- The viewer renders every line; there is no virtualisation yet, so very large
  files are truncated rather than fully rendered.
