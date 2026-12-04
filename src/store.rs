//! Chat sessions on disk: one JSON file per conversation.
//!
//! Images live inline as base64 so a saved transcript is self-contained; the
//! GUI writes them to a temp file when it needs a thumbnail after a reload.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::chat::{Msg, TodoItem};

#[derive(Serialize, Deserialize, Clone)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub updated: u64,
    pub msgs: Vec<Msg>,
    /// Empty means a legacy flat chat, shown only during migration.
    #[serde(default)]
    pub project: String,
    /// A chat created by `/team`, shown with a live team board.
    #[serde(default)]
    pub team: bool,
}

pub fn dir(project: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("chats")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("chats")
    };
    let _ = fs::create_dir_all(&d);
    d
}

use std::path::Path;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A process-unique chat id. The old second-resolution `chat-<seconds>` could
/// hand the same id to two chats (or two tests) created in one second, and a
/// restart could collide with the previous process' last id.
pub fn new_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("chat-{}-{}-{}", now(), std::process::id(), seq)
}

/// A deterministic, no-LLM checkpoint for one chat. It lives beside the chat
/// data, not in the workspace, so writing it never needs approval.
pub fn checkpoint_path(project: &str, chat_id: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("checkpoints")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("checkpoints")
    };
    let _ = fs::create_dir_all(&d);
    d.join(format!("{chat_id}.md"))
}

/// The model-maintained task list for one chat. It lives beside the chats so a
/// restart does not lose the plan.
pub fn todos_path(project: &str, chat_id: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("todos")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("todos")
    };
    let _ = fs::create_dir_all(&d);
    d.join(format!("{chat_id}.json"))
}

pub fn load_todos(project: &str, chat_id: &str) -> Vec<TodoItem> {
    if chat_id.trim().is_empty() {
        return Vec::new();
    }
    let Ok(raw) = fs::read_to_string(todos_path(project, chat_id)) else {
        return Vec::new();
    };
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default()
}

pub fn save_todos(project: &str, chat_id: &str, todos: &[TodoItem]) -> Result<(), String> {
    if chat_id.trim().is_empty() {
        return Ok(());
    }
    let raw = serde_json::to_string_pretty(todos).map_err(|e| e.to_string())?;
    fs::write(todos_path(project, chat_id), raw).map_err(|e| e.to_string())
}

/// The durable mission for one chat: the goal, plan, acceptance criteria and
/// evidence that must survive compaction and restarts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Feature {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub passes: bool,
    #[serde(default)]
    pub evidence: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mission {
    pub goal: String,
    pub steps: Vec<TodoItem>,
    pub acceptance: Vec<String>,
    pub evidence: Vec<String>,
    #[serde(default)]
    pub features: Vec<Feature>,
    #[serde(default)]
    pub progress: String,
    #[serde(default)]
    pub baseline: String,
    #[serde(default)]
    pub updated: u64,
}

pub fn missions_dir(project: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("missions")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("missions")
    };
    let _ = fs::create_dir_all(&d);
    d
}

pub fn mission_path(project: &str, chat_id: &str) -> PathBuf {
    missions_dir(project).join(format!("{chat_id}.json"))
}

/// Every persisted mission for a project, newest first, skipping malformed
/// files. The caller decides which missions are unfinished.
pub fn list_missions(project: &str) -> Vec<(String, Mission)> {
    let dir = missions_dir(project);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Some(chat) = path
            .file_stem()
            .and_then(|x| x.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mission) = serde_json::from_str::<Mission>(raw.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        out.push((chat, mission));
    }
    out.sort_by(|a, b| b.1.updated.cmp(&a.1.updated).then_with(|| a.0.cmp(&b.0)));
    out
}

pub fn load_mission(project: &str, chat_id: &str) -> Mission {
    if chat_id.trim().is_empty() {
        return Mission::default();
    }
    let Ok(raw) = fs::read_to_string(mission_path(project, chat_id)) else {
        return Mission::default();
    };
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default()
}

