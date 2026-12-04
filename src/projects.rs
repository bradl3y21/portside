//! Projects are folders. Each one owns its chats and its coding workspace.
//!
//! The registry is a small JSON file under `%LOCALAPPDATA%\llm-client`; chat
//! files live under `projects/<id>/chats`. The canonical path is hashed for a
//! stable id, so moving a project keeps its id only if the path is unchanged.

use std::collections::HashMap;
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
    /// The project a bare "New chat" starts in. Exactly one entry should have
    /// this set; the first-run bootstrap creates one if the list has none.
    #[serde(default)]
    pub default: bool,
    /// Pinned projects sort above ordinary recents, below the default.
    #[serde(default)]
    pub pinned: bool,
    /// Set on a Git worktree workspace: the project it was branched from.
    #[serde(default)]
    pub parent: String,
    /// The branch of a workspace worktree, e.g. `portside/landing-page`.
    #[serde(default)]
    pub branch: String,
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

fn path_key(path: &str) -> String {
    clean_display(path)
        .trim_end_matches(['\\', '/'])
        .replace('\\', "/")
        .to_lowercase()
}

fn sort(list: &mut [Project]) {
    list.sort_by(|a, b| {
        b.default
            .cmp(&a.default)
            .then_with(|| b.pinned.cmp(&a.pinned))
            .then_with(|| b.opened.cmp(&a.opened))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Collapse duplicate paths (legacy registries can contain the same folder under
/// two ids). The newest entry wins, but a default/pin flag is never lost.
fn dedupe(list: &mut Vec<Project>) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Project> = Vec::new();
    for project in list.drain(..) {
        if project.path.trim().is_empty() {
            continue;
        }
        let key = path_key(&project.path);
        if let Some(&index) = seen.get(&key) {
            let existing = &mut out[index];
            existing.default |= project.default;
            existing.pinned |= project.pinned;
            if existing.parent.is_empty() {
                existing.parent = project.parent;
            }
            if existing.branch.is_empty() {
                existing.branch = project.branch;
            }
            if project.opened > existing.opened {
                existing.opened = project.opened;
            }
            if existing.name.is_empty() {
                existing.name = project.name;
            }
        } else {
            seen.insert(key, out.len());
            out.push(project);
        }
    }
    *list = out;
}

fn under_root(path: &str, root: &str) -> bool {
    let path = path_key(path);
    let root = path_key(root);
    if root.is_empty() {
        return false;
    }
    path == root || path.starts_with(&format!("{root}/"))
}

/// Remove registry entries whose folder lives under one of the temp roots.
/// This only forgets the entry; the folder and its chats stay on disk.
fn forget_under(list: &mut Vec<Project>, roots: &[String]) -> bool {
    let before = list.len();
    list.retain(|project| !roots.iter().any(|root| under_root(&project.path, root)));
    before != list.len()
}

pub fn forget_ephemeral(list: &mut Vec<Project>) -> bool {
    let mut roots = Vec::new();
    for key in ["TEMP", "TMP"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                roots.push(value);
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(
            Path::new(&local)
                .join("Temp")
                .to_string_lossy()
                .to_string(),
        );
    }
    let changed = forget_under(list, &roots);
    if changed {
        let _ = save(list);
    }
    changed
}

pub fn load() -> Vec<Project> {
    let body = fs::read_to_string(registry()).unwrap_or_default();
    let body = body.trim_start_matches('\u{feff}');
    let mut list: Vec<Project> = serde_json::from_str(body).unwrap_or_default();
    dedupe(&mut list);
    sort(&mut list);
    list
}

pub fn save(list: &[Project]) -> Result<(), String> {
    let path = registry();
    let body = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

fn upsert(list: &mut Vec<Project>, raw: &str, make_default: bool) -> Result<Project, String> {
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
        default: make_default,
        pinned: false,
        parent: String::new(),
        branch: String::new(),
    };
    if make_default {
        for entry in list.iter_mut() {
            entry.default = false;
        }
    }
    dedupe(list);
    // The canonical path is the identity. A legacy entry can carry an id that
    // is not the path hash (the old hand-written the-return entry did), so
    // never decide by id alone or a duplicate is pushed and then merged away.
    let wanted = path_key(&project.path);
    if let Some(existing) = list
        .iter_mut()
        .find(|p| path_key(&p.path) == wanted)
    {
        existing.path = project.path.clone();
        existing.name = project.name.clone();
        existing.opened = project.opened;
        existing.default |= make_default;
    } else {
        list.push(project.clone());
    }
    sort(list);
    save(list)?;
    list.iter()
        .find(|p| path_key(&p.path) == wanted)
        .cloned()
        .ok_or_else(|| "project vanished after save".to_string())
}

/// Add a folder or refresh its name/time. The canonical path is the identity.
pub fn ensure(list: &mut Vec<Project>, raw: &str) -> Result<Project, String> {
    upsert(list, raw, false)
}

/// Register a Git worktree as a child project. The canonical path is still the
/// identity; the parent and branch are display / lifecycle metadata.
pub fn ensure_workspace(
    list: &mut Vec<Project>,
    raw: &str,
    parent: &str,
    branch: &str,
) -> Result<Project, String> {
    let project = upsert(list, raw, false)?;
    if let Some(existing) = list.iter_mut().find(|p| p.id == project.id) {
        existing.parent = parent.to_string();
        existing.branch = branch.to_string();
    }
    sort(list);
    save(list)?;
    find(list, &project.id)
        .cloned()
        .ok_or_else(|| "workspace vanished after save".to_string())
}

/// The app-owned default project. It is deliberately outside OpenCode's
/// working tree so the two tools do not mix their scratch files.
pub fn default_project_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    Path::new(&home).join("Documents").join("Portside")
}

/// Create `Documents\Portside` if needed and make it the default when the
/// registry has no default yet. An existing default is kept, and its folder is
/// recreated if it was deleted.
pub fn bootstrap_default(list: &mut Vec<Project>) -> Result<Project, String> {
    if let Some(project) = list.iter().find(|p| p.default).cloned() {
        let folder = PathBuf::from(&project.path);
        if !folder.is_dir() {
            fs::create_dir_all(&folder)
                .map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        // Persist any dedupe/normalization that load() performed.
        save(list)?;
        return Ok(project);
    }
    let folder = default_project_path();
    fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    upsert(list, &folder.to_string_lossy(), true)
}

pub fn find<'a>(list: &'a [Project], id: &str) -> Option<&'a Project> {
    list.iter().find(|p| p.id == id)
}

pub fn default_project(list: &[Project]) -> Option<&Project> {
    list.iter().find(|p| p.default)
}

fn set_default_mut(list: &mut Vec<Project>, id: &str) -> Result<Project, String> {
    let Some(index) = list.iter().position(|p| p.id == id) else {
        return Err("no such project".into());
    };
    for (i, project) in list.iter_mut().enumerate() {
        project.default = i == index;
    }
    sort(list);
    Ok(list
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| "project vanished".to_string())?)
}

