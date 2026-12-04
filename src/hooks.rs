//! Claude Code-style lifecycle hooks.
//!
//! Hooks are command handlers read from `.claude/settings.json`,
//! `.claude/settings.local.json` and the global `settings.json`. They receive
//! the event JSON on stdin and can block a `PreToolUse` call with exit code 2
//! or a JSON permission decision. Hooks are off unless configured, and their
//! definitions never enter the model prompt.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

const MAX_HOOKS: usize = 64;
const MAX_OUTPUT: usize = 12_000;

#[derive(Clone, Debug, Default)]
pub struct LoadedHooks {
    events: BTreeMap<String, Vec<HookGroup>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct HookGroup {
    #[serde(default)]
    matcher: String,
    #[serde(default)]
    hooks: Vec<HookHandler>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct HookHandler {
    #[serde(default)]
    r#type: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    shell: String,
    /// Seconds before the hook is killed. Defaults to 60.
    #[serde(default)]
    timeout: Option<u64>,
    /// HTTP hook fields.
    #[serde(default)]
    url: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Settings {
    #[serde(default)]
    hooks: BTreeMap<String, Vec<HookGroup>>,
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub block: Option<String>,
    pub context: Option<String>,
}

fn user_home() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())
        .map(PathBuf::from)
}

pub(crate) fn project_hooks_trusted(root: &Path) -> bool {
    if std::env::var("PORTSIDE_TRUST_PROJECT_HOOKS")
        .ok()
        .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        return true;
    }
    root.join(".portside").join("trust-hooks").is_file()
}

pub(crate) fn settings_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR") {
        out.push(Path::new(&dir).join("settings.json"));
    } else if let Some(home) = user_home() {
        out.push(home.join(".claude").join("settings.json"));
    }
    // Committed project hooks can execute arbitrary commands, so they need an
    // explicit trust marker. A personal settings.local.json is trusted.
    if project_hooks_trusted(root) {
        out.push(root.join(".claude").join("settings.json"));
    }
    out.push(root.join(".claude").join("settings.local.json"));
    out.extend(crate::plugins::hook_files(root));
    out
}

pub fn load(root: &Path) -> LoadedHooks {
    let mut events: BTreeMap<String, Vec<HookGroup>> = BTreeMap::new();
    for path in settings_files(root) {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(settings) = serde_json::from_str::<Settings>(text.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        for (event, groups) in settings.hooks {
            events.entry(event).or_default().extend(groups);
        }
    }
    LoadedHooks { events }
}

impl LoadedHooks {
    fn event(&self, name: &str) -> &[HookGroup] {
        self.events.get(name).map(Vec::as_slice).unwrap_or(&[])
    }
}

fn matcher_matches(matcher: &str, tool: &str) -> bool {
    let matcher = matcher.trim();
    if matcher.is_empty() || matcher == "*" {
        return true;
    }
    matcher.split(['|', ',']).map(str::trim).any(|part| {
        part == tool
            || part
                .strip_suffix(".*")
                .is_some_and(|prefix| tool.starts_with(prefix))
    })
}

fn head(text: &str, cap: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let mut out: String = text.chars().take(cap).collect();
    out.push_str("\n[... truncated]");
    out
}

fn expand_project_dir(value: &str, root: &Path) -> String {
    let root = root.display().to_string();
    value
        .replace("${CLAUDE_PROJECT_DIR}", &root)
        .replace("$CLAUDE_PROJECT_DIR", &root)
}

fn context_event(event: &str) -> bool {
    matches!(
        event,
        "PostToolUse"
            | "PostToolUseFailure"
            | "PostToolBatch"
            | "SessionStart"
            | "SessionEnd"
            | "SubagentStart"
            | "SubagentStop"
            | "PermissionRequest"
    )
}

fn run_http_handler(root: &Path, event: &str, handler: &HookHandler, input: &Value) -> Outcome {
    let url = expand_project_dir(&handler.url, root);
    if url.trim().is_empty() {
        return Outcome::default();
    }
    let method = handler.method.trim().to_ascii_uppercase();
    let method = if method.is_empty() { "POST".into() } else { method };
    let body = if handler.body.trim().is_empty() {
        input.to_string()
    } else {
        expand_project_dir(&handler.body, root)
    };
    let timeout_s = handler.timeout.unwrap_or(60).clamp(1, 600);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(timeout_s))
        .build();
    let request = match method.as_str() {
        "GET" => agent.get(&url),
        "PUT" => agent.put(&url),
        "PATCH" => agent.request("PATCH", &url),
        "DELETE" => agent.delete(&url),
        _ => agent.post(&url),
    };
    let mut request = request.set("Content-Type", "application/json");
    for (key, value) in &handler.headers {
        request = request.set(key, &expand_project_dir(value, root));
    }
    let response = if matches!(method.as_str(), "GET" | "DELETE") {
        request.call()
    } else {
        request.send_string(&body)
    };
    match response {
        Ok(response) => {
            let text = response.into_string().unwrap_or_default();
            outcome_from_output(event, &text)
        }
        Err(ureq::Error::Status(code, response)) => {
            let text = response.into_string().unwrap_or_default();
            if code == 2 {
                return Outcome {
                    block: Some(head(&text, MAX_OUTPUT)),
                    context: None,
                };
            }
            Outcome::default()
        }
        Err(_) => Outcome::default(),
    }
}

