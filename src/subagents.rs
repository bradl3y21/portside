//! In-memory registry for background subagents.
//!
//! `task(background=true)` starts a child and returns immediately. The child
//! writes its report here when it finishes; the parent turn consumes finished
//! reports either through `task_wait` or at the start of its next round. The
//! registry is process-local on purpose: a restart must not pretend a child is
//! still running.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::chat::Msg;
use crate::store;

pub const RUNNING: &str = "running";
pub const DONE: &str = "done";
pub const FAILED: &str = "failed";
pub const CANCELLED: &str = "cancelled";
pub const INTERRUPTED: &str = "interrupted";

#[derive(Clone, Debug)]
pub struct Child {
    pub id: String,
    pub agent: String,
    pub description: String,
    pub prompt: String,
    pub project: String,
    pub chat: String,
    pub status: String,
    pub report: String,
    pub worktree: String,
    pub model: String,
    pub port: u16,
    pub started: u64,
    pub finished: u64,
    pub consumed: bool,
    pub background: bool,
    /// Live cumulative usage across the child's rounds.
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub rounds: u32,
    pub cancel: Arc<AtomicBool>,
}

/// Persisted metadata for one child, one file per id. The transcript is a
/// separate `.msgs.json` file so the live panel can poll metadata cheaply.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Record {
    pub id: String,
    pub agent: String,
    pub description: String,
    pub prompt: String,
    pub project: String,
    pub chat: String,
    pub status: String,
    pub report: String,
    pub worktree: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub port: u16,
    pub started: u64,
    pub finished: u64,
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub rounds: u32,
}


static CHILDREN: OnceLock<Mutex<HashMap<String, Child>>> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);

