//! User-defined agents.
//!
//! Agents are Markdown files under `.claude/agents`, `.opencode/agents` or
//! `.portside/agents`. The frontmatter carries the display and selection
//! fields; the body is the agent's system prompt. Only subagent-capable agents
//! are offered through the `task` tool, and only their name and description are
//! advertised.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::project_config::Rule;

const MAX_AGENTS: usize = 32;
const MAX_DESCRIPTION: usize = 320;
const MAX_SYSTEM: usize = 8000;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Agent {
    pub id: String,
    pub description: String,
    /// `primary`, `subagent` or `all`.
    pub mode: String,
    pub system: String,
    pub model: String,
    pub steps: Option<u32>,
    pub hidden: bool,
    pub tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub permission_mode: String,
    pub memory: String,
    pub skills: Vec<String>,
    #[serde(skip)]
    pub permissions: Vec<Rule>,
}

impl Agent {
    pub fn subagent_capable(&self) -> bool {
        matches!(self.mode.as_str(), "subagent" | "all")
    }
}

fn push_rule(rules: &mut Vec<Rule>, rule: Option<Rule>) {
    if let Some(rule) = rule {
        if !rule.action.trim().is_empty()
            && !rule.resource.trim().is_empty()
            && !rule.effect.trim().is_empty()
        {
            rules.push(rule);
        }
    }
}

fn set_rule_field(rule: &mut Rule, key: &str, value: &str) {
    let value = value.trim().trim_matches(['"', '\'']).to_string();
    match key {
        "action" => rule.action = value,
        "resource" => rule.resource = value,
        "effect" => rule.effect = value,
        _ => {}
    }
}

fn frontmatter(text: &str) -> (BTreeMap<String, String>, Vec<Rule>, String) {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if !trimmed.starts_with("---") {
        return (BTreeMap::new(), Vec::new(), text.to_string());
    }
    let mut lines = trimmed.lines();
    lines.next();
    let mut fields = BTreeMap::new();
    let mut permissions = Vec::new();
    let mut current: Option<Rule> = None;
    let mut in_permissions = false;
    let mut body = Vec::new();
    let mut in_header = true;
    for line in lines {
        if in_header && line.trim() == "---" {
            push_rule(&mut permissions, current.take());
            in_header = false;
            continue;
        }
        if !in_header {
            body.push(line);
            continue;
        }
        if in_permissions {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix("- ") {
                push_rule(&mut permissions, current.take());
                let mut rule = Rule::default();
                if let Some((key, value)) = rest.split_once(':') {
                    set_rule_field(&mut rule, key.trim(), value);
                }
                current = Some(rule);
                continue;
            }
            if let Some((key, value)) = line.split_once(':') {
                let key = key.trim();
                if matches!(key, "action" | "resource" | "effect") {
                    if let Some(rule) = current.as_mut() {
                        set_rule_field(rule, key, value);
                    }
                    continue;
                }
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                continue;
            }
            push_rule(&mut permissions, current.take());
            in_permissions = false;
        }
        if line.trim_start().starts_with("permissions:") {
            in_permissions = true;
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        fields.insert(
            key.to_string(),
            value.trim().trim_matches(['"', '\'']).to_string(),
        );
    }
    push_rule(&mut permissions, current.take());
    (fields, permissions, body.join("\n"))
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

fn global_agents_dir() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())?;
    let dir = PathBuf::from(home)
        .join(".config")
        .join("opencode")
        .join("agents");
    dir.is_dir().then_some(dir)
}

fn global_claude_agents_dir() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())?;
    let dir = PathBuf::from(home).join(".claude").join("agents");
    dir.is_dir().then_some(dir)
}

fn split_tools(value: &str) -> Vec<String> {
    value
        .split([',', ' '])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .take(32)
        .map(ToString::to_string)
        .collect()
}

