//! Minimal LSP client over stdio.
//!
//! One language server is started lazily per workspace root and language. The
//! first slice is read-only: diagnostics, definition, references, hover and
//! workspace symbols. Servers are external tools (rust-analyzer, clangd,
//! pyright, tsserver, gopls, …); nothing is bundled.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::project_config::LspServerConfig;

const MAX_DIAGNOSTICS: usize = 40;
const MAX_LOCATIONS: usize = 30;

type Pending = Arc<Mutex<HashMap<i64, Sender<Value>>>>;
type Diagnostics = Arc<Mutex<HashMap<String, Vec<Value>>>>;

/// One file changed by a WorkspaceEdit, with normalized LF text.
#[derive(Clone, Debug)]
pub struct LspFileEdit {
    pub path: PathBuf,
    pub rel: String,
    pub old: String,
    pub new: String,
    pub edits: usize,
}

struct Server {
    language: String,
    child: Child,
    out: Sender<Value>,
    pending: Pending,
    diagnostics: Diagnostics,
    next_id: i64,
    versions: HashMap<String, i64>,
}

static SERVERS: OnceLock<Mutex<HashMap<String, Arc<Mutex<Server>>>>> = OnceLock::new();

fn servers() -> &'static Mutex<HashMap<String, Arc<Mutex<Server>>>> {
    SERVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn find_tool(name: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(name) {
        if !path.trim().is_empty() && Path::new(&path).is_file() {
            return Some(PathBuf::from(path));
        }
    }
    if Path::new(name).is_file() {
        return Some(PathBuf::from(name));
    }
    let exe = if name.ends_with(".exe") || name.ends_with(".cmd") || name.ends_with(".bat") {
        name.to_string()
    } else {
        format!("{name}.exe")
    };
    let mut cmd = Command::new("where");
    cmd.arg(&exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
            {
                return Some(PathBuf::from(line));
            }
        }
    }
    // .cmd tools (pyright-langserver, typescript-language-server) are not
    // found by `where <name>.exe`; ask for the bare name too.
    if !name.contains('.') {
        for ext in ["cmd", "bat"] {
            let mut cmd = Command::new("where");
            cmd.arg(format!("{name}.{ext}"));
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    if let Some(line) = String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                    {
                        return Some(PathBuf::from(line));
                    }
                }
            }
        }
    }
    None
}

pub fn language_for(path: &Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" => Some("rust"),
        "kt" | "kts" => Some("kotlin"),
        "ts" | "tsx" => Some("typescript"),
        "js" | "jsx" | "mjs" | "cjs" => Some("javascript"),
        "py" | "pyi" => Some("python"),
        "go" => Some("go"),
        "c" | "h" => Some("c"),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => Some("cpp"),
        "cs" => Some("csharp"),
        "dart" => Some("dart"),
        "swift" => Some("swift"),
        _ => None,
    }
}

fn config_key(language: &str) -> &str {
    match language {
        "javascript" => "typescript",
        other => other,
    }
}

fn auto_spec(root: &Path, language: &str) -> Option<(String, Vec<String>)> {
    let has = |name: &str| root.join(name).is_file();
    let spec = match language {
        "rust" if has("Cargo.toml") => ("rust-analyzer", vec![]),
        "kotlin" if has("settings.gradle.kts") || has("settings.gradle") => {
            ("kotlin-language-server", vec![])
        }
        "python" if has("pyproject.toml") || has("requirements.txt") || has("setup.py") => {
            ("pyright-langserver", vec!["--stdio".into()])
        }
        "typescript" | "javascript"
            if has("package.json") && (has("tsconfig.json") || has("jsconfig.json")) =>
        {
            ("typescript-language-server", vec!["--stdio".into()])
        }
        "go" if has("go.mod") => ("gopls", vec![]),
        "c" | "cpp" if has("compile_commands.json") || has("CMakeLists.txt") => {
            ("clangd", vec![])
        }
        "dart" if has("pubspec.yaml") => ("dart", vec!["language-server".into()]),
        _ => return None,
    };
    let path = find_tool(spec.0)?;
    Some((path.display().to_string(), spec.1))
}

