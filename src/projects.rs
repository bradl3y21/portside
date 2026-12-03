//! Projects are folders. Each one owns its chats and its coding workspace.
//!
//! The registry is a small JSON file under `%LOCALAPPDATA%\llm-client`; chat
//! files live under `projects/<id>/chats`. The canonical path is hashed for a
//! stable id, so moving a project keeps its id only if the path is unchanged.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    /// Display path (canonical, without the Windows `\\?\` prefix).
    pub path: String,
    pub name: String,
    pub opened: u64,
}

fn registry() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let dir = Path::new(&base).join("llm-client");
    let _ = fs::create_dir_all(&dir);
    dir.join("projects.json")
}

fn clean_display(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

pub fn load() -> Vec<Project> {
    let body = fs::read_to_string(registry()).unwrap_or_default();
    let body = body.trim_start_matches('\u{feff}');
    let mut list: Vec<Project> = serde_json::from_str(body).unwrap_or_default();
    list.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.name.cmp(&b.name)));
    list.dedup_by(|a, b| a.id == b.id);
    list
}

pub fn save(list: &[Project]) -> Result<(), String> {
    let path = registry();
    let body = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

/// Add a folder or refresh its name/time. The canonical path is the identity.
pub fn ensure(list: &mut Vec<Project>, raw: &str) -> Result<Project, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("empty project folder".into());
    }
    let canonical = fs::canonicalize(raw).map_err(|e| format!("{raw}: {e}"))?;
    if !canonical.is_dir() {
        return Err(format!("{} is not a folder", canonical.display()));
    }
    let key = canonical.to_string_lossy().to_string();
    let id = hex::encode(Sha256::digest(key.as_bytes()))[..16].to_string();
    let name = canonical
        .file_name()
        .map(|x| x.to_string_lossy().to_string())
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| clean_display(&key));
    let project = Project {
        id: id.clone(),
        path: clean_display(&key),
        name,
        opened: crate::store::now(),
    };
    if let Some(existing) = list.iter_mut().find(|p| p.id == id) {
        existing.path = project.path.clone();
        existing.name = project.name.clone();
        existing.opened = project.opened;
    } else {
        list.push(project.clone());
    }
    list.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.name.cmp(&b.name)));
    save(list)?;
    Ok(project)
}

pub fn find<'a>(list: &'a [Project], id: &str) -> Option<&'a Project> {
    list.iter().find(|p| p.id == id)
}


