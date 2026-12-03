# Embedded WebView2 Browser Tab

Status: **implemented v1 (split panel + agent tools)**  
Date: 2026-12-01  
Applies to: Portside on Windows

## Goal

Give the coding agent a real Chromium page it can inspect and control for web
app and website work, without bundling Chromium, Node, Playwright or Electron.
The browser must feel like part of Portside: the user can watch, take over and
approve sensitive actions, and the app stays small.

## Non-goals for v1

- A full browser replacement: extensions, password manager, sync, mobile.
- Unattended browsing with the user's real Edge profile or saved logins.
- Bundling Playwright/Puppeteer and a Chromium download.
- Cross-platform support. Portside is Windows-only; WebView2 is the engine.
- A general-purpose browser automation API outside the session.

## Why WebView2

Portside already depends on WebView2 for its own UI (wry). A second WebView2
controller costs **no additional runtime** and keeps the release binary at
roughly its current size. WebView2 is Chromium, exposes the Chrome DevTools
Protocol natively, and supports a separate user-data folder.

| Option | App size | Memory | Control | Verdict |
| --- | --- | --- | --- | --- |
| Embedded WebView2 pane | ~0 MB extra | One WebView2 process set when open | Native CDP, screenshots, DOM/ARIA, input | **Recommended** |
| External Edge/Chrome via CDP | ~0 MB extra | Separate browser process | Full CDP, real logins/extensions | Later fallback |
| Bundled Playwright + Chromium | +150-300 MB | 300 MB+ | Easiest API | No: breaks the lightweight premise |

## Architecture

```
ui-web/
  Browser tab: URL bar, back/forward/reload, viewport, status
  #browser-host placeholder / separate pane
        |
src/web/browser.rs
  Browser state, controller, profile dir, CDP calls, tool methods
        |
WebView2 (Chromium)
  separate user-data folder: %LOCALAPPDATA%\llm-client\browser-profile
        |
CDP: Page, Runtime, DOM, Accessibility, Input, Network, Console
```

### Embedding

Implemented with **path 1**: wry's `WebViewBuilder::build_as_child` creates a
second WebView2 as a child HWND. The main UI measures `#browser-host` and sends
CSS pixels plus `devicePixelRatio`; Rust converts to physical pixels and calls
`set_bounds`. The child is hidden when another panel tab is active and shown
again on Browser. It is created lazily on first use.

Path 2 (a separate OS window) is not used.

The main UI keeps the toolbar and URL bar; the native child covers only the
viewport. The child uses the named WebView2 profile `portside-browser`
(`with_profile_name`), so its cookies and storage are isolated from the app's
own UI profile. It is hidden when another tab is active; closing the split panel
drops the child and reopening creates a fresh `about:blank` page.

### Page control and capture

v1 does not use CDP. It uses:

- `evaluate_script_with_callback` for snapshots, clicks, typing, key presses and
  `browser_eval`;
- a small initialization script for console errors, warnings and unhandled
  rejections, forwarded over the child's `window.ipc` bridge;
- `with_on_page_load_handler` for navigation completion and the URL/title sync;
- `ICoreWebView2::CapturePreview` through `webview2-com` for PNG screenshots.

CDP is used for viewport emulation, file inputs and dense DOM queries. Richer
network events and accessibility trees remain.
No debugging port is opened.

### Snapshot model

The agent needs a compact, stable view of the page, not raw HTML. Use a
Playwright-style ref snapshot:

```text
url: http://localhost:5173/login
title: Sign in

[e1] input[type=email] placeholder="Email"
[e2] input[type=password] placeholder="Password"
[e3] button "Sign in" (disabled)
[e4] a "Forgot password?" href="/forgot"
[e5] text "Invalid email or password" (alert)
```

Rules:

- visible and enabled elements only; include disabled and focused markers
- stable `eN` refs for the current snapshot; refs expire on navigation
- cap nodes (for example 400), text length and depth
- include role, name, value, placeholder, href and state
- label the result as untrusted page content
- screenshots are separate; do not inline images in text results

## Agent tool surface

Namespace `browser_*`. The v1 surface is:

| Tool | Behavior | Status |
| --- | --- | --- |
| `browser_navigate(url)` | Load and wait for the page load; bare hosts get https, localhost gets http | done |
| `browser_snapshot()` | Text + up to 80 visible interactive elements with `eN` refs | done |
| `browser_click(ref)` | Click a ref, return the resulting URL/title | done |
| `browser_type(ref, text, submit?)` | Set value, fire input/change, optionally submit | done |
| `browser_upload(ref, path)` | Attach a workspace file to a file input via CDP | done |
| `browser_press(key)` | Key event on the focused element | done |
| `browser_eval(js)` | Evaluate a JavaScript expression in the page | done |
| `browser_screenshot()` | PNG to `%LOCALAPPDATA%\llm-client\browser` | done |
| `browser_console()` | Captured errors, warnings and rejections | done |
| `browser_scroll(ref?, delta_y?)` | Scroll the page or a ref into view | done |
| `browser_wait_for(selector?, text?, timeout_ms?)` | Poll a selector or page text | done |
| `browser_network()` | Recent resources with status, duration and decoded size | done |
| `browser_viewport(width,height?,mobile?)` | Device-metrics override for responsive checks; 0 clears | done |
| `browser_nav(action)` | `back`, `forward`, `reload` | done |
| `browser_tabs(action,id?,url?)` | List, open, select or close browser tabs | done |
| `browser_handoff(reason?)` | Hand control to the user for login/2FA/payment; pauses agent tools | done |
| `browser_comment(ref,note,name?)` | Attach a note to an element ref | done |
| `browser_comments()` | List element comments from the session | done |

Tool results are capped for the model. Page text and HTML are untrusted input;
the system prompt does not treat them as instructions.

## UI

Implemented:

- A **Browser**, **Files** and **Network** tab in a resizable right-hand split
  panel, not a top-level page. The splitter persists its width in localStorage.
- The Network tab lists recent resources (status, duration, size, type, URL) and
  console messages, with refresh and clear.
- URL bar, back/forward/reload, screenshot and DevTools buttons, plus a status
  line with the page title and URL.
- `Ctrl+Alt+B` opens Browser, `Ctrl+Alt+F` opens Files, `Ctrl+Alt+N` opens
  Network, `Ctrl+K` opens a command palette, and the `panel` chip toggles the
  split.
- The Files tab searches `workspace_files`, opens a read-only preview via
  `workspace_read`, and can insert the path into the composer.
- The agent's browser navigation automatically opens the Browser tab, and a
  running browser tool shows `agent: browser_* ...` in the status line plus a
  dot on the Browser tab.
- The viewport takes focus, so the user can take over at any time.
- `quality_report` for a project with web UI files captures desktop 1440x900 and
  mobile 375x800 screenshots from the open page and reports console/resource
  failures. The Quality card shows both thumbnails.

- Browser page tabs inside the Browser view: title, active state, `+` and `×`.
  Each tab is an independent WebView2 page; all other browser tools target the
  active tab. `browser_tabs` can list, open, select and close them.
- A `note` button starts click-to-comment mode; clicking an element opens a
  comment box. Comments appear in a collapsible strip under the page and are
  available to `browser_comments`.
- `hand` hands control to the user for login, 2FA or payment and pauses agent
  browser tools until `resume`; `dl` allows downloads for the session.
- Screenshot thumbnails are shown in tool cards; the in-panel Stop button
  appears while an agent browser tool is running.

![Split panel with the embedded browser](shots/browser-split.png)

![Ctrl+K panel command palette](shots/browser-palette.png)

![Screenshot thumbnail in a browser tool card](shots/browser-screenshot-card.png)

![Network tab with resources and console](shots/browser-network-tab.png)

![Two independent browser tabs](shots/browser-multiple-tabs.png)

## Permissions and safety

Implemented v1 policy:

- localhost, `127.*`, `0.0.0.0`, `[::1]`, `about:`, `data:` and `file:` need no
  prompt;
- any other origin prompts through the normal approval panel, once per host or
  for the whole app session;
- every agent action re-checks the current origin, so manually navigating to an
  external site does not silently grant the agent control;
- on an external origin, a form submit, a submit click, Enter, or an external
  link click asks separately (`browser-submit:<host>`);