fn resolve_spec(
    root: &Path,
    path: &Path,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<(String, Vec<String>), String> {
    let language = language_for(path).ok_or_else(|| {
        format!(
            "no LSP language mapping for {}",
            path.extension().and_then(|e| e.to_str()).unwrap_or("this file")
        )
    })?;
    let key = config_key(language);
    if let Some(cfg) = config.get(key).or_else(|| config.get(language)) {
        if !cfg.command.trim().is_empty() {
            return Ok((cfg.command.trim().to_string(), cfg.args.clone()));
        }
    }
    if config.len() == 1 {
        if let Some(cfg) = config.values().next() {
            if !cfg.command.trim().is_empty() {
                return Ok((cfg.command.trim().to_string(), cfg.args.clone()));
            }
        }
    }
    auto_spec(root, language).ok_or_else(|| {
        format!(
            "no {language} language server configured or found; add lsp.{language} to \
             .portside.json"
        )
    })
}

fn file_uri(path: &Path) -> String {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = path.display().to_string().replace('\\', "/");
    let text = raw.strip_prefix("//?/").unwrap_or(&raw);
    let mut out = String::from("file:///");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'/' | b':' | b'-' | b'_' | b'.' | b'~')
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn uri_to_path(uri: &str) -> String {
    let raw = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"))
        .unwrap_or(uri);
    let mut bytes = Vec::new();
    let mut chars = raw.as_bytes().iter();
    while let Some(&b) = chars.next() {
        if b == b'%' {
            let hi = chars.next().and_then(|b| (*b as char).to_digit(16));
            let lo = chars.next().and_then(|b| (*b as char).to_digit(16));
            if let (Some(hi), Some(lo)) = (hi, lo) {
                bytes.push((hi * 16 + lo) as u8);
                continue;
            }
        }
        bytes.push(b);
    }
    let text = String::from_utf8_lossy(&bytes).to_string();
    #[cfg(windows)]
    {
        text.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        text
    }
}

fn write_message(stdin: &mut ChildStdin, value: &Value) -> Result<(), String> {
    let body = serde_json::to_string(value).map_err(|e| e.to_string())?;
    write!(stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body)
        .map_err(|e| e.to_string())?;
    stdin.flush().map_err(|e| e.to_string())
}

fn reader_loop(
    stdout: std::process::ChildStdout,
    pending: Pending,
    diagnostics: Diagnostics,
    out: Sender<Value>,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut length = 0usize;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length:") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        if length == 0 {
            continue;
        }
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&body) else {
            continue;
        };
        if let Some(id) = value.get("id").and_then(|v| v.as_i64()) {
            if value.get("method").is_some() {
                // Server-initiated request. Most servers only need a null
                // response here; workspace/configuration expects one item per
                // requested section.
                let method = value.get("method").and_then(|v| v.as_str()).unwrap_or("");
                let result = if method == "workspace/configuration" {
                    let n = value
                        .pointer("/params/items")
                        .and_then(|v| v.as_array())
                        .map(|v| v.len())
                        .unwrap_or(0);
                    Value::Array(vec![Value::Null; n])
                } else {
                    Value::Null
                };
                let _ = out.send(json!({"jsonrpc":"2.0","id":id,"result":result}));
            } else if let Some(tx) = pending.lock().unwrap().remove(&id) {
                let _ = tx.send(value);
            }
            continue;
        }
        if value.get("method").and_then(|v| v.as_str())
            == Some("textDocument/publishDiagnostics")
        {
            if let Some(params) = value.get("params") {
                if let Some(uri) = params.get("uri").and_then(|v| v.as_str()) {
                    let items = params
                        .get("diagnostics")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    diagnostics
                        .lock()
                        .unwrap()
                        .insert(uri.to_string(), items);
                }
            }
        }
    }
}