pub fn save_mission(project: &str, chat_id: &str, mission: &Mission) -> Result<(), String> {
    if chat_id.trim().is_empty() {
        return Ok(());
    }
    let raw = serde_json::to_string_pretty(mission).map_err(|e| e.to_string())?;
    fs::write(mission_path(project, chat_id), raw).map_err(|e| e.to_string())
}

/// One retained REA evidence record. The full payload stays in the tool card;
/// this is the compact index the Settings panel shows.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReaEvidence {
    pub id: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub summary: String,
}

fn rea_evidence_path(project: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let dir = if project.trim().is_empty() {
        Path::new(&base).join("llm-client")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
    };
    let _ = fs::create_dir_all(&dir);
    dir.join("rea-evidence.json")
}

pub fn load_rea_evidence(project: &str) -> Vec<ReaEvidence> {
    let Ok(raw) = fs::read_to_string(rea_evidence_path(project)) else {
        return Vec::new();
    };
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default()
}

pub fn append_rea_evidence(project: &str, entry: ReaEvidence) -> Result<(), String> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let _guard = LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap();
    if entry.id.trim().is_empty() {
        return Ok(());
    }
    let mut list = load_rea_evidence(project);
    list.retain(|old| old.id != entry.id);
    list.insert(0, entry);
    list.truncate(50);
    let raw = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    fs::write(rea_evidence_path(project), raw).map_err(|e| e.to_string())
}

/// The last compaction result for one chat, kept beside the chat so a failure
/// is still visible after a reload. It is an audit record, not history.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CompactionRecord {
    pub status: String,
    pub before: usize,
    pub after: usize,
    pub duration_ms: u64,
    pub detail: String,
    pub summary: String,
    pub written: u64,
}

pub fn compaction_path(project: &str, chat_id: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("compaction")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("compaction")
    };
    let _ = fs::create_dir_all(&d);
    d.join(format!("{chat_id}.json"))
}

pub fn load_compaction(project: &str, chat_id: &str) -> Option<CompactionRecord> {
    if chat_id.trim().is_empty() {
        return None;
    }
    let body = fs::read_to_string(compaction_path(project, chat_id)).ok()?;
    serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()
}

pub fn save_compaction(
    project: &str,
    chat_id: &str,
    record: &CompactionRecord,
) -> Result<(), String> {
    if chat_id.trim().is_empty() {
        return Err("no chat id".into());
    }
    let path = compaction_path(project, chat_id);
    let body = serde_json::to_string(record).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UndoEdit {
    /// Stable id so a turn revert can remove the matching entry from the
    /// session undo list.
    #[serde(default)]
    pub id: String,
    pub path: String,
    pub old: String,
    pub applied_hash: String,
    #[serde(default)]
    pub created: bool,
    #[serde(default)]
    pub snapshot: Option<PathBuf>,
}

/// One user turn. The history position is captured before the user message is
/// appended; the applied edits are appended as the turn writes files. The edits
/// are self-contained so a revert does not depend on the 20-entry session undo
/// list surviving a restart.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TurnRecord {
    pub turn: usize,
    pub user: String,
    pub history_before: usize,
    #[serde(default)]
    pub undo_before: usize,
    pub created: u64,
    #[serde(default)]
    pub edits: Vec<UndoEdit>,
    #[serde(default)]
    pub used_memories: Vec<String>,
}

pub fn turns_path(project: &str, chat_id: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("turns")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("turns")
    };
    let _ = fs::create_dir_all(&d);
    d.join(format!("{chat_id}.json"))
}

