//! Minimal Model Context Protocol client over stdio.
//!
//! Portside starts each enabled server from
//! `%LOCALAPPDATA%\llm-client\mcp.json`, performs the initialize handshake,
//! lists its tools and exposes them to the model as
//! `mcp__<server>__<tool>`. Calls are JSON-RPC over the child's stdin/stdout.
//! No network, no SDK: std only.

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Deserialize)]
struct ServerConfig {
    #[serde(default)]
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: HashMap<String, String>,
    /// Streamable HTTP MCP endpoint. When set, no child process is started.
    #[serde(default)]
    url: String,
    /// Extra HTTP headers, e.g. Authorization: Bearer <token>.
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default = "default_true")]
    enabled: bool,
    /// Optional allowlist of tool names to offer the model by default.
    #[serde(default)]
    tools: Vec<String>,
    /// Extra tools discoverable through mcp_tool_search and enableable for the
    /// session. Keep mutating/live tools out of this list.
    #[serde(default)]
    catalog: Vec<String>,
    /// How long one tool call may take, seconds. Blender renders can be slow.
    #[serde(default = "default_timeout")]
    timeout_s: u64,
}

fn default_true() -> bool {
    true
}

fn default_timeout() -> u64 {
    240
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Config {
    #[serde(default)]
    servers: HashMap<String, ServerConfig>,
}

enum Transport {
    Stdio {
        child: Child,
        stdin: ChildStdin,
        rx: mpsc::Receiver<Value>,
    },
    Http {
        url: String,
        headers: HashMap<String, String>,
        session: Option<String>,
        agent: ureq::Agent,
    },
}

struct Server {
    name: String,
    transport: Transport,
    next_id: u64,
    timeout: Duration,
    tools: Vec<Value>,
    visible: Vec<String>,
    catalog: Vec<String>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Transport::Stdio { child, .. } = &mut self.transport {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Registry {
    servers: Vec<Server>,
    last_attempt: Option<Instant>,
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
static IMAGE_SEQ: AtomicU64 = AtomicU64::new(1);

fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| {
        Mutex::new(Registry {
            servers: Vec::new(),
            last_attempt: None,
        })
    })
}

fn config_path() -> PathBuf {
    if let Ok(path) = std::env::var("PORTSIDE_MCP_CONFIG") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("llm-client").join("mcp.json")
}

/// A conservative read-only REA set. The full server has 270+ tools; offering
/// all of them would drown the local model and the context window. Users can
/// add names to `tools` in mcp.json when they need a specialist operation.
const REA_TOOLS: &[&str] = &[
    "binary_session",
    "inspect_desktop_application",
    "inspect_artifact",
    "inspect_binary_hardening",
    "inspect_pe_imports",
    "inspect_managed_artifact",
    "analyze_javascript_application",
    "inspect_web_page",
    "search_procedures",
    "analyze_function",
    "procedure_pseudo_code",
    "trace_feature",
    "inspect_analysis_view",
    "get_evidence_bundle",
];

/// Read-only REA tools discoverable through the catalog. Mutating and live
/// instrumentation tools stay out unless the user adds them to mcp.json.
const REA_CATALOG: &[&str] = &[
    "binary_session",
    "inspect_desktop_application",
    "inspect_artifact",
    "inspect_binary_hardening",
    "inspect_binary_layout",
    "inspect_pe_imports",
    "inspect_pe_resources",
    "inspect_pe_load_config",
    "inspect_pe_overlay",
    "inspect_pe_certificates",
    "inspect_pe_unwind_ranges",
    "inspect_managed_artifact",
    "inspect_managed_members",
    "inspect_android_package",
    "inspect_android_class",
    "inspect_android_method",
    "analyze_javascript_application",
    "analyze_web_bundle",
    "inspect_web_page",
    "list_electron_targets",
    "inspect_electron_page",
    "inspect_electron_fuses",
    "trace_javascript_semantics",
    "list_procedures",
    "search_procedures",
    "analyze_function",
    "procedure_pseudo_code",
    "batch_decompile",
    "get_call_graph",
    "trace_call_path",
    "trace_feature",
    "list_strings",
    "search_strings",
    "list_names",
    "xrefs",
    "inspect_native_instruction",
    "inspect_native_exports",
    "inspect_macho",
    "inspect_plist",
    "inspect_signature",
    "list_unknowns",
    "inspect_analysis_settings",
    "inspect_elf_dependencies",
    "inspect_dwarf_units",
    "inspect_elf_notes",
    "inspect_byte_entropy",
    "inspect_go_binary",
    "inspect_rust_binary",
    "inspect_sqlite_database",
    "inspect_wasm_artifact",
    "inspect_model_artifact",
    "inspect_v8_code_cache",
    "inspect_python_pyc",
];

fn rea_server_value() -> Value {
    #[cfg(windows)]
    let (command, args) = (
        "cmd",
        vec![
            "/C",
            "npx",
            "-y",
            "-p",
            "node@24.22.1",
            "-p",
            "rea-agents@7.0.0",
            "rea",
            "mcp",
        ],
    );
    #[cfg(not(windows))]
    let (command, args) = (
        "npx",
        vec![
            "-y",
            "-p",
            "node@24.22.1",
            "-p",
            "rea-agents@7.0.0",
            "rea",
            "mcp",
        ],
    );
    json!({
        "command": command,
        "args": args,
        "enabled": true,
        "timeout_s": 900,
        "tools": REA_TOOLS,
        "catalog": REA_CATALOG,
    })
}

fn read_config_value(path: &std::path::Path) -> Value {
    let Ok(text) = std::fs::read_to_string(path) else {
        return json!({ "servers": {} });
    };
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .unwrap_or_else(|_| json!({ "servers": {} }))
}

fn write_config_value(path: &std::path::Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let body = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, body).map_err(|e| format!("{}: {e}", path.display()))
}

fn configured_names_at(path: &std::path::Path) -> Vec<String> {
    let root = read_config_value(path);
    let Some(servers) = root.get("servers").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut names: Vec<String> = servers
        .iter()
        .filter(|(_, cfg)| cfg.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true))
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names
}