fn run_handler(root: &Path, event: &str, handler: &HookHandler, input: &Value) -> Outcome {
    if handler.r#type == "http" {
        return run_http_handler(root, event, handler, input);
    }
    if handler.r#type != "command" || handler.command.trim().is_empty() {
        return Outcome::default();
    }
    let command = expand_project_dir(&handler.command, root);
    let args: Vec<String> = handler
        .args
        .iter()
        .map(|arg| expand_project_dir(arg, root))
        .collect();
    let mut cmd = if !args.is_empty() {
        let mut cmd = Command::new(&command);
        cmd.args(&args);
        cmd
    } else if handler.shell.eq_ignore_ascii_case("powershell") {
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &command,
        ]);
        cmd
    } else if cfg!(windows) {
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/C", &command]);
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &command]);
        cmd
    };
    cmd.current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = cmd.spawn() else {
        return Outcome {
            block: Some(format!("hook could not start: {command}")),
            context: None,
        };
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.to_string().as_bytes());
    }
    let stdout_reader = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        })
    });
    let stderr_reader = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        })
    });
    let timeout_s = handler.timeout.unwrap_or(60).clamp(1, 600);
    let deadline = Instant::now() + Duration::from_secs(timeout_s);
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    break child.wait().ok();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break None,
        }
    };
    let stdout = stdout_reader
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let stderr = stderr_reader
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let stdout = stdout.trim().to_string();
    let stderr = stderr.trim().to_string();
    if timed_out {
        return Outcome {
            block: Some(format!("hook timed out after {timeout_s}s")),
            context: None,
        };
    }
    let Some(status) = status else {
        return Outcome {
            block: Some("hook did not finish".into()),
            context: None,
        };
    };
    let code = status.code().unwrap_or(-1);

    if code == 2 {
        let reason = if stderr.is_empty() { stdout } else { stderr };
        return Outcome {
            block: Some(head(&reason, MAX_OUTPUT)),
            context: None,
        };
    }
    if !status.success() {
        return Outcome::default();
    }

    outcome_from_output(event, &stdout)
}

