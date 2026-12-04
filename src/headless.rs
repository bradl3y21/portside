//! Headless `-p`: one prompt through the same tool runner as the GUI.
//!
//! The loop is deliberately small: stream one assistant turn, execute the tool
//! calls through `web::app::run_tool`, append the results, repeat until the
//! model answers without a tool call or `--max-turns` is reached. Sessions live
//! under `%LOCALAPPDATA%\llm-client\headless` so `--continue` and `--resume`
//! work without touching the GUI chat list.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::chat::{self, Msg};
use crate::project_config::{self, GateConfig, Permissions, Policy};
use crate::web::UserEvent;
use crate::workspace::Workspace;

#[derive(Clone, Debug)]
pub struct PrintOptions {
    pub prompt: String,
    pub output_format: String,
    pub system: Option<String>,
    pub temperature: f32,
    pub show_reasoning: bool,
    pub port: u16,
    pub max_turns: Option<u32>,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub permission_mode: String,
    pub continue_session: bool,
    pub resume: Option<String>,
    pub session_id: Option<String>,
    pub json_schema: Option<String>,
    pub json_schema_file: Option<PathBuf>,
    pub include_partial_messages: bool,
    pub web: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct HeadlessSession {
    id: String,
    cwd: String,
    updated: u64,
    #[serde(default)]
    msgs: Vec<Msg>,
}

fn millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn sessions_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let dir = Path::new(&base).join("llm-client").join("headless");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn session_path(id: &str) -> PathBuf {
    sessions_dir().join(format!("{id}.json"))
}

fn read_session(id: &str) -> Result<HeadlessSession, String> {
    let path = session_path(id);
    let body = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn write_session(session: &HeadlessSession) -> Result<(), String> {
    let path = session_path(&session.id);
    let body = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

fn clean_cwd(cwd: &Path) -> String {
    let text = cwd.display().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

fn latest_session(cwd: &str) -> Option<HeadlessSession> {
    let want = cwd.to_lowercase();
    let mut best: Option<HeadlessSession> = None;
    for entry in fs::read_dir(sessions_dir()).ok()? {
        let path = entry.ok()?.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Ok(body) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(session) = serde_json::from_str::<HeadlessSession>(body.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        if session.cwd.to_lowercase() != want {
            continue;
        }
        if best.as_ref().is_none_or(|best| session.updated >= best.updated) {
            best = Some(session);
        }
    }
    best
}

fn strip_system(mut msgs: Vec<Msg>) -> Vec<Msg> {
    msgs.retain(|m| m.role != "system");
    msgs
}

fn normalize_tool_name(name: &str) -> String {
    let name = name.trim();
    if let Some(inner) = name
        .strip_prefix("Bash(")
        .or_else(|| name.strip_prefix("bash("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let _ = inner;
        return "shell".into();
    }
    if name.starts_with("Edit(") || name.starts_with("edit(") {
        return "edit".into();
    }
    if name.starts_with("Write(") || name.starts_with("write(") {
        return "write".into();
    }
    match name.to_ascii_lowercase().as_str() {
        "bash" | "shell" | "run_command" => "shell".into(),
        "read" => "read".into(),
        "write" | "create_file" => "write".into(),
        "edit" | "apply_patch" | "apply_patches" => "edit".into(),
        "glob" => "glob".into(),
        "grep" => "grep".into(),
        "websearch" | "web_search" | "search" => "web_search".into(),
        "webfetch" | "web_fetch" => "web_fetch".into(),
        "task" => "task".into(),
        other => other.to_string(),
    }
}

fn tool_listed(list: &[String], name: &str) -> bool {
    let name = normalize_tool_name(name);
    list.iter().any(|item| {
        let item = normalize_tool_name(item);
        item == name
            || item == "*"
            || item
                .strip_suffix(".*")
                .is_some_and(|prefix| name.starts_with(prefix))
    })
}

/// Small local models sometimes emit a bare JSON tool call instead of the
/// `<tool_call>` wrapper. Accept that shape only when it names a real tool, so
/// a final answer that happens to contain JSON is left alone.
fn parse_bare_json_tool_call(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text)
        .trim();
    let text = text.strip_suffix("```").unwrap_or(text).trim();
    let value: Value = serde_json::from_str(text).ok()?;
    let name = value.get("name").and_then(|v| v.as_str())?.trim();
    let args = value
        .get("arguments")
        .or_else(|| value.get("args"))
        .or_else(|| value.get("tool_input"))?;
    if name.is_empty() {
        return None;
    }
    let args = if let Some(s) = args.as_str() {
        s.to_string()
    } else {
        args.to_string()
    };
    Some((name.to_string(), args))
}

fn tool_allowed(opts: &PrintOptions, name: &str) -> bool {
    if opts
        .disallowed_tools
        .iter()
        .any(|item| !item.contains('(') && tool_listed(std::slice::from_ref(item), name))
    {
        return false;
    }
    if !opts.allowed_tools.is_empty() && !tool_listed(&opts.allowed_tools, name) {
        return false;
    }
    true
}

fn supported_tool(name: &str) -> bool {
    matches!(
        name,
        "read"
            | "write"
            | "edit"
            | "shell"
            | "create_file"
            | "apply_patch"
            | "apply_patches"
            | "run_gate"
            | "quality_report"
            | "grep"
            | "glob"
            | "repo_map"
            | "request_render"
            | "web_search"
            | "web_fetch"
            | "research"
            | "torrent_search"
            | "docs_search"
            | "docs_read"
            | "docs_sources"
            | "process_start"
            | "process_list"
            | "process_logs"
            | "process_stop"
            | "lsp_status"
            | "lsp_diagnostics"
            | "lsp_definition"
            | "lsp_references"
            | "lsp_hover"
            | "lsp_symbols"
            | "skill"
            | "mcp_tool_search"
            | "mcp_tool_enable"
    ) || name.starts_with("mcp__")
}

fn plan_safe(name: &str) -> bool {
    matches!(
        name,
        "read"
            | "grep"
            | "glob"
            | "repo_map"
            | "web_search"
            | "web_fetch"
            | "research"
            | "torrent_search"
            | "docs_search"
            | "docs_read"
            | "docs_sources"
            | "lsp_status"
            | "lsp_diagnostics"
            | "lsp_definition"
            | "lsp_references"
            | "lsp_hover"
            | "lsp_symbols"
            | "skill"
            | "mcp_tool_search"
    )
}

fn add_tools(out: &mut Vec<Value>, value: Value, plan: bool, opts: &PrintOptions) {
    let Some(items) = value.as_array() else {
        return;
    };
    for item in items {
        let name = item
            .pointer("/function/name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if name.is_empty()
            || !supported_tool(name)
            || (plan && !plan_safe(name))
            || !tool_allowed(opts, name)
        {
            continue;
        }
        if out.iter().any(|have| {
            have.pointer("/function/name").and_then(|v| v.as_str()) == Some(name)
        }) {
            continue;
        }
        out.push(item.clone());
    }
}

fn build_tools(
    opts: &PrintOptions,
    workspace: Option<&Workspace>,
    gate: Option<&GateConfig>,
    permissions: &Permissions,
    docs_available: bool,
    web_on: bool,
    has_skills: bool,
) -> Value {
    let plan = opts.permission_mode == "plan";
    let mut list = Vec::new();
    add_tools(&mut list, chat::workspace_tool(), plan, opts);
    if has_skills {
        add_tools(&mut list, chat::skill_tool(), plan, opts);
    }
    if docs_available {
        add_tools(&mut list, chat::docs_tool(), plan, opts);
    }
    if web_on {
        add_tools(&mut list, chat::web_tool(), plan, opts);
    }
    if project_config::mcp_policy(permissions) == Policy::Allow {
        let allowed = if permissions.mcp_servers.is_empty() {
            None
        } else {
            Some(permissions.mcp_servers.as_slice())
        };
        add_tools(
            &mut list,
            Value::Array(crate::mcp::tool_schemas(allowed)),
            plan,
            opts,
        );
        add_tools(&mut list, chat::mcp_catalog_tool(), plan, opts);
    }
    if let Some(ws) = workspace {
        let _ = ws;
        add_tools(&mut list, chat::process_tool(), plan, opts);
        add_tools(&mut list, chat::lsp_tool(), plan, opts);
        add_tools(&mut list, chat::quality_tool(), plan, opts);
    }
    if gate.is_some() {
        add_tools(&mut list, chat::gate_tool(), plan, opts);
    }
    Value::Array(list)
}

fn harden_permissions(permissions: &mut Permissions) {
    for rule in &mut permissions.rules {
        if rule.effect.eq_ignore_ascii_case("ask") {
            rule.effect = "deny".into();
        }
    }
    if permissions.shell.eq_ignore_ascii_case("ask") {
        permissions.shell = "deny".into();
    }
    if permissions.writes.eq_ignore_ascii_case("ask") {
        permissions.writes = "deny".into();
    }
    if permissions.mcp.eq_ignore_ascii_case("ask") {
        permissions.mcp = "deny".into();
    }
}

fn apply_permissions(opts: &PrintOptions, permissions: &mut Permissions) {
    match opts.permission_mode.as_str() {
        "plan" => {
            permissions.shell = "deny".into();
            permissions.writes = "deny".into();
            permissions.mcp = "deny".into();
        }
        "acceptEdits" => {
            permissions.shell = "ask".into();
            permissions.writes = "allow".into();
            permissions.mcp = "deny".into();
        }
        "bypassPermissions" => {
            permissions.shell = "allow".into();
            permissions.writes = "allow".into();
            permissions.mcp = "allow".into();
        }
        _ => {
            permissions.shell = "ask".into();
            permissions.writes = "ask".into();
            permissions.mcp = "deny".into();
        }
    }
    for name in &opts.allowed_tools {
        if name.contains('(') {
            if let Some(rule) = project_config::claude_rule(name, "allow") {
                permissions.rules.push(rule);
            }
            continue;
        }
        match normalize_tool_name(name).as_str() {
            "shell" => permissions.shell = "allow".into(),
            "write" | "edit" => permissions.writes = "allow".into(),
            "mcp" => permissions.mcp = "allow".into(),
            other if other.starts_with("mcp__") => permissions.mcp = "allow".into(),
            _ => {}
        }
    }
    for name in &opts.disallowed_tools {
        if name.contains('(') {
            if let Some(rule) = project_config::claude_rule(name, "deny") {
                permissions.rules.push(rule);
            }
            continue;
        }
        match normalize_tool_name(name).as_str() {
            "shell" => permissions.shell = "deny".into(),
            "write" | "edit" => permissions.writes = "deny".into(),
            "mcp" => permissions.mcp = "deny".into(),
            other => permissions.rules.push(project_config::Rule {
                action: "*".into(),
                resource: other.into(),
                effect: "deny".into(),
            }),
        }
    }
    harden_permissions(permissions);
}

fn emit(value: Value) {
    println!("{value}");
    use std::io::Write;
    let _ = std::io::stdout().flush();
}

fn head_chars(text: &str, cap: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let mut out: String = text.chars().take(cap).collect();
    out.push_str("\n[... truncated]");
    out
}

fn parse_json_value(text: &str) -> Option<Value> {
    let text = text.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text)
        .trim();
    let text = text.strip_suffix("```").unwrap_or(text).trim();
    serde_json::from_str(text).ok()
}

fn schema_type_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    }
}

fn validate_schema(schema: &Value, value: &Value) -> Result<(), String> {
    if let Some(kind) = schema.get("type").and_then(|v| v.as_str()) {
        if !schema_type_matches(kind, value) {
            return Err(format!("expected {kind}"));
        }
    }
    if let Some(items) = schema.get("enum").and_then(|v| v.as_array()) {
        if !items.iter().any(|item| item == value) {
            return Err("value is not in enum".into());
        }
    }
    if let Some(any) = schema.get("anyOf").and_then(|v| v.as_array()) {
        if !any.iter().any(|sub| validate_schema(sub, value).is_ok()) {
            return Err("value does not match anyOf".into());
        }
    }
    if let Some(one) = schema.get("oneOf").and_then(|v| v.as_array()) {
        let hits = one
            .iter()
            .filter(|sub| validate_schema(sub, value).is_ok())
            .count();
        if hits != 1 {
            return Err("value does not match exactly one oneOf branch".into());
        }
    }
    if let Some(all) = schema.get("allOf").and_then(|v| v.as_array()) {
        for sub in all {
            validate_schema(sub, value)?;
        }
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(|v| v.as_array()) {
            for key in required.iter().filter_map(|v| v.as_str()) {
                if !object.contains_key(key) {
                    return Err(format!("missing required property {key}"));
                }
            }
        }
        if let Some(properties) = schema.get("properties").and_then(|v| v.as_object()) {
            for (key, sub) in properties {
                if let Some(item) = object.get(key) {
                    validate_schema(sub, item).map_err(|e| format!("{key}: {e}"))?;
                }
            }
        }
    }
    if let Some(array) = value.as_array() {
        if let Some(sub) = schema.get("items") {
            for item in array {
                validate_schema(sub, item)?;
            }
        }
    }
    Ok(())
}

fn is_error_text(name: &str, text: &str) -> bool {
    !crate::web::app::tool_ok(name, text)
}

impl HeadlessSession {
    fn save(&self) -> Result<(), String> {
        write_session(self)
    }
}

fn new_session_id() -> String {
    format!("portside-{}-{}", std::process::id(), millis())
}

fn safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.contains("..")
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

pub fn run(opts: &PrintOptions) -> Result<(), String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let cwd_display = clean_cwd(&cwd);
    let root = PathBuf::from(&cwd_display);
    crate::web::app::set_hook_root(root.clone());
    let started = Instant::now();

    // A tao proxy is only used for non-blocking status/undo events by the
    // shared tool runner. The loop itself never needs a window.
    let event_loop = tao::event_loop::EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let mut session = if let Some(id) = opts
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if opts.resume.is_some() || opts.continue_session {
            return Err("--session-id cannot be combined with --resume or --continue".into());
        }
        if !safe_session_id(id) {
            return Err("--session-id may only contain letters, numbers, '-', '_' and '.'".into());
        }
        if session_path(id).exists() {
            return Err(format!(
                "session {id} already exists; use --resume {id} to continue it"
            ));
        }
        HeadlessSession {
            id: id.to_string(),
            cwd: cwd_display.clone(),
            updated: crate::store::now(),
            msgs: Vec::new(),
        }
    } else if let Some(id) = opts.resume.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !safe_session_id(id) {
            return Err("--resume needs a session id".into());
        }
        read_session(id)?
    } else if opts.continue_session {
        latest_session(&cwd_display).unwrap_or_else(|| HeadlessSession {
            id: new_session_id(),
            cwd: cwd_display.clone(),
            updated: crate::store::now(),
            msgs: Vec::new(),
        })
    } else {
        HeadlessSession {
            id: new_session_id(),
            cwd: cwd_display.clone(),
            updated: crate::store::now(),
            msgs: Vec::new(),
        }
    };
    let source = if !session.msgs.is_empty() {
        "resume"
    } else {
        "startup"
    };
    let setup = crate::hooks::setup(&root, &session.id);
    if let Some(reason) = setup.block {
        return Err(reason);
    }
    let start = crate::hooks::session_start(&root, &session.id, source);
    if let Some(reason) = start.block {
        let _ = crate::hooks::session_end(&root, &session.id, "blocked");
        return Err(reason);
    }