fn rea_enabled_at(path: &std::path::Path) -> bool {
    let root = read_config_value(path);
    root.get("servers")
        .and_then(|v| v.get("rea"))
        .map(|cfg| cfg.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true))
        .unwrap_or(false)
}

fn set_rea_at(path: &std::path::Path, on: bool) -> Result<(), String> {
    let mut root = read_config_value(path);
    if !root.get("servers").map(Value::is_object).unwrap_or(false) {
        root["servers"] = json!({});
    }
    let existing = root["servers"].get("rea").cloned();
    match (existing, on) {
        (Some(mut cfg), _) if cfg.is_object() => {
            cfg["enabled"] = json!(on);
            root["servers"]["rea"] = cfg;
        }
        (_, true) => {
            root["servers"]["rea"] = rea_server_value();
        }
        (_, false) => {}
    }
    write_config_value(path, &root)
}

/// UI-safe status: configured and enabled, plus all configured server names.
pub fn rea_status() -> Value {
    let path = config_path();
    let configured = read_config_value(&path)
        .get("servers")
        .and_then(|v| v.get("rea"))
        .is_some();
    json!({
        "configured": configured,
        "enabled": rea_enabled_at(&path),
        "servers": configured_names_at(&path),
    })
}

/// Enable or disable the built-in REA preset. An existing custom `rea` entry
/// is preserved; only its `enabled` flag changes.
pub fn set_rea(on: bool) -> Result<Value, String> {
    let path = config_path();
    set_rea_at(&path, on)?;
    restart();
    Ok(rea_status())
}

/// Drop every running MCP child so the next request re-reads mcp.json.
pub fn restart() {
    if let Ok(mut reg) = registry().lock() {
        reg.servers.clear();
        reg.last_attempt = None;
    }
}

fn parse_config(body: &str) -> Result<Config, serde_json::Error> {
    // A file saved by Notepad or Windows PowerShell may start with a UTF-8 BOM;
    // serde does not skip it, and silently defaulting hid every server.
    serde_json::from_str(body.trim_start_matches('\u{feff}'))
}

fn images_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("llm-client").join("mcp-images")
}

/// One job for every MCP child. Closing Portside's last handle kills the whole
/// set, including on a force-kill, so no orphan Blender or asset servers linger.
#[cfg(windows)]
fn job() -> Option<&'static crate::server::job::Job> {
    static JOB: OnceLock<crate::server::job::Job> = OnceLock::new();
    if let Some(job) = JOB.get() {
        return Some(job);
    }
    let job = crate::server::job::Job::new()?;
    let _ = JOB.set(job);
    JOB.get()
}

