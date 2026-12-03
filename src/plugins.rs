//! Local Portside/Claude plugins.
//!
//! A plugin is a directory with a `.claude-plugin/plugin.json` (or
//! `plugin.json`) manifest and optional `commands/`, `agents/`, `skills/` and
//! `hooks/` folders. Plugins are opt-in so a cloned repository cannot add
//! instructions, hooks or commands without consent. Enablement lives in
//! `<workspace>/.portside/plugins.json`.
//!
//! Discovery order is global then project, and a later plugin with the same id
//! replaces an earlier one. Component names are namespaced with the plugin id
//! so `/review` and a plugin's `review` command do not collide.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const MAX_PLUGINS: usize = 64;
const MAX_DESCRIPTION: usize = 320;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub path: String,
    pub enabled: bool,
    pub commands: usize,
    pub agents: usize,
    pub skills: usize,
    pub hooks: usize,
    #[serde(skip)]
    command_dir: Option<PathBuf>,
    #[serde(skip)]
    agent_dir: Option<PathBuf>,
    #[serde(skip)]
    skill_dir: Option<PathBuf>,
    #[serde(skip)]
    hook_file: Option<PathBuf>,
    #[serde(skip)]
    mcp_file: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Manifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    enabled: Vec<String>,
}

fn user_home() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())
        .map(PathBuf::from)
}

fn state_path(workspace: &Path) -> PathBuf {
    workspace.join(".portside").join("plugins.json")
}

fn load_state(workspace: &Path) -> State {
    let Ok(text) = fs::read_to_string(state_path(workspace)) else {
        return State::default();
    };
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default()
}

pub fn set_enabled(workspace: &Path, id: &str, enabled: bool) -> Result<(), String> {
    let mut state = load_state(workspace);
    state
        .enabled
        .retain(|item| !item.eq_ignore_ascii_case(id));
    if enabled {
        state.enabled.push(id.to_string());
    }
    state.enabled.sort();
    state.enabled.dedup();
    let path = state_path(workspace);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let body = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

fn sanitize_id(value: &str) -> String {
    let mut out = String::new();
    for ch in value.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn count_md(dir: &Path) -> usize {
    fn walk(dir: &Path, depth: usize, out: &mut usize) {
        if depth > 6 || *out >= 256 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, out);
            } else if path.extension().and_then(|x| x.to_str()) == Some("md") {
                *out += 1;
            }
        }
    }
    let mut count = 0;
    walk(dir, 0, &mut count);
    count
}

fn manifest(dir: &Path) -> Option<Manifest> {
    for path in [
        dir.join(".claude-plugin").join("plugin.json"),
        dir.join("plugin.json"),
    ] {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(value) = serde_json::from_str::<Manifest>(text.trim_start_matches('\u{feff}')) {
            return Some(value);
        }
    }
    None
}

fn component_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = dir.join(name);
    path.is_dir().then_some(path)
}