    let project = crate::instructions::load(&root);
    let project_name = root
        .file_name()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_default();
    let project_cfg = project_config::load(&cwd_display)?;
    let gate = project_cfg.gate.clone();
    let mut permissions = project_cfg.permissions.clone();
    apply_permissions(opts, &mut permissions);

    let settings = crate::settings::load().unwrap_or_default();
    let configured_ctx = settings.ctx.trim().parse().unwrap_or(32_768);
    let ctx = crate::server::context_size(opts.port)
        .map(|actual| actual.min(configured_ctx))
        .unwrap_or(configured_ctx);
    crate::chat::set_prompt_ctx(ctx);
    let web_on = opts.web.unwrap_or(settings.web);
    let workspace = Workspace::open(&cwd_display).ok();
    let docs_available = crate::docs::DocsIndex::has_packs();
    let tools_value = build_tools(
        opts,
        workspace.as_ref(),
        gate.as_ref(),
        &permissions,
        docs_available,
        web_on,
        !project.skills.is_empty(),
    );
    let tools_opt = if tools_value.as_array().is_some_and(|items| !items.is_empty()) {
        Some(&tools_value)
    } else {
        None
    };

    let mut user_prompt = opts.prompt.trim().to_string();
    let prompt_hook = crate::hooks::user_prompt_submit(&root, &user_prompt);
    if let Some(reason) = prompt_hook.block {
        let _ = crate::hooks::session_end(&root, &session.id, "blocked");
        return Err(reason);
    }
    if let Some(context) = prompt_hook.context {
        if !context.trim().is_empty() {
            user_prompt.push_str("\n\n[hook] ");
            user_prompt.push_str(context.trim());
        }
    }