pub fn load_turns(project: &str, chat_id: &str) -> Vec<TurnRecord> {
    if chat_id.trim().is_empty() {
        return Vec::new();
    }
    fs::read_to_string(turns_path(project, chat_id))
        .ok()
        .and_then(|body| serde_json::from_str(body.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

pub fn save_turns(project: &str, chat_id: &str, turns: &[TurnRecord]) -> Result<(), String> {
    if chat_id.trim().is_empty() {
        return Err("no chat id".into());
    }
    let path = turns_path(project, chat_id);
    let body = serde_json::to_string(turns).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

/// One file restored by a turn revert. `content` is the post-turn state to
/// redo; `post_hash` is the file hash after the revert (empty when the turn
/// created the file and it is now absent).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RedoFile {
    pub path: String,
    pub content: String,
    #[serde(default)]
    pub created: bool,
    #[serde(default)]
    pub post_hash: String,
}

/// The single redo slot for a chat. It captures the history suffix, the turn
/// records, the touched files and the memory digests a revert removed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RedoRecord {
    pub chat_id: String,
    pub history_before: usize,
    #[serde(default)]
    pub history: Vec<Msg>,
    #[serde(default)]
    pub turns: Vec<TurnRecord>,
    #[serde(default)]
    pub files: Vec<RedoFile>,
    #[serde(default)]
    pub memories: Vec<serde_json::Value>,
    pub created: u64,
}

pub fn redo_path(project: &str, chat_id: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = if project.trim().is_empty() {
        Path::new(&base).join("llm-client").join("redo")
    } else {
        Path::new(&base)
            .join("llm-client")
            .join("projects")
            .join(project)
            .join("redo")
    };
    let _ = fs::create_dir_all(&d);
    d.join(format!("{chat_id}.json"))
}

pub fn load_redo(project: &str, chat_id: &str) -> Option<RedoRecord> {
    if chat_id.trim().is_empty() {
        return None;
    }
    fs::read_to_string(redo_path(project, chat_id))
        .ok()
        .and_then(|body| serde_json::from_str(body.trim_start_matches('\u{feff}')).ok())
}

pub fn save_redo(project: &str, record: &RedoRecord) -> Result<(), String> {
    if record.chat_id.trim().is_empty() {
        return Err("no chat id".into());
    }
    let path = redo_path(project, &record.chat_id);
    let body = serde_json::to_string(record).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn remove_redo(project: &str, chat_id: &str) {
    if !chat_id.trim().is_empty() {
        let _ = fs::remove_file(redo_path(project, chat_id));
    }
}

fn copy_file_if_exists(src: &Path, dst: &Path) -> Result<bool, String> {
    if !src.is_file() {
        return Ok(false);
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::copy(src, dst).map_err(|e| format!("{} -> {}: {e}", src.display(), dst.display()))?;
    Ok(true)
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("{} -> {}: {e}", entry.path().display(), target.display()))?;
        }
    }
    Ok(())
}

fn remove_path(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Move a normal chat and every sidecar to another project. Team chats are
/// deliberately rejected: their run state and worktrees are project-bound.
pub fn move_chat(
    from_project: &str,
    to_project: &str,
    chat_id: &str,
    allow_team: bool,
) -> Result<(), String> {
    if from_project.trim() == to_project.trim() {
        return Err("the chat is already in that project".into());
    }
    if chat_id.trim().is_empty()
        || chat_id.contains(['/', '\\'])
        || chat_id.contains("..")
    {
        return Err("invalid chat id".into());
    }
    let session = load(from_project, chat_id)?;
    if session.team && !allow_team {
        return Err("team chats need the team-run move path".into());
    }
    let source_chat = dir(from_project).join(format!("{chat_id}.json"));
    let target_chat = dir(to_project).join(format!("{chat_id}.json"));
    if target_chat.exists() {
        return Err("that project already has a chat with this id".into());
    }

    let pairs = [
        (
            checkpoint_path(from_project, chat_id),
            checkpoint_path(to_project, chat_id),
        ),
        (
            todos_path(from_project, chat_id),
            todos_path(to_project, chat_id),
        ),
        (
            mission_path(from_project, chat_id),
            mission_path(to_project, chat_id),
        ),
        (
            compaction_path(from_project, chat_id),
            compaction_path(to_project, chat_id),
        ),
        (
            turns_path(from_project, chat_id),
            turns_path(to_project, chat_id),
        ),
        (
            redo_path(from_project, chat_id),
            redo_path(to_project, chat_id),
        ),
    ];
    let source_subagents = dir(from_project).join("subagents").join(chat_id);
    let target_subagents = dir(to_project).join("subagents").join(chat_id);

    let mut copied: Vec<PathBuf> = Vec::new();
    let fail = |error: String, copied: &[PathBuf]| {
        for path in copied {
            remove_path(path);
        }
        Err(error)
    };
    for (source, target) in &pairs {
        match copy_file_if_exists(source, target) {
            Ok(true) => copied.push(target.clone()),
            Ok(false) => {}
            Err(e) => return fail(e, &copied),
        }
    }
    if source_subagents.is_dir() {
        if let Err(e) = copy_dir_all(&source_subagents, &target_subagents) {
            return fail(e, &copied);
        }
        copied.push(target_subagents.clone());
    }

    let mut moved = session;
    moved.project = to_project.to_string();
    if let Err(e) = save(&moved) {
        return fail(e, &copied);
    }

    // The destination is complete. Source cleanup should not fail the move;
    // anything left behind is visible but the chat already exists in its new
    // project.
    for (source, _) in &pairs {
        let _ = fs::remove_file(source);
    }
    remove_path(&source_subagents);
    let _ = fs::remove_file(&source_chat);
    Ok(())
}

pub fn save(s: &Session) -> Result<(), String> {
    let path = dir(&s.project).join(format!("{}.json", s.id));
    let body = serde_json::to_string(s).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load(project: &str, id: &str) -> Result<Session, String> {
    let path = dir(project).join(format!("{id}.json"));
    let body = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&body).map_err(|e| format!("{}: {e}", path.display()))
}

/// Newest first.
pub fn list(project: &str) -> Vec<Session> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir(project)) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if let Ok(body) = fs::read_to_string(&p) {
            if let Ok(s) = serde_json::from_str::<Session>(&body) {
                out.push(s);
            }
        }
    }
    out.sort_by(|a, b| b.updated.cmp(&a.updated));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_moves_with_all_sidecars() {
        let from = format!("move-from-{}-{}", std::process::id(), now());
        let to = format!("move-to-{}-{}", std::process::id(), now());
        let chat = "chat-move";
        let session = Session {
            id: chat.into(),
            title: "move me".into(),
            updated: now(),
            msgs: vec![Msg::user("hello")],
            project: from.clone(),
            team: false,
        };
        save(&session).unwrap();
        fs::write(checkpoint_path(&from, chat), "checkpoint").unwrap();
        fs::write(todos_path(&from, chat), "todos").unwrap();
        fs::write(mission_path(&from, chat), "mission").unwrap();
        fs::write(compaction_path(&from, chat), "compaction").unwrap();
        fs::write(turns_path(&from, chat), "turns").unwrap();
        fs::write(redo_path(&from, chat), "redo").unwrap();
        let subagents = dir(&from).join("subagents").join(chat);
        fs::create_dir_all(&subagents).unwrap();
        fs::write(subagents.join("child.json"), "child").unwrap();

        move_chat(&from, &to, chat, false).unwrap();

        let loaded = load(&to, chat).unwrap();
        assert_eq!(loaded.project, to);
        assert_eq!(loaded.title, "move me");
        assert!(load(&from, chat).is_err());
        assert_eq!(
            fs::read_to_string(checkpoint_path(&to, chat)).unwrap(),
            "checkpoint"
        );
        assert_eq!(fs::read_to_string(todos_path(&to, chat)).unwrap(), "todos");
        assert_eq!(
            fs::read_to_string(mission_path(&to, chat)).unwrap(),
            "mission"
        );
        assert_eq!(
            fs::read_to_string(compaction_path(&to, chat)).unwrap(),
            "compaction"
        );
        assert_eq!(fs::read_to_string(turns_path(&to, chat)).unwrap(), "turns");
        assert_eq!(fs::read_to_string(redo_path(&to, chat)).unwrap(), "redo");
        assert_eq!(
            fs::read_to_string(
                dir(&to)
                    .join("subagents")
                    .join(chat)
                    .join("child.json")
            )
            .unwrap(),
            "child"
        );
        assert!(!dir(&from).join(format!("{chat}.json")).exists());

        let _ = fs::remove_dir_all(dir(&from).parent().unwrap());
        let _ = fs::remove_dir_all(dir(&to).parent().unwrap());
    }

    #[test]
    fn a_team_chat_cannot_be_moved() {
        let from = format!("move-team-from-{}-{}", std::process::id(), now());
        let to = format!("move-team-to-{}-{}", std::process::id(), now());
        let chat = "chat-team";
        let session = Session {
            id: chat.into(),
            title: "team".into(),
            updated: now(),
            msgs: Vec::new(),
            project: from.clone(),
            team: true,
        };
        save(&session).unwrap();
        assert!(move_chat(&from, &to, chat, false).is_err());
        assert!(load(&from, chat).is_ok());
        let _ = fs::remove_dir_all(dir(&from).parent().unwrap());
        let _ = fs::remove_dir_all(dir(&to).parent().unwrap());
    }

    #[test]
    fn redo_record_round_trips() {
        let project = format!("redo-test-{}", std::process::id());
        let record = RedoRecord {
            chat_id: "chat-1".into(),
            history_before: 1,
            history: vec![Msg::user("task")],
            turns: vec![TurnRecord {
                turn: 0,
                user: "task".into(),
                history_before: 1,
                undo_before: 0,
                created: 1,
                edits: Vec::new(),
                used_memories: Vec::new(),
            }],
            files: vec![RedoFile {
                path: "a.py".into(),
                content: "new".into(),
                created: false,
                post_hash: "h".into(),
            }],
            memories: vec![serde_json::json!({"id": "mem-1"})],
            created: 1,
        };
        save_redo(&project, &record).unwrap();
        let loaded = load_redo(&project, "chat-1").unwrap();
        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.turns.len(), 1);
        assert_eq!(loaded.files[0].path, "a.py");
        assert_eq!(loaded.memories[0]["id"], "mem-1");
        remove_redo(&project, "chat-1");
        assert!(load_redo(&project, "chat-1").is_none());
    }

    #[test]
    fn turn_records_round_trip() {
        let project = format!("turn-test-{}", std::process::id());
        let turns = vec![TurnRecord {
            turn: 0,
            user: "make an addon".into(),
            history_before: 1,
            undo_before: 0,
            created: 1,
            edits: Vec::new(),
            used_memories: Vec::new(),
        }];
        save_turns(&project, "chat-1", &turns).unwrap();
        let loaded = load_turns(&project, "chat-1");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].user, "make an addon");
        assert_eq!(loaded[0].history_before, 1);
        let _ = fs::remove_file(turns_path(&project, "chat-1"));
    }

    #[test]
    fn compaction_record_round_trips() {
        let project = format!("compaction-test-{}", std::process::id());
        let record = CompactionRecord {
            status: "failed".into(),
            before: 152,
            after: 152,
            duration_ms: 4200,
            detail: "model returned no usable summary".into(),
            summary: String::new(),
            written: 1,
        };
        save_compaction(&project, "chat-1", &record).unwrap();
        let loaded = load_compaction(&project, "chat-1").unwrap();
        assert_eq!(loaded.status, "failed");
        assert_eq!(loaded.before, 152);
        assert_eq!(loaded.duration_ms, 4200);
        assert!(loaded.detail.contains("no usable summary"));
        let _ = fs::remove_file(compaction_path(&project, "chat-1"));
    }

    #[test]
    fn mission_round_trips() {
        let project = format!("mission-test-{}", std::process::id());
        let mission = Mission {
            goal: "ship the gate".into(),
            steps: vec![TodoItem {
                text: "run the test".into(),
                status: "in_progress".into(),
            }],
            acceptance: vec!["cargo test".into()],
            evidence: vec!["GATE PASS".into()],
            features: vec![Feature {
                id: "F1".into(),
                text: "gate passes".into(),
                passes: true,
                evidence: "GATE PASS".into(),
            }],
            progress: "gate green".into(),
            baseline: "abc123".into(),
            updated: now(),
        };
        save_mission(&project, "chat-1", &mission).unwrap();
        let loaded = load_mission(&project, "chat-1");
        assert_eq!(loaded.goal, "ship the gate");
        assert_eq!(loaded.evidence, ["GATE PASS"]);
        let _ = fs::remove_file(mission_path(&project, "chat-1"));
    }

    #[test]
    fn rea_evidence_is_deduped_and_newest_first() {
        let project = format!("rea-evidence-{}", std::process::id());
        append_rea_evidence(
            &project,
            ReaEvidence {
                id: "ev1".into(),
                tool: "inspect_pe_imports".into(),
                bytes: 10,
                created: 1,
                ..ReaEvidence::default()
            },
        )
        .unwrap();
        append_rea_evidence(
            &project,
            ReaEvidence {
                id: "ev2".into(),
                tool: "trace_feature".into(),
                bytes: 20,
                created: 2,
                ..ReaEvidence::default()
            },
        )
        .unwrap();
        append_rea_evidence(
            &project,
            ReaEvidence {
                id: "ev1".into(),
                tool: "inspect_pe_imports".into(),
                bytes: 30,
                created: 3,
                ..ReaEvidence::default()
            },
        )
        .unwrap();
        let list = load_rea_evidence(&project);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "ev1");
        assert_eq!(list[0].bytes, 30);
        assert_eq!(list[1].id, "ev2");
        let _ = fs::remove_file(rea_evidence_path(&project));
    }

    #[test]
    fn lists_missions_newest_first() {
        let project = format!("mission-list-{}", std::process::id());
        let older = Mission {
            goal: "older".into(),
            updated: 1,
            ..Mission::default()
        };
        let newer = Mission {
            goal: "newer".into(),
            updated: 2,
            ..Mission::default()
        };
        save_mission(&project, "chat-a", &older).unwrap();
        save_mission(&project, "chat-b", &newer).unwrap();
        let listed = list_missions(&project);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].0, "chat-b");
        assert_eq!(listed[0].1.goal, "newer");
        assert_eq!(listed[1].0, "chat-a");
        let _ = fs::remove_dir_all(missions_dir(&project));
    }

    #[test]
    fn todo_list_round_trips() {
        let project = format!("todo-test-{}", std::process::id());
        let todos = vec![
            TodoItem {
                text: "inspect the failure".into(),
                status: "in_progress".into(),
            },
            TodoItem {
                text: "edit the test".into(),
                status: "pending".into(),
            },
        ];
        save_todos(&project, "chat-1", &todos).unwrap();
        let loaded = load_todos(&project, "chat-1");
        assert_eq!(loaded, todos);
        let _ = fs::remove_file(todos_path(&project, "chat-1"));
    }
}

/// First user line, trimmed to something that fits the sidebar.
pub fn title_of(msgs: &[Msg]) -> String {
    let first = msgs
        .iter()
        .find(|m| m.role == "user" && !m.context)
        .map(|m| m.content.trim().to_string())
        .unwrap_or_default();
    let first = first
        .strip_prefix("/search ")
        .map(|s| format!("search: {s}"))
        .unwrap_or(first);
    let line = first.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        "new chat".to_string()
    } else if line.chars().count() > 48 {
        format!("{}...", line.chars().take(45).collect::<String>())
    } else {
        line.to_string()
    }
}
