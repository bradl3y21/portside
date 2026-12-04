//! wry (WebView2) shell for Portside.
//!
//! Debug builds read `ui-web/` from disk on every request, so a CSS or JS edit
//! is F5, not a cargo rebuild. Release builds embed the same files.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, Theme, WindowBuilder},
};
use wry::{
    http::{header::CONTENT_TYPE, Request, Response},
    DragDropEvent, PermissionKind, PermissionResponse, WebView, WebViewBuilder,
    WebViewBuilderExtWindows,
};

use app::{App, PollCfg};

#[cfg(windows)]
fn notify_window(window: &tao::window::Window) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::{
        FlashWindowEx, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY, MB_ICONINFORMATION,
    };
    let info = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd: HWND(window.hwnd() as *mut core::ffi::c_void),
        dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
        uCount: 6,
        dwTimeout: 0,
    };
    unsafe {
        let _ = FlashWindowEx(&info);
        let _ = MessageBeep(MB_ICONINFORMATION);
    }
}

#[cfg(not(windows))]
fn notify_window(_window: &tao::window::Window) {}

#[cfg(windows)]
pub(crate) fn work_area() -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut rect as *mut RECT as *mut core::ffi::c_void,
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    Some((
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}

#[cfg(not(windows))]
pub(crate) fn work_area() -> Option<(i32, i32, i32, i32)> {
    None
}

#[cfg(windows)]
pub(crate) fn tile_main_left() {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetForegroundWindow, GetWindowRect, SetWindowPos, SWP_NOACTIVATE,
        SWP_NOZORDER,
    };
    let Some((x, y, w, h)) = work_area() else {
        return;
    };
    let hwnd = unsafe {
        let title: Vec<u16> = "Portside\0".encode_utf16().collect();
        let found = FindWindowW(std::ptr::null(), title.as_ptr());
        if found.is_null() {
            GetForegroundWindow()
        } else {
            found
        }
    };
    if hwnd.is_null() {
        return;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            w / 2,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn tile_main_left() {}

fn eval_exit_if_requested() {
    if std::env::var_os("PORTSIDE_EVAL_EXIT").is_some() {
        crate::lsp::shutdown_all();
        crate::processes::stop_all();
        std::process::exit(0);
    }
}

fn app_log_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let dir = PathBuf::from(base).join("llm-client").join("logs");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("app.log")
}

fn app_log(msg: &str) {
    use std::io::Write;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("{stamp} {msg}\n");
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(app_log_path())
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

fn install_panic_log() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        let mut body = String::new();
        body.push_str(&format!("panic: {info}\n"));
        if let Some(loc) = info.location() {
            body.push_str(&format!(
                "location: {}:{}:{}\n",
                loc.file(),
                loc.line(),
                loc.column()
            ));
        }
        if let Some(s) = info.payload().downcast_ref::<&str>() {
            body.push_str(s);
            body.push('\n');
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            body.push_str(s);
            body.push('\n');
        }
        body.push_str(&std::backtrace::Backtrace::force_capture().to_string());
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(app_log_path())
            .and_then(|mut f| f.write_all(body.as_bytes()));
    }));
}

pub(crate) mod app;
mod voice;
#[cfg(not(debug_assertions))]
mod assets;

pub enum UserEvent {
    Ipc(String),
    Eval(String),
    Delta {
        idx: usize,
        reasoning: bool,
        text: String,
    },
    Reset {
        idx: usize,
    },
    RoundEnd {
        idx: usize,
        thought: String,
    },
    Replace {
        idx: usize,
        text: String,
        reasoning: String,
    },
    Sources {
        role: String,
        text: String,
    },
    Status {
        text: String,
        detail: Option<String>,
    },
    AgentDone {
        idx: usize,
        outcome: app::AgentOutcome,
    },
    Failed {
        idx: usize,
        error: String,
    },
    SubagentDone {
        project: String,
        chat: String,
        id: String,
    },
    TeamDone {
        project: String,
        chat: String,
        run_id: String,
        status: String,
        detail: String,
    },
    TeamModel {
        model: String,
        reply: mpsc::Sender<Result<(), String>>,
    },
    TeamParallel {
        parallel: u32,
        reply: mpsc::Sender<Result<(), String>>,
    },
    BrowserJob(app::BrowserJob),
    BrowserIpc {
        page: u64,
        body: String,
    },
    Files(Vec<PathBuf>),
    Drag {
        on: bool,
    },
    Compacted {
        history: Vec<crate::chat::Msg>,
        result: Result<crate::web::app::CompactReport, String>,
    },
    CompactionAudit(crate::store::CompactionRecord),
    Health {
        port: u16,
        info: Option<crate::server::HealthInfo>,
    },
    Voice(serde_json::Value),
    Hf(serde_json::Value),
    Tool {
        idx: usize,
        id: String,
        name: String,
        args: String,
        result: Option<String>,
        running: bool,
        ok: bool,
    },
    Undo(app::UndoEdit),
    #[allow(dead_code)]
    Approval {
        id: u64,
        title: String,
        body: String,
        reply: mpsc::Sender<app::ApprovalAnswer>,
    },
}