impl Server {
    fn start(root: &Path, language: &str, command: &str, args: &[String]) -> Result<Server, String> {
        let mut cmd = if command.ends_with(".cmd") || command.ends_with(".bat") {
            let mut cmd = Command::new("cmd");
            cmd.arg("/C").arg(command).args(args);
            cmd
        } else {
            let mut cmd = Command::new(command);
            cmd.args(args);
            cmd
        };
        cmd.current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("spawn {command}: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (out, rx) = mpsc::channel::<Value>();
        std::thread::spawn(move || {
            let mut stdin = stdin;
            while let Ok(value) = rx.recv() {
                if write_message(&mut stdin, &value).is_err() {
                    break;
                }
            }
        });
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let diagnostics: Diagnostics = Arc::new(Mutex::new(HashMap::new()));
        let pending_reader = pending.clone();
        let diag_reader = diagnostics.clone();
        let out_reader = out.clone();
        std::thread::spawn(move || {
            reader_loop(stdout, pending_reader, diag_reader, out_reader);
        });
        let mut server = Server {
            language: language.into(),
            child,
            out,
            pending,
            diagnostics,
            next_id: 1,
            versions: HashMap::new(),
        };
        server.initialize(root)?;
        Ok(server)
    }

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.out
            .send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .map_err(|_| "language server is closed".to_string())?;
        match rx.recv_timeout(timeout) {
            Ok(value) => {
                if let Some(err) = value.get("error") {
                    return Err(format!("{method}: {err}"));
                }
                Ok(value.get("result").cloned().unwrap_or(Value::Null))
            }
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(format!("{method} timed out after {}s", timeout.as_secs()))
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.out
            .send(json!({"jsonrpc":"2.0","method":method,"params":params}))
            .map_err(|_| "language server is closed".to_string())
    }

    fn initialize(&mut self, root: &Path) -> Result<(), String> {
        let root_uri = file_uri(root);
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace");
        let params = json!({
            "processId": null,
            "rootPath": root.display().to_string(),
            "rootUri": root_uri,
            "capabilities": {
                "textDocument": {
                    "publishDiagnostics": {"relatedInformation": true},
                    "definition": {"linkSupport": true},
                    "references": {},
                    "hover": {"contentFormat": ["markdown", "plaintext"]},
                    "documentSymbol": {"hierarchicalDocumentSymbolSupport": true}
                },
                "workspace": {
                    "symbol": {},
                    "workspaceFolders": true,
                    "configuration": true
                }
            },
            "workspaceFolders": [{"uri": root_uri, "name": name}]
        });
        self.request("initialize", params, Duration::from_secs(20))?;
        self.notify("initialized", json!({}))?;
        Ok(())
    }

    fn open(&mut self, path: &Path) -> Result<(String, String), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let uri = file_uri(path);
        let version = self.versions.get(&uri).copied().unwrap_or(0) + 1;
        self.versions.insert(uri.clone(), version);
        let language = language_for(path).unwrap_or(&self.language).to_string();
        if version == 1 {
            self.notify(
                "textDocument/didOpen",
                json!({"textDocument": {
                    "uri": uri, "languageId": language, "version": version, "text": text
                }}),
            )?;
        } else {
            self.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": text}]
                }),
            )?;
        }
        Ok((uri, text))
    }

    fn diagnostics(&mut self, path: &Path, timeout: Duration) -> Result<Vec<Value>, String> {
        let (uri, _) = self.open(path)?;
        self.diagnostics.lock().unwrap().remove(&uri);
        let start = Instant::now();
        let mut first = None;
        loop {
            if let Some(items) = self.diagnostics.lock().unwrap().get(&uri).cloned() {
                if first.is_none() {
                    first = Some(Instant::now());
                }
                if first.map(|t| t.elapsed() >= Duration::from_millis(500)).unwrap_or(false)
                    || start.elapsed() >= timeout
                {
                    return Ok(items);
                }
            }
            if start.elapsed() >= timeout {
                return Ok(Vec::new());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn spawn_key(root: &Path, language: &str) -> String {
    format!("{}|{}", root.display(), language)
}

fn ensure_server(
    root: &Path,
    path: &Path,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<(Arc<Mutex<Server>>, String), String> {
    let language = language_for(path).ok_or("no LSP language for this file")?;
    let key = spawn_key(root, language);
    if let Some(server) = servers().lock().unwrap().get(&key).cloned() {
        if let Ok(mut guard) = server.lock() {
            if guard.child.try_wait().ok().flatten().is_none() {
                return Ok((server.clone(), language.to_string()));
            }
        }
        servers().lock().unwrap().remove(&key);
    }
    let (command, args) = resolve_spec(root, path, config)?;
    let server = Arc::new(Mutex::new(Server::start(
        root,
        language,
        &command,
        &args,
    )?));
    servers()
        .lock()
        .unwrap()
        .insert(key, server.clone());
    Ok((server, language.to_string()))
}

fn error_text(item: &Value) -> String {
    let severity = match item.get("severity").and_then(|v| v.as_i64()).unwrap_or(1) {
        1 => "error",
        2 => "warning",
        3 => "info",
        _ => "hint",
    };
    let message = item
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let range = item.get("range").cloned().unwrap_or(Value::Null);
    let line = range
        .pointer("/start/line")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        + 1;
    let col = range
        .pointer("/start/character")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        + 1;
    let source = item.get("source").and_then(|v| v.as_str()).unwrap_or("");
    let code = item
        .get("code")
        .map(|v| v.to_string().trim_matches('"').to_string())
        .unwrap_or_default();
    let mut out = format!("- {severity} {line}:{col} {message}");
    if !source.is_empty() || !code.is_empty() {
        out.push_str(&format!(" [{source} {code}]"));
    }
    out
}

pub fn diagnostics(
    root: &Path,
    path: &Path,
    config: &BTreeMap<String, LspServerConfig>,
    timeout: Duration,
) -> String {
    let (server, language) = match ensure_server(root, path, config) {
        Ok(v) => v,
        Err(e) => return format!("lsp_diagnostics failed: {e}"),
    };
    let mut guard = server.lock().unwrap();
    match guard.diagnostics(path, timeout) {
        Err(e) => format!("lsp_diagnostics failed: {e}"),
        Ok(items) if items.is_empty() => format!(
            "no diagnostics for {} ({language}; the server may still be indexing)",
            display_path(path)
        ),
        Ok(items) => {
            let mut out = format!(
                "{} diagnostic(s) for {} ({language}):\n",
                items.len(),
                display_path(path)
            );
            for item in items.iter().take(MAX_DIAGNOSTICS) {
                out.push_str(&error_text(item));
                out.push('\n');
            }
            if items.len() > MAX_DIAGNOSTICS {
                out.push_str("(capped)\n");
            }
            out
        }
    }
}

fn location_text(item: &Value) -> Option<String> {
    let uri = item
        .get("targetUri")
        .or_else(|| item.get("uri"))
        .and_then(|v| v.as_str())?;
    let range = item
        .get("targetSelectionRange")
        .or_else(|| item.get("range"))
        .cloned()
        .unwrap_or(Value::Null);
    let line = range
        .pointer("/start/line")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        + 1;
    let col = range
        .pointer("/start/character")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        + 1;
    Some(format!("{}:{}:{}", uri_to_path(uri), line, col))
}

fn location_list(result: &Value, label: &str) -> String {
    let items: Vec<&Value> = match result {
        Value::Array(items) => items.iter().collect(),
        Value::Object(_) => vec![result],
        _ => Vec::new(),
    };
    if items.is_empty() {
        return format!("{label}: no locations");
    }
    let mut out = format!("{label} ({}):\n", items.len());
    for item in items.iter().take(MAX_LOCATIONS) {
        if let Some(text) = location_text(item) {
            out.push_str("- ");
            out.push_str(&text);
            out.push('\n');
        }
    }
    if items.len() > MAX_LOCATIONS {
        out.push_str("(capped)\n");
    }
    out
}

pub fn definition(
    root: &Path,
    path: &Path,
    line: u64,
    column: u64,
    config: &BTreeMap<String, LspServerConfig>,
) -> String {
    let (server, _) = match ensure_server(root, path, config) {
        Ok(v) => v,
        Err(e) => return format!("lsp_definition failed: {e}"),
    };
    let mut guard = server.lock().unwrap();
    let (uri, _) = match guard.open(path) {
        Ok(v) => v,
        Err(e) => return format!("lsp_definition failed: {e}"),
    };
    let params = json!({
        "textDocument": {"uri": uri},
        "position": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)}
    });
    match guard.request("textDocument/definition", params, Duration::from_secs(5)) {
        Ok(result) => location_list(&result, "definition"),
        Err(e) => format!("lsp_definition failed: {e}"),
    }
}

pub fn references(
    root: &Path,
    path: &Path,
    line: u64,
    column: u64,
    config: &BTreeMap<String, LspServerConfig>,
) -> String {
    let (server, _) = match ensure_server(root, path, config) {
        Ok(v) => v,
        Err(e) => return format!("lsp_references failed: {e}"),
    };
    let mut guard = server.lock().unwrap();
    let (uri, _) = match guard.open(path) {
        Ok(v) => v,
        Err(e) => return format!("lsp_references failed: {e}"),
    };
    let params = json!({
        "textDocument": {"uri": uri},
        "position": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)},
        "context": {"includeDeclaration": true}
    });
    match guard.request("textDocument/references", params, Duration::from_secs(8)) {
        Ok(result) => location_list(&result, "references"),
        Err(e) => format!("lsp_references failed: {e}"),
    }
}