fn read_sse<R: BufRead>(reader: R, want: Option<u64>) -> Result<Value, String> {
    let mut data = String::new();
    for line in reader.lines() {
        let line = line.map_err(|e| format!("HTTP MCP stream: {e}"))?;
        if line.is_empty() {
            if !data.trim().is_empty() {
                if let Ok(value) = serde_json::from_str::<Value>(data.trim()) {
                    if let Some(id) = want {
                        if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
                            return Ok(value);
                        }
                    } else {
                        return Ok(value);
                    }
                }
                data.clear();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("data:") {
            data.push_str(rest.trim_start());
            data.push('\n');
        }
    }
    if !data.trim().is_empty() {
        if let Ok(value) = serde_json::from_str::<Value>(data.trim()) {
            if let Some(id) = want {
                if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
                    return Ok(value);
                }
            } else {
                return Ok(value);
            }
        }
    }
    if want.is_none() {
        Ok(Value::Null)
    } else {
        Err("HTTP MCP stream ended without a response".into())
    }
}

fn http_request(
    transport: &mut Transport,
    msg: &Value,
    want: Option<u64>,
    timeout: Duration,
) -> Result<Value, String> {
    let Transport::Http {
        url,
        headers,
        session,
        agent,
    } = transport
    else {
        return Err("not an HTTP transport".into());
    };
    let line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
    let mut req = agent
        .post(url.as_str())
        .timeout(timeout)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json, text/event-stream")
        .set("MCP-Protocol-Version", "2024-11-05");
    for (key, value) in headers {
        req = req.set(key, value);
    }
    if let Some(id) = session.as_deref() {
        req = req.set("Mcp-Session-Id", id);
    }
    let response = match req.send_string(&line) {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            return Err(format!("HTTP {code}: {}", body.trim()));
        }
        Err(error) => return Err(format!("HTTP MCP: {error}")),
    };
    if let Some(id) = response.header("mcp-session-id") {
        *session = Some(id.to_string());
    }
    let content_type = response
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    let reader = BufReader::new(response.into_reader());
    if content_type.contains("text/event-stream") {
        return read_sse(reader, want);
    }
    let mut body = String::new();
    let mut reader = reader;
    std::io::Read::read_to_string(&mut reader, &mut body)
        .map_err(|e| format!("HTTP MCP body: {e}"))?;
    if body.trim().is_empty() {
        return if want.is_none() {
            Ok(Value::Null)
        } else {
            Err("HTTP MCP returned an empty body".into())
        };
    }
    let value: Value =
        serde_json::from_str(&body).map_err(|e| format!("HTTP MCP JSON: {e}: {body}"))?;
    if let Some(id) = want {
        if value.get("id").and_then(|v| v.as_u64()) != Some(id) {
            return Err(format!("HTTP MCP response id mismatch: {value}"));
        }
    }
    Ok(value)
}

impl Server {
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if matches!(&self.transport, Transport::Http { .. }) {
            let response = http_request(&mut self.transport, &msg, Some(id), self.timeout)?;
            if let Some(err) = response.get("error") {
                return Err(format!("{method}: {err}"));
            }
            return Ok(response.get("result").cloned().unwrap_or(Value::Null));
        }
        let Transport::Stdio { stdin, rx, .. } = &mut self.transport else {
            return Err(format!("{method}: no transport"));
        };
        let mut line = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .map_err(|e| format!("{method}: write: {e}"))?;
        stdin
            .flush()
            .map_err(|e| format!("{method}: flush: {e}"))?;