fn detach_console() {
    // Keep the parent console when diagnosing startup; a detached console hides
    // errors from the shell.
    if std::env::var_os("PORTSIDE_KEEP_CONSOLE").is_some() {
        return;
    }
    // A GUI launched from a terminal shares that console's lifetime. Replace it
    // with a hidden one so a child `serve` still inherits valid stdio.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{AllocConsole, FreeConsole, GetConsoleWindow};
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

        FreeConsole();
        if AllocConsole() != 0 {
            let hwnd = GetConsoleWindow();
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

fn mime(path: &str) -> &'static str {
    if path.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if path.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if path.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if path.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".ico") {
        "image/x-icon"
    } else if path.ends_with(".woff2") {
        "font/woff2"
    } else {
        "application/octet-stream"
    }
}

fn load(path: &str) -> Option<Vec<u8>> {
    #[cfg(debug_assertions)]
    {
        use std::path::Component;

        // Only plain relative paths: no `..`, no roots, no prefixes.
        let rel = std::path::Path::new(path);
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui-web");
        std::fs::read(root.join(rel)).ok()
    }
    #[cfg(not(debug_assertions))]
    {
        assets::get(path).map(<[u8]>::to_vec)
    }
}

fn serve(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = request.uri().path().trim_start_matches('/');
    if let Some(name) = path.strip_prefix("mobile/") {
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let file = app::mobile_image_file(name)
            .or_else(|| {
                let settings = std::fs::read_to_string(
                    std::path::Path::new(&std::env::var("LOCALAPPDATA").ok()?)
                        .join("llm-client")
                        .join("settings.json"),
                )
                .ok()?;
                let value: serde_json::Value = serde_json::from_str(&settings).ok()?;
                let workspace = value.get("workspace")?.as_str()?;
                let root =
                    std::fs::canonicalize(std::path::Path::new(workspace).join("mobile")).ok()?;
                let full = std::fs::canonicalize(root.join(name)).ok()?;
                full.starts_with(&root).then_some(full)
            })
            .or_else(|| {
                // The app process has no App state here; the capture folder is
                // the only other sanctioned location.
                let base = std::env::var("LOCALAPPDATA").ok()?;
                let root = std::fs::canonicalize(
                    std::path::Path::new(&base).join("llm-client").join("mobile"),
                )
                .ok()?;
                let full = std::fs::canonicalize(root.join(name)).ok()?;
                full.starts_with(&root).then_some(full)
            });
        if let Some(full) = file {
            if let Ok(bytes) = std::fs::read(&full) {
                return Response::builder()
                    .header(CONTENT_TYPE, "image/png")
                    .header("Cache-Control", "no-store")
                    .body(Cow::Owned(bytes))
                    .expect("valid image response");
            }
        }
    }
    let path = if path.is_empty() { "index.html" } else { path };

    match load(path) {
        Some(body) => Response::builder()
            .header(CONTENT_TYPE, mime(path))
            .header("Cache-Control", "no-store")
            .body(Cow::Owned(body))
            .expect("valid asset response"),
        None => Response::builder()
            .status(404)
            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Cow::Borrowed(&b"not found"[..]))
            .expect("valid 404 response"),
    }
}

