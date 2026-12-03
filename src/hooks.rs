//! Claude Code-style lifecycle hooks.
//!
//! Hooks are command handlers read from `.claude/settings.json`,
//! `.claude/settings.local.json` and the global `settings.json`. They receive
//! the event JSON on stdin and can block a `PreToolUse` call with exit code 2
//! or a JSON permission decision. Hooks are off unless configured, and their
//! definitions never enter the model prompt.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

fn project_hooks_trusted(root: &Path) -> bool {
    if std::env::var("PORTSIDE_TRUST_PROJECT_HOOKS")
        .ok()
        .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        return true;
    }
    root.join(".portside").join("trust-hooks").is_file()
}

fn settings_paths(root: &Path) -> Vec<PathBuf> {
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
    out
}

pub fn load(root: &Path) -> LoadedHooks {
    let mut events: BTreeMap<String, Vec<HookGroup>> = BTreeMap::new();
    for path in settings_paths(root) {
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

fn run_handler(root: &Path, event: &str, handler: &HookHandler, input: &Value) -> Outcome {
    if handler.r#type != "command" || handler.command.trim().is_empty() {
        return Outcome::default();
    }
    let mut cmd = if !handler.args.is_empty() {
        let mut cmd = Command::new(&handler.command);
        cmd.args(&handler.args);
        cmd
    } else if handler.shell.eq_ignore_ascii_case("powershell") {
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &handler.command,
        ]);
        cmd
    } else if cfg!(windows) {
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/C", &handler.command]);
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &handler.command]);
        cmd
    };
    cmd.current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = cmd.spawn() else {
        return Outcome {
            block: Some(format!("hook could not start: {}", handler.command)),
            context: None,
        };
    };
    if let Some(stdin) = child.stdin.as_mut() {
        let _ = stdin.write_all(input.to_string().as_bytes());
    }
    let Ok(output) = child.wait_with_output() else {
        return Outcome {
            block: Some("hook did not finish".into()),
            context: None,
        };
    };
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let code = output.status.code().unwrap_or(-1);

    if code == 2 {
        let reason = if stderr.is_empty() { stdout } else { stderr };
        return Outcome {
            block: Some(head(&reason, MAX_OUTPUT)),
            context: None,
        };
    }
    if !output.status.success() {
        return Outcome::default();
    }

    let Ok(value) = serde_json::from_str::<Value>(&stdout) else {
        // A plain-text hook result is context only for PostToolUse; for a
        // PreToolUse event it stays silent rather than injecting arbitrary text.
        if event == "PostToolUse" && !stdout.is_empty() {
            return Outcome {
                block: None,
                context: Some(head(&stdout, MAX_OUTPUT)),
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
}
