//! Read-only workspace access for the coding tools.
//!
//! Every path is resolved under one root, symlinks are canonicalized, and the
//! tools return bounded results. The model gets line-addressed slices and
//! snippets, never an unbounded repository dump.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::{Regex, RegexBuilder};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const READ_LINES: usize = 160;
pub const READ_BYTES: usize = 24_000;
pub const SEARCH_MATCHES: usize = 40;
pub const LIST_FILES: usize = 400;
const MAX_FILE_BYTES: u64 = 2_000_000;
const MAX_DEPTH: usize = 10;

const IGNORE_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
    ".next",
    ".turbo",
    "vendor",
];

#[derive(Clone, Debug)]
pub struct Workspace {
    root: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReadFile {
    pub path: String,
    pub hash: String,
    pub start: usize,
    pub end: usize,
    pub total_lines: usize,
    pub content: String,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Match {
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ListFiles {
    pub files: Vec<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileStat {
    pub path: String,
    pub size: u64,
    pub modified_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct WrittenFile {
    pub path: String,
    pub hash: String,
    pub bytes: usize,
    pub crlf: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct MapEntry {
    pub path: String,
    pub bytes: u64,
    /// Query hits plus the import-graph PageRank boost.
    pub hits: usize,
}

#[derive(Clone, Debug, Default)]
struct MapFile {
    rel: String,
    bytes: u64,
    hits: usize,
    imports: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub path: PathBuf,
    pub rel: String,
    pub text: String,
    pub hash: String,
    pub crlf: bool,
}

impl Document {
    pub fn normalized(&self) -> String {
        self.text.replace("\r\n", "\n")
    }
}

impl Workspace {
    pub fn open(raw: &str) -> Result<Workspace, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("no workspace folder is set; choose one in Settings".into());
        }
        let root = fs::canonicalize(raw).map_err(|e| format!("{raw}: {e}"))?;
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        Ok(Workspace { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn root_display(&self) -> String {
        self.root.display().to_string()
    }

    /// Resolve a workspace-relative file. Absolute paths, `..`, and symlinks
    /// that escape the root are rejected.
    pub fn file(&self, raw: &str) -> Result<PathBuf, String> {
        let full = self.resolve(raw)?;
        if !full.is_file() {
            return Err(format!("{raw}: not a file"));
        }
        Ok(full)
    }

    /// Load a full file for a hash-checked edit. This is separate from
    /// `read`: the model still sees only bounded slices, while the patch tool
    /// must apply against the complete current text.
    pub fn document(&self, raw: &str) -> Result<Document, String> {
        let rel = normalize_rel(raw)?;
        if is_sensitive(&rel) {
            return Err(format!(
                "{rel}: refused because it may contain secrets; ask the user to edit it"
            ));
        }
        let path = self.file(raw)?;
        let meta = fs::metadata(&path).map_err(|e| format!("{rel}: {e}"))?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!("{rel}: file is too large ({} bytes)", meta.len()));
        }
        let bytes = fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
        if bytes.iter().take(4096).any(|b| *b == 0) {
            return Err(format!("{rel}: binary file"));
        }
        let text = String::from_utf8(bytes.clone()).map_err(|_| format!("{rel}: not UTF-8"))?;
        let crlf = text.contains("\r\n");
        Ok(Document {
            path,
            rel,
            text,
            hash: hex::encode(Sha256::digest(&bytes)),
            crlf,
        })
    }

    pub fn dir(&self, raw: &str) -> Result<PathBuf, String> {
        self.directory(raw)
    }

    /// Normalize a workspace-relative path without requiring the file to
    /// exist. Used by the diff view for deleted files. Sensitive names are
    /// refused just like reads.
    pub fn relative(&self, raw: &str) -> Result<String, String> {
        let rel = normalize_rel(raw)?;
        if is_sensitive(&rel) {
            return Err(format!("{rel}: refused because it may contain secrets"));
        }
        Ok(rel)
    }

    /// Cheap metadata for the code viewer's auto-refresh. It never reads the
    /// file body, so watching a large file stays inexpensive.
    pub fn stat(&self, raw: &str) -> Result<FileStat, String> {
        let rel = normalize_rel(raw)?;
        let full = self.file(raw)?;
        let meta = fs::metadata(&full).map_err(|e| format!("{rel}: {e}"))?;
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Ok(FileStat {
            path: rel,
            size: meta.len(),
            modified_ms,
        })
    }

    /// Read a bounded binary asset for the code viewer (images only at the
    /// call site). Sensitive paths and oversized files are refused.
    pub fn asset(&self, raw: &str, max: u64) -> Result<(String, Vec<u8>), String> {
        let rel = normalize_rel(raw)?;
        if is_sensitive(&rel) {
            return Err(format!("{rel}: refused because it may contain secrets"));
        }
        let full = self.file(raw)?;
        let meta = fs::metadata(&full).map_err(|e| format!("{rel}: {e}"))?;
        if meta.len() > max {
            return Err(format!("{rel}: file is too large ({} bytes)", meta.len()));
        }
        let bytes = fs::read(&full).map_err(|e| format!("{rel}: {e}"))?;
        Ok((rel, bytes))
    }

    /// Save a human edit. The caller has already checked the project's write
    /// policy; this enforces the workspace boundary, the sensitive-file rule
    /// and the optimistic-concurrency hash guard. Line endings follow the file
    /// that was read, so a CRLF file stays CRLF.
    pub fn write_document(
        &self,
        raw: &str,
        content: &str,
        base_hash: Option<&str>,
        force: bool,
    ) -> Result<WrittenFile, String> {
        let doc = self.document(raw)?;
        if !force {
            if let Some(base) = base_hash.filter(|value| !value.is_empty()) {
                if base != doc.hash {
                    return Err(format!(
                        "conflict: {} changed on disk since it was opened",
                        doc.rel
                    ));
                }
            }
        }
        let mut body = content.replace("\r\n", "\n");
        if doc.crlf {
            body = body.replace('\n', "\r\n");
        }
        fs::write(&doc.path, body.as_bytes()).map_err(|e| format!("{}: {e}", doc.rel))?;
        let hash = hex::encode(Sha256::digest(body.as_bytes()));
        Ok(WrittenFile {
            path: doc.rel,
            hash,
            bytes: body.len(),
            crlf: doc.crlf,
        })
    }

    /// Validate a path for a file that does not exist yet. Missing folders are
    /// allowed: the nearest existing ancestor must be inside the workspace, and
    /// `create_file` creates the rest after approval.
    pub fn new_file(&self, raw: &str) -> Result<PathBuf, String> {
        let rel = normalize_rel(raw)?;
        if is_sensitive(&rel) {
            return Err(format!("{rel}: refused because it may contain secrets"));
        }
        let path = self.root.join(Path::new(&rel));
        if path.exists() {
            return Err(format!("{rel}: already exists; use apply_patch"));
        }
        let mut existing = path
            .parent()
            .ok_or_else(|| format!("{rel}: no parent folder"))?;
        while !existing.exists() {
            existing = existing
                .parent()
                .ok_or_else(|| format!("{rel}: no existing parent folder"))?;
        }
        let canon = fs::canonicalize(existing).map_err(|e| format!("{rel}: {e}"))?;
        if !canon.starts_with(&self.root) {
            return Err(format!("{rel}: outside the workspace"));
        }
        Ok(path)
    }

    fn directory(&self, raw: &str) -> Result<PathBuf, String> {
        if raw.trim().is_empty() || raw.trim() == "." || raw.trim() == "/" {
            return Ok(self.root.clone());
        }
        let full = self.resolve(raw)?;
        if !full.is_dir() {
            return Err(format!("{raw}: not a folder"));
        }
        Ok(full)
    }

    fn resolve(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim().trim_start_matches("./");
        if raw.is_empty() {
            return Err("empty path".into());
        }
        let rel = Path::new(raw);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(format!("{raw}: paths must be relative to the workspace"));
        }
        let full = self.root.join(rel);
        let canon = fs::canonicalize(&full).map_err(|e| format!("{raw}: {e}"))?;
        if !canon.starts_with(&self.root) {
            return Err(format!("{raw}: outside the workspace"));
        }
        Ok(canon)
    }

    pub fn read(&self, raw: &str, start: Option<usize>, end: Option<usize>) -> Result<ReadFile, String> {
        let rel = normalize_rel(raw)?;
        if is_sensitive(&rel) {
            return Err(format!(
                "{rel}: refused because it may contain secrets; ask the user to paste the value"
            ));
        }
        let full = self.file(raw)?;
        let meta = fs::metadata(&full).map_err(|e| format!("{rel}: {e}"))?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!("{rel}: file is too large ({} bytes)", meta.len()));
        }
        let bytes = fs::read(&full).map_err(|e| format!("{rel}: {e}"))?;
        if bytes.iter().take(4096).any(|b| *b == 0) {
            return Err(format!("{rel}: binary file"));
        }
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let total = lines.len();
        let first = start.unwrap_or(1).max(1);
        let last = end
            .unwrap_or(first.saturating_add(READ_LINES - 1))
            .min(total)
            .max(first);
        let capped_last = last.min(first.saturating_add(READ_LINES - 1));
        let mut out = String::new();
        let mut used = 0usize;
        let mut actual_last = first.saturating_sub(1);
        for (i, line) in lines
            .iter()
            .enumerate()
            .skip(first.saturating_sub(1))
            .take(capped_last.saturating_sub(first) + 1)
        {
            let row = format!("{:05}| {line}\n", i + 1);
            if used + row.len() > READ_BYTES {
                break;
            }
            used += row.len();
            out.push_str(&row);
            actual_last = i + 1;
        }
        let hash = hex::encode(Sha256::digest(&bytes));
        Ok(ReadFile {
            path: rel,
            hash,
            start: first,
            end: actual_last.max(first),
            total_lines: total,
            content: out,
            truncated: actual_last < total || capped_last < last,
        })
    }

    pub fn list(&self, dir: Option<&str>) -> Result<ListFiles, String> {
        let base = self.directory(dir.unwrap_or(""))?;
        let mut files = Vec::new();
        let mut truncated = false;
        self.walk(&base, &mut |path| {
            if files.len() >= LIST_FILES {
                truncated = true;
                return false;
            }
            let rel = path
                .strip_prefix(&self.root)
                .ok()
                .and_then(|p| normalize_rel(&p.to_string_lossy()).ok())
                .unwrap_or_default();
            if rel.is_empty() {
                return true;
            }
            files.push(rel);
            true
        })?;
        files.sort();
        files.dedup();
        Ok(ListFiles { files, truncated })
    }

    /// Literal or regex search, with a real glob path filter. A filter without
    /// wildcards keeps the old substring behaviour (`include: ".rs"`).
    pub fn search_advanced(
        &self,
        query: &str,
        glob: Option<&str>,
        regex: bool,
        case_sensitive: bool,
        limit: usize,
    ) -> Result<Vec<Match>, String> {
        if query.trim().is_empty() {
            return Err("grep needs a pattern".into());
        }
        let limit = limit.clamp(1, 200);
        let re = if regex {
            Some(
                RegexBuilder::new(query)
                    .case_insensitive(!case_sensitive)
                    .build()
                    .map_err(|e| format!("bad regex: {e}"))?,
            )
        } else {
            None
        };
        let needle = query.to_lowercase();
        let filter = glob.unwrap_or("").trim();
        let wildcard = filter.contains('*') || filter.contains('?') || filter.contains('[');
        let mut out = Vec::new();
        self.walk(&self.root, &mut |path| {
            if out.len() >= limit {
                return false;
            }
            let rel = match path
                .strip_prefix(&self.root)
                .ok()
                .and_then(|p| normalize_rel(&p.to_string_lossy()).ok())
            {
                Some(v) => v,
                None => return true,
            };
            if is_sensitive(&rel) {
                return true;
            }
            if !filter.is_empty()
                && !(if wildcard {
                    glob_match(filter, &rel)
                } else {
                    rel.contains(filter)
                })
            {
                return true;
            }
            let meta = match fs::metadata(path) {
                Ok(m) => m,
                Err(_) => return true,
            };
            if meta.len() > MAX_FILE_BYTES {
                return true;
            }
            let bytes = match fs::read(path) {
                Ok(v) => v,
                Err(_) => return true,
            };
            if bytes.iter().take(4096).any(|b| *b == 0) {
                return true;
            }
            let text = String::from_utf8_lossy(&bytes);
            for (i, line) in text.lines().enumerate() {
                let hit = match &re {
                    Some(re) => re.is_match(line),
                    None if case_sensitive => line.contains(query),
                    None => line.to_lowercase().contains(&needle),
                };
                if hit {
                    out.push(Match {
                        path: rel.clone(),
                        line: i + 1,
                        text: line.trim().chars().take(220).collect(),
                    });
                    if out.len() >= limit {
                        return false;
                    }
                }
            }
            true
        })?;
        Ok(out)
    }

    pub fn glob(&self, pattern: &str, limit: usize) -> Result<Vec<String>, String> {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return Err("glob needs a pattern".into());
        }
        let limit = limit.clamp(1, 400);
        let mut out = Vec::new();
        self.walk(&self.root, &mut |path| {
            if out.len() >= limit {
                return false;
            }
            if let Ok(rel) = path
                .strip_prefix(&self.root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
            {
                if glob_match(pattern, &rel) {
                    out.push(rel);
                }
            }
            true
        })?;
        out.sort();
        Ok(out)
    }

    /// A compact file inventory for orientation before a task.
    pub fn repo_map(&self, limit: usize) -> Result<(Vec<MapEntry>, bool), String> {
        let limit = limit.clamp(20, 800);
        let mut out = Vec::new();
        let mut truncated = false;
        self.walk(&self.root, &mut |path| {
            if out.len() >= limit {
                truncated = true;
                return false;
            }
            let rel = match path
                .strip_prefix(&self.root)
                .ok()
                .and_then(|p| normalize_rel(&p.to_string_lossy()).ok())
            {
                Some(v) if !v.is_empty() => v,
                _ => return true,
            };
            let bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            out.push(MapEntry { path: rel, bytes, hits: 0 });
            true
        })?;
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok((out, truncated))
    }

    /// Rank files by the task terms. Path matches weigh more than body hits;
    /// the result is deliberately a map, not a file dump: the model reads the
    /// top entries next.
    pub fn repo_map_ranked(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<MapEntry>, bool), String> {
        let terms: Vec<String> = query
            .unwrap_or("")
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|term| term.len() >= 2)
            .map(str::to_string)
            .collect();
        if terms.is_empty() {
            return self.repo_map(limit);
        }
        let limit = limit.clamp(20, 800);
        let mut files: Vec<(String, PathBuf, u64)> = Vec::new();
        let mut truncated = false;
        self.walk(&self.root, &mut |path| {
            let rel = match path
                .strip_prefix(&self.root)
                .ok()
                .and_then(|p| normalize_rel(&p.to_string_lossy()).ok())
            {
                Some(v) if !v.is_empty() => v,
                _ => return true,
            };
            let bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            files.push((rel, path.to_path_buf(), bytes));
            if files.len() >= 4000 {
                truncated = true;
                return false;
            }
            true
        })?;
        let known: HashMap<String, usize> = files
            .iter()
            .enumerate()
            .map(|(index, (rel, _, _))| (rel.to_lowercase(), index))
            .collect();
        let mut scored: Vec<MapFile> = Vec::with_capacity(files.len());
        let mut read_budget = 32 * 1024 * 1024usize;
        for (rel, path, bytes) in &files {
            let lower_path = rel.to_lowercase();
            let path_hits = terms.iter().filter(|term| lower_path.contains(*term)).count();
            let mut body_hits = 0usize;
            let mut imports = Vec::new();
            if *bytes <= MAX_FILE_BYTES && read_budget > 0 {
                if let Ok(data) = fs::read(path) {
                    if !data.iter().take(4096).any(|b| *b == 0) {
                        read_budget = read_budget.saturating_sub(data.len());
                        let text = String::from_utf8_lossy(&data);
                        let lower = text.to_lowercase();
                        body_hits = terms
                            .iter()
                            .map(|term| lower.matches(term).count().min(20))
                            .sum();
                        imports = import_targets(rel, &text, &known);
                    }
                }
            }
            scored.push(MapFile {
                rel: rel.clone(),
                bytes: *bytes,
                hits: path_hits * 20 + body_hits,
                imports,
            });
        }
        let ranks = page_rank(&scored);
        let mut out: Vec<MapEntry> = scored
            .iter()
            .enumerate()
            .filter(|(_, file)| file.hits > 0)
            .map(|(index, file)| MapEntry {
                path: file.rel.clone(),
                bytes: file.bytes,
                hits: file.hits + (ranks.get(index).copied().unwrap_or(0.0) * 10_000.0) as usize,
            })
            .collect();
        out.sort_by(|a, b| b.hits.cmp(&a.hits).then_with(|| a.path.cmp(&b.path)));
        if out.len() > limit {
            out.truncate(limit);
            truncated = true;
        }
        Ok((out, truncated))
    }

    fn walk(&self, base: &Path, visit: &mut dyn FnMut(&Path) -> bool) -> Result<(), String> {
        fn inner(
            root: &Path,
            dir: &Path,
            depth: usize,
            visit: &mut dyn FnMut(&Path) -> bool,
        ) -> bool {
            if depth > MAX_DEPTH {
                return true;
            }
            let rd = match fs::read_dir(dir) {
                Ok(v) => v,
                Err(_) => return true,
            };
            for entry in rd.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if path.is_dir() {
                    if IGNORE_DIRS.contains(&name.as_str()) || name.starts_with('.') {
                        continue;
                    }
                    if !inner(root, &path, depth + 1, visit) {
                        return false;
                    }
                } else if path.is_file() {
                    if name.starts_with('.') && name != ".gitignore" {
                        continue;
                    }
                    if !visit(&path) {
                        return false;
                    }
                }
            }
            true
        }
        inner(&self.root, base, 0, visit);
        Ok(())
    }
}