fn initial_size() -> (f32, f32) {
    // Default 1180x780. The override exists so a review shot can be taken at
    // the same scale as a previous one.
    std::env::var("PORTSIDE_WEB_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        })
        .unwrap_or((1180.0, 780.0))
}

fn eval(webview: &WebView, js: String) {
    let _ = webview.evaluate_script(&js);
}

fn reply_js(id: u64, ok: bool, data: &serde_json::Value) -> String {
    let body = serde_json::to_string(data).unwrap_or_else(|_| "null".into());
    format!("window.__ps&&window.__ps.reply({id},{ok},{body})")
}

fn event_js(name: &str, data: &serde_json::Value) -> String {
    let name = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
    let body = serde_json::to_string(data).unwrap_or_else(|_| "null".into());
    format!("window.__ps&&window.__ps.event({name},{body})")
}

fn send_events(webview: &WebView, events: &[app::Event]) {
    for e in events {
        eval(webview, event_js(e.name, &e.data));
    }
}

/// Headless team entry point for the `team` CLI. The event loop is kept alive
/// for the proxy but never run; UI events are queued and discarded.
pub fn team_cli(
    project: &str,
    workspace: &str,
    preset: &str,
    goal: &str,
    port: u16,
) -> Result<(), String> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let result = app::headless_team(proxy, project, workspace, preset, goal, port);
    drop(event_loop);
    result
}