pub fn hover(
    root: &Path,
    path: &Path,
    line: u64,
    column: u64,
    config: &BTreeMap<String, LspServerConfig>,
) -> String {
    let (server, _) = match ensure_server(root, path, config) {
        Ok(v) => v,
        Err(e) => return format!("lsp_hover failed: {e}"),
    };
    let mut guard = server.lock().unwrap();
    let (uri, _) = match guard.open(path) {
        Ok(v) => v,
        Err(e) => return format!("lsp_hover failed: {e}"),
    };
    let params = json!({
        "textDocument": {"uri": uri},
        "position": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)}
    });
    match guard.request("textDocument/hover", params, Duration::from_secs(5)) {
        Ok(result) => {
            let contents = result.get("contents").cloned().unwrap_or(Value::Null);
            let text = match contents {
                Value::String(s) => s,
                Value::Object(o) => o
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(|v| {
                        v.as_str().map(str::to_string).or_else(|| {
                            v.get("value").and_then(|x| x.as_str()).map(str::to_string)
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            if text.trim().is_empty() {
                "hover: no information".into()
            } else {
                format!("hover:\n{}", head(&text, 4000))
            }
        }
        Err(e) => format!("lsp_hover failed: {e}"),
    }
}

fn symbol_location_path(item: &Value) -> Option<String> {
    let uri = item
        .get("location")
        .and_then(|v| v.get("uri"))
        .and_then(|v| v.as_str())?;
    Some(uri_to_path(uri))
}

/// Return relative files with at least one workspace symbol match, ranked by
/// match count. This feeds the semantic ranking in `repo_map`.
pub fn symbol_files(
    root: &Path,
    query: &str,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<Vec<(String, usize)>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let source = first_source(root).ok_or("no source file found")?;
    let (server, _) = ensure_server(root, &source, config)?;
    let mut guard = server.lock().unwrap();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let terms: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|term| term.len() >= 3)
        .take(4)
        .collect();
    for term in terms {
        let result = guard.request(
            "workspace/symbol",
            json!({ "query": term }),
            Duration::from_secs(8),
        )?;
        for item in result.as_array().into_iter().flatten() {
            let Some(path) = symbol_location_path(item) else {
                continue;
            };
            let path = PathBuf::from(path);
            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
            if !canonical.starts_with(&root) {
                continue;
            }
            let rel = canonical
                .strip_prefix(&root)
                .unwrap_or(&canonical)
                .display()
                .to_string()
                .replace('\\', "/");
            *counts.entry(rel).or_insert(0) += 1;
        }
    }
    let mut out: Vec<(String, usize)> = counts.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(out)
}

pub fn symbols(root: &Path, query: &str, config: &BTreeMap<String, LspServerConfig>) -> String {    let Some(any) = first_source(root) else {
        return "lsp_symbols failed: no source file found".into();
    };
    let (server, _) = match ensure_server(root, &any, config) {
        Ok(v) => v,
        Err(e) => return format!("lsp_symbols failed: {e}"),
    };
    let mut guard = server.lock().unwrap();
    let params = json!({"query": query});
    match guard.request("workspace/symbol", params, Duration::from_secs(15)) {
        Ok(result) => {
            let items = result.as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                return format!("workspace symbols: no match for {query:?}");
            }
            let mut out = format!("workspace symbols ({}):\n", items.len().min(50));
            for item in items.iter().take(50) {
                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let kind = item.get("kind").and_then(|v| v.as_i64()).unwrap_or(0);
                let container = item
                    .get("containerName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let location = item.get("location").map(location_text).flatten().unwrap_or_default();
                out.push_str(&format!("- {name} (kind {kind}) {container} {location}\n"));
            }
            out
        }
        Err(e) => format!("lsp_symbols failed: {e}"),
    }
}

fn offset_at(text: &str, line: u64, character: u64) -> Result<usize, String> {
    let mut start = 0usize;
    for _ in 0..line {
        start = text[start..]
            .find('\n')
            .map(|index| start + index + 1)
            .ok_or_else(|| format!("line {} is past the end of the file", line + 1))?;
    }
    let mut end = text[start..]
        .find('\n')
        .map(|index| start + index)
        .unwrap_or(text.len());
    // A CRLF line ending is not part of the character count.
    if end > start && text.as_bytes()[end - 1] == b'\r' {
        end -= 1;
    }
    let mut units = 0u64;
    for (offset, ch) in text[start..end].char_indices() {
        if units == character {
            return Ok(start + offset);
        }
        let width = ch.len_utf16() as u64;
        if units < character && units + width > character {
            return Err(format!(
                "column {} splits a UTF-16 surrogate pair on line {}",
                character + 1,
                line + 1
            ));
        }
        units += width;
    }
    if units == character {
        Ok(end)
    } else {
        Err(format!(
            "column {} is past the end of line {}",
            character + 1,
            line + 1
        ))
    }
}

/// Apply LSP TextEdits to LF-normalized text. Edits are applied from the end
/// so earlier offsets stay valid; overlapping edits are rejected.
pub fn apply_text_edits(text: &str, edits: &[Value]) -> Result<String, String> {
    let mut parsed: Vec<(usize, usize, String)> = Vec::new();
    for (index, edit) in edits.iter().enumerate() {
        let range = edit
            .get("range")
            .ok_or_else(|| format!("edit {} has no range", index + 1))?;
        let start = range
            .pointer("/start/line")
            .and_then(|value| value.as_u64())
            .ok_or_else(|| format!("edit {} has no start line", index + 1))?;
        let start_col = range
            .pointer("/start/character")
            .and_then(|value| value.as_u64())
            .ok_or_else(|| format!("edit {} has no start column", index + 1))?;
        let end = range
            .pointer("/end/line")
            .and_then(|value| value.as_u64())
            .ok_or_else(|| format!("edit {} has no end line", index + 1))?;
        let end_col = range
            .pointer("/end/character")
            .and_then(|value| value.as_u64())
            .ok_or_else(|| format!("edit {} has no end column", index + 1))?;
        let start_offset = offset_at(text, start, start_col)?;
        let end_offset = offset_at(text, end, end_col)?;
        if start_offset > end_offset {
            return Err(format!("edit {} has an inverted range", index + 1));
        }
        let new_text = edit
            .get("newText")
            .and_then(|value| value.as_str())
            .ok_or_else(|| format!("edit {} has no newText", index + 1))?
            .replace("\r\n", "\n");
        parsed.push((start_offset, end_offset, new_text));
    }
    parsed.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut next_start = text.len();
    for (start, end, _) in &parsed {
        if *end > next_start {
            return Err("LSP edits overlap".into());
        }
        next_start = *start;
    }
    let mut out = text.to_string();
    for (start, end, new_text) in parsed {
        out.replace_range(start..end, &new_text);
    }
    Ok(out)
}

/// Convert a WorkspaceEdit (`changes` or text-document `documentChanges`) into
/// normalized per-file edits. File create/rename/delete operations are not
/// applied here; callers get a clear error instead of a partial edit.
pub fn workspace_edit_files(root: &Path, edit: &Value) -> Result<Vec<LspFileEdit>, String> {
    let root_abs = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut by_path: BTreeMap<PathBuf, Vec<Value>> = BTreeMap::new();
    if let Some(changes) = edit.get("changes").and_then(|value| value.as_object()) {
        for (uri, edits) in changes {
            let path = PathBuf::from(uri_to_path(uri));
            let list = edits.as_array().cloned().unwrap_or_default();
            by_path.entry(path).or_default().extend(list);
        }
    }
    if let Some(changes) = edit.get("documentChanges").and_then(|value| value.as_array()) {
        for change in changes {
            if let Some(kind) = change.get("kind").and_then(|value| value.as_str()) {
                return Err(format!(
                    "the language server requested {}, which Portside does not apply yet",
                    kind
                ));
            }
            let Some(uri) = change
                .pointer("/textDocument/uri")
                .and_then(|value| value.as_str())
            else {
                continue;
            };
            let edits = change
                .get("edits")
                .and_then(|value| value.as_array())
                .cloned()
                .unwrap_or_default();
            by_path
                .entry(PathBuf::from(uri_to_path(uri)))
                .or_default()
                .extend(edits);
        }
    }
    let mut out = Vec::new();
    for (path, edits) in by_path {
        if edits.is_empty() {
            continue;
        }
        let canonical = std::fs::canonicalize(&path).unwrap_or(path.clone());
        if !canonical.starts_with(&root_abs) {
            return Err(format!(
                "the language server targets {}, outside the workspace",
                display_path(&path)
            ));
        }
        let raw = std::fs::read_to_string(&canonical)
            .map_err(|e| format!("{}: {e}", display_path(&canonical)))?;
        let old = raw.replace("\r\n", "\n");
        let new = apply_text_edits(&old, &edits)?;
        if new == old {
            continue;
        }
        let rel = canonical
            .strip_prefix(&root_abs)
            .unwrap_or(&canonical)
            .display()
            .to_string()
            .replace('\\', "/");
        out.push(LspFileEdit {
            path: canonical,
            rel,
            old,
            new,
            edits: edits.len(),
        });
    }
    Ok(out)
}

/// Ask the server for a rename WorkspaceEdit. Positions are 1-based.
pub fn rename(
    root: &Path,
    path: &Path,
    line: u64,
    column: u64,
    new_name: &str,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<Value, String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err("a new name is required".into());
    }
    if new_name.contains(['\r', '\n', '\0']) {
        return Err("the new name must be a single symbol name".into());
    }
    let (server, _) = ensure_server(root, path, config)?;
    let mut guard = server.lock().unwrap();
    let (uri, _) = guard.open(path)?;
    let params = json!({
        "textDocument": {"uri": uri},
        "position": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)},
        "newName": new_name
    });
    guard.request(
        "textDocument/rename",
        params,
        Duration::from_secs(15),
    )
}