        let deadline = Instant::now() + self.timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("{method}: timed out"));
            }
            match rx.recv_timeout(left) {
                Ok(value) => {
                    if value.get("method").is_some() {
                        // A server notification or request; not an answer.
                        continue;
                    }
                    if value.get("id").and_then(|x| x.as_u64()) != Some(id) {
                        continue;
                    }
                    if let Some(err) = value.get("error") {
                        return Err(format!("{method}: {err}"));
                    }
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
                Err(_) => return Err(format!("{method}: timed out")),
            }
        }
    }

    fn notify(&mut self, method: &str) -> Result<(), String> {
        let msg = json!({"jsonrpc": "2.0", "method": method});
        if matches!(&self.transport, Transport::Http { .. }) {
            http_request(&mut self.transport, &msg, None, self.timeout)?;
            return Ok(());
        }
        let Transport::Stdio { stdin, .. } = &mut self.transport else {
            return Err(format!("{method}: no transport"));
        };
        let mut line = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .map_err(|e| format!("{method}: write: {e}"))?;
        stdin
            .flush()
            .map_err(|e| format!("{method}: flush: {e}"))
    }

    fn initialize(&mut self) -> Result<(), String> {
        let params = json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "portside", "version": env!("CARGO_PKG_VERSION")}
        });
        self.request("initialize", params)?;
        self.notify("notifications/initialized")?;
        let result = self.request("tools/list", json!({}))?;
        if let Some(items) = result.get("tools").and_then(|x| x.as_array()) {
            for tool in items {
                let name = tool.get("name").and_then(|x| x.as_str()).unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let description = tool
                    .get("description")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                let schema = tool
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                let exposed = format!("mcp__{}__{}", self.name, name);
                self.tools.push(json!({
                    "type": "function",
                    "function": {
                        "name": exposed,
                        "description": format!("[{}] {}", self.name, description),
                        "parameters": schema,
                    }
                }));
            }
        }
        Ok(())
    }
}

fn spawn(name: &str, cfg: &ServerConfig) -> Result<Server, String> {
    let timeout = Duration::from_secs(cfg.timeout_s.max(10));
    if !cfg.url.trim().is_empty() {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(timeout)
            .build();
        let mut server = Server {
            name: name.to_string(),
            transport: Transport::Http {
                url: cfg.url.clone(),
                headers: cfg.headers.clone(),
                session: None,
                agent,
            },
            next_id: 1,
            timeout,
            tools: Vec::new(),
            visible: cfg.tools.clone(),
            catalog: cfg.catalog.clone(),
        };
        server.initialize()?;
        return Ok(server);
    }
    if cfg.command.trim().is_empty() {
        return Err("no command or url".into());
    }
    let mut cmd = Command::new(&cfg.command);
    cmd.args(&cfg.args)
        .envs(&cfg.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", cfg.command))?;
    #[cfg(windows)]
    if let Some(job) = job() {
        let _ = job.assign(&child);
    }
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if tx.send(value).is_err() {
                break;
            }
        }
    });
    let mut server = Server {
        name: name.to_string(),
        transport: Transport::Stdio { child, stdin, rx },
        next_id: 1,
        timeout,
        tools: Vec::new(),
        visible: cfg.tools.clone(),
        catalog: cfg.catalog.clone(),
    };
    server.initialize()?;
    Ok(server)
}

fn ensure(reg: &mut Registry) {
    if !reg.servers.is_empty() {
        return;
    }
    if let Some(last) = reg.last_attempt {
        if last.elapsed() < Duration::from_secs(20) {
            return;
        }
    }
    reg.last_attempt = Some(Instant::now());
    let path = config_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let config = match parse_config(&text) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("mcp: parse {}: {e}", path.display());
            return;
        }
    };
    let mut config = config;
    let workspace = crate::settings::load()
        .map(|settings| settings.workspace)
        .unwrap_or_default();
    if !workspace.trim().is_empty() {
        for path in crate::plugins::mcp_files(Path::new(&workspace)) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(plugin) = parse_config(&text) else {
                eprintln!("mcp: parse plugin {}", path.display());
                continue;
            };
            for (name, server) in plugin.servers {
                config.servers.entry(name).or_insert(server);
            }
        }
    }
    let mut names: Vec<&String> = config.servers.keys().collect();
    names.sort();
    for name in names {
        let server = &config.servers[name];
        if !server.enabled {
            continue;
        }
        match spawn(name, server) {
            Ok(server) => reg.servers.push(server),
            Err(e) => eprintln!("mcp: {name}: {e}"),
        }
    }
}

/// Tool schemas for the model, filtered by the project's server allowlist and
/// each server's optional tool allowlist. Empty when no server is reachable.
fn server_allowed(name: &str, allowed_servers: Option<&[String]>) -> bool {
    match allowed_servers {
        Some(allowed) if !allowed.is_empty() => {
            allowed.iter().any(|n| n.eq_ignore_ascii_case(name))
        }
        _ => true,
    }
}