fn hook_file(dir: &Path) -> Option<PathBuf> {
    for path in [
        dir.join("hooks").join("hooks.json"),
        dir.join("hooks").join("hooks.jsonc"),
        dir.join("hooks.json"),
    ] {
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn mcp_file(dir: &Path) -> Option<PathBuf> {
    for path in [dir.join(".mcp.json"), dir.join("mcp.json")] {
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn load_plugin(dir: &Path, enabled: bool) -> Option<Plugin> {
    let manifest = manifest(dir)?;
    let name = if manifest.name.trim().is_empty() {
        dir.file_name()
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_else(|| "plugin".into())
    } else {
        manifest.name.trim().to_string()
    };
    let id = sanitize_id(&name);
    if id.is_empty() {
        return None;
    }
    let command_dir = component_dir(dir, "commands");
    let agent_dir = component_dir(dir, "agents");
    let skill_dir = component_dir(dir, "skills");
    let hook_file = hook_file(dir);
    let mcp_file = mcp_file(dir);
    Some(Plugin {
        id,
        name,
        version: manifest.version.trim().to_string(),
        description: if manifest.description.trim().is_empty() {
            "local plugin".into()
        } else {
            manifest.description.trim().chars().take(MAX_DESCRIPTION).collect()
        },
        path: dir.display().to_string(),
        enabled,
        commands: command_dir.as_deref().map(count_md).unwrap_or(0),
        agents: agent_dir.as_deref().map(count_md).unwrap_or(0),
        skills: skill_dir.as_deref().map(count_md).unwrap_or(0),
        hooks: usize::from(hook_file.is_some()),
        command_dir,
        agent_dir,
        skill_dir,
        hook_file,
        mcp_file,
    })
}

fn roots(workspace: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = user_home() {
        out.push(home.join(".claude").join("plugins"));
    }
    out.push(workspace.join(".claude").join("plugins"));
    out.push(workspace.join(".portside").join("plugins"));
    out
}

/// Load all plugins and their enablement state. A later source with the same id
/// replaces an earlier one.
pub fn load(workspace: &Path) -> Vec<Plugin> {
    let state = load_state(workspace);
    let mut by_id: BTreeMap<String, Plugin> = BTreeMap::new();

    // A plugin rooted at the workspace itself.
    if workspace.join(".claude-plugin").join("plugin.json").is_file() {
        if let Some(plugin) = load_plugin(
            workspace,
            state.enabled.iter().any(|id| id.eq_ignore_ascii_case("project")),
        ) {
            by_id.insert(plugin.id.clone(), plugin);
        }
    }

    for root in roots(workspace) {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        dirs.sort();
        for dir in dirs {
            if !dir.is_dir() || by_id.len() >= MAX_PLUGINS {
                continue;
            }
            let id = dir
                .file_name()
                .map(|x| sanitize_id(&x.to_string_lossy()))
                .unwrap_or_default();
            let enabled = state
                .enabled
                .iter()
                .any(|item| item.eq_ignore_ascii_case(&id));
            if let Some(plugin) = load_plugin(&dir, enabled) {
                by_id.insert(plugin.id.clone(), plugin);
            }
        }
    }
    by_id.into_values().collect()
}

pub fn enabled(workspace: &Path) -> Vec<Plugin> {
    load(workspace)
        .into_iter()
        .filter(|plugin| plugin.enabled)
        .collect()
}

pub fn find<'a>(plugins: &'a [Plugin], id: &str) -> Option<&'a Plugin> {
    plugins
        .iter()
        .find(|plugin| plugin.id == id)
        .or_else(|| plugins.iter().find(|plugin| plugin.id.eq_ignore_ascii_case(id)))
}

pub fn command_roots(workspace: &Path) -> Vec<(PathBuf, String)> {
    enabled(workspace)
        .into_iter()
        .filter_map(|plugin| plugin.command_dir.map(|dir| (dir, plugin.id)))
        .collect()
}

pub fn agent_roots(workspace: &Path) -> Vec<(PathBuf, String)> {
    enabled(workspace)
        .into_iter()
        .filter_map(|plugin| plugin.agent_dir.map(|dir| (dir, plugin.id)))
        .collect()
}

pub fn skill_dirs(workspace: &Path) -> Vec<PathBuf> {
    enabled(workspace)
        .into_iter()
        .filter_map(|plugin| plugin.skill_dir)
        .collect()
}

pub fn hook_files(workspace: &Path) -> Vec<PathBuf> {
    enabled(workspace)
        .into_iter()
        .filter_map(|plugin| plugin.hook_file)
        .collect()
}

pub fn mcp_files(workspace: &Path) -> Vec<PathBuf> {
    enabled(workspace)
        .into_iter()
        .filter_map(|plugin| plugin.mcp_file)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portside-plugins-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn plugin(root: &Path, name: &str) {
        let dir = root.join(".portside").join("plugins").join(name);
        fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
        fs::create_dir_all(dir.join("commands").join("team")).unwrap();
        fs::create_dir_all(dir.join("agents")).unwrap();
        fs::create_dir_all(dir.join("skills").join("review")).unwrap();
        fs::create_dir_all(dir.join("hooks")).unwrap();
        fs::write(
            dir.join(".claude-plugin/plugin.json"),
            format!(r#"{{"name":"{name}","version":"1.0","description":"test plugin"}}"#),
        )
        .unwrap();
        fs::write(dir.join("commands/team/audit.md"), "audit").unwrap();
        fs::write(dir.join("agents/reviewer.md"), "review").unwrap();
        fs::write(dir.join("skills/review/SKILL.md"), "skill").unwrap();
        fs::write(dir.join("hooks/hooks.json"), "{\"hooks\":{}}").unwrap();
        fs::write(dir.join(".mcp.json"), "{\"servers\":{}}").unwrap();
    }

    #[test]
    fn disabled_by_default_then_enabled() {
        let dir = temp("enable");
        plugin(&dir, "demo");
        let list = load(&dir);
        assert_eq!(list.len(), 1);
        assert!(!list[0].enabled);
        assert_eq!(list[0].commands, 1);
        assert_eq!(list[0].agents, 1);
        assert_eq!(list[0].skills, 1);
        assert_eq!(list[0].hooks, 1);
        assert!(command_roots(&dir).is_empty());
        set_enabled(&dir, "demo", true).unwrap();
        let list = load(&dir);
        assert!(list[0].enabled);
        let roots = command_roots(&dir);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].1, "demo");
        assert_eq!(mcp_files(&dir).len(), 1);
        set_enabled(&dir, "demo", false).unwrap();
        assert!(enabled(&dir).is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