fn children() -> &'static Mutex<HashMap<String, Child>> {
    CHILDREN.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn new_id() -> String {
    format!(
        "sa-{}-{}",
        now_millis(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

/// Register a child without the background capacity check. Blocking `task`
/// children use this path; the worker pool already bounds them.
pub fn register_unchecked(child: Child) {
    children()
        .lock()
        .unwrap()
        .insert(child.id.clone(), child);
}

/// Register a running child if this chat is below `max`. The capacity check
/// and the insert happen under one lock, so two simultaneous spawns cannot
/// both take the last slot.
pub fn register(child: Child, max: usize) -> Result<(), String> {
    let mut map = children().lock().unwrap();
    let running = map
        .values()
        .filter(|c| {
            c.project == child.project
                && c.chat == child.chat
                && c.background
                && c.status == RUNNING
        })
        .count();
    let max = max.max(1);
    if running >= max {
        return Err(format!(
            "subagent limit reached: {running} background child(s) already running (limit {max})"
        ));
    }
    map.insert(child.id.clone(), child);
    Ok(())
}

fn session_dir(project: &str, chat: &str) -> PathBuf {
    store::dir(project).join("subagents").join(chat)
}

fn meta_path(project: &str, chat: &str, id: &str) -> PathBuf {
    session_dir(project, chat).join(format!("{id}.json"))
}

fn messages_path(project: &str, chat: &str, id: &str) -> PathBuf {
    session_dir(project, chat).join(format!("{id}.msgs.json"))
}

/// Write the current registry metadata for one child. The transcript is written
/// separately, so this stays cheap for the live panel.
pub fn save_meta(project: &str, chat: &str, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("invalid subagent id".into());
    }
    let Some(child) = get(project, chat, id) else {
        return Ok(());
    };
    let record = Record {
        id: child.id,
        agent: child.agent,
        description: child.description,
        prompt: child.prompt,
        project: child.project,
        chat: child.chat,
        status: child.status,
        report: child.report,
        worktree: child.worktree,
        model: child.model,
        port: child.port,
        started: child.started,
        finished: child.finished,
        prompt_tokens: child.prompt_tokens,
        completion_tokens: child.completion_tokens,
        rounds: child.rounds,
    };
    let dir = session_dir(project, chat);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let body = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    let path = meta_path(project, chat, id);
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn save_messages(
    project: &str,
    chat: &str,
    id: &str,
    messages: &[Msg],
) -> Result<(), String> {
    if !valid_id(id) {
        return Err("invalid subagent id".into());
    }
    let dir = session_dir(project, chat);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let body = serde_json::to_string(messages).map_err(|e| e.to_string())?;
    let path = messages_path(project, chat, id);
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load_record(project: &str, chat: &str, id: &str) -> Option<Record> {
    if !valid_id(id) {
        return None;
    }
    let body = fs::read_to_string(meta_path(project, chat, id)).ok()?;
    serde_json::from_str(&body).ok()
}

pub fn load_messages(project: &str, chat: &str, id: &str) -> Vec<Msg> {
    if !valid_id(id) {
        return Vec::new();
    }
    let Ok(body) = fs::read_to_string(messages_path(project, chat, id)) else {
        return Vec::new();
    };
    serde_json::from_str(&body).unwrap_or_default()
}

/// Metadata for every child in a chat, newest last. A record left `running`
/// by a previous process is reported as interrupted; the child cannot still be
/// alive after a restart.
pub fn list_records(project: &str, chat: &str) -> Vec<Record> {
    let dir = session_dir(project, chat);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !name.ends_with(".json") || name.ends_with(".msgs.json") {
            continue;
        }
        let Ok(body) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut record) = serde_json::from_str::<Record>(&body) else {
            continue;
        };
        if record.status == RUNNING {
            record.status = INTERRUPTED.into();
        }
        out.push(record);
    }
    out.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Add one round's usage to the live child. The parent's Agents panel polls
/// this registry, so it updates without a disk write per round.
pub fn add_usage(id: &str, prompt: u64, completion: u64, round: u32) {
    if let Some(child) = children().lock().unwrap().get_mut(id) {
        child.prompt_tokens = child.prompt_tokens.saturating_add(prompt);
        child.completion_tokens = child.completion_tokens.saturating_add(completion);
        child.rounds = round;
    }
}

pub fn clear_worktree(id: &str) {
    if let Some(child) = children().lock().unwrap().get_mut(id) {
        child.worktree.clear();
    }
}

pub fn set_record_worktree(project: &str, chat: &str, id: &str, worktree: &str) {
    if !valid_id(id) {
        return;
    }
    let path = meta_path(project, chat, id);
    let Ok(body) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(mut record) = serde_json::from_str::<Record>(&body) else {
        return;
    };
    record.worktree = worktree.to_string();
    if let Ok(body) = serde_json::to_string_pretty(&record) {
        let _ = fs::write(&path, body);
    }
}

pub fn finish(id: &str, report: String) {
    let mut map = children().lock().unwrap();
    let Some(child) = map.get_mut(id) else {
        return;
    };
    child.worktree = report
        .lines()
        .find_map(|line| line.trim().strip_prefix("worktree: "))
        .unwrap_or("")
        .to_string();
    child.status = if report.trim() == "subagent cancelled" {
        CANCELLED.into()
    } else if report.starts_with("subagent failed") {
        FAILED.into()
    } else {
        DONE.into()
    };
    child.report = report;
    child.finished = now();
}

pub fn get(project: &str, chat: &str, id: &str) -> Option<Child> {
    let map = children().lock().unwrap();
    map.get(id)
        .filter(|c| c.project == project && c.chat == chat)
        .cloned()
}

pub fn list(project: &str, chat: &str) -> Vec<Child> {
    let map = children().lock().unwrap();
    let mut out: Vec<Child> = map
        .values()
        .filter(|c| c.project == project && c.chat == chat)
        .cloned()
        .collect();
    out.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Take reports that finished since the last call. Marking them consumed here
/// prevents the next round from injecting the same report twice.
pub fn take_finished(project: &str, chat: &str) -> Vec<Child> {
    let mut map = children().lock().unwrap();
    let mut out: Vec<Child> = map
        .values()
        .filter(|c| {
            c.project == project
                && c.chat == chat
                && c.background
                && c.status != RUNNING
                && !c.consumed
        })
        .cloned()
        .collect();
    for child in &mut out {
        if let Some(stored) = map.get_mut(&child.id) {
            stored.consumed = true;
        }
    }
    out.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Block until a child finishes or the timeout expires. Returning an empty
/// vector means "nothing finished in time", not "no such task".
pub fn wait(project: &str, chat: &str, id: Option<&str>, timeout: Duration) -> Vec<Child> {
    let timeout = timeout.clamp(Duration::from_secs(1), Duration::from_secs(600));
    let deadline = Instant::now() + timeout;
    loop {
        let mut map = children().lock().unwrap();
        let matching: Vec<&Child> = map
            .values()
            .filter(|c| c.project == project && c.chat == chat && c.background)
            .filter(|c| id.map(|want| c.id == want).unwrap_or(true))
            .collect();
        if matching.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<Child> = matching
            .iter()
            .filter(|c| c.status != RUNNING)
            .map(|c| (*c).clone())
            .collect();
        if !out.is_empty() {
            for child in &out {
                if let Some(stored) = map.get_mut(&child.id) {
                    stored.consumed = true;
                }
            }
            drop(map);
            out.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.id.cmp(&b.id)));
            return out;
        }
        drop(map);
        if Instant::now() >= deadline {
            return Vec::new();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn consume(id: &str) {
    if let Some(child) = children().lock().unwrap().get_mut(id) {
        child.consumed = true;
    }
}

pub fn cancel(id: &str) -> bool {
    let mut map = children().lock().unwrap();
    let Some(child) = map.get_mut(id) else {
        return false;
    };
    child.cancel.store(true, Ordering::Relaxed);
    if child.status == RUNNING {
        child.status = CANCELLED.into();
        child.report = "subagent cancelled".into();
        child.finished = now();
        child.consumed = true;
    }
    true
}

pub fn cancel_session(project: &str, chat: &str) -> usize {
    let mut map = children().lock().unwrap();
    let mut count = 0;
    for child in map
        .values_mut()
        .filter(|c| c.project == project && c.chat == chat && c.status == RUNNING)
    {
        child.cancel.store(true, Ordering::Relaxed);
        child.status = CANCELLED.into();
        child.report = "subagent cancelled".into();
        child.finished = now();
        child.consumed = true;
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn child(id: &str, project: &str, chat: &str) -> Child {
        Child {
            id: id.into(),
            agent: "explore".into(),
            description: "probe".into(),
            prompt: "probe".into(),
            project: project.into(),
            chat: chat.into(),
            status: RUNNING.into(),
            report: String::new(),
            worktree: String::new(),
            model: "test".into(),
            port: 0,
            started: now(),
            finished: 0,
            prompt_tokens: 0,
            completion_tokens: 0,
            rounds: 0,
            consumed: false,
            background: true,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn usage_accumulates_on_the_live_child() {
        let p = format!("p-{}", new_id());
        let c = format!("c-{}", new_id());
        let id = new_id();
        register_unchecked(child(&id, &p, &c));
        add_usage(&id, 120, 30, 1);
        add_usage(&id, 200, 40, 2);
        let live = get(&p, &c, &id).unwrap();
        assert_eq!(live.prompt_tokens, 320);
        assert_eq!(live.completion_tokens, 70);
        assert_eq!(live.rounds, 2);
        finish(&id, "done".into());
        let _ = std::fs::remove_dir_all(store::dir(&p));
    }

    #[test]
    fn finished_reports_are_taken_once() {
        let p = format!("p-{}", new_id());
        let c = format!("c-{}", new_id());
        let id = new_id();
        register(child(&id, &p, &c), 4).unwrap();
        finish(&id, "SUBAGENT REPORT: found it".into());
        let taken = take_finished(&p, &c);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].status, DONE);
        assert!(taken[0].report.contains("found it"));
        assert!(take_finished(&p, &c).is_empty());
    }

    #[test]
    fn capacity_is_per_chat() {
        let p = format!("p-{}", new_id());
        let c = format!("c-{}", new_id());
        register(child(&new_id(), &p, &c), 1).unwrap();
        assert!(register(child(&new_id(), &p, &c), 1).is_err());
        let other = format!("c-{}", new_id());
        assert!(register(child(&new_id(), &p, &other), 1).is_ok());
    }

    #[test]
    fn cancel_sets_the_flag_and_status() {
        let p = format!("p-{}", new_id());
        let c = format!("c-{}", new_id());
        let id = new_id();
        let item = child(&id, &p, &c);
        let flag = item.cancel.clone();
        register(item, 4).unwrap();
        assert!(cancel(&id));
        assert!(flag.load(Ordering::Relaxed));
        let item = get(&p, &c, &id).unwrap();
        assert_eq!(item.status, CANCELLED);
    }

    #[test]
    fn wait_returns_a_completed_child() {
        let p = format!("p-{}", new_id());
        let c = format!("c-{}", new_id());
        let id = new_id();
        register(child(&id, &p, &c), 4).unwrap();
        let report = id.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            finish(&report, "done".into());
        });
        let out = wait(&p, &c, Some(&id), Duration::from_secs(2));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, DONE);
    }

    #[test]
    fn transcript_ids_cannot_escape_the_session_folder() {
        assert!(valid_id("sa-123-0"));
        assert!(!valid_id("../secret"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id(""));
        assert!(load_record("p", "c", "../x").is_none());
        assert!(load_messages("p", "c", "../x").is_empty());
    }

    #[test]
    fn records_round_trip_and_stale_running_is_interrupted() {        let p = format!("p-{}", new_id());
        let c = format!("c-{}", new_id());
        let id = new_id();
        register(child(&id, &p, &c), 4).unwrap();
        save_meta(&p, &c, &id).unwrap();
        save_messages(
            &p,
            &c,
            &id,
            &[Msg::user("hello"), Msg::assistant("world")],
        )
        .unwrap();
        let msgs = load_messages(&p, &c, &id);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].content, "world");
        let listed = list_records(&p, &c);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].status, INTERRUPTED);
        finish(&id, "final".into());
        save_meta(&p, &c, &id).unwrap();
        let listed = list_records(&p, &c);
        assert_eq!(listed[0].status, DONE);
        assert_eq!(listed[0].report, "final");
        let _ = fs::remove_dir_all(session_dir(&p, &c));
    }
}