/// Ask the server for document-formatting TextEdits, wrapped as a WorkspaceEdit.
pub fn formatting(
    root: &Path,
    path: &Path,
    tab_size: u64,
    insert_spaces: bool,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<Value, String> {
    let (server, _) = ensure_server(root, path, config)?;
    let mut guard = server.lock().unwrap();
    let (uri, _) = guard.open(path)?;
    let params = json!({
        "textDocument": {"uri": uri},
        "options": {
            "tabSize": tab_size.clamp(1, 16),
            "insertSpaces": insert_spaces
        }
    });
    let edits = guard.request(
        "textDocument/formatting",
        params,
        Duration::from_secs(15),
    )?;
    if edits.is_null() {
        return Ok(json!({"changes": {}}));
    }
    if !edits.is_array() {
        return Err("the language server returned formatting data that is not an edit list".into());
    }
    let uri = file_uri(path);
    let mut changes = serde_json::Map::new();
    changes.insert(uri, edits);
    Ok(json!({"changes": changes}))
}

fn code_action_range(
    line: u64,
    column: u64,
    end_line: Option<u64>,
    end_column: Option<u64>,
) -> Value {
    let start = json!({
        "line": line.saturating_sub(1),
        "character": column.saturating_sub(1)
    });
    let end = json!({
        "line": end_line.unwrap_or(line).saturating_sub(1),
        "character": end_column.unwrap_or(column).saturating_sub(1)
    });
    json!({"start": start, "end": end})
}

fn request_code_actions(
    guard: &mut Server,
    uri: &str,
    range: Value,
) -> Result<Vec<Value>, String> {
    let params = json!({
        "textDocument": {"uri": uri},
        "range": range,
        "context": {"diagnostics": [], "triggerKind": 1}
    });
    let result = guard.request(
        "textDocument/codeAction",
        params,
        Duration::from_secs(12),
    )?;
    match result {
        Value::Array(items) => Ok(items),
        Value::Object(_) => Ok(vec![result]),
        _ => Ok(Vec::new()),
    }
}

/// List code actions for a position or range. Actions are returned as the
/// server sent them; the handler decides which fields to show.
pub fn code_actions(
    root: &Path,
    path: &Path,
    line: u64,
    column: u64,
    end_line: Option<u64>,
    end_column: Option<u64>,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<Vec<Value>, String> {
    let (server, _) = ensure_server(root, path, config)?;
    let mut guard = server.lock().unwrap();
    let (uri, _) = guard.open(path)?;
    request_code_actions(
        &mut guard,
        &uri,
        code_action_range(line, column, end_line, end_column),
    )
}

/// Resolve one code action (1-based index) into a WorkspaceEdit. Commands are
/// not executed; only actions with an edit (or a resolvable edit) are applied.
pub fn code_action_edit(
    root: &Path,
    path: &Path,
    line: u64,
    column: u64,
    end_line: Option<u64>,
    end_column: Option<u64>,
    index: usize,
    config: &BTreeMap<String, LspServerConfig>,
) -> Result<(String, Value), String> {
    let (server, _) = ensure_server(root, path, config)?;
    let mut guard = server.lock().unwrap();
    let (uri, _) = guard.open(path)?;
    let actions = request_code_actions(
        &mut guard,
        &uri,
        code_action_range(line, column, end_line, end_column),
    )?;
    let action = actions
        .get(index.saturating_sub(1))
        .ok_or_else(|| format!("there is no code action {index}"))?;
    let title = action
        .get("title")
        .and_then(|value| value.as_str())
        .unwrap_or("code action")
        .to_string();
    if let Some(edit) = action.get("edit").filter(|edit| !edit.is_null()) {
        return Ok((title, edit.clone()));
    }
    if action.get("data").is_some() {
        let resolved = guard.request(
            "codeAction/resolve",
            action.clone(),
            Duration::from_secs(12),
        )?;
        if let Some(edit) = resolved.get("edit").filter(|edit| !edit.is_null()) {
            return Ok((title, edit.clone()));
        }
    }
    Err(format!(
        "{title}: the action has no edit (commands are not executed)"
    ))
}

pub fn status(root: &Path, config: &BTreeMap<String, LspServerConfig>) -> String {
    let mut out = format!("LSP root: {}\n", display_path(root));
    if config.is_empty() {
        out.push_str("configured: none (auto-detect is on)\n");
    } else {
        out.push_str("configured:\n");
        for (language, cfg) in config {
            let found = find_tool(&cfg.command).is_some();
            out.push_str(&format!(
                "- {language}: {} {}{}\n",
                cfg.command,
                cfg.args.join(" "),
                if found { "" } else { " (not found)" }
            ));
        }
    }
    out.push_str("auto-detect:\n");
    for language in ["rust", "python", "typescript", "go", "kotlin", "dart", "cpp"] {
        if let Some((command, _)) = auto_spec(root, language) {
            out.push_str(&format!("- {language}: {command}\n"));
        }
    }
    let prefix = format!("{}|", root.display());
    let running: Vec<String> = servers()
        .lock()
        .unwrap()
        .keys()
        .filter(|key| key.starts_with(&prefix))
        .cloned()
        .collect();
    if running.is_empty() {
        out.push_str("running: none\n");
    } else {
        out.push_str("running:\n");
        for key in running {
            out.push_str(&format!("- {}\n", key.trim_start_matches(&prefix)));
        }
    }
    out
}

pub fn shutdown_all() {
    let entries: Vec<_> = servers().lock().unwrap().drain().map(|(_, v)| v).collect();
    for server in entries {
        if let Ok(mut guard) = server.lock() {
            let _ = guard.request("shutdown", Value::Null, Duration::from_secs(1));
            let _ = guard.notify("exit", Value::Null);
            let _ = guard.child.kill();
            let _ = guard.child.wait();
        }
    }
}

fn first_source(root: &Path) -> Option<PathBuf> {
    for name in ["src/main.rs", "src/lib.rs", "app/src/main/java", "lib", "src"] {
        let path = root.join(name);
        if path.is_file() {
            return Some(path);
        }
        if path.is_dir() {
            let mut stack = vec![path];
            while let Some(dir) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if language_for(&path).is_some() {
                        return Some(path);
                    }
                }
            }
        }
    }
    // Last resort: the nearest source file in the root.
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && language_for(&path).is_some() {
            return Some(path);
        }
    }
    None
}

