//! User-defined slash commands.
//!
//! Commands are Markdown files under `.claude/commands`,
//! `.opencode/commands` or `.portside/commands` and optional global
//! `~/.claude/commands` and `~/.config/opencode/commands` directories. The body
//! is a prompt template; `$ARGUMENTS` and `$1`..`$9` are expanded before the
//! normal send path. Bodies never enter the system prompt.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const MAX_COMMANDS: usize = 64;
const MAX_DESCRIPTION: usize = 240;
const MAX_TEMPLATE: usize = 24_000;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Command {
    pub name: String,
    pub description: String,
    pub agent: String,
    pub model: String,
    pub argument_hint: String,
    /// Claude Code's `allowed-tools` frontmatter, parsed for the composer and
    /// permission layer. The command body still never enters the system prompt.
    pub allowed_tools: Vec<String>,
    /// Skill IDs to preload into the expanded prompt.
    #[serde(default)]
    pub skills: Vec<String>,
    pub subagent: bool,
    #[serde(skip)]
    pub template: String,
}

#[derive(Clone, Debug)]
pub struct Expanded {
    pub prompt: String,
    pub agent: String,
    pub model: String,
    pub subagent: bool,
    pub allowed_tools: Vec<String>,
    pub skills: Vec<String>,
}

fn frontmatter(text: &str) -> (BTreeMap<String, String>, String) {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if !trimmed.starts_with("---") {
        return (BTreeMap::new(), text.to_string());
    }
    let mut lines = trimmed.lines();
    lines.next();
    let mut fields = BTreeMap::new();
    let mut body = Vec::new();
    let mut in_header = true;
    for line in lines {
        if in_header && line.trim() == "---" {
            in_header = false;
            continue;
        }
        if in_header {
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
        } else {
            body.push(line);
        }
    }
    (fields, body.join("\n"))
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

fn global_commands_dir() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())?;
    let dir = PathBuf::from(home)
        .join(".config")
        .join("opencode")
        .join("commands");
    dir.is_dir().then_some(dir)
}

fn global_claude_commands_dir() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())?;
    let dir = PathBuf::from(home).join(".claude").join("commands");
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

fn load_file(path: &Path, name: &str) -> Option<Command> {
    let text = fs::read_to_string(path).ok()?;
    let (fields, body) = frontmatter(&text);
    if body.trim().is_empty() {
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
                .unwrap_or_else(|| "custom command".into())
        });
    Some(Command {
        name: name.to_string(),
        description,
        agent: fields.get("agent").cloned().unwrap_or_default(),
        model: fields.get("model").cloned().unwrap_or_default(),
        argument_hint: fields.get("argument-hint").cloned().unwrap_or_default(),
        allowed_tools: fields
            .get("allowed-tools")
            .map(|value| split_tools(value))
            .unwrap_or_default(),
        skills: fields
            .get("skills")
            .map(|value| split_tools(value))
            .unwrap_or_default(),
        subagent: fields
            .get("subagent")
            .map(|value| matches!(value.to_ascii_lowercase().as_str(), "true" | "yes" | "1"))
            .unwrap_or(false),
        template: head(&body, MAX_TEMPLATE),
    })
}