/// A tool is visible by default when its server has no allowlist, or when it is
/// in the default `tools` list or the discoverable `catalog` list.
fn catalog_allowed(visible: &[String], catalog: &[String], real: &str) -> bool {
    visible.is_empty()
        || visible.iter().any(|name| name == real)
        || catalog.iter().any(|name| name == real)
}

pub fn tool_schemas(allowed_servers: Option<&[String]>) -> Vec<Value> {
    let mut reg = registry().lock().unwrap();
    ensure(&mut reg);
    let mut out = Vec::new();
    for server in &reg.servers {
        if !server_allowed(&server.name, allowed_servers) {
            continue;
        }
        let prefix = format!("mcp__{}__", server.name);
        for schema in &server.tools {
            let exposed = schema
                .pointer("/function/name")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let real = exposed.strip_prefix(&prefix).unwrap_or(exposed);
            if !server.visible.is_empty() && !server.visible.iter().any(|name| name == real) {
                continue;
            }
            out.push(schema.clone());
        }
    }
    out
}

/// Search every allowed server's visible and catalog tools. Results are text;
/// the model enables a name and sees its full schema next round.
pub fn search_tools(query: &str, limit: usize, allowed_servers: Option<&[String]>) -> String {
    let query = query.trim();
    if query.is_empty() {
        return "mcp_tool_search needs a query".into();
    }
    let needle = query.to_lowercase();
    let limit = limit.clamp(1, 12);
    let mut reg = registry().lock().unwrap();
    ensure(&mut reg);
    let mut hits: Vec<(String, String, String, String)> = Vec::new();
    for server in &reg.servers {
        if !server_allowed(&server.name, allowed_servers) {
            continue;
        }
        let prefix = format!("mcp__{}__", server.name);
        for schema in &server.tools {
            let exposed = schema
                .pointer("/function/name")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let real = exposed.strip_prefix(&prefix).unwrap_or(exposed);
            if !catalog_allowed(&server.visible, &server.catalog, real) {
                continue;
            }
            let description = schema
                .pointer("/function/description")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            if !format!("{exposed} {real} {description}")
                .to_lowercase()
                .contains(&needle)
            {
                continue;
            }
            let required = schema
                .pointer("/function/parameters/required")
                .and_then(|x| x.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            hits.push((
                exposed.to_string(),
                server.name.clone(),
                description.replace('\n', " "),
                required,
            ));
        }
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0));
    hits.truncate(limit);
    if hits.is_empty() {
        return format!("No MCP tools matched {query:?}. Try a broader term or inspect the server's tool list.");
    }
    let mut out = format!("MCP tools matching {query:?} ({}):\n", hits.len());
    for (exposed, server, description, required) in &hits {
        out.push_str(&format!(
            "- {exposed} [{server}]\n  {}\n",
            description.chars().take(260).collect::<String>()
        ));
        if !required.is_empty() {
            out.push_str(&format!("  required: {required}\n"));
        }
    }
    out.push_str(
        "Enable any of these with mcp_tool_enable({tools:[...]}); the full schema is \
         offered on the next round. Default tools are already available.",
    );
    out
}

pub fn enable_tools(names: &[String], allowed_servers: Option<&[String]>) -> String {
    if names.is_empty() {
        return "mcp_tool_enable needs a tools array".into();
    }
    let mut reg = registry().lock().unwrap();
    ensure(&mut reg);
    let mut enabled = Vec::new();
    let mut already = Vec::new();
    let mut errors = Vec::new();
    for name in names.iter().take(12) {
        let mut found = false;
        for server in reg.servers.iter_mut() {
            if !server_allowed(&server.name, allowed_servers) {
                continue;
            }
            let prefix = format!("mcp__{}__", server.name);
            let Some(real) = name.strip_prefix(&prefix) else {
                continue;
            };
            found = true;
            if server.visible.is_empty() || server.visible.iter().any(|n| n == real) {
                already.push(name.clone());
            } else if server.catalog.iter().any(|n| n == real) {
                server.visible.push(real.to_string());
                enabled.push(name.clone());
            } else {
                errors.push(format!("{name}: not in that server's catalog"));
            }
            break;
        }
        if !found {
            errors.push(format!("{name}: no such connected tool"));
        }
    }
    let mut out = String::new();
    if !enabled.is_empty() {
        out.push_str(&format!(
            "enabled for this session: {}. The full schema is available on the next round.\n",
            enabled.join(", ")
        ));
    }
    if !already.is_empty() {
        out.push_str(&format!("already available: {}\n", already.join(", ")));
    }
    if !errors.is_empty() {
        out.push_str(&format!("not enabled: {}\n", errors.join("; ")));
    }
    out
}