pub fn hash_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

fn normalize_rel(raw: &str) -> Result<String, String> {
    let raw = raw.trim().trim_start_matches("./").replace('\\', "/");
    if raw.is_empty() || raw.starts_with('/') || raw.split('/').any(|p| p == "..") {
        return Err(format!("{raw}: paths must be relative to the workspace"));
    }
    Ok(raw)
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = pattern.replace('\\', "/");
    let text = text.replace('\\', "/");
    glob_match_inner(pattern.as_bytes(), text.as_bytes())
}

fn glob_match_inner(pattern: &[u8], text: &[u8]) -> bool {
    if pattern.is_empty() {
        return text.is_empty();
    }
    if pattern.starts_with(b"**/") {
        let rest = &pattern[3..];
        if glob_match_inner(rest, text) {
            return true;
        }
        for i in 0..text.len() {
            if text[i] == b'/' && glob_match_inner(rest, &text[i + 1..]) {
                return true;
            }
        }
        return false;
    }
    if pattern.starts_with(b"**") {
        let rest = &pattern[2..];
        for i in 0..=text.len() {
            if glob_match_inner(rest, &text[i..]) {
                return true;
            }
        }
        return false;
    }
    match pattern[0] {
        b'*' => {
            let rest = &pattern[1..];
            if glob_match_inner(rest, text) {
                return true;
            }
            for i in 0..text.len() {
                if text[i] == b'/' {
                    break;
                }
                if glob_match_inner(rest, &text[i + 1..]) {
                    return true;
                }
            }
            false
        }
        b'?' => !text.is_empty() && text[0] != b'/' && glob_match_inner(&pattern[1..], &text[1..]),
        b'[' => {
            let Some(end) = pattern.iter().position(|&c| c == b']') else {
                return false;
            };
            if end < 2 || text.is_empty() {
                return false;
            }
            let class = &pattern[1..end];
            let c = text[0];
            let negated = class[0] == b'!' || class[0] == b'^';
            let mut hit = false;
            let mut i = if negated { 1 } else { 0 };
            while i < class.len() {
                if i + 2 < class.len() && class[i + 1] == b'-' {
                    if c >= class[i] && c <= class[i + 2] {
                        hit = true;
                    }
                    i += 3;
                } else {
                    if c == class[i] {
                        hit = true;
                    }
                    i += 1;
                }
            }
            if negated {
                hit = !hit;
            }
            hit && glob_match_inner(&pattern[end + 1..], &text[1..])
        }
        c => !text.is_empty() && text[0] == c && glob_match_inner(&pattern[1..], &text[1..]),
    }
}