pub fn set_default(list: &mut Vec<Project>, id: &str) -> Result<Project, String> {
    let project = set_default_mut(list, id)?;
    save(list)?;
    Ok(project)
}

fn toggle_pin_mut(list: &mut Vec<Project>, id: &str) -> Result<Project, String> {
    let project = list
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| "no such project".to_string())?;
    project.pinned = !project.pinned;
    let result = project.clone();
    sort(list);
    Ok(result)
}

pub fn toggle_pin(list: &mut Vec<Project>, id: &str) -> Result<Project, String> {
    let project = toggle_pin_mut(list, id)?;
    save(list)?;
    Ok(project)
}

fn remove_mut(list: &mut Vec<Project>, id: &str) -> Result<(), String> {
    let project = find(list, id).ok_or_else(|| "no such project".to_string())?;
    if project.default {
        return Err("the default project cannot be removed; set another default first".into());
    }
    list.retain(|p| p.id != id);
    sort(list);
    Ok(())
}

/// Forget a project entry. The folder and its chats are left untouched.
pub fn remove(list: &mut Vec<Project>, id: &str) -> Result<(), String> {
    remove_mut(list, id)?;
    save(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: &str, path: &str, opened: u64) -> Project {
        Project {
            id: id.into(),
            path: path.into(),
            name: path.rsplit(['\\', '/']).next().unwrap_or(path).into(),
            opened,
            default: false,
            pinned: false,
            parent: String::new(),
            branch: String::new(),
        }
    }

    #[test]
    fn duplicate_paths_collapse_and_keep_newest_and_default() {
        let mut list = vec![
            project("old", r"C:\work\app", 1),
            project("new", r"c:/work/app/", 5),
            project("other", r"C:\work\other", 2),
        ];
        list[0].default = true;
        dedupe(&mut list);
        assert_eq!(list.len(), 2);
        let app = list.iter().find(|p| p.id == "old").unwrap();
        assert_eq!(app.opened, 5);
        assert!(app.default);
    }

    #[test]
    fn temp_roots_are_forgotten_without_touching_normal_projects() {
        let mut list = vec![
            project("tmp", r"C:\Users\me\AppData\Local\Temp\opencode\test", 1),
            project("doc", r"C:\Users\me\Documents\Portside", 2),
        ];
        let roots = vec![r"C:\Users\me\AppData\Local\Temp".to_string()];
        assert!(forget_under(&mut list, &roots));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "doc");
    }

    #[test]
    fn only_one_project_is_default() {
        let mut list = vec![project("a", r"C:\a", 1), project("b", r"C:\b", 2)];
        let chosen = set_default_mut(&mut list, "b").unwrap();
        assert_eq!(chosen.id, "b");
        assert_eq!(list.iter().filter(|p| p.default).count(), 1);
        assert!(list[0].id == "b");
    }

    #[test]
    fn the_default_project_lives_under_documents_portside() {
        let path = default_project_path();
        assert_eq!(
            path.file_name().and_then(|x| x.to_str()),
            Some("Portside")
        );
        assert_eq!(
            path.parent().and_then(|x| x.file_name()).and_then(|x| x.to_str()),
            Some("Documents")
        );
    }

    #[test]
    fn the_default_project_cannot_be_removed() {
        let mut list = vec![project("default", r"C:\work\default", 1)];
        list[0].default = true;
        assert!(remove_mut(&mut list, "default").is_err());
        assert_eq!(list.len(), 1);
    }
}