/// Connected server names, for the system prompt and the UI.
pub fn server_names() -> Vec<String> {
    let mut reg = registry().lock().unwrap();
    ensure(&mut reg);
    reg.servers.iter().map(|server| server.name.clone()).collect()
}

pub fn has_server(name: &str) -> bool {
    server_names().iter().any(|server| server == name)
}

fn save_image(data: &str, mime: &str) -> Option<PathBuf> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()?;
    if bytes.is_empty() || bytes.len() > 20_000_000 {
        return None;
    }
    let dir = images_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let ext = if mime.contains("jpeg") || mime.contains("jpg") {
        "jpg"
    } else {
        "png"
    };
    let seq = IMAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("mcp-{}-{seq}.{ext}", std::process::id()));
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

fn format_result(value: &Value) -> String {
    let mut out = String::new();
    if let Some(items) = value.get("content").and_then(|x| x.as_array()) {
        for item in items {
            match item.get("type").and_then(|x| x.as_str()) {
                Some("text") => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(item.get("text").and_then(|x| x.as_str()).unwrap_or(""));
                }
                Some("image") => {
                    let mime = item
                        .get("mimeType")
                        .and_then(|x| x.as_str())
                        .unwrap_or("image/png");
                    let data = item.get("data").and_then(|x| x.as_str()).unwrap_or("");
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    match save_image(data, mime) {
                        Some(path) => {
                            out.push_str(&format!("[image saved: {}]", path.display()));
                        }
                        None => out.push_str("[image content could not be saved]"),
                    }
                }
                _ => {}
            }
        }
    }
    if out.is_empty() {
        out = value.to_string();
    }
    if value.get("isError").and_then(|x| x.as_bool()) == Some(true) {
        format!("tool error: {out}")
    } else {
        out
    }
}

/// Paths of images an MCP tool saved, in the order the result mentions them.
pub fn image_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(start) = line.find("[image saved: ") else {
            continue;
        };
        let rest = &line[start + "[image saved: ".len()..];
        let Some(end) = rest.find(']') else {
            continue;
        };
        let path = PathBuf::from(rest[..end].trim());
        if path.is_file() {
            out.push(path);
        }
    }
    out
}

fn call_with(exposed: &str, args: &Value, only_visible: bool) -> String {
    let mut reg = registry().lock().unwrap();
    ensure(&mut reg);
    for server in reg.servers.iter_mut() {
        let prefix = format!("mcp__{}__", server.name);
        let Some(real) = exposed.strip_prefix(&prefix) else {
            continue;
        };
        if !server
            .tools
            .iter()
            .any(|tool| tool.pointer("/function/name").and_then(|x| x.as_str()) == Some(exposed))
        {
            continue;
        }
        if only_visible
            && !server.visible.is_empty()
            && !server.visible.iter().any(|name| name == real)
        {
            continue;
        }
        let params = json!({"name": real, "arguments": args});
        return match server.request("tools/call", params) {
            Ok(value) => format_result(&value),
            Err(e) => format!("{exposed} failed: {e}"),
        };
    }
    format!("unknown MCP tool {exposed}")
}

/// Call an exposed `mcp__<server>__<tool>` name. Host tools use this to reach
/// curated hidden tools; the model uses `call_model` so an allowlist cannot be
/// bypassed by guessing an unoffered tool name.
pub fn call(exposed: &str, args: &Value) -> String {
    call_with(exposed, args, false)
}