fn is_sensitive(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name == "id_rsa"
        || name == "id_ed25519"
        || name == ".npmrc"
        || name == "credentials"
}

fn join_rel(dir: &str, spec: &str) -> String {
    let spec = spec
        .replace('\\', "/")
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_string();
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in spec.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/").to_lowercase()
}

fn resolve_known(known: &HashMap<String, usize>, base: &str) -> Option<usize> {
    let base = base.trim_matches('/').to_lowercase();
    if base.is_empty() {
        return None;
    }
    let mut candidates = vec![base.clone()];
    for ext in [
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".go", ".c", ".cc", ".cpp",
        ".h", ".hpp", ".cs",
    ] {
        candidates.push(format!("{base}{ext}"));
    }
    for index in [
        "mod.rs",
        "index.ts",
        "index.tsx",
        "index.js",
        "index.jsx",
        "__init__.py",
    ] {
        candidates.push(format!("{base}/{index}"));
    }
    candidates
        .iter()
        .find_map(|candidate| known.get(candidate).copied())
}

fn rust_mod_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^\s*(?:pub\s+)?mod\s+([A-Za-z0-9_]+)\s*;").unwrap())
}

fn rust_use_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^\s*(?:pub\s+)?use\s+(?:crate|self|super)::([A-Za-z0-9_:]+)").unwrap()
    })
}