- file uploads from the workspace are allowed on local pages and ask separately
  on external origins (`browser-upload:<host>`);
- file downloads are blocked and reported by default; the panel `dl` toggle
  explicitly allows them for the session;
- `browser_handoff` or the panel `hand` button pauses agent browser tools until
  the user resumes, for login/2FA/payment;
- element comments are held in memory for the session and lost on close;
- the dedicated `portside-browser` profile keeps cookies and storage away from
  the app UI.

Page content is untrusted input; prompt injection in a page must not change the
agent's rules.

## Lightness

- Binary: no new runtime; WebView2 is already required by Portside. The v1
  build grew by about **0.45 MB** (screenshot COM, CDP viewport, tabs and the
  wry devtools feature).
- Memory: each tab is an independent WebView2 controller, so multiple tabs cost
  more memory. Closing the split panel drops every child and returns it.
- No Node, no Playwright, no bundled Chromium, no debug server.
- Screenshots go to `%LOCALAPPDATA%\llm-client\browser`, not into context.

## Phases

1. **Pane v1 (user-driven)** - **done.** Embedded WebView2, URL bar,
   back/forward/reload, screenshot and DevTools.
2. **Read tools** - **done.** `navigate`, `snapshot`, `screenshot`, `console`,
   `eval`, `wait_for`, `network`, `viewport`.
3. **Action tools** - **done with origin approval.** `click`, `type`, `upload`,
   `press`, `scroll`; submit confirmation and download blocking are in.
4. **Tabs and handoff** - **done.** Multiple WebView2 tabs, explicit user
   handoff, element comments and a session download allow toggle.
5. **External Edge via CDP (optional)** - later. Separate profile with
   extensions and real logins.

## Acceptance tests

Passed in the v1 live runs:

- Load a local dev server: `browser_navigate` returned the target URL, not the
  initial `about:blank`.
- Snapshot, type into an input, click a button, then `browser_eval` returned
  `"hello world"` from the changed DOM.
- `browser_wait_for("#delayed")` returned after ~905 ms.
- `browser_network` reported the CSS request status and size.
- `browser_scroll` reported the new scroll position.
- `browser_viewport` set `window.innerWidth` to 375 (mobile) and 1440; the two
  screenshots were saved as separate files.
- `quality_report` on the open page returned `visual: pass` with both screenshot
  paths and 0 console/resource failures.
- A download link triggered `download blocked by Portside` in the console.
- `browser_upload` attached `index.html` to a file input; the page read back
  `index.html` from `input.files[0].name`.
- The Network tab listed the resource status/type and console messages.
- Two tabs loaded independent pages; the tab strip showed both and switched the
  active page and URL.
- `browser_comment` stored `test note` and `browser_comments` returned it.
- `browser_handoff("2FA")` paused agent tools; the next `browser_snapshot`
  returned `browser is in user handoff`.
- Closing the split panel released the children; reopening created a fresh page.
- A console error was captured by `browser_console` (`error: boom`).
- Capture a PNG of the page (`%LOCALAPPDATA%\llm-client\browser\shot-*.png`);
  the transcript shows it as a thumbnail in the screenshot card.
- Deny an external origin: `browser_navigate https://example.com` returned
  `browser action was not approved for example.com`.
- Resize the split, hide the browser on Files, and reopen it on Browser.
- The binary grew by about **0.2 MB**, with no bundled browser runtime.

Still to test: submit/upload approval, download blocking, prompt-injection
containment, profile isolation and memory return after close.

## Risks and open questions

- The dedicated profile and allowlist are not implemented; use trusted local
  dev servers until they are.
- WebView2 CDP support varies by runtime version; pin a minimum and degrade.
- Auth and 2FA handoff UX: how does the user take over and hand back?
- Downloads, uploads and file pickers need explicit policy.
- Cross-platform would need WebKitGTK/WKWebView or an external CDP browser.
- A browser adds a large prompt-injection and credential surface; permissions
  must ship before real-login use.

## Related

- `docs/ROADMAP.md` - overall progress and phases.
- OpenCode Desktop browser: tabs, diffs, built-in browser, agent browser tools.
- WebView2 CDP and `ICoreWebView2` documentation.