pub fn call_model(exposed: &str, args: &Value) -> String {
    call_with(exposed, args, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_allows_defaults_and_catalog_only() {
        let visible = vec!["inspect_pe_imports".to_string()];
        let catalog = vec!["list_strings".to_string()];
        assert!(catalog_allowed(&visible, &catalog, "inspect_pe_imports"));
        assert!(catalog_allowed(&visible, &catalog, "list_strings"));
        assert!(!catalog_allowed(&visible, &catalog, "start_frida_session"));
        let all = Vec::new();
        assert!(catalog_allowed(&all, &catalog, "anything"));
    }

    #[test]
    fn sse_parser_extracts_the_matching_response() {
        let input = "event: message\n\
                     data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n\
                     data: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"ok\":true}}\n\n";
        let value = read_sse(std::io::Cursor::new(input.as_bytes()), Some(7)).unwrap();
        assert_eq!(value["id"], 7);
        assert_eq!(value["result"]["ok"], true);
    }

    #[test]
    fn config_parses_http_url_headers_and_catalog() {
        let cfg: Config = serde_json::from_str(
            r#"{"servers":{"x":{"url":"http://127.0.0.1:9000/mcp","headers":{"Authorization":"Bearer t"},"enabled":true,"catalog":["a"],"timeout_s":30}}}"#,
        )
        .unwrap();
        let server = &cfg.servers["x"];
        assert_eq!(server.url, "http://127.0.0.1:9000/mcp");
        assert_eq!(server.headers["Authorization"], "Bearer t");
        assert_eq!(server.catalog, ["a"]);
    }

    #[test]
    fn rea_preset_is_pinned_and_curated() {
        let cfg = rea_server_value();
        assert_eq!(cfg["timeout_s"], 900);
        let tools = cfg["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 14);
        assert!(tools.iter().any(|v| v == "analyze_function"));
        assert!(tools.iter().any(|v| v == "inspect_web_page"));
        assert!(!tools.iter().any(|v| v == "start_frida_session"));
        let catalog = cfg["catalog"].as_array().unwrap();
        assert!(catalog.len() > tools.len());
        assert!(catalog.iter().any(|v| v == "list_strings"));
        assert!(!catalog.iter().any(|v| v == "start_frida_session"));
        #[cfg(windows)]
        {
            assert_eq!(cfg["command"], "cmd");
            let args = cfg["args"].as_array().unwrap();
            assert!(args.iter().any(|v| v == "rea-agents@7.0.0"));
            assert!(args.iter().any(|v| v == "node@24.22.1"));
        }
    }

    #[test]
    fn set_rea_preserves_other_servers_and_toggles() {
        let dir = std::env::temp_dir().join(format!("portside-mcp-set-rea-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mcp.json");
        std::fs::write(
            &path,
            r#"{"servers":{"blender":{"command":"x","enabled":true}}}"#,
        )
        .unwrap();
        set_rea_at(&path, true).unwrap();
        assert!(rea_enabled_at(&path));
        assert_eq!(configured_names_at(&path), ["blender", "rea"]);
        set_rea_at(&path, false).unwrap();
        assert!(!rea_enabled_at(&path));
        assert_eq!(configured_names_at(&path), ["blender"]);
        let root = read_config_value(&path);
        assert!(root["servers"]["blender"].is_object());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_accepts_a_utf8_bom_and_reports_bad_json() {
        let config = parse_config(
            "\u{feff}{\"servers\":{\"raea\":{\"command\":\"python.exe\",\"enabled\":true}}}",
        )
        .unwrap();
        assert!(config.servers.contains_key("raea"));
        assert!(parse_config("\u{feff}{ nope").is_err());
    }

    #[test]
    fn image_paths_parses_saved_marker() {
        let dir = std::env::temp_dir().join(format!("portside-mcp-image-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mcp-23540-1.png");
        std::fs::write(&path, b"x").unwrap();
        let text = format!("[image saved: {}]\n", path.display());
        let paths = image_paths(&text);
        assert_eq!(paths.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn real_mcp_smoke() {
        let names = server_names();
        println!("servers: {names:?}");
        assert!(names.iter().any(|name| name == "raea"), "raea server missing");
        assert!(
            names.iter().any(|name| name == "texture"),
            "texture server missing"
        );

        let skill = call("mcp__raea__raea_skill", &json!({"topic": "raea"}));
        println!("raea_skill: {}", skill.chars().take(160).collect::<String>());
        assert!(
            !skill.contains("raea_skill failed:") && !skill.contains("unknown MCP"),
            "{skill}"
        );

        let info = call(
            "mcp__texture__image_info",
            &json!({
                "project": r"C:\src\raea\portside\projects\the-return",
                "path": "compositions/media/asphalt033_grey.jpg"
            }),
        );
        println!("texture_info: {}", info.chars().take(160).collect::<String>());
        assert!(info.contains("1024x1024"), "{info}");
    }
}