fn js_import_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?m)(?:from\s+|require\(\s*|import\s+)["']([^"']+)["']"#).unwrap()
    })
}

fn py_import_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^\s*(?:from\s+([.\w]+)\s+import|import\s+([.\w]+))").unwrap()
    })
}

fn c_include_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?m)^\s*#\s*include\s+["<]([^">]+)[">]"#).unwrap())
}

/// Lightweight import edges for the semantic map. This is deliberately
/// tree-sitter-free: a small regex set keeps the binary and the map fast while
/// still surfacing the module graph that PageRank needs.
fn import_targets(rel: &str, text: &str, known: &HashMap<String, usize>) -> Vec<usize> {
    let dir = rel.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
    let ext = rel.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    let mut out = Vec::new();
    let mut add = |base: String| {
        if let Some(index) = resolve_known(known, &base) {
            if !out.contains(&index) {
                out.push(index);
            }
        }
    };
    match ext {
        "rs" => {
            for capture in rust_mod_re().captures_iter(text) {
                add(join_rel(dir, &capture[1]));
            }
            for capture in rust_use_re().captures_iter(text) {
                let pieces: Vec<&str> = capture[1].split("::").collect();
                for end in (1..=pieces.len()).rev() {
                    add(join_rel(dir, &pieces[..end].join("/")));
                }
            }
        }
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => {
            for capture in js_import_re().captures_iter(text) {
                let spec = capture[1].trim();
                if spec.starts_with('.') || spec.starts_with('/') {
                    add(join_rel(dir, spec));
                    if let Some(stem) = spec.rsplit_once('/') {
                        add(join_rel(dir, &format!("{}/index", stem.0)));
                    }
                }
            }
        }
        "py" => {
            for capture in py_import_re().captures_iter(text) {
                let module = capture
                    .get(1)
                    .or_else(|| capture.get(2))
                    .map(|m| m.as_str())
                    .unwrap_or("");
                if module.is_empty() {
                    continue;
                }
                let dots = module.chars().take_while(|c| *c == '.').count();
                let rest = module.trim_start_matches('.');
                if rest.is_empty() {
                    continue;
                }
                let mut base = dir.to_string();
                for _ in 1..dots {
                    base.push_str("/..");
                }
                add(join_rel(&base, &rest.replace('.', "/")));
            }
        }
        "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "hh" => {
            for capture in c_include_re().captures_iter(text) {
                add(join_rel(dir, &capture[1]));
                add(join_rel("", &capture[1]));
            }
        }
        _ => {}
    }
    out
}

