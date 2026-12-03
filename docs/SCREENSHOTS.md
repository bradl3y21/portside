# Portside screenshots

Captures of the Portside desktop client. Everything shown is local: the model,
the projects, the chats, the browser panel and the voice server all run on the
machine. There is no cloud account and no telemetry.

## Chat

![Portside chat](screenshots/chat.png)

A streaming reply with the token counts, context usage and the project/chat
sidebar. The status line shows the model, context size and free VRAM.

## Models

![Portside models](screenshots/models.png)

The local GGUF list: size, architecture, expert layout and per-expert memory.
**Start** launches the selected model; **Refresh** rescans the models folder.

## Browser panel

![Portside browser panel](screenshots/browser.png)

The split panel with Browser and Files tabs. The browser can be driven by the
model through MCP tools (`browser_navigate`, `browser_snapshot`, `browser_click`,
and the rest).

## Voice

![Portside voice](screenshots/voice.png)

The local voice server and transcript. Haru-4B runs locally; the text server
stays stopped while the voice server has the GPU.

## Tools and MCP

![Portside tools](screenshots/tools.png)

Tool calls from MCP servers. Each call is a reviewable card with its arguments,
state and result; tool calls are offered only to requests that ask for them.

## Projects

![Portside projects](screenshots/projects.png)

A project workspace with its own folder and chats. The coding console, LSP
tools, managed processes and the review gate all operate inside the project.