fn load_file(path: &Path, id: &str, default_mode: &str) -> Option<Agent> {
    let text = fs::read_to_string(path).ok()?;
    let (fields, permissions, body) = frontmatter(&text);
    if id.trim().is_empty() {
        return None;
    }
    let description = fields
        .get("description")
        .map(|value| head(value, MAX_DESCRIPTION))
        .unwrap_or_else(|| {
            body.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| head(line, MAX_DESCRIPTION))
                .unwrap_or_else(|| "custom agent".into())
        });
    let mode = fields
        .get("mode")
        .map(|value| value.to_ascii_lowercase())
        .filter(|value| matches!(value.as_str(), "primary" | "subagent" | "all"))
        .unwrap_or_else(|| default_mode.into());
    let steps = fields
        .get("steps")
        .and_then(|value| value.trim().parse::<u32>().ok())
        .map(|value| value.clamp(1, 512));
    let hidden = fields
        .get("hidden")
        .map(|value| matches!(value.to_ascii_lowercase().as_str(), "true" | "yes" | "1"))
        .unwrap_or(false);
    let tools = fields
        .get("tools")
        .map(|value| split_tools(value))
        .unwrap_or_default();
    let disallowed_tools = fields
        .get("disallowedTools")
        .or_else(|| fields.get("disallowed_tools"))
        .map(|value| split_tools(value))
        .unwrap_or_default();
    let skills = fields
        .get("skills")
        .map(|value| split_tools(value))
        .unwrap_or_default();
    let permission_mode = fields
        .get("permissionMode")
        .or_else(|| fields.get("permission_mode"))
        .cloned()
        .unwrap_or_default();
    let memory = fields.get("memory").cloned().unwrap_or_default();
    Some(Agent {
        id: id.to_string(),
        description,
        mode,
        system: head(&body, MAX_SYSTEM),
        model: fields.get("model").cloned().unwrap_or_default(),
        steps,
        hidden,
        tools,
        disallowed_tools,
        permission_mode,
        memory,
        skills,
        permissions,
    })
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    prefix: &str,
    default_mode: &str,
    out: &mut Vec<Agent>,
) {
    if depth > 6 || out.len() >= MAX_AGENTS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_AGENTS {
            return;
        }
        if path.is_dir() {
            walk_dir(root, &path, depth + 1, prefix, default_mode, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(rel) = path.strip_prefix(root).ok() else {
            continue;
        };
        let mut id = rel
            .with_extension("")
            .components()
            .map(|part| part.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("/");
        if id.is_empty() {
            continue;
        }
        if !prefix.is_empty() {
            id = format!("{prefix}/{id}");
        }
        if let Some(agent) = load_file(&path, &id, default_mode) {
            out.push(agent);
        }
    }
}

/// Load global then project agents. Later sources override earlier ones, and
/// project `.portside/agents` wins over `.opencode/agents`.
pub fn load(workspace: &Path) -> Vec<Agent> {
    let mut roots: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(dir) = global_agents_dir() {
        roots.push((dir, "primary"));
    }
    if let Some(dir) = global_claude_agents_dir() {
        roots.push((dir, "subagent"));
    }
    roots.push((workspace.join(".opencode").join("agents"), "primary"));
    roots.push((workspace.join(".claude").join("agents"), "subagent"));
    roots.push((workspace.join(".portside").join("agents"), "primary"));

    let mut by_id: BTreeMap<String, Agent> = BTreeMap::new();
    for (root, default_mode) in roots {
        let mut found = Vec::new();
        walk_dir(&root, &root, 0, "", default_mode, &mut found);
        for agent in found {
            by_id.insert(agent.id.clone(), agent);
        }
    }
    for (root, prefix) in crate::plugins::agent_roots(workspace) {
        let mut found = Vec::new();
        walk_dir(&root, &root, 0, &prefix, "subagent", &mut found);
        for agent in found {
            by_id.insert(agent.id.clone(), agent);
        }
    }
    by_id.into_values().collect()
}

pub fn find<'a>(agents: &'a [Agent], id: &str) -> Option<&'a Agent> {
    agents
        .iter()
        .find(|agent| agent.id == id)
        .or_else(|| agents.iter().find(|agent| agent.id.eq_ignore_ascii_case(id)))
}

/// IDs the `task` tool may offer. Hidden agents and primary-only agents are
/// excluded; the parent sees only names in the tool schema.
pub fn subagent_ids(agents: &[Agent]) -> Vec<String> {
    agents
        .iter()
        .filter(|agent| !agent.hidden && agent.subagent_capable())
        .take(16)
        .map(|agent| agent.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("portside-agents-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loads_agents_and_parses_fields() {
        let dir = temp("load");
        fs::create_dir_all(dir.join(".opencode/agents/team")).unwrap();
        fs::create_dir_all(dir.join(".portside/agents")).unwrap();
        fs::write(
            dir.join(".opencode/agents/team/reviewer.md"),
            "---\ndescription: Reviews changes\nmode: subagent\nmodel: coder\nsteps: 4\n---\nReview only. Do not edit.\n",
        )
        .unwrap();
        fs::write(
            dir.join(".portside/agents/planner.md"),
            "---\ndescription: Plans work\nmode: primary\nhidden: true\n---\nPlan first.\n",
        )
        .unwrap();
        let agents = load(&dir);
        let reviewer = find(&agents, "team/reviewer").unwrap();
        assert_eq!(reviewer.description, "Reviews changes");
        assert_eq!(reviewer.mode, "subagent");
        assert_eq!(reviewer.model, "coder");
        assert_eq!(reviewer.steps, Some(4));
        assert!(reviewer.system.contains("Do not edit"));
        let planner = find(&agents, "planner").unwrap();
        assert!(planner.hidden);
        assert_eq!(planner.mode, "primary");
        assert_eq!(subagent_ids(&agents), vec!["team/reviewer"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn loads_claude_agents_as_subagents() {
        let dir = temp("claude");
        fs::create_dir_all(dir.join(".claude/agents")).unwrap();
        fs::write(
            dir.join(".claude/agents/reviewer.md"),
            "---\ndescription: Reviews changes\ntools: Read, Grep, Bash\npermissionMode: plan\nmemory: project\n---\nReview only.\n",
        )
        .unwrap();
        let agents = load(&dir);
        let reviewer = find(&agents, "reviewer").unwrap();
        assert_eq!(reviewer.mode, "subagent");
        assert_eq!(reviewer.tools.join(","), "Read,Grep,Bash");
        assert_eq!(reviewer.permission_mode, "plan");
        assert_eq!(reviewer.memory, "project");
        assert!(subagent_ids(&agents).contains(&"reviewer".into()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn project_agent_overrides_global_same_id() {
        let dir = temp("override");
        fs::create_dir_all(dir.join(".opencode/agents")).unwrap();
        fs::create_dir_all(dir.join(".portside/agents")).unwrap();
        fs::write(
            dir.join(".opencode/agents/reviewer.md"),
            "---\ndescription: Old\nmode: subagent\n---\nOld body.\n",
        )
        .unwrap();
        fs::write(
            dir.join(".portside/agents/reviewer.md"),
            "---\ndescription: New\nmode: subagent\n---\nNew body.\n",
        )
        .unwrap();
        let agents = load(&dir);
        assert_eq!(find(&agents, "reviewer").unwrap().description, "New");
        let _ = fs::remove_dir_all(dir);
    }
}