fn outcome_from_output(event: &str, stdout: &str) -> Outcome {
    let stdout = stdout.trim();
    let Ok(value) = serde_json::from_str::<Value>(stdout) else {
        // A plain-text hook result is context only for post/lifecycle events;
        // for PreToolUse it stays silent rather than injecting arbitrary text.
        if context_event(event) && !stdout.is_empty() {
            return Outcome {
                block: None,
                context: Some(head(stdout, MAX_OUTPUT)),
            };
        }
        return Outcome::default();
    };
    let mut outcome = Outcome::default();
    if let Some(block) = value.get("hookSpecificOutput") {
        if let Some(decision) = block.get("permissionDecision").and_then(Value::as_str) {
            if matches!(decision.to_ascii_lowercase().as_str(), "deny" | "ask") {
                let reason = block
                    .get("permissionDecisionReason")
                    .and_then(Value::as_str)
                    .unwrap_or("hook denied the tool call");
                outcome.block = Some(head(reason, MAX_OUTPUT));
            }
        }
        if let Some(context) = block.get("additionalContext").and_then(Value::as_str) {
            outcome.context = Some(head(context, MAX_OUTPUT));
        }
    }
    if let Some(decision) = value.get("decision").and_then(Value::as_str) {
        if decision.eq_ignore_ascii_case("block") {
            let reason = value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("hook blocked the action");
            outcome.block = Some(head(reason, MAX_OUTPUT));
        }
    }
    outcome
}

fn run_event(root: &Path, event: &str, tool: Option<&str>, input: &Value) -> Vec<Outcome> {
    let loaded = load(root);
    let mut out = Vec::new();
    for group in loaded.event(event) {
        if let Some(tool) = tool {
            if !matcher_matches(&group.matcher, tool) {
                continue;
            }
        }
        for handler in &group.hooks {
            if out.len() >= MAX_HOOKS {
                return out;
            }
            out.push(run_handler(root, event, handler, input));
        }
    }
    out
}

pub fn pre_tool_use(root: &Path, tool: &str, args: &Value) -> Outcome {
    let input = json!({
        "hook_event_name": "PreToolUse",
        "cwd": root.display().to_string(),
        "tool_name": tool,
        "tool_input": args,
        "tool_use_id": "portside"
    });
    let mut result = Outcome::default();
    for run in run_event(root, "PreToolUse", Some(tool), &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("blocked by PreToolUse hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result.context.get_or_insert_with(String::new).push_str(&context);
        }
    }
    result
}