    let mut msgs = strip_system(std::mem::take(&mut session.msgs));
    let mut system = opts.system.clone().unwrap_or_default();
    let block = project.prompt_block();
    if !block.trim().is_empty() {
        if !system.trim().is_empty() {
            system.push_str("\n\n");
        }
        system.push_str(&block);
    }
    let guidance = format!(
        "You are Portside in headless mode, working in {cwd_display}. Use the tools to inspect and \
         change the workspace. Read a file before editing it and never invent file contents. Use \
         shell for commands and verify changes with the narrowest test or gate available. Do not \
         repeat the same tool with the same arguments. The host is Windows and shell uses cmd.exe: \
         use dir/type/where, not ls/cat/head/pwd, and quote paths with spaces. If a permission is \
         denied, state the concrete blocker instead of trying to bypass it."
    );
    if !system.trim().is_empty() {
        system.push_str("\n\n");
    }
    system.push_str(&guidance);
    let json_schema = if let Some(text) = opts.json_schema.as_deref() {
        let value: Value = serde_json::from_str(text)
            .map_err(|e| format!("--json-schema is not valid JSON: {e}"))?;
        Some(value)
    } else if let Some(path) = opts.json_schema_file.as_deref() {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Some(value)
    } else {
        None
    };
    if let Some(schema) = &json_schema {
        system.push_str(
            "\n\nReturn only one JSON value matching this JSON Schema; no prose and no code fence:\n",
        );
        system.push_str(&head_chars(&schema.to_string(), 6000));
    }
    if let Some(context) = start.context {
        if !context.trim().is_empty() {
            system.push_str("\n\n[SessionStart hook] ");
            system.push_str(context.trim());
        }
    }
    if !system.trim().is_empty() {
        msgs.insert(0, Msg::system(system));
    }
    if let Some(ws) = workspace.as_ref() {
        let (context_msg, _) = crate::web::app::context_for(ws, &user_prompt, &[]);
        if let Some(context) = context_msg {
            msgs.push(context);
        }
    }
    msgs.push(Msg::user(user_prompt));