fn head(text: &str, cap: usize) -> String {
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let mut out: String = text.chars().take(cap).collect();
    out.push_str("\n[... truncated]");
    out
}

fn display_path(path: &Path) -> String {
    let raw = path.display().to_string();
    raw.strip_prefix("\\\\?\\").unwrap_or(&raw).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_extensions() {
        assert_eq!(language_for(Path::new("a.rs")), Some("rust"));
        assert_eq!(language_for(Path::new("a.kt")), Some("kotlin"));
        assert_eq!(language_for(Path::new("a.tsx")), Some("typescript"));
        assert_eq!(language_for(Path::new("a.unknown")), None);
    }

    #[test]
    fn file_uri_round_trips_spaces() {
        let path = Path::new(r"C:\A Folder\a b.rs");
        let uri = file_uri(path);
        assert!(uri.starts_with("file:///C:/A%20Folder/a%20b.rs"), "{uri}");
        assert_eq!(uri_to_path(&uri), r"C:\A Folder\a b.rs");
    }

    #[test]
    fn text_edits_apply_back_to_front_and_count_utf16() {
        let text = "let x = \"😀\";\nlet name = old;\n";
        let edits = vec![
            json!({
                "range": {
                    "start": {"line": 0, "character": 9},
                    "end": {"line": 0, "character": 11}
                },
                "newText": "ok"
            }),
            json!({
                "range": {
                    "start": {"line": 1, "character": 11},
                    "end": {"line": 1, "character": 14}
                },
                "newText": "new"
            }),
        ];
        let out = apply_text_edits(text, &edits).unwrap();
        assert_eq!(out, "let x = \"ok\";\nlet name = new;\n");
    }

    #[test]
    fn text_edits_reject_overlaps_and_bad_positions() {
        let text = "abcdef\n";
        let overlapping = vec![
            json!({
                "range": {
                    "start": {"line": 0, "character": 0},
                    "end": {"line": 0, "character": 3}
                },
                "newText": "x"
            }),
            json!({
                "range": {
                    "start": {"line": 0, "character": 2},
                    "end": {"line": 0, "character": 5}
                },
                "newText": "y"
            }),
        ];
        assert!(apply_text_edits(text, &overlapping).is_err());
        let past_end = vec![json!({
            "range": {
                "start": {"line": 0, "character": 99},
                "end": {"line": 0, "character": 99}
            },
            "newText": "x"
        })];
        assert!(apply_text_edits(text, &past_end).is_err());
    }

    #[test]
    fn workspace_edits_resolve_files_and_normalize_crlf() {
        let root = std::env::temp_dir().join(format!("portside-lsp-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        let path = root.join("src").join("a.rs");
        std::fs::write(&path, "fn old() {\r\n}\r\n").unwrap();
        let edit = json!({
            "changes": {
                file_uri(&path): [{
                    "range": {
                        "start": {"line": 0, "character": 3},
                        "end": {"line": 0, "character": 6}
                    },
                    "newText": "new"
                }]
            }
        });
        let files = workspace_edit_files(&root, &edit).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].rel, "src/a.rs");
        assert_eq!(files[0].old, "fn old() {\n}\n");
        assert_eq!(files[0].new, "fn new() {\n}\n");

        let outside = std::env::temp_dir().join("outside-portside.rs");
        let outside_edit = json!({
            "changes": {
                file_uri(&outside): [{
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 0}
                    },
                    "newText": "x"
                }]
            }
        });
        assert!(workspace_edit_files(&root, &outside_edit).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fake_server_drives_rename_format_and_code_actions() {
        if find_tool("python").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("portside-lsp-fake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        let file = root.join("src").join("main.rs");
        std::fs::write(&file, "fn old() {\n}\n").unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tools")
            .join("fake_lsp.py")
            .display()
            .to_string();
        let mut config = BTreeMap::new();
        config.insert(
            "rust".into(),
            LspServerConfig {
                command: "python".into(),
                args: vec![script],
            },
        );

        let edit = rename(&root, &file, 1, 4, "renamed", &config).unwrap();
        let files = workspace_edit_files(&root, &edit).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].new, "fn renamed() {\n}\n");

        let edit = formatting(&root, &file, 4, true, &config).unwrap();
        let files = workspace_edit_files(&root, &edit).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].new.starts_with("// formatted\n"));

        let actions = code_actions(&root, &file, 1, 1, None, None, &config).unwrap();
        assert_eq!(actions.len(), 2);
        let (title, edit) =
            code_action_edit(&root, &file, 1, 1, None, None, 1, &config).unwrap();
        assert_eq!(title, "Add fake header");
        let files = workspace_edit_files(&root, &edit).unwrap();
        assert!(files[0].new.starts_with("// header\n"));
        assert!(code_action_edit(&root, &file, 1, 1, None, None, 2, &config).is_err());

        shutdown_all();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_a_content_length_frame() {
        let body = r#"{"jsonrpc":"2.0","method":"x","params":{}}"#;
        let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
        let mut reader = BufReader::new(frame.as_bytes());
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(v) = line.strip_prefix("Content-Length:") {
                length = v.trim().parse().unwrap();
            }
        }
        let mut buf = vec![0; length];
        reader.read_exact(&mut buf).unwrap();
        let value: Value = serde_json::from_slice(&buf).unwrap();
        assert_eq!(value["method"], "x");
    }
}
