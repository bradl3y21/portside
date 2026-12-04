//! Dependency-free context storage and selection, ported from
//! `tools/context_engine/context_engine.py`.
//!
//! The Python module is the reference and test fixture. This port keeps the
//! same rules: hash-addressed blobs, budgeted selection, compact board
//! rendering, JSONL storage with dedupe/GC, and deterministic summaries.
//!
//! The full Python API is ported even where the app only uses part of it; the
//! storage and GC accessors are exercised by the module tests and kept for
//! later chat/team evidence use.
#![allow(dead_code)]

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Cheap deterministic estimate: at least 1, roughly `ceil(chars / 4)`.
pub fn token_estimate(text: &str) -> usize {
    ((text.chars().count() + 3) / 4).max(1)
}

fn take_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Store arbitrary bytes keyed by their lowercase hex SHA-256 digest.
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, String> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        Ok(Self { root })
    }

    fn path(&self, digest: &str) -> Result<PathBuf, String> {
        if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("invalid sha256 digest".into());
        }
        if digest.chars().any(|c| c.is_ascii_uppercase()) {
            return Err("invalid sha256 digest".into());
        }
        Ok(self.root.join(digest))
    }

    pub fn put(&self, data: &[u8]) -> Result<String, String> {
        let digest = hex::encode(Sha256::digest(data));
        let path = self.path(&digest)?;
        if !path.exists() {
            let tmp = self.root.join(format!(".{digest}.tmp"));
            fs::write(&tmp, data).map_err(|e| format!("{}: {e}", tmp.display()))?;
            if let Err(error) = fs::rename(&tmp, &path) {
                let _ = fs::remove_file(&tmp);
                if !path.exists() {
                    return Err(format!("{}: {error}", path.display()));
                }
            }
        }
        Ok(digest)
    }

    pub fn get(&self, digest: &str) -> Result<Vec<u8>, String> {
        let path = self.path(digest)?;
        if !path.exists() {
            return Err(format!("missing blob {digest}"));
        }
        fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn has(&self, digest: &str) -> bool {
        self.path(digest).map(|path| path.exists()).unwrap_or(false)
    }

    pub fn size(&self, digest: &str) -> Result<u64, String> {
        let path = self.path(digest)?;
        if !path.exists() {
            return Err(format!("missing blob {digest}"));
        }
        fs::metadata(&path)
            .map(|meta| meta.len())
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContextItem {
    pub id: String,
    pub role: String,
    pub text: String,
    pub importance: i64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub tokens: usize,
}

impl ContextItem {
    pub fn new(
        id: impl Into<String>,
        role: impl Into<String>,
        text: impl Into<String>,
        importance: i64,
        tags: Vec<String>,
        created: u64,
    ) -> Self {
        let text = text.into();
        let tokens = token_estimate(&text);
        Self {
            id: id.into(),
            role: role.into(),
            text,
            importance,
            tags,
            created,
            tokens,
        }
    }

    fn ensure_tokens(&mut self) {
        if self.tokens == 0 {
            self.tokens = token_estimate(&self.text);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TeamBoardEntry {
    pub task: String,
    pub owner: String,
    pub phase: String,
    pub summary: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub created: u64,
}

fn query_score(item: &ContextItem, query: &str, wanted_tags: &[&str]) -> usize {
    let mut score = 0usize;
    if !query.is_empty() {
        let text_words: HashSet<String> = item
            .text
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .collect();
        let item_tags: HashSet<String> =
            item.tags.iter().map(|tag| tag.to_lowercase()).collect();
        for word in query.split_whitespace().map(|word| word.to_lowercase()) {
            if text_words.contains(&word) {
                score += 1;
            }
            if item_tags.contains(&word) {
                score += 1;
            }
        }
    }
    for tag in wanted_tags {
        if item.tags.iter().any(|item_tag| item_tag == tag) {
            score += 1;
        }
    }
    score
}

/// Choose a subset that never exceeds `max_tokens`. Pinned items are taken
/// first, then relevance, importance, newest `created` and input order.
pub fn select_context(
    items: &[ContextItem],
    max_tokens: usize,
    pinned_ids: &[&str],
    query: &str,
    wanted_tags: &[&str],
) -> Vec<ContextItem> {
    let pinned: HashSet<&str> = pinned_ids.iter().copied().collect();
    let mut ordered: Vec<usize> = (0..items.len()).collect();
    ordered.sort_by(|&a, &b| {
        let item_a = &items[a];
        let item_b = &items[b];
        query_score(item_b, query, wanted_tags)
            .cmp(&query_score(item_a, query, wanted_tags))
            .then_with(|| item_b.importance.cmp(&item_a.importance))
            .then_with(|| item_a.created.cmp(&item_b.created))
            .then_with(|| a.cmp(&b))
    });

    let mut chosen: Vec<(usize, ContextItem)> = Vec::new();
    let mut seen_texts: HashSet<String> = HashSet::new();
    let mut used = 0usize;

    for &index in &ordered {
        let item = &items[index];
        if !pinned.contains(item.id.as_str()) {
            continue;
        }
        if item.tokens <= max_tokens
            && used + item.tokens <= max_tokens
            && !seen_texts.contains(&item.text)
        {
            chosen.push((index, item.clone()));
            seen_texts.insert(item.text.clone());
            used += item.tokens;
        }
    }

    for &index in &ordered {
        let item = &items[index];
        if pinned.contains(item.id.as_str()) {
            continue;
        }
        if item.tokens > max_tokens {
            continue;
        }
        if seen_texts.contains(&item.text) {
            continue;
        }
        if used + item.tokens <= max_tokens {
            chosen.push((index, item.clone()));
            seen_texts.insert(item.text.clone());
            used += item.tokens;
        }
    }

    chosen.sort_by_key(|(index, _)| *index);
    chosen.into_iter().map(|(_, item)| item).collect()
}

/// Render a compact shared board for one task prompt. Dependencies come first,
/// then entries that share a task file, then newest entries. Identical
/// summaries are deduplicated and the rendered text stays within `max_tokens`.
pub fn render_board(
    entries: &[TeamBoardEntry],
    task: Option<&str>,
    dependencies: &[String],
    task_files: &[String],
    max_tokens: usize,
) -> String {
    if entries.is_empty() {
        return "(no board context)".into();
    }
    let deps: HashSet<&str> = dependencies.iter().map(String::as_str).collect();
    let mut files: HashSet<&str> = task_files.iter().map(String::as_str).collect();
    if let Some(task) = task {
        for entry in entries {
            if entry.task == task {
                files.extend(entry.files.iter().map(String::as_str));
            }
        }
    }

    let mut ordered: Vec<usize> = (0..entries.len()).collect();
    ordered.sort_by(|&a, &b| {
        let entry_a = &entries[a];
        let entry_b = &entries[b];
        let priority_a = if deps.contains(entry_a.task.as_str()) {
            0
        } else if entry_a.files.iter().any(|file| files.contains(file.as_str())) {
            1
        } else {
            2
        };
        let priority_b = if deps.contains(entry_b.task.as_str()) {
            0
        } else if entry_b.files.iter().any(|file| files.contains(file.as_str())) {
            1
        } else {
            2
        };
        priority_a
            .cmp(&priority_b)
            .then_with(|| entry_b.created.cmp(&entry_a.created))
    });

    let mut blocks: Vec<String> = Vec::new();
    let mut used = 0usize;
    let mut seen: HashSet<&str> = HashSet::new();
    for &index in &ordered {
        let entry = &entries[index];
        if seen.contains(entry.summary.as_str()) {
            continue;
        }
        let mut block = format!(
            "## {} ({}, {})\n{}",
            entry.task, entry.owner, entry.phase, entry.summary
        );
        if !entry.files.is_empty() {
            block.push_str(&format!("\nfiles: {}", entry.files.join(", ")));
        }
        let tokens = token_estimate(&block);
        if used + tokens > max_tokens {
            continue;
        }
        seen.insert(entry.summary.as_str());
        blocks.push(block);
        used += tokens;
    }

    let mut joined = blocks.join("\n\n");
    while !blocks.is_empty() && token_estimate(&joined) > max_tokens {
        blocks.pop();
        joined = blocks.join("\n\n");
    }
    if blocks.is_empty() {
        "(no board context)".into()
    } else {
        joined
    }
}

#[derive(Clone, Debug, Default)]
pub struct ContextStats {
    pub items: usize,
    pub board: usize,
    pub bytes: u64,
    pub blob_bytes: u64,
}

/// JSONL persistence for items and board entries. Text and summaries live in
/// blobs; the records carry `text_hash` / `summary_hash`.
pub struct ContextStore {
    items_path: PathBuf,
    board_path: PathBuf,
    blobs: BlobStore,
}

impl ContextStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, String> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        let blobs = BlobStore::new(root.join("blobs"))?;
        Ok(Self {
            items_path: root.join("items.jsonl"),
            board_path: root.join("board.jsonl"),
            blobs,
        })
    }

    pub fn append_item(&self, item: &ContextItem) -> Result<(), String> {
        let digest = self.blobs.put(item.text.as_bytes())?;
        let record = serde_json::json!({
            "id": item.id,
            "role": item.role,
            "importance": item.importance,
            "tags": item.tags,
            "created": item.created,
            "tokens": item.tokens,
            "text_hash": digest,
        });
        append_line(&self.items_path, &record.to_string())
    }

    pub fn append_board(&self, entry: &TeamBoardEntry) -> Result<(), String> {
        let digest = self.blobs.put(entry.summary.as_bytes())?;
        let record = serde_json::json!({
            "task": entry.task,
            "owner": entry.owner,
            "phase": entry.phase,
            "files": entry.files,
            "evidence": entry.evidence,
            "created": entry.created,
            "summary_hash": digest,
        });
        append_line(&self.board_path, &record.to_string())
    }

    pub fn load_items(&self) -> Vec<ContextItem> {
        let mut out = Vec::new();
        let Ok(body) = fs::read_to_string(&self.items_path) else {
            return out;
        };
        for line in body.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let Some(id) = value.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(role) = value.get("role").and_then(|v| v.as_str()) else {
                continue;
            };
            let text = match value.get("text_hash").and_then(|v| v.as_str()) {
                Some(digest) => match self.blobs.get(digest) {
                    Ok(bytes) => String::from_utf8(bytes).unwrap_or_default(),
                    Err(_) => value
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                },
                None => value
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            };
            let mut item = ContextItem {
                id: id.to_string(),
                role: role.to_string(),
                text,
                importance: value
                    .get("importance")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                tags: string_vec(value.get("tags")),
                created: value.get("created").and_then(|v| v.as_u64()).unwrap_or(0),
                tokens: value.get("tokens").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            };
            item.ensure_tokens();
            out.push(item);
        }
        out
    }

    pub fn load_board(&self) -> Vec<TeamBoardEntry> {
        let mut out = Vec::new();
        let Ok(body) = fs::read_to_string(&self.board_path) else {
            return out;
        };
        for line in body.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let (Some(task), Some(owner), Some(phase)) = (
                value.get("task").and_then(|v| v.as_str()),
                value.get("owner").and_then(|v| v.as_str()),
                value.get("phase").and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            let summary = match value.get("summary_hash").and_then(|v| v.as_str()) {
                Some(digest) => match self.blobs.get(digest) {
                    Ok(bytes) => String::from_utf8(bytes).unwrap_or_default(),
                    Err(_) => value
                        .get("summary")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                },
                None => value
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            };
            out.push(TeamBoardEntry {
                task: task.to_string(),
                owner: owner.to_string(),
                phase: phase.to_string(),
                summary,
                files: string_vec(value.get("files")),
                evidence: string_vec(value.get("evidence")),
                created: value.get("created").and_then(|v| v.as_u64()).unwrap_or(0),
            });
        }
        out
    }

    /// Deduplicate exact text, keep the newest item, rewrite atomically and
    /// return how many entries were removed.
    pub fn compact_items(&self) -> Result<usize, String> {
        let items = self.load_items();
        let mut best: std::collections::HashMap<String, ContextItem> =
            std::collections::HashMap::new();
        for item in &items {
            match best.get(&item.text) {
                Some(existing) if existing.created >= item.created => {}
                _ => {
                    best.insert(item.text.clone(), item.clone());
                }
            }
        }
        let removed = items.len().saturating_sub(best.len());
        let mut kept: Vec<ContextItem> = best.into_values().collect();
        kept.sort_by(|a, b| a.id.cmp(&b.id));
        let tmp = self.items_path.with_extension("jsonl.tmp");
        let mut body = String::new();
        for item in &kept {
            let digest = self.blobs.put(item.text.as_bytes())?;
            let record = serde_json::json!({
                "id": item.id,
                "role": item.role,
                "importance": item.importance,
                "tags": item.tags,
                "created": item.created,
                "tokens": item.tokens,
                "text_hash": digest,
            });
            body.push_str(&record.to_string());
            body.push('\n');
        }
        fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
        replace_file(&tmp, &self.items_path)?;
        Ok(removed)
    }

    /// Remove blobs not referenced by any item or board record.
    pub fn gc(&self) -> Result<usize, String> {
        let mut referenced: HashSet<String> = HashSet::new();
        for path in [&self.items_path, &self.board_path] {
            let Ok(body) = fs::read_to_string(path) else {
                continue;
            };
            for line in body.lines() {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
                    continue;
                };
                for key in ["text_hash", "summary_hash"] {
                    if let Some(digest) = value.get(key).and_then(|v| v.as_str()) {
                        referenced.insert(digest.to_string());
                    }
                }
            }
        }
        let mut removed = 0usize;
        let blob_dir = self.blobs.root.clone();
        let Ok(entries) = fs::read_dir(&blob_dir) else {
            return Ok(removed);
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || !entry.path().is_file() {
                continue;
            }
            if !referenced.contains(&name) {
                if fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    pub fn stats(&self) -> ContextStats {
        let items = self.load_items();
        let board = self.load_board();
        let bytes = file_len(&self.items_path) + file_len(&self.board_path);
        let mut blob_bytes = 0u64;
        if let Ok(entries) = fs::read_dir(self.blobs.root.clone()) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || !entry.path().is_file() {
                    continue;
                }
                blob_bytes += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            }
        }
        ContextStats {
            items: items.len(),
            board: board.len(),
            bytes,
            blob_bytes,
        }
    }
}

fn append_line(path: &Path, line: &str) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(line.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn replace_file(tmp: &Path, path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    fs::rename(tmp, path).map_err(|e| format!("{} -> {}: {e}", tmp.display(), path.display()))
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn string_vec(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Deterministic extractive summary: first non-empty lines, trimmed to
/// `max_chars`, ending with `...` when shortened.
pub fn summarize_text(text: &str, max_chars: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut result = String::new();
    for line in lines {
        if result.chars().count() + line.chars().count() > max_chars {
            if !result.is_empty() {
                return format!("{}...", take_chars(&result, max_chars.saturating_sub(3)));
            }
            if max_chars > 3 {
                return format!("{}...", take_chars(line, max_chars - 3));
            }
            return take_chars(line, max_chars);
        }
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(line);
    }
    if result.chars().count() <= max_chars {
        result
    } else {
        format!("{}...", take_chars(&result, max_chars.saturating_sub(3)))
    }
}

/// Per-project context storage under `%LOCALAPPDATA%\llm-client`.
pub fn root_for(project: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let root = Path::new(&base).join("llm-client");
    if project.trim().is_empty() {
        root.join("context")
    } else {
        root.join("projects").join(project).join("context")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portside-context-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn token_estimate_matches_the_python_floor() {
        assert_eq!(token_estimate(""), 1);
        assert_eq!(token_estimate("abcd"), 1);
        assert_eq!(token_estimate(&"a".repeat(400)), 100);
        assert_eq!(token_estimate("hello world"), 3);
    }

    #[test]
    fn blobs_are_content_addressed_and_digests_are_validated() {
        let root = temp("blobs");
        let store = BlobStore::new(&root).unwrap();
        let a = store.put(b"hello context").unwrap();
        let b = store.put(b"hello context").unwrap();
        assert_eq!(a, b);
        assert_eq!(store.get(&a).unwrap(), b"hello context");
        assert!(store.has(&a));
        assert_eq!(store.size(&a).unwrap(), 13);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert!(!store.has("../escape"));
        assert!(store.get("../escape").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn selection_respects_budget_importance_and_input_order() {
        let items = vec![
            ContextItem::new("a", "user", "alpha", 1, vec![], 1),
            ContextItem::new("b", "tool", "bravo", 9, vec![], 2),
            ContextItem::new("c", "assistant", "charlie", 5, vec![], 3),
            ContextItem::new("d", "tool", "delta", 9, vec![], 9),
        ];
        let chosen = select_context(&items, 4, &[], "", &[]);
        assert!(chosen.iter().map(|item| item.tokens).sum::<usize>() <= 4);
        assert_eq!(
            chosen.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["b", "d"]
        );
        let all = select_context(&items, 20, &[], "", &[]);
        assert_eq!(
            all.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c", "d"]
        );
    }

    #[test]
    fn pinned_items_win_and_duplicate_text_is_kept_once() {
        let items = vec![
            ContextItem::new("a", "user", "alpha", 1, vec![], 1),
            ContextItem::new("b", "tool", "bravo", 9, vec![], 2),
            ContextItem::new("c", "assistant", "charlie", 5, vec![], 3),
            ContextItem::new("d", "tool", "delta", 9, vec![], 9),
            ContextItem::new("e", "tool", "alpha", 0, vec![], 99),
        ];
        let chosen = select_context(&items, 4, &["a"], "", &[]);
        let ids: Vec<&str> = chosen.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"]);
        let chosen = select_context(
            &[
                ContextItem::new("a", "user", "aaaa", 0, vec![], 1),
                ContextItem::new("b", "user", "bbbb", 0, vec![], 2),
            ],
            1,
            &["a", "b"],
            "",
            &[],
        );
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].id, "a");
    }

    #[test]
    fn query_and_tags_can_outrank_importance() {
        let items = vec![
            ContextItem::new("a", "tool", "database migration", 1, vec!["db".into()], 1),
            ContextItem::new("b", "user", "ui polish", 9, vec!["ui".into()], 2),
        ];
        let chosen = select_context(&items, 5, &[], "ui", &[]);
        assert_eq!(chosen[0].id, "b");
        let chosen = select_context(&items, 5, &[], "", &["db"]);
        assert_eq!(chosen[0].id, "a");
    }

    #[test]
    fn board_prioritizes_dependencies_files_and_newest_entries() {
        let entries = vec![
            TeamBoardEntry {
                task: "r1".into(),
                owner: "architect".into(),
                phase: "research".into(),
                summary: "old plan".into(),
                files: vec![],
                evidence: vec![],
                created: 1,
            },
            TeamBoardEntry {
                task: "w1".into(),
                owner: "builder".into(),
                phase: "implement".into(),
                summary: "new work".into(),
                files: vec!["app.js".into()],
                evidence: vec![],
                created: 9,
            },
        ];
        let text = render_board(
            &entries,
            Some("w2"),
            &["r1".to_string()],
            &["app.js".to_string()],
            40,
        );
        assert!(text.find("old plan").unwrap() < text.find("new work").unwrap());
        let text = render_board(&entries, None, &[], &[], 50);
        assert!(text.find("new work").unwrap() < text.find("old plan").unwrap());
    }

    #[test]
    fn board_dedupes_and_stays_within_budget() {
        let entries = vec![
            TeamBoardEntry {
                task: "a".into(),
                owner: "x".into(),
                phase: "implement".into(),
                summary: "same".into(),
                files: vec![],
                evidence: vec![],
                created: 1,
            },
            TeamBoardEntry {
                task: "b".into(),
                owner: "y".into(),
                phase: "implement".into(),
                summary: "same".into(),
                files: vec![],
                evidence: vec![],
                created: 2,
            },
            TeamBoardEntry {
                task: "c".into(),
                owner: "z".into(),
                phase: "review".into(),
                summary: "other".into(),
                files: vec![],
                evidence: vec![],
                created: 3,
            },
        ];
        let text = render_board(&entries, None, &[], &[], 12);
        assert!(token_estimate(&text) <= 12);
        assert_eq!(text.matches("same").count(), 1);
        assert_eq!(render_board(&[], None, &[], &[], 12), "(no board context)");
    }

    #[test]
    fn store_round_trips_compacts_and_gcs() {
        let root = temp("store");
        let store = ContextStore::new(&root).unwrap();
        store
            .append_item(&ContextItem::new("a", "user", "one", 0, vec![], 1))
            .unwrap();
        store
            .append_item(&ContextItem::new("b", "user", "one", 0, vec![], 2))
            .unwrap();
        store
            .append_item(&ContextItem::new("c", "user", "two", 0, vec![], 3))
            .unwrap();
        store
            .append_board(&TeamBoardEntry {
                task: "t1".into(),
                owner: "builder".into(),
                phase: "implement".into(),
                summary: "work".into(),
                files: vec![],
                evidence: vec![],
                created: 0,
            })
            .unwrap();
        assert_eq!(store.load_items().len(), 3);
        assert_eq!(store.load_board().len(), 1);
        let as_text = fs::read_to_string(root.join("items.jsonl")).unwrap();
        assert!(!as_text.contains("one"));
        assert!(as_text.contains("text_hash"));
        assert_eq!(store.compact_items().unwrap(), 1);
        assert_eq!(store.load_items().len(), 2);
        let stats = store.stats();
        assert_eq!(stats.items, 2);
        assert_eq!(stats.board, 1);
        assert!(stats.bytes > 0);
        assert!(stats.blob_bytes > 0);
        let orphan = store.blobs.put(b"orphan").unwrap();
        assert!(store.gc().unwrap() >= 1);
        assert!(!store.blobs.has(&orphan));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn inline_legacy_records_still_load() {
        let root = temp("legacy");
        fs::write(
            root.join("items.jsonl"),
            "{\"id\":\"old\",\"role\":\"user\",\"text\":\"legacy text\",\"created\":1}\n",
        )
        .unwrap();
        let store = ContextStore::new(&root).unwrap();
        let items = store.load_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "legacy text");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn summarize_is_deterministic_and_marks_truncation() {
        let text = "# Heading\n\nfirst line\nsecond line\nthird line";
        let out = summarize_text(text, 40);
        assert!(out.starts_with("# Heading"));
        assert!(out.chars().count() <= 43);
        assert!(out.ends_with("..."));
        let out = summarize_text(&"z".repeat(100), 20);
        assert!(out.ends_with("..."));
        assert!(out.chars().count() <= 20);
        assert_eq!(summarize_text("", 20), "");
    }
}