    let max_turns = opts
        .max_turns
        .unwrap_or(if opts.permission_mode == "plan" { 6 } else { 24 })
        .clamp(1, 200);
    let mut sources: Vec<(String, String)> = Vec::new();
    let mut torrents: Vec<String> = Vec::new();
    let approvals = Arc::new(Mutex::new(std::collections::HashSet::new()));
    let cancel = Arc::new(AtomicBool::new(false));
    let mut usage_in = 0u32;
    let mut usage_out = 0u32;
    let mut final_text = String::new();
    let mut last_stats = chat::Stats::default();
    let mut rounds = 0u32;
    let mut hit_turn_cap = false;
    let mut empty_retries = 0u32;

    let result: Result<(), String> = (|| {
        while rounds < max_turns {
            if crate::web::app::estimate_tokens(&msgs) > 24_000 {
                let _ = crate::web::app::compact_history(
                    opts.port,
                    &project_name,
                    &mut msgs,
                    3,
                    &root,
                    "auto",
                );
            }
            rounds += 1;
            final_text.clear();
            let turn = chat::stream_turn(
                opts.port,
                &msgs,
                Some(opts.temperature),
                None,
                tools_opt,
                false,
                None,
                Some(cancel.clone()),
                |delta, reasoning| {
                    if reasoning && !opts.show_reasoning {
                        return;
                    }
                    if !reasoning {
                        final_text.push_str(delta);
                    }
                    if opts.output_format == "text" && !reasoning {
                        print!("{delta}");
                        use std::io::Write;
                        let _ = std::io::stdout().flush();
                    }
                    if opts.output_format == "stream-json" {
                        if opts.include_partial_messages {
                            emit(json!({
                                "type": "stream_event",
                                "event": {
                                    "type": "content_block_delta",
                                    "delta": {
                                        "type": "text_delta",
                                        "text": delta
                                    }
                                },
                                "reasoning": reasoning
                            }));
                        }
                        emit(json!({
                            "type": "assistant_delta",
                            "text": delta,
                            "reasoning": reasoning
                        }));
                    }
                },
            )?;
            usage_in = usage_in.saturating_add(turn.stats.approx_prompt_tokens);
            usage_out = usage_out.saturating_add(turn.stats.completion_tokens);
            last_stats = turn.stats.clone();

            let (mut clean, mut text_calls) = chat::parse_text_tool_calls(&turn.text);
            if turn.tool_calls.is_empty() && text_calls.is_empty() {
                if let Some((name, args)) = parse_bare_json_tool_call(&clean) {
                    if supported_tool(&name) && tool_allowed(opts, &name) {
                        text_calls.push((name, args));
                        clean.clear();
                    }
                }
            }
            let mut calls: Vec<(String, String, String)> = Vec::new();
            for call in &turn.tool_calls {
                calls.push((call.id.clone(), call.name.clone(), call.arguments.clone()));
            }
            for (i, (name, args)) in text_calls.iter().enumerate() {
                calls.push((
                    format!("text-{rounds}-{i}"),
                    name.clone(),
                    args.clone(),
                ));
            }

            if calls.is_empty() {
                if clean.trim().is_empty() && empty_retries == 0 {
                    empty_retries += 1;
                    msgs.push(Msg::user(
                        "Your last response was empty. Continue the task and answer in text.",
                    ));
                    continue;
                }
                final_text = clean;
                break;
            }

            let calls_json = Value::Array(
                calls
                    .iter()
                    .map(|(id, name, args)| {
                        json!({
                            "id": id,
                            "type": "function",
                            "function": {"name": name, "arguments": args}
                        })
                    })
                    .collect(),
            );
            msgs.push(Msg::assistant_tool_calls(clean.clone(), calls_json));

            let mut batch = Vec::new();
            for (id, name, args_text) in &calls {
                let args: Value = serde_json::from_str(args_text).unwrap_or_default();
                if opts.output_format == "stream-json" {
                    emit(json!({
                        "type": "tool_use",
                        "id": id,
                        "name": name,
                        "input": args
                    }));
                } else if opts.output_format == "text" {
                    eprintln!("[tool] {name}");
                }
                let content = if !tool_allowed(opts, name) {
                    format!("{name} is not enabled for this headless session")
                } else if opts.permission_mode == "plan" && !plan_safe(name) {
                    format!("{name} is not available in plan mode")
                } else {
                    crate::web::app::run_tool(
                        &proxy,
                        name,
                        &args,
                        &mut sources,
                        &mut torrents,
                        workspace.as_ref(),
                        gate.as_ref(),
                        &permissions,
                        &project_name,
                        &approvals,
                        None,
                    )
                };
                let is_error = is_error_text(name, &content);
                if opts.output_format == "stream-json" {
                    emit(json!({
                        "type": "tool_result",
                        "tool_use_id": id,
                        "name": name,
                        "content": content,
                        "is_error": is_error
                    }));
                }
                batch.push(json!({
                    "tool_name": name,
                    "tool_use_id": id,
                    "is_error": is_error
                }));
                msgs.push(Msg::tool_result(
                    id.clone(),
                    crate::web::app::model_tool_result(name, &content),
                ));
            }
            let batch_note = crate::hooks::post_tool_batch(&root, &Value::Array(batch));
            if !batch_note.trim().is_empty() {
                msgs.push(Msg::user(format!("[hook] {}", batch_note.trim())));
            }
            session.msgs = msgs.clone();
            session.cwd = cwd_display.clone();
            session.updated = crate::store::now();
            let _ = session.save();
            if rounds >= max_turns {
                hit_turn_cap = true;
            }
        }
        Ok(())
    })();