pub fn user_prompt_submit(root: &Path, prompt: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "UserPromptSubmit",
        "cwd": root.display().to_string(),
        "prompt": prompt
    });
    let mut result = Outcome::default();
    for run in run_event(root, "UserPromptSubmit", None, &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("blocked by UserPromptSubmit hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn stop(root: &Path, last_assistant_message: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "Stop",
        "cwd": root.display().to_string(),
        "stop_hook_active": false,
        "last_assistant_message": last_assistant_message
    });
    let mut result = Outcome::default();
    for run in run_event(root, "Stop", None, &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("Stop hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn pre_compact(root: &Path, trigger: &str, history_len: usize) -> Result<Option<String>, String> {
    let input = json!({
        "hook_event_name": "PreCompact",
        "cwd": root.display().to_string(),
        "trigger": trigger,
        "custom_instructions": "",
        "history_len": history_len
    });
    let mut note = None;
    for run in run_event(root, "PreCompact", None, &input) {
        if let Some(reason) = run.block {
            return Err(format!("blocked by PreCompact hook: {reason}"));
        }
        if let Some(context) = run.context {
            note.get_or_insert_with(String::new).push_str(&context);
        }
    }
    Ok(note)
}

pub fn post_tool_use(root: &Path, tool: &str, args: &Value, output: &str) -> String {
    let input = json!({
        "hook_event_name": "PostToolUse",
        "cwd": root.display().to_string(),
        "tool_name": tool,
        "tool_input": args,
        "tool_response": output,
        "tool_use_id": "portside"
    });
    let mut extra = String::new();
    for run in run_event(root, "PostToolUse", Some(tool), &input) {
        if let Some(context) = run.context {
            extra.push_str(&context);
        }
        if let Some(feedback) = run.block {
            extra.push_str(&feedback);
        }
    }
    if extra.trim().is_empty() {
        output.to_string()
    } else {
        format!("{output}\n\n[hook] {}", extra.trim())
    }
}

pub fn post_tool_use_failure(root: &Path, tool: &str, args: &Value, error: &str) -> String {
    let input = json!({
        "hook_event_name": "PostToolUseFailure",
        "cwd": root.display().to_string(),
        "tool_name": tool,
        "tool_input": args,
        "tool_use_id": "portside",
        "error": error,
        "is_interrupt": false
    });
    let mut extra = String::new();
    for run in run_event(root, "PostToolUseFailure", Some(tool), &input) {
        if let Some(context) = run.context {
            extra.push_str(&context);
        }
        if let Some(reason) = run.block {
            extra.push_str(&reason);
        }
    }
    if extra.trim().is_empty() {
        error.to_string()
    } else {
        format!("{error}\n\n[hook] {}", extra.trim())
    }
}

pub fn post_tool_batch(root: &Path, results: &Value) -> String {
    let input = json!({
        "hook_event_name": "PostToolBatch",
        "cwd": root.display().to_string(),
        "tool_results": results
    });
    let mut extra = String::new();
    for run in run_event(root, "PostToolBatch", None, &input) {
        if let Some(context) = run.context {
            extra.push_str(&context);
        }
    }
    extra
}

pub fn permission_request(
    root: &Path,
    tool: &str,
    args: &Value,
    title: &str,
    body: &str,
) -> Outcome {
    let input = json!({
        "hook_event_name": "PermissionRequest",
        "cwd": root.display().to_string(),
        "tool_name": tool,
        "tool_input": args,
        "tool_use_id": "portside",
        "permission_request": {"title": title, "body": body}
    });
    let mut result = Outcome::default();
    for run in run_event(root, "PermissionRequest", Some(tool), &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("PermissionRequest hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn session_start(root: &Path, session_id: &str, source: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "SessionStart",
        "cwd": root.display().to_string(),
        "session_id": session_id,
        "source": source
    });
    let mut result = Outcome::default();
    for run in run_event(root, "SessionStart", None, &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("SessionStart hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn session_end(root: &Path, session_id: &str, reason: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "SessionEnd",
        "cwd": root.display().to_string(),
        "session_id": session_id,
        "reason": reason
    });
    let mut result = Outcome::default();
    for run in run_event(root, "SessionEnd", None, &input) {
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn subagent_start(root: &Path, id: &str, agent: &str, description: &str, prompt: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "SubagentStart",
        "cwd": root.display().to_string(),
        "agent_id": id,
        "agent_type": agent,
        "description": description,
        "prompt": prompt
    });
    let mut result = Outcome::default();
    for run in run_event(root, "SubagentStart", Some(agent), &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("SubagentStart hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn subagent_stop(root: &Path, id: &str, agent: &str, status: &str, report: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "SubagentStop",
        "cwd": root.display().to_string(),
        "agent_id": id,
        "agent_type": agent,
        "status": status,
        "last_assistant_message": report
    });
    let mut result = Outcome::default();
    for run in run_event(root, "SubagentStop", Some(agent), &input) {
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn setup(root: &Path, session_id: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "Setup",
        "cwd": root.display().to_string(),
        "session_id": session_id
    });
    let mut result = Outcome::default();
    for run in run_event(root, "Setup", None, &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("Setup hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn user_prompt_expansion(root: &Path, original: &str, expanded: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "UserPromptExpansion",
        "cwd": root.display().to_string(),
        "original_prompt": original,
        "prompt": expanded
    });
    let mut result = Outcome::default();
    for run in run_event(root, "UserPromptExpansion", None, &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("UserPromptExpansion hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn post_compact(root: &Path, trigger: &str, before: usize, after: usize) -> Outcome {
    let input = json!({
        "hook_event_name": "PostCompact",
        "cwd": root.display().to_string(),
        "trigger": trigger,
        "before": before,
        "after": after
    });
    let mut result = Outcome::default();
    for run in run_event(root, "PostCompact", None, &input) {
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn stop_failure(root: &Path, error: &str, last_assistant_message: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "StopFailure",
        "cwd": root.display().to_string(),
        "error": error,
        "last_assistant_message": last_assistant_message
    });
    let mut result = Outcome::default();
    for run in run_event(root, "StopFailure", None, &input) {
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

pub fn notification(root: &Path, message: &str, kind: &str) -> Outcome {
    let input = json!({
        "hook_event_name": "Notification",
        "cwd": root.display().to_string(),
        "message": message,
        "notification_type": kind
    });
    let mut result = Outcome::default();
    for run in run_event(root, "Notification", None, &input) {
        if let Some(reason) = run.block {
            result.block = Some(format!("Notification hook: {reason}"));
            return result;
        }
        if let Some(context) = run.context {
            result
                .context
                .get_or_insert_with(String::new)
                .push_str(&context);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("portside-hooks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".claude")).unwrap();
        dir
    }

    #[cfg(windows)]
    fn hook_cmd(root: &Path, name: &str, body: &str) -> PathBuf {
        let path = root.join(name);
        fs::write(&path, format!("@echo off\r\n{body}\r\n")).unwrap();
        path
    }

    #[cfg(windows)]
    #[test]
    fn pre_tool_use_denies_by_json_decision() {
        let dir = temp("deny");
        let hook = hook_cmd(
            &dir,
            "deny.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"nope\"}}",
        );
        fs::write(
            dir.join(".claude/settings.json"),
            format!(
                "{{\"hooks\":{{\"PreToolUse\":[{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook.display()
            ),
        )
        .unwrap();
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"PreToolUse\":[{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = pre_tool_use(&dir, "Bash", &json!({"command":"dir"}));
        assert!(out.block.unwrap().contains("nope"));
        assert!(pre_tool_use(&dir, "Read", &json!({})).block.is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn post_tool_use_adds_context() {
        let dir = temp("post");
        let hook = hook_cmd(
            &dir,
            "post.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"PostToolUse\",\"additionalContext\":\"formatted\"}}",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"PostToolUse\":[{{\"matcher\":\"Edit|Write\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = post_tool_use(&dir, "Edit", &json!({}), "changed");
        assert!(out.contains("changed"));
        assert!(out.contains("formatted"));
        assert_eq!(post_tool_use(&dir, "Read", &json!({}), "changed"), "changed");
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn user_prompt_submit_denies() {
        let dir = temp("prompt");
        let hook = hook_cmd(
            &dir,
            "prompt.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"UserPromptSubmit\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"prompt nope\"}}",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"UserPromptSubmit\":[{{\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = user_prompt_submit(&dir, "hello");
        assert!(out.block.unwrap().contains("prompt nope"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn stop_adds_context() {
        let dir = temp("stop");
        let hook = hook_cmd(
            &dir,
            "stop.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"Stop\",\"additionalContext\":\"tests passed\"}}",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"Stop\":[{{\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = stop(&dir, "done");
        assert!(out.context.unwrap().contains("tests passed"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn pre_compact_can_block() {
        let dir = temp("precompact");
        let hook = hook_cmd(
            &dir,
            "compact.cmd",
            "echo do not compact 1>&2\r\nexit /b 2",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"PreCompact\":[{{\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let err = pre_compact(&dir, "auto", 12).unwrap_err();
        assert!(err.contains("do not compact"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn project_hooks_require_trust() {
        let dir = temp("trust");
        let hook = hook_cmd(
            &dir,
            "trust.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"trusted\"}}",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.json"),
            format!(
                "{{\"hooks\":{{\"PreToolUse\":[{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        assert!(pre_tool_use(&dir, "Bash", &json!({})).block.is_none());
        fs::create_dir_all(dir.join(".portside")).unwrap();
        fs::write(dir.join(".portside/trust-hooks"), b"trusted").unwrap();
        assert!(pre_tool_use(&dir, "Bash", &json!({}))
            .block
            .unwrap()
            .contains("trusted"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn exit_code_two_blocks() {
        let dir = temp("exit");
        let hook = hook_cmd(&dir, "exit.cmd", "echo blocked by code two 1>&2\r\nexit /b 2");
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"PreToolUse\":[{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = pre_tool_use(&dir, "Bash", &json!({}));
        assert!(out.block.unwrap().contains("blocked by code two"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn session_start_and_end_add_context() {
        let dir = temp("session");
        let start = hook_cmd(
            &dir,
            "start.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"SessionStart\",\"additionalContext\":\"welcome\"}}",
        );
        let end = hook_cmd(
            &dir,
            "end.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"SessionEnd\",\"additionalContext\":\"bye\"}}",
        );
        let start_path = start.display().to_string().replace('\\', "/");
        let end_path = end.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"SessionStart\":[{{\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}],\"SessionEnd\":[{{\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                start_path, end_path
            ),
        )
        .unwrap();
        assert!(session_start(&dir, "s1", "startup")
            .context
            .unwrap()
            .contains("welcome"));
        assert!(session_end(&dir, "s1", "done")
            .context
            .unwrap()
            .contains("bye"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn post_tool_use_failure_adds_context() {
        let dir = temp("failure");
        let hook = hook_cmd(
            &dir,
            "failure.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"PostToolUseFailure\",\"additionalContext\":\"retry with a shorter command\"}}",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"PostToolUseFailure\":[{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\"}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = post_tool_use_failure(&dir, "Bash", &json!({}), "exit 1");
        assert!(out.contains("exit 1"));
        assert!(out.contains("retry with a shorter command"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn project_dir_placeholder_is_expanded() {
        let dir = temp("placeholder");
        hook_cmd(
            &dir,
            "placeholder.cmd",
            "echo {\"hookSpecificOutput\":{\"hookEventName\":\"PostToolUse\",\"additionalContext\":\"expanded\"}}",
        );
        fs::write(
            dir.join(".claude/settings.local.json"),
            "{\"hooks\":{\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"${CLAUDE_PROJECT_DIR}/placeholder.cmd\"}]}]}}",
        )
        .unwrap();
        let out = post_tool_use(&dir, "Read", &json!({}), "ok");
        assert!(out.contains("expanded"));
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn hook_timeout_blocks() {
        let dir = temp("timeout");
        let hook = hook_cmd(
            &dir,
            "slow.cmd",
            "ping -n 6 127.0.0.1 >nul\r\nexit /b 0",
        );
        let hook_path = hook.display().to_string().replace('\\', "/");
        fs::write(
            dir.join(".claude/settings.local.json"),
            format!(
                "{{\"hooks\":{{\"PreToolUse\":[{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"{}\",\"timeout\":1}}]}}]}}}}",
                hook_path
            ),
        )
        .unwrap();
        let out = pre_tool_use(&dir, "Bash", &json!({}));
        assert!(out.block.unwrap().contains("timed out"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn http_hook_parses_a_json_decision() {
        use std::io::{Read, Write};
        use std::net::{Shutdown, TcpListener};
        use std::time::{Duration, Instant};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            // Serve a few connections: ureq can probe and then reconnect. Stop
            // after a short idle period so the thread never outlives the suite.
            let mut deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let (mut socket, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(_) => return,
                };
                deadline = Instant::now() + Duration::from_secs(3);
                let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
                // Read the whole request before answering. A one-shot read can
                // answer while the client is still writing, and the reset can
                // discard the response under a parallel test run.
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                let mut header_end = None;
                let mut content_length = 0usize;
                loop {
                    let n = match socket.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    request.extend_from_slice(&buf[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let head = String::from_utf8_lossy(&request[..pos]);
                            content_length = head
                                .lines()
                                .find_map(|line| {
                                    let (key, value) = line.split_once(':')?;
                                    if key.eq_ignore_ascii_case("content-length") {
                                        value.trim().parse::<usize>().ok()
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(0);
                        }
                    }
                    if let Some(start) = header_end {
                        if request.len() >= start + content_length {
                            break;
                        }
                    }
                    if request.len() > 1_000_000 {
                        break;
                    }
                }
                let body = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"http nope"}}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes());
                let _ = socket.shutdown(Shutdown::Write);
            }
        });
        let dir = temp("http");
        let handler = HookHandler {
            r#type: "http".into(),
            url: format!("http://{addr}/hook"),
            ..HookHandler::default()
        };
        let out = run_handler(&dir, "PreToolUse", &handler, &json!({"tool_name":"Bash"}));
        assert!(out.block.unwrap().contains("http nope"));
        let _ = fs::remove_dir_all(dir);
    }
}