fn page_rank(files: &[MapFile]) -> Vec<f64> {
    let n = files.len();
    if n == 0 {
        return Vec::new();
    }
    let mut incoming: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut degree = vec![0usize; n];
    for (from, file) in files.iter().enumerate() {
        for &to in &file.imports {
            if to < n && to != from {
                incoming[to].push(from);
                degree[from] += 1;
            }
        }
    }
    let damping = 0.85;
    let mut rank = vec![1.0 / n as f64; n];
    for _ in 0..10 {
        let dangling: f64 = (0..n)
            .filter(|index| degree[*index] == 0)
            .map(|index| rank[index])
            .sum();
        let dangling_share = damping * dangling / n as f64;
        let mut next = vec![(1.0 - damping) / n as f64 + dangling_share; n];
        for to in 0..n {
            for &from in &incoming[to] {
                if degree[from] > 0 {
                    next[to] += damping * rank[from] / degree[from] as f64;
                }
            }
        }
        rank = next;
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PathBuf, Workspace) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("portside-ws-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        fs::write(dir.join("README.md"), "hello workspace\n").unwrap();
        fs::write(dir.join("target/ignored.rs"), "println!(\"ignored\");\n").unwrap();
        fs::write(dir.join(".env"), "SECRET=x\n").unwrap();
        let ws = Workspace::open(dir.to_str().unwrap()).unwrap();
        (dir, ws)
    }

    #[test]
    fn read_has_hash_and_line_numbers() {
        let (dir, ws) = fixture();
        let f = ws.read("src/main.rs", None, None).unwrap();
        assert!(f.content.contains("00001| fn main()"));
        assert_eq!(f.hash.len(), 64);
        assert_eq!(f.total_lines, 3);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_escape_and_secrets() {
        let (dir, ws) = fixture();
        assert!(ws.read("../outside", None, None).is_err());
        assert!(ws.read("/etc/passwd", None, None).is_err());
        assert!(ws.read(".env", None, None).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn search_ignores_build_dirs_and_caps() {
        let (dir, ws) = fixture();
        let hits = ws
            .search_advanced("println", None, false, false, SEARCH_MATCHES)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "src/main.rs");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn glob_matches_dirs_and_wildcards() {
        assert!(glob_match("**/*.rs", "main.rs"));
        assert!(glob_match("**/*.rs", "src/main.rs"));
        assert!(glob_match("src/**/*.rs", "src/main.rs"));
        assert!(glob_match("src/**/*.rs", "src/deep/lib.rs"));
        assert!(!glob_match("*.rs", "src/main.rs"));
        assert!(glob_match("src/?.rs", "src/a.rs"));
        assert!(glob_match("src/[ab].rs", "src/a.rs"));
        assert!(!glob_match("src/[!a].rs", "src/a.rs"));
    }

    #[test]
    fn regex_and_glob_search() {
        let (dir, ws) = fixture();
        fs::create_dir_all(dir.join("src/deep")).unwrap();
        fs::write(dir.join("src/deep/lib.rs"), "pub fn deeper() {}\n").unwrap();
        let hits = ws
            .search_advanced(r"fn\s+deeper", Some("src/**/*.rs"), true, false, 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "src/deep/lib.rs");
        let files = ws.glob("src/**/*.rs", 10).unwrap();
        assert!(files.contains(&"src/main.rs".into()));
        assert!(files.contains(&"src/deep/lib.rs".into()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn repo_map_lists_visible_files() {
        let (dir, ws) = fixture();
        let (map, truncated) = ws.repo_map(100).unwrap();
        assert!(!truncated);
        assert!(map.iter().any(|e| e.path == "src/main.rs"));
        assert!(!map.iter().any(|e| e.path.starts_with("target/")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn ranked_repo_map_puts_matching_files_first() {
        let (dir, ws) = fixture();
        fs::write(dir.join("src/auth.rs"), "fn login() {}\nfn token() {}\n").unwrap();
        fs::write(dir.join("README.md"), "hello\n").unwrap();
        let (map, _) = ws.repo_map_ranked(Some("login token"), 10).unwrap();
        assert_eq!(map[0].path, "src/auth.rs");
        assert!(map[0].hits > 0);
        assert!(!map.iter().any(|e| e.path == "README.md"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn import_graph_resolves_relative_modules_and_ranks_central_files() {
        let known: HashMap<String, usize> = [
            ("src/main.rs", 0),
            ("src/auth.rs", 1),
            ("src/util.rs", 2),
            ("web/app.ts", 3),
            ("web/lib.ts", 4),
            ("pkg/main.py", 5),
            ("pkg/core.py", 6),
        ]
        .into_iter()
        .map(|(path, index)| (path.to_string(), index))
        .collect();
        let rust = import_targets(
            "src/main.rs",
            "mod auth;\nuse crate::util::helper;\n",
            &known,
        );
        assert!(rust.contains(&1), "{rust:?}");
        assert!(rust.contains(&2), "{rust:?}");
        let ts = import_targets("web/app.ts", "import { x } from \"./lib\";\n", &known);
        assert!(ts.contains(&4), "{ts:?}");
        let py = import_targets("pkg/main.py", "from .core import x\n", &known);
        assert!(py.contains(&6), "{py:?}");

        let files = vec![
            MapFile {
                rel: "a".into(),
                imports: vec![1, 2],
                ..MapFile::default()
            },
            MapFile {
                rel: "b".into(),
                imports: vec![],
                ..MapFile::default()
            },
            MapFile {
                rel: "c".into(),
                imports: vec![1],
                ..MapFile::default()
            },
        ];
        let ranks = page_rank(&files);
        assert!(ranks[1] > ranks[0], "{ranks:?}");
        assert!(ranks[1] > ranks[2], "{ranks:?}");
    }

    #[test]
    fn list_skips_target() {
        let (dir, ws) = fixture();
        let list = ws.list(None).unwrap();
        assert!(list.files.contains(&"src/main.rs".into()));
        assert!(!list.files.iter().any(|f| f.starts_with("target/")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn new_file_allows_missing_folders_and_rejects_escapes() {
        let (dir, ws) = fixture();
        let path = ws.new_file("new/nested/created.rs").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "fn created() {}\n").unwrap();
        assert!(ws.file("new/nested/created.rs").is_ok());
        assert!(ws.new_file("new/nested/created.rs").is_err());
        assert!(ws.new_file("../escape.rs").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn document_preserves_crlf_marker_and_normalizes_for_editing() {
        let (dir, ws) = fixture();
        fs::write(dir.join("crlf.txt"), "one\r\ntwo\r\n").unwrap();
        let doc = ws.document("crlf.txt").unwrap();
        assert!(doc.crlf);
        assert_eq!(doc.normalized(), "one\ntwo\n");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn stat_and_asset_are_bounded() {
        let (dir, ws) = fixture();
        let stat = ws.stat("src/main.rs").unwrap();
        assert_eq!(stat.path, "src/main.rs");
        assert!(stat.size > 0);
        assert!(stat.modified_ms > 0);

        let (rel, bytes) = ws.asset("src/main.rs", 1024).unwrap();
        assert_eq!(rel, "src/main.rs");
        assert!(!bytes.is_empty());
        assert!(ws.asset("src/main.rs", 1).is_err());
        assert!(ws.asset(".env", 1024).is_err());
        assert!(ws.stat("../outside").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn write_document_guards_hash_and_preserves_crlf() {
        let (dir, ws) = fixture();
        let doc = ws.document("src/main.rs").unwrap();
        let written = ws
            .write_document("src/main.rs", "fn main() {}\n", Some(&doc.hash), false)
            .unwrap();
        assert_ne!(written.hash, doc.hash);
        assert_eq!(
            fs::read_to_string(dir.join("src/main.rs")).unwrap(),
            "fn main() {}\n"
        );
        assert!(ws
            .write_document("src/main.rs", "stale\n", Some(&doc.hash), false)
            .is_err());
        let forced = ws
            .write_document("src/main.rs", "forced\n", Some(&doc.hash), true)
            .unwrap();
        assert!(forced.bytes > 0);
        assert!(ws
            .write_document(".env", "x\n", None, true)
            .is_err());

        fs::write(dir.join("crlf.txt"), "one\r\ntwo\r\n").unwrap();
        let crlf = ws.document("crlf.txt").unwrap();
        let out = ws
            .write_document("crlf.txt", "one\ntwo\nthree\n", Some(&crlf.hash), false)
            .unwrap();
        assert!(out.crlf);
        assert_eq!(
            fs::read_to_string(dir.join("crlf.txt")).unwrap(),
            "one\r\ntwo\r\nthree\r\n"
        );
        let _ = fs::remove_dir_all(dir);
    }
}