    session.msgs = msgs;
    session.updated = crate::store::now();
    let _ = session.save();
    let _ = crate::hooks::session_end(
        &root,
        &session.id,
        if result.is_ok() && !hit_turn_cap {
            "success"
        } else {
            "error"
        },
    );
    result?;

    let (structured_output, schema_error) = if let Some(schema) = &json_schema {
        match parse_json_value(&final_text) {
            Some(value) => match validate_schema(schema, &value) {
                Ok(()) => (Some(value), None),
                Err(e) => (None, Some(format!("JSON Schema mismatch: {e}"))),
            },
            None => (None, Some("the final answer is not valid JSON".into())),
        }
    } else {
        (None, None)
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    match opts.output_format.as_str() {
        "text" => {
            println!();
            println!(
                "[{} tok, {:.1} tok/s, first {:.2}s, {} round(s)]",
                last_stats.completion_tokens,
                last_stats.tok_per_s(),
                last_stats.first_token_ms as f64 / 1000.0,
                rounds
            );
        }
        "json" | "stream-json" => {
            let (subtype, is_error) = if hit_turn_cap {
                ("error_max_turns", true)
            } else if schema_error.is_some() {
                ("error_json_schema", true)
            } else {
                ("success", false)
            };
            let mut value = json!({
                "type": "result",
                "subtype": subtype,
                "is_error": is_error,
                "duration_ms": duration_ms,
                "num_turns": rounds,
                "result": final_text,
                "usage": {
                    "input_tokens": usage_in,
                    "output_tokens": usage_out
                },
                "session_id": session.id
            });
            if let Some(output) = structured_output {
                value["structured_output"] = output;
            }
            if let Some(error) = &schema_error {
                value["error"] = json!(error);
            }
            emit(value);
        }
        _ => unreachable!(),
    }
    // Keep the tao loop alive until every tool call has finished.
    drop(event_loop);
    if hit_turn_cap {
        return Err(format!(
            "reached --max-turns {max_turns} before the model returned a final answer"
        ));
    }
    if let Some(error) = schema_error {
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> PrintOptions {
        PrintOptions {
            prompt: "hi".into(),
            output_format: "text".into(),
            system: None,
            temperature: 0.7,
            show_reasoning: true,
            port: 8080,
            max_turns: None,
            allowed_tools: Vec::new(),
            disallowed_tools: Vec::new(),
            permission_mode: "default".into(),
            continue_session: false,
            resume: None,
            session_id: None,
            json_schema: None,
            json_schema_file: None,
            include_partial_messages: false,
            web: None,
        }
    }

    #[test]
    fn claude_tool_names_normalize() {
        assert_eq!(normalize_tool_name("Bash"), "shell");
        assert_eq!(normalize_tool_name("Bash(git status:*)"), "shell");
        assert_eq!(normalize_tool_name("Read"), "read");
        assert_eq!(normalize_tool_name("Edit(src/**)"), "edit");
        assert_eq!(normalize_tool_name("WebSearch"), "web_search");
    }

    #[test]
    fn allow_and_deny_lists_filter_tools() {
        let mut o = opts();
        o.allowed_tools = vec!["Read".into(), "Bash".into()];
        assert!(tool_allowed(&o, "read"));
        assert!(tool_allowed(&o, "shell"));
        assert!(!tool_allowed(&o, "write"));
        o.disallowed_tools = vec!["Bash".into()];
        assert!(!tool_allowed(&o, "shell"));
    }

    #[test]
    fn bare_json_tool_call_parses() {
        let call = parse_bare_json_tool_call(
            "```json\n{\"name\":\"read\",\"arguments\":{\"path\":\"Cargo.toml\"}}\n```",
        )
        .unwrap();
        assert_eq!(call.0, "read");
        assert!(call.1.contains("Cargo.toml"));
        assert!(parse_bare_json_tool_call("The package is llm-client.").is_none());
        assert!(parse_bare_json_tool_call("{\"name\":\"read\"}").is_none());
    }

    #[test]
    fn plan_mode_keeps_only_read_tools() {
        let mut o = opts();
        o.permission_mode = "plan".into();
        assert!(plan_safe("read"));
        assert!(!plan_safe("write"));
        assert!(!plan_safe("shell"));
        let tools = build_tools(
            &o,
            None,
            None,
            &Permissions::default(),
            false,
            false,
            false,
        );
        let names: Vec<&str> = tools
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item.pointer("/function/name").and_then(|v| v.as_str()))
            .collect();
        assert!(names.contains(&"read"));
        assert!(!names.contains(&"write"));
        assert!(!names.contains(&"shell"));
    }

    #[test]
    fn permission_modes_harden_asks() {
        let mut o = opts();
        let mut permissions = Permissions::default();
        permissions.shell = "ask".into();
        permissions.writes = "ask".into();
        apply_permissions(&o, &mut permissions);
        assert_eq!(permissions.shell, "deny");
        assert_eq!(permissions.writes, "deny");

        o.permission_mode = "acceptEdits".into();
        let mut permissions = Permissions::default();
        apply_permissions(&o, &mut permissions);
        assert_eq!(permissions.writes, "allow");
        assert_eq!(permissions.shell, "deny");

        o.permission_mode = "bypassPermissions".into();
        let mut permissions = Permissions::default();
        apply_permissions(&o, &mut permissions);
        assert_eq!(permissions.shell, "allow");
        assert_eq!(permissions.writes, "allow");
    }

    #[test]
    fn json_schema_validates_required_fields_and_types() {
        let schema = json!({
            "type": "object",
            "required": ["ok", "items"],
            "properties": {
                "ok": {"type": "boolean"},
                "items": {"type": "array", "items": {"type": "string"}}
            }
        });
        assert!(validate_schema(&schema, &json!({"ok": true, "items": ["a"]})).is_ok());
        assert!(validate_schema(&schema, &json!({"ok": true})).is_err());
        assert!(validate_schema(&schema, &json!({"ok": "yes", "items": []})).is_err());
        assert!(validate_schema(&schema, &json!({"ok": true, "items": [1]})).is_err());
    }

    #[test]
    fn session_ids_are_path_safe() {
        assert!(safe_session_id("portside-123-1796"));
        assert!(safe_session_id("team.review_1"));
        assert!(!safe_session_id(""));
        assert!(!safe_session_id("../escape"));
        assert!(!safe_session_id("a/b"));
        assert!(!safe_session_id(".hidden"));
    }
}