fn walk_dir(root: &Path, dir: &Path, depth: usize, prefix: &str, out: &mut Vec<Command>) {
    if depth > 6 || out.len() >= MAX_COMMANDS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_COMMANDS {
            return;
        }
        if path.is_dir() {
            walk_dir(root, &path, depth + 1, prefix, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(rel) = path.strip_prefix(root).ok() else {
            continue;
        };
        let name = rel
            .with_extension("")
            .components()
            .map(|part| part.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("/");
        if name.is_empty() {
            continue;
        }
        let name = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if let Some(command) = load_file(&path, &name) {
            out.push(command);
        }
    }
}

/// Load global then project commands. A later source with the same name
/// replaces an earlier one. Project `.portside/commands` wins over
/// `.opencode/commands`.
pub fn load(workspace: &Path) -> Vec<Command> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = global_commands_dir() {
        roots.push(dir);
    }
    if let Some(dir) = global_claude_commands_dir() {
        roots.push(dir);
    }
    roots.push(workspace.join(".opencode").join("commands"));
    roots.push(workspace.join(".claude").join("commands"));
    roots.push(workspace.join(".portside").join("commands"));

    let mut by_name: BTreeMap<String, Command> = BTreeMap::new();
    for root in roots {
        let mut found = Vec::new();
        walk_dir(&root, &root, 0, "", &mut found);
        for command in found {
            by_name.insert(command.name.clone(), command);
        }
    }
    for (root, prefix) in crate::plugins::command_roots(workspace) {
        let mut found = Vec::new();
        walk_dir(&root, &root, 0, &prefix, &mut found);
        for command in found {
            by_name.insert(command.name.clone(), command);
        }
    }
    by_name.into_values().collect()
}

fn arguments(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        if ch.is_whitespace() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn substitute(template: &str, args: &str, positional: &[String]) -> String {
    let mut prompt = template.replace("$ARGUMENTS", args);
    for index in (1..=9).rev() {
        let value = positional.get(index - 1).map(String::as_str).unwrap_or("");
        prompt = prompt.replace(&format!("${index}"), value);
    }
    if !args.is_empty()
        && !template.contains("$ARGUMENTS")
        && !(1..=9).any(|index| template.contains(&format!("${index}")))
    {
        prompt.push_str("\n\n");
        prompt.push_str(args);
    }
    prompt
}

/// Expand a `/name args` invocation. Built-in commands take precedence and are
/// handled before this function is called, so only custom names are resolved.
pub fn expand(commands: &[Command], text: &str) -> Result<Option<Expanded>, String> {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix('/') else {
        return Ok(None);
    };
    let mut split = rest.splitn(2, char::is_whitespace);
    let name = split.next().unwrap_or("").trim();
    let args = split.next().unwrap_or("").trim();
    if name.is_empty() {
        return Ok(None);
    }
    let Some(command) = commands
        .iter()
        .find(|command| command.name == name)
        .or_else(|| {
            commands
                .iter()
                .find(|command| command.name.eq_ignore_ascii_case(name))
        })
    else {
        return Ok(None);
    };
    let positional = arguments(args);
    let prompt = substitute(&command.template, args, &positional);
    if prompt.trim().is_empty() {
        return Err(format!("command {name} has an empty prompt"));
    }
    Ok(Some(Expanded {
        prompt,
        agent: command.agent.clone(),
        model: command.model.clone(),
        subagent: command.subagent,
        allowed_tools: command.allowed_tools.clone(),
        skills: command.skills.clone(),
    }))
}

/// Return the shell commands inside `!` blocks, in order. Expansion is left to
/// the caller so it can apply the project's shell policy.
pub fn shell_blocks(template: &str) -> Vec<(usize, usize, String)> {
    let bytes = template.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] != b'!' || bytes[index + 1] != b'`' {
            index += 1;
            continue;
        }
        let start = index + 2;
        let Some(end_rel) = template[start..].find('`') else {
            break;
        };
        let end = start + end_rel;
        let body = template[start..end].trim();
        if !body.is_empty() {
            out.push((index, end + 1, body.to_string()));
        }
        index = end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("portside-commands-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loads_nested_global_and_project_commands() {
        let dir = temp("load");
        fs::create_dir_all(dir.join(".opencode/commands/team")).unwrap();
        fs::create_dir_all(dir.join(".claude/commands/team")).unwrap();
        fs::create_dir_all(dir.join(".portside/commands")).unwrap();
        fs::write(
            dir.join(".opencode/commands/team/review.md"),
            "---\ndescription: Review a change\nagent: plan\n---\nReview $ARGUMENTS.",
        )
        .unwrap();
        fs::write(
            dir.join(".claude/commands/team/audit.md"),
            "---\ndescription: Claude-style audit\nargument-hint: [path]\nallowed-tools: Read, Grep, Bash\n---\nAudit $ARGUMENTS.",
        )
        .unwrap();
        fs::write(
            dir.join(".portside/commands/plan.md"),
            "Plan $1 with $2.",
        )
        .unwrap();
        let commands = load(&dir);
        assert!(commands.iter().any(|c| c.name == "team/review"));
        let audit = commands.iter().find(|c| c.name == "team/audit").unwrap();
        assert_eq!(audit.argument_hint, "[path]");
        assert_eq!(audit.allowed_tools.join(","), "Read,Grep,Bash");
        let plan = commands.iter().find(|c| c.name == "plan").unwrap();
        assert_eq!(plan.description, "Plan $1 with $2.");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn loads_enabled_plugin_commands_with_namespace() {
        let dir = temp("plugin");
        let plugin = dir.join(".portside/plugins/demo");
        fs::create_dir_all(plugin.join(".claude-plugin")).unwrap();
        fs::create_dir_all(plugin.join("commands/team")).unwrap();
        fs::write(
            plugin.join(".claude-plugin/plugin.json"),
            r#"{"name":"demo","version":"1.0","description":"Demo"}"#,
        )
        .unwrap();
        fs::write(
            plugin.join("commands/team/audit.md"),
            "---\ndescription: Plugin audit\nallowed-tools: Read\n---\nAudit $ARGUMENTS.",
        )
        .unwrap();
        fs::write(
            dir.join(".portside/plugins.json"),
            r#"{"enabled":["demo"]}"#,
        )
        .unwrap();
        let commands = load(&dir);
        let audit = commands.iter().find(|c| c.name == "demo/team/audit").unwrap();
        assert_eq!(audit.description, "Plugin audit");
        assert_eq!(audit.allowed_tools.join(","), "Read");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn expands_arguments_and_positions() {
        let dir = temp("expand");
        fs::create_dir_all(dir.join(".opencode/commands")).unwrap();
        fs::write(
            dir.join(".opencode/commands/review.md"),
            "---\ndescription: Review\n---\nReview $1. Focus on $2.",
        )
        .unwrap();
        let commands = load(&dir);
        let expanded = expand(&commands, "/review src/auth.ts \"error handling\"")
            .unwrap()
            .unwrap();
        assert_eq!(expanded.prompt, "Review src/auth.ts. Focus on error handling.");
        let expanded = expand(&commands, "/review src/auth.ts").unwrap().unwrap();
        assert_eq!(expanded.prompt, "Review src/auth.ts. Focus on .");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn appends_arguments_when_the_template_has_no_placeholders() {
        let dir = temp("append");
        fs::create_dir_all(dir.join(".opencode/commands")).unwrap();
        fs::write(
            dir.join(".opencode/commands/explain.md"),
            "Explain this code clearly.",
        )
        .unwrap();
        let commands = load(&dir);
        let expanded = expand(&commands, "/explain src/cache.ts")
            .unwrap()
            .unwrap();
        assert_eq!(
            expanded.prompt,
            "Explain this code clearly.\n\nsrc/cache.ts"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_shell_blocks() {
        let blocks = shell_blocks("Review:\n!`git diff --stat`\nThen:\n!`git diff`");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].2, "git diff --stat");
        assert_eq!(blocks[1].2, "git diff");
    }

    #[test]
    fn unknown_command_is_not_an_expansion() {
        let commands = vec![Command {
            name: "review".into(),
            description: "Review".into(),
            template: "Review $ARGUMENTS.".into(),
            ..Command::default()
        }];
        assert!(expand(&commands, "/missing x").unwrap().is_none());
        assert!(expand(&commands, "hello").unwrap().is_none());
    }
}
