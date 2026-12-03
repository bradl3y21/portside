# Chat windows

Status: **implemented**, 2026-12-03.

Portside can open one chat per separate window. This is the parallel-work path:
keep the main shell for projects, models and settings, and pop a chat out when
you want two conversations visible or on different monitors at once.

The detached window is deliberately **chat-only**: transcript, composer, model
and server state, tool cards, context meter and approvals. It does not clone the
sidebar, tabs, models page, settings page, voice tab or split panel.

## Open a window

Hover a chat row in the sidebar and click the **↗** button. The main app spawns
a second Portside process with:

```text
llm-client web --chat <chat-id>
```

The child inherits the active project, port and engine kind through
`PORTSIDE_PROJECT`, `PORTSIDE_PORT` and `PORTSIDE_EDGE0`, loads that exact chat
from disk, and points its WebView at `chat.html`.

The **◫** button (or **+ Split** above the chat list) does the same and also
tiles the main window to the left half and the chat to the right half. This is
a visual split using two windows, not a second chat pane inside the same
WebView.

## Behavior

- Uses the server that is already running; it never starts or stops a model
  server itself.
- Each window has its own transcript, composer, cancellation flag and
  approvals.
- Chats are stored in the same per-project chat files as the main app.
- `/stop`, `/new` and approvals work in the chat window.
- Tool calls and results render as collapsible cards under the assistant turn.
- Closing the window does not close the main app or the server.

## Limits

- Windows are separate processes, not tabs in one process.
- Team chats stay in the main **Team** tab; the sidebar does not offer detached
  windows for them, so the member board and steering remain together.
- Opening the **same** chat in two windows is allowed but not locked; the last
  writer wins, so use one window per chat when you can.
- The detached window does not expose models, settings, voice, browser, mobile
  or project management yet. Use the main window for those.
- If no server is running, the window shows `server not running` and stays
  read-only until one is started from the main window or another client.
- Drag-and-drop images are not wired into the chat-only surface yet.

## Verification

- Main window with a project and one saved chat: clicking **↗** created a second
  Portside process titled `Portside - <chat title>`.
- The child loaded the selected chat's entries and rendered the transcript.
- `node --check ui-web/chat-window.js` passes.
- `cargo test`: **212 passed, 5 ignored, 0 failed** (2026-12-03).