pub fn run(
    _model_flag: Option<PathBuf>,
    autostart: bool,
    ask: Option<String>,
    chat: Option<String>,
    page: i32,
    _pack_flag: Option<PathBuf>,
    _hot_flag: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    detach_console();
    install_panic_log();
    app_log("web start");

    let chat_only = chat.is_some();
    let (win_w, win_h) = if chat_only {
        (760.0, 860.0)
    } else {
        initial_size()
    };
    let page = if chat_only {
        "chat.html"
    } else {
        match page {
            1 => "models",
            2 => "settings",
            3 => "voice",
            _ => "chat",
        }
    };

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Health poller: one thread, fed a (port, is_edge0) pair on every change.
    let (health_tx, health_rx) = mpsc::channel::<PollCfg>();
    {
        let hproxy = proxy.clone();
        std::thread::spawn(move || {
            let Ok(mut cfg) = health_rx.recv() else {
                return;
            };
            loop {
                if cfg.0 > 0 {
                    let info = crate::server::health_info(cfg.0);
                    let _ = hproxy.send_event(UserEvent::Health {
                        port: cfg.0,
                        info,
                    });
                }
                match health_rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(next) => cfg = next,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    }

    let mut app = App::new();
    if let Ok(path) = std::env::var("PORTSIDE_PROJECT") {
        if !path.trim().is_empty() {
            if let Err(err) = app.switch_project(&path) {
                eprintln!("PORTSIDE_PROJECT: {err}");
            }
        }
    }
    if let Ok(port) = std::env::var("PORTSIDE_PORT") {
        if let Ok(port) = port.trim().parse::<u16>() {
            app.port = port;
        }
    }
    if std::env::var("PORTSIDE_EDGE0").ok().as_deref() == Some("1") {
        app.is_edge0 = true;
    }
    app.set_health_channel(health_tx);
    let chat_title = if let Some(id) = chat.as_deref() {
        if id == "new" {
            "new chat".to_string()
        } else {
            match app.handle("open_chat", &serde_json::json!({ "id": id }), &proxy) {
                Ok(_) => app
                    .chats
                    .iter()
                    .find(|chat| chat.id == id)
                    .map(|chat| chat.title.clone())
                    .unwrap_or_else(|| "chat".into()),
                Err(err) => {
                    app.status = format!("open chat failed: {err}");
                    "Portside chat".into()
                }
            }
        }
    } else {
        String::new()
    };

    // Test hook for the tool loop: lets a review run exercise the web path
    // without a mouse click on the toggle.
    if std::env::var_os("PORTSIDE_WEB_TOOLS").is_some() {
        app.web = true;
        app.settings.web = true;
    }

    // --autostart starts the selected engine before the window appears; the
    // boot payload then shows "starting...", and the health poller fills in the
    // rest. A failure is reported in the sidebar, not as a process exit.
    if autostart {
        if let Err(e) = app.start_server() {
            app.status = format!("start failed: {e}");
        }
    }

    let icon = Icon::from_rgba(
        include_bytes!("../../assets/portside-icon.rgba").to_vec(),
        64,
        64,
    )
    .ok();
    let window = WindowBuilder::new()
        .with_title(if chat_only {
            if chat_title.is_empty() {
                "Portside Chat".to_string()
            } else {
                format!("Portside - {chat_title}")
            }
        } else {
            "Portside".to_string()
        })
        .with_theme(Some(Theme::Dark))
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(win_w, win_h))
        .with_min_inner_size(LogicalSize::new(
            if chat_only { 520.0 } else { 860.0 },
            if chat_only { 480.0 } else { 560.0 },
        ))
        .build(&event_loop)?;
    if chat_only {
        window.set_focus();
    }
    #[cfg(windows)]
    if std::env::var("PORTSIDE_TILE").ok().as_deref() == Some("right") {
        tile_main_left();
        if let Some((x, y, w, h)) = work_area() {
            window.set_outer_position(PhysicalPosition::new(x + w / 2, y));
            window.set_inner_size(PhysicalSize::new(w / 2, h));
        }
    }

    let ipc_proxy = proxy.clone();
    let drag_proxy = proxy.clone();
    let webview = WebViewBuilder::new()
        // A custom-protocol page is not a secure origin by default, and
        // WebView2 refuses microphone access there. The https mapping gives
        // the same embedded assets at https://portside.localhost.
        .with_https_scheme(true)
        .with_autoplay(true)
        .with_permission_handler(|kind| match kind {
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .with_custom_protocol("portside".into(), move |_id, request| serve(request))
        .with_ipc_handler(move |request| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(request.body().clone()));
        })
        // Native OS drop: paths, not blobs. Returning true blocks WebView2's
        // default, which is to navigate the page to file:///...
        .with_drag_drop_handler(move |event| {
            match event {
                DragDropEvent::Enter { paths, .. } => {
                    if !paths.is_empty() {
                        let _ = drag_proxy.send_event(UserEvent::Drag { on: true });
                    }
                }
                DragDropEvent::Drop { paths, .. } => {
                    let _ = drag_proxy.send_event(UserEvent::Drag { on: false });
                    if !paths.is_empty() {
                        let _ = drag_proxy.send_event(UserEvent::Files(paths));
                    }
                }
                DragDropEvent::Leave => {
                    let _ = drag_proxy.send_event(UserEvent::Drag { on: false });
                }
                DragDropEvent::Over { .. } => {}
                _ => {}
            }
            true
        })
        .with_url(if chat_only {
            "portside://localhost/chat.html".to_string()
        } else {
            format!("portside://localhost/#{page}")
        })
        .build(&window)?;

    // `--ask` types into the real composer and clicks Send, so it exercises the
    // same path a user does. The snippet retries until the page has booted.
    if let Some(q) = ask {
        let q = serde_json::to_string(&q).unwrap_or_else(|_| "\"\"".into());
        let js = format!(
            r#"(function t(){{var d=document.querySelector('#draft');var s=document.querySelector('#send');var st=document.querySelector('#status');if(!window.__ps||!d||!s||!st)return setTimeout(t,100);if(!/ready|using/.test(st.textContent))return setTimeout(t,300);d.value={q};d.dispatchEvent(new Event('input'));s.click();}})()"#
        );
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            let _ = proxy.send_event(UserEvent::Eval(js));
        });
    }

    // Deterministic file hook for the same reason: exercises winimg + the
    // pending preview + an image-bearing request without an OS drag.
    if let Ok(path) = std::env::var("PORTSIDE_WEB_FILE") {
        let p = PathBuf::from(path);
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1000));
            let _ = proxy.send_event(UserEvent::Files(vec![p]));
        });
    }

    // Test hook: evaluate one JS file after the page boots. Used by the voice
    // probe (microphone availability, secure context) without a mouse click.
    if let Ok(path) = std::env::var("PORTSIDE_WEB_EVAL_FILE") {
        if let Ok(js) = std::fs::read_to_string(path) {
            let proxy = proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                let _ = proxy.send_event(UserEvent::Eval(js));
            });
        }
    }

    // Deterministic click hook for the screenshot loop: WebView2 ignores
    // synthetic OS clicks from a different DPI context. Comma-separated CSS
    // selectors, clicked 1.5 s apart through the real handlers.
    if let Ok(list) = std::env::var("PORTSIDE_WEB_CLICK") {
        for (i, sel) in list.split(',').enumerate() {
            let sel = serde_json::to_string(sel.trim()).unwrap_or_else(|_| "\"\"".into());
            let js = format!(
                r#"(function t(){{var e=document.querySelector({sel});if(!window.__ps||!e)return setTimeout(t,100);e.click();}})()"#
            );
            let proxy = proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500 + i as u64 * 1500));
                let _ = proxy.send_event(UserEvent::Eval(js));
            });
        }
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                app_log("window close requested");
                app.shutdown();
                let _ = crate::settings::save(&app.settings);
                *control_flow = ControlFlow::Exit;
            }

            Event::WindowEvent {
                event: WindowEvent::Destroyed,
                ..
            } => {
                app_log("window destroyed");
            }

            Event::UserEvent(UserEvent::Ipc(body)) => {
                let parsed: Result<serde_json::Value, _> = serde_json::from_str(&body);
                let Ok(v) = parsed else {
                    return;
                };
                let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
                let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
                let args = v.get("args").cloned().unwrap_or(serde_json::Value::Null);

                if let Some(result) = app.browser_ui(&window, &proxy, cmd, &args) {
                    match result {
                        Ok(data) => eval(&webview, reply_js(id, true, &data)),
                        Err(err) => {
                            let data = serde_json::json!({ "error": err });
                            eval(&webview, reply_js(id, false, &data));
                        }
                    }
                } else {
                    match app.handle(cmd, &args, &proxy) {
                        Ok(reply) => {
                            eval(&webview, reply_js(id, true, &reply.data));
                            send_events(&webview, &reply.events);
                        }
                        Err(err) => {
                            let data = serde_json::json!({ "error": err });
                            eval(&webview, reply_js(id, false, &data));
                        }
                    }
                }
            }

            Event::UserEvent(UserEvent::BrowserJob(job)) => {
                let events = app.browser_job(&window, &proxy, job);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::BrowserIpc { page, body }) => {
                let events = app.browser_ipc(page, &body);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::Eval(js)) => eval(&webview, js),

            Event::UserEvent(UserEvent::Delta {
                idx,
                reasoning,
                text,
            }) => {
                if let Some(e) = app.delta(idx, reasoning, &text) {
                    eval(&webview, event_js(e.name, &e.data));
                }
            }

            Event::UserEvent(UserEvent::Reset { idx }) => {
                if let Some(e) = app.reset_entry(idx) {
                    eval(&webview, event_js(e.name, &e.data));
                }
            }

            Event::UserEvent(UserEvent::RoundEnd { idx, thought }) => {
                if let Some(e) = app.round_end(idx, thought) {
                    eval(&webview, event_js(e.name, &e.data));
                }
            }

            Event::UserEvent(UserEvent::Replace {
                idx,
                text,
                reasoning,
            }) => {
                if let Some(e) = app.replace_entry(idx, text, reasoning) {
                    eval(&webview, event_js(e.name, &e.data));
                }
            }

            Event::UserEvent(UserEvent::Sources { role, text }) => {
                if let Some(e) = app.sources(role, text) {
                    eval(&webview, event_js(e.name, &e.data));
                }
            }

            Event::UserEvent(UserEvent::Status { text, detail }) => {
                let events = app.status_event(text, detail);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::AgentDone { idx, outcome }) => {
                let events = app.agent_done(idx, outcome);
                send_events(&webview, &events);
                let root = if app.settings.workspace.trim().is_empty() {
                    std::path::PathBuf::from(".")
                } else {
                    std::path::PathBuf::from(&app.settings.workspace)
                };
                let _ = crate::hooks::notification(&root, "turn finished", "turn_done");
                if app.settings.notify_done {
                    notify_window(&window);
                }
                eval_exit_if_requested();
            }

            Event::UserEvent(UserEvent::Failed { idx, error }) => {
                let events = app.failed(idx, error);
                send_events(&webview, &events);
                let root = if app.settings.workspace.trim().is_empty() {
                    std::path::PathBuf::from(".")
                } else {
                    std::path::PathBuf::from(&app.settings.workspace)
                };
                let _ = crate::hooks::notification(&root, "turn failed", "turn_failed");
                if app.settings.notify_done {
                    notify_window(&window);
                }
                eval_exit_if_requested();
            }

            Event::UserEvent(UserEvent::SubagentDone { project, chat, id }) => {
                let events = app.subagent_done(&project, &chat, &id);
                send_events(&webview, &events);
                if app.settings.notify_done {
                    notify_window(&window);
                }
            }

            Event::UserEvent(UserEvent::TeamDone {
                project,
                chat,
                run_id,
                status,
                detail,
            }) => {
                let root = if app.settings.workspace.trim().is_empty() {
                    PathBuf::from(".")
                } else {
                    PathBuf::from(&app.settings.workspace)
                };
                let _ = crate::hooks::notification(
                    &root,
                    &format!("team {status}"),
                    "team_done",
                );
                if app.settings.notify_done
                    && matches!(status.as_str(), "done" | "blocked" | "failed")
                {
                    notify_window(&window);
                }
                eval(
                    &webview,
                    event_js(
                        "team",
                        &serde_json::json!({
                            "project": project,
                            "chat": chat,
                            "run_id": run_id,
                            "status": status,
                            "detail": detail,
                        }),
                    ),
                );
            }

            Event::UserEvent(UserEvent::TeamModel { model, reply }) => {
                let result = app.switch_team_model(&model);
                let _ = reply.send(result);
                eval(
                    &webview,
                    event_js(
                        "status",
                        &serde_json::json!({
                            "status": app.status,
                            "detail": app.detail,
                        }),
                    ),
                );
                eval(
                    &webview,
                    event_js(
                        "model",
                        &serde_json::json!({
                            "name": app.model_name,
                            "port": app.port,
                            "edge0": app.is_edge0,
                        }),
                    ),
                );
            }

            Event::UserEvent(UserEvent::TeamParallel { parallel, reply }) => {
                let result = app.set_server_parallel(parallel);
                if result.is_err() && parallel == 1 && app.server_parallel > 1 {
                    app.pending_parallel_restore = true;
                }
                let _ = reply.send(result);
                eval(
                    &webview,
                    event_js(
                        "status",
                        &serde_json::json!({
                            "status": app.status,
                            "detail": app.detail,
                        }),
                    ),
                );
                eval(
                    &webview,
                    event_js(
                        "server",
                        &serde_json::json!({
                            "ready": app.ready,
                            "status": app.status,
                            "detail": app.detail,
                            "engine": app.engine,
                            "model": app.s_model,
                            "profile": app.profile.id,
                            "origin": app.origin,
                            "vision": app.vision,
                            "ctx_max": app.ctx_max.to_string(),
                            "low_vram": app.low_vram,
                            "port": app.port,
                            "slots": app.server_parallel,
                        }),
                    ),
                );
            }

            Event::UserEvent(UserEvent::Files(paths)) => {
                let events = app.files(paths);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::Drag { on }) => {
                eval(
                    &webview,
                    event_js("drag", &serde_json::json!({ "on": on })),
                );
            }

            Event::UserEvent(UserEvent::Compacted { history, result }) => {
                let events = app.compacted(history, result);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::CompactionAudit(record)) => {
                let events = app.compaction_audit(record);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::Health { port, info }) => {
                let events = app.health(port, info);
                send_events(&webview, &events);
            }

            Event::UserEvent(UserEvent::Tool {
                idx,
                id,
                name,
                args,
                result,
                running,
                ok,
            }) => {
                if let Some(event) = app.tool_event(idx, &id, &name, &args, result, running, ok) {
                    eval(&webview, event_js(event.name, &event.data));
                }
            }

            Event::UserEvent(UserEvent::Voice(data)) => {
                eval(&webview, event_js("voice", &data));
            }

            Event::UserEvent(UserEvent::Hf(data)) => {
                eval(&webview, event_js("hf", &data));
            }

            Event::UserEvent(UserEvent::Undo(edit)) => {
                app.undo_applied(edit);
            }

            Event::UserEvent(UserEvent::Approval {
                id,
                title,
                body,
                reply,
            }) => {
                app.approvals.insert(id, reply);
                window.set_focus();
                eval(
                    &webview,
                    event_js(
                        "approval",
                        &serde_json::json!({ "id": id, "title": title, "body": body }),
                    ),
                );
            }

            _ => {}
        }
    });
}
