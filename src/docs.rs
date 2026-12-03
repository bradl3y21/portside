//! Local, versioned documentation packs.
//!
//! A pack is a directory with `manifest.json` and `docs.jsonl`. The index is
//! built in memory at load time; there is no service and no network access.
//! Packs are read-only and live under `%LOCALAPPDATA%\llm-client\docs`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Manifest {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub smoke: Vec<String>,
    #[serde(default)]
    pub items: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct DocLine {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub id: String,
    pub title: String,
    pub text: String,
    pub kind: String,
    pub source: String,
    pub version: String,
    pub pack: String,
    pub tags: Vec<String>,
    terms: HashMap<String, u32>,
    len: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchHit {
    pub id: String,
    pub title: String,
    pub source: String,
    pub version: String,
    pub pack: String,
    pub kind: String,
    pub score: f64,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct PreflightHit {
    pub id: String,
    pub title: String,
    pub pack: String,
    pub source: String,
    pub version: String,
    pub snippet: String,
    pub matched: usize,
}

#[derive(Clone, Debug)]
pub struct Preflight {
    pub terms: Vec<String>,
    pub hits: Vec<PreflightHit>,
    pub text: String,
}

impl Preflight {
    /// A short transcript marker: the packs and entries that were retrieved.
    pub fn marker(&self) -> String {
        let mut out = format!(
            "Local hub preflight - {} refs for: {}\n",
            self.hits.len(),
            self.terms.join(", ")
        );
        for (i, hit) in self.hits.iter().enumerate() {
            out.push_str(&format!(
                "{}. [{}] {} - {} ({} {})\n",
                i + 1,
                hit.pack,
                hit.title,
                hit.id,
                hit.source,
                hit.version
            ));
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct DocsIndex {
    pub manifests: Vec<Manifest>,
    docs: Vec<Doc>,
    df: HashMap<String, u32>,
    avg_len: f64,
}

const MAX_DOC_CHARS: usize = 240_000;
const MAX_DOCS_PER_PACK: usize = 40_000;
const MAX_TEXT: usize = 12_000;

fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut add = |token: &str| {
        let lower = token.to_ascii_lowercase();
        if lower.len() > 1 {
            out.push(lower.clone());
            if lower.contains('.') || lower.contains('_') {
                for part in lower.split(['.', '_']) {
                    if part.len() > 1 {
                        out.push(part.to_string());
                    }
                }
            }
            // Split camelCase runs too: readFile -> read, file.
            let mut camel = String::new();
            let mut prev_lower = false;
            for ch in token.chars() {
                if ch.is_ascii_uppercase() && prev_lower && !camel.is_empty() {
                    let part = camel.to_ascii_lowercase();
                    if part.len() > 1 {
                        out.push(part);
                    }
                    camel.clear();
                }
                if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                    camel.push(ch);
                    prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
                }
            }
            let part = camel.to_ascii_lowercase();
            if part.len() > 1 && part != lower {
                out.push(part);
            }
        }
    };
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            cur.push(ch);
        } else if !cur.is_empty() {
            add(&cur);
            cur.clear();
        }
    }
    if !cur.is_empty() {
        add(&cur);
    }
    out
}

fn term_counts(text: &str) -> HashMap<String, u32> {
    let mut map = HashMap::new();
    for term in terms(text) {
        *map.entry(term).or_insert(0) += 1;
    }
    map
}

fn snippet(text: &str, query: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = query
        .split_whitespace()
        .filter(|x| x.len() > 2)
        .next()
        .unwrap_or(query)
        .to_ascii_lowercase();
    let pos = lower.find(&needle).unwrap_or(0);
    let mut start = pos.saturating_sub(100);
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (pos + 260).min(text.len());
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    let mut out: String = text[start..end]
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out.trim().to_string()
}

/// Words that describe the request rather than an API. They stay out of the
/// preflight query so a generic task does not pull generic documentation.
const PREFLIGHT_STOP: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "into", "your", "you", "are", "was",
    "were", "have", "has", "had", "will", "would", "should", "must", "can", "could", "may",
    "not", "but", "all", "any", "each", "every", "some", "such", "than", "then", "there",
    "their", "them", "they", "what", "when", "where", "which", "while", "who", "how", "its",
    "it", "is", "be", "been", "being", "of", "to", "in", "on", "at", "by", "as", "or", "an",
    "a", "also", "only", "just", "more", "most", "less", "very", "own", "same", "other",
    "build", "make", "create", "write", "add", "need", "needs", "want", "wants", "use", "uses",
    "using", "used", "implement", "implementing", "provide", "provides", "include", "includes",
    "support", "supports", "allow", "allows", "ensure", "keep", "keeps", "show", "shows",
    "page", "pages", "site", "sites", "app", "apps", "application", "applications", "file",
    "files", "code", "project", "projects", "workspace", "folder", "task", "tasks", "step",
    "steps", "required", "require", "requires", "requirement", "requirements", "feature",
    "features", "default", "defaults", "must", "never", "always", "each", "every", "one",
    "two", "three", "four", "five", "first", "second", "third", "single", "multiple", "full",
    "complete", "simple", "small", "working", "version", "readme", "test", "tests", "testing",
    "python", "javascript", "typescript", "html", "css", "json", "node", "framework",
    "framework", "library", "packages", "package", "dependencies", "dependency", "external",
    "network", "assets", "asset", "image", "images", "font", "fonts", "icon", "icons",
    "design", "designs", "polished", "visually", "look", "looks", "feel", "style", "styles",
    "color", "colors", "palette", "type", "spacing", "template", "generic", "mock", "real",
    "folder", "listens", "serves", "stored", "store", "stores", "storing", "document",
    "documented", "documentation", "print", "prints", "exit", "nonzero", "starts", "start",
    "stop", "stops", "runs", "run", "run_gate", "quality_report", "browser", "preview",
];

/// API and security vocabulary. A prompt that names one of these has something
/// the local packs can actually answer, so preflight is worth the tokens.
const PREFLIGHT_STRONG: &[&str] = &[
    "csrf", "xsrf", "xss", "csp", "cors", "sqli", "sql", "injection", "pbkdf2", "hmac",
    "sha256", "hash", "hashing", "salt", "session", "sessions", "cookie", "cookies",
    "httponly", "samesite", "csrf_token", "token", "auth", "authentication", "authorization",
    "login", "logout", "password", "passwords", "rate", "limiting", "limit", "audit",
    "escaping", "escape", "sanitize", "sanitize", "validation", "validate", "parameterized",
    "prepared", "traversal", "encryption", "encrypt", "tls", "https", "idor", "admin", "role",
    "roles", "aria", "wcag", "accessibility", "accessible", "contrast", "focus", "keyboard",
    "label", "labels", "alt", "media", "query", "queries", "viewport", "responsive",
    "semantic", "lighthouse", "axe", "localstorage", "storage", "fetch", "form", "forms",
    "endpoint", "rest", "sqlite", "sqlite3", "threading", "secret", "digest", "cursor",
    "transaction", "foreign", "index", "server", "http", "https", "url", "uri", "api",
    "callback", "handler", "route", "router", "middleware", "redirect", "header", "headers",
    "content-security-policy", "referrer-policy", "x-frame-options", "nosniff", "flex",
    "grid", "animation", "motion", "reduced-motion", "prefers-reduced-motion", "dialog",
    "modal", "dropdown", "menu", "toggle", "filter", "filters", "localstorage",
];

fn preflight_stop(term: &str) -> bool {
    PREFLIGHT_STOP.contains(&term)
}

fn preflight_strong(term: &str) -> bool {
    PREFLIGHT_STRONG.contains(&term)
}

/// Distinctiveness. A rare, unambiguous term is worth a citation on its own;
/// a common one needs a second match before preflight trusts a hit.
fn preflight_weight(term: &str) -> u32 {
    match term {
        "csrf" | "xsrf" | "xss" | "csp" | "cors" | "sqli" | "sql" | "injection" | "pbkdf2"
        | "hmac" | "idor" | "traversal" | "parameterized" | "prepared" | "httponly"
        | "samesite" | "nosniff" | "x-frame-options" | "content-security-policy" => 7,
        "hashing" | "hash" | "salt" | "session" | "cookie" | "escaping" | "sanitize"
        | "validation" | "rate" | "limiting" | "audit" | "accessibility" | "aria" | "wcag"
        | "contrast" | "keyboard" | "localstorage" | "focus" | "media" | "query"
        | "prefers-reduced-motion" | "accessible" => 6,
        "token" | "password" | "header" | "headers" | "login" | "logout" | "admin" | "role"
        | "auth" | "authentication" | "authorization" | "form" | "responsive" | "viewport"
        | "semantic" | "label" | "alt" | "fetch" | "sqlite" | "sqlite3" | "threading"
        | "secret" | "digest" | "cursor" | "transaction" | "foreign" | "index" | "server"
        | "http" | "https" | "url" | "endpoint" | "redirect" | "menu" | "toggle"
        | "filter" | "storage" | "dialog" | "modal" | "dropdown" | "grid" | "flex"
        | "animation" | "motion" | "escape" | "validate" | "queries" | "referrer-policy"
        | "api" | "rest" | "route" | "router"
        | "handler" | "callback" | "middleware" | "forms" | "labels" | "lighthouse" | "axe"
        | "static" | "template" => 5,
        _ if preflight_strong(term) => 4,
        _ => 0,
    }
}

/// Normalize a candidate to the form most likely to appear in a doc.
fn preflight_stem(term: &str) -> String {
    let mut out = term.to_string();
    if out.len() > 4 && out.ends_with("ies") {
        out.truncate(out.len() - 3);
        out.push('y');
    } else if out.len() > 4 && out.ends_with("ses") {
        out.truncate(out.len() - 2);
    } else if out.len() > 3 && out.ends_with('s') && !out.ends_with("ss") && !out.ends_with("us")
        && !matches!(out.as_str(), "https" | "csp" | "xss" | "csrf" | "cors" | "class")
    {
        out.truncate(out.len() - 1);
    }
    out
}

fn preflight_concept(term: &str) -> String {
    let stem = preflight_stem(term);
    match stem.as_str() {
        "pbkdf2" | "hmac" | "hash" | "hashing" | "salt" | "sha256" | "password" => {
            "password-hashing".into()
        }
        "csrf" | "xsrf" | "token" => "csrf".into(),
        "xss" | "escaping" | "escape" | "sanitize" => "xss".into(),
        "sql" | "injection" | "sqli" | "parameterized" | "prepared" => "sql-injection".into(),
        "session" | "cookie" => "session".into(),
        "header" | "csp" | "httponly" | "samesite" | "nosniff" | "referrer-policy"
        | "x-frame-options" => "headers".into(),
        "aria" | "accessibility" | "accessible" | "wcag" | "contrast" | "keyboard" | "focus" => {
            "a11y".into()
        }
        "media" | "query" | "responsive" | "viewport" => "responsive".into(),
        "localstorage" | "storage" => "storage".into(),
        _ => stem,
    }
}

/// Pull 3-5 API/security terms out of a user prompt without a model.
fn preflight_terms(prompt: &str) -> (Vec<String>, bool) {
    let lower = prompt.to_ascii_lowercase();
    let mut strong_phrase = false;
    let phrases: &[(&str, &[&str])] = &[
        ("sql injection", &["sql", "injection"]),
        ("cross-site scripting", &["xss"]),
        ("cross site scripting", &["xss"]),
        ("content security policy", &["csp"]),
        ("path traversal", &["traversal"]),
        ("rate limit", &["rate", "limiting"]),
        ("security header", &["header"]),
        ("session cookie", &["cookie"]),
        ("password hash", &["password", "hashing"]),
        ("audit log", &["audit"]),
        ("accessibility", &["accessibility"]),
        ("media quer", &["media", "query"]),
        ("focus visible", &["focus"]),
        ("color contrast", &["contrast"]),
        ("parameterized sql", &["parameterized"]),
        ("prepared statement", &["prepared"]),
        ("localstorage", &["localstorage"]),
        ("local storage", &["localstorage"]),
    ];

    let mut weighted: Vec<(u32, usize, String, String)> = Vec::new();
    let mut add = |term: &str, weight: u32, order: usize| {
        let stem = preflight_stem(term);
        if stem.len() < 3 || preflight_stop(&stem) {
            return;
        }
        let concept = preflight_concept(&stem);
        if let Some(slot) = weighted.iter_mut().find(|(_, _, _, c)| *c == concept) {
            if weight > slot.0 {
                slot.0 = weight;
                slot.1 = order;
                slot.2 = stem;
            }
        } else {
            weighted.push((weight, order, stem, concept));
        }
    };

    for (i, (phrase, terms)) in phrases.iter().enumerate() {
        if lower.contains(phrase) {
            strong_phrase = true;
            for term in *terms {
                add(term, preflight_weight(term).max(6), i);
            }
        }
    }

    let mut order = 100;
    for raw in prompt.split(|c: char| {
        !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ':' || c == '#')
    }) {
        let token = raw.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ':' || c == '#')
        });
        if token.len() < 3 || token.len() > 40 {
            continue;
        }
        let lower_token = token.to_ascii_lowercase();
        if lower_token.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if preflight_stop(&lower_token) {
            continue;
        }
        let technical = token.chars().any(|c| c.is_ascii_uppercase())
            || token.contains('_')
            || token.contains('.')
            || token.contains(':')
            || token.contains('#');
        let strong_term = preflight_strong(&lower_token) || preflight_strong(&preflight_stem(&lower_token));
        let weight = if strong_term {
            preflight_weight(&preflight_stem(&lower_token)).max(preflight_weight(&lower_token)).max(4)
        } else if technical {
            3
        } else if token.len() >= 6 {
            1
        } else {
            0
        };
        if weight > 0 {
            add(&lower_token, weight, order);
        }
        order += 1;
    }

    // Keep the strongest five concepts, then restore reading order.
    weighted.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    weighted.truncate(5);
    weighted.sort_by_key(|(_, order, _, _)| *order);
    let strong = strong_phrase
        || weighted
            .iter()
            .any(|(w, _, t, _)| *w >= 3 && preflight_strong(t));
    let terms = weighted.into_iter().map(|(_, _, t, _)| t).collect();
    (terms, strong)
}

fn clip_chars(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push_str(" ...");
    }
    out
}

/// Cheap check before loading the 345 MB index: does this prompt name enough
/// API/security vocabulary that the hub could help? A poem or a shell task
/// never pays the index load.
pub fn preflight_wanted(prompt: &str) -> bool {
    let (terms, strong) = preflight_terms(prompt);
    terms.len() >= 3 && strong
}

impl DocsIndex {
    pub fn default_dir() -> PathBuf {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        Path::new(&base).join("llm-client").join("docs")
    }

    pub fn load_default() -> DocsIndex {
        let dir = Self::default_dir();
        let mut paths = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir()
                    && path.join("manifest.json").is_file()
                    && path.join("docs.jsonl").is_file()
                {
                    paths.push(path);
                }
            }
        }
        Self::load_paths(&paths)
    }

    pub fn has_packs() -> bool {
        let dir = Self::default_dir();
        fs::read_dir(dir)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    let path = entry.path();
                    path.is_dir()
                        && path.join("manifest.json").is_file()
                        && path.join("docs.jsonl").is_file()
                })
            })
            .unwrap_or(false)
    }

    pub fn load_paths(paths: &[PathBuf]) -> DocsIndex {
        let mut index = DocsIndex::default();
        for path in paths {
            if let Err(e) = index.load_pack(path) {
                eprintln!("docs: skip {}: {e}", path.display());
            }
        }
        index.finish();
        index
    }

    fn load_pack(&mut self, dir: &Path) -> Result<(), String> {
        let manifest_raw = fs::read_to_string(dir.join("manifest.json"))
            .map_err(|e| format!("manifest: {e}"))?;
        let manifest_raw = manifest_raw.trim_start_matches('\u{feff}');
        let manifest: Manifest =
            serde_json::from_str(manifest_raw).map_err(|e| format!("manifest JSON: {e}"))?;
        if manifest.id.trim().is_empty() {
            return Err("manifest has no id".into());
        }
        let docs_raw = fs::read_to_string(dir.join("docs.jsonl"))
            .map_err(|e| format!("docs.jsonl: {e}"))?;
        let mut count = 0usize;
        for line in docs_raw.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let Ok(doc) = serde_json::from_str::<DocLine>(line) else {
                continue;
            };
            if doc.id.trim().is_empty() || doc.text.trim().is_empty() {
                continue;
            }
            let text: String = doc.text.chars().take(MAX_DOC_CHARS).collect();
            let terms = term_counts(&format!("{} {} {}", doc.title, doc.tags.join(" "), text));
            let len: u32 = terms.values().sum();
            self.docs.push(Doc {
                id: doc.id,
                title: doc.title,
                text,
                kind: doc.kind,
                source: doc.source,
                version: if doc.version.is_empty() {
                    manifest.version.clone()
                } else {
                    doc.version
                },
                pack: manifest.id.clone(),
                tags: doc.tags,
                terms,
                len,
            });
            count += 1;
            if count >= MAX_DOCS_PER_PACK {
                break;
            }
        }
        let mut m = manifest;
        if m.items == 0 {
            m.items = count;
        }
        self.manifests.push(m);
        Ok(())
    }

    fn finish(&mut self) {
        let mut total = 0u64;
        for doc in &self.docs {
            total += doc.len as u64;
            for term in doc.terms.keys() {
                *self.df.entry(term.clone()).or_insert(0) += 1;
            }
        }
        self.avg_len = if self.docs.is_empty() {
            0.0
        } else {
            total as f64 / self.docs.len() as f64
        };
    }

    pub fn available(&self) -> bool {
        !self.docs.is_empty()
    }

    pub fn search(&self, query: &str, scope: Option<&str>, k: usize) -> Vec<SearchHit> {
        let qterms: Vec<String> = {
            let mut seen = HashSet::new();
            terms(query)
                .into_iter()
                .filter(|t| seen.insert(t.clone()))
                .collect()
        };
        if qterms.is_empty() || self.docs.is_empty() {
            return Vec::new();
        }
        let k = k.clamp(1, 20);
        let n = self.docs.len() as f64;
        let k1 = 1.2;
        let b = 0.75;
        let mut hits: Vec<(f64, usize)> = Vec::new();
        let scope = scope.map(|s| s.to_ascii_lowercase());
        for (i, doc) in self.docs.iter().enumerate() {
            if let Some(scope) = &scope {
                if !doc.pack.to_ascii_lowercase().contains(scope)
                    && !doc.id.to_ascii_lowercase().contains(scope)
                {
                    continue;
                }
            }
            let mut score = 0.0;
            let mut matched = 0usize;
            for term in &qterms {
                let Some(&tf) = doc.terms.get(term) else {
                    continue;
                };
                matched += 1;
                let df = *self.df.get(term).unwrap_or(&0) as f64;
                let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
                let denom = tf as f64 + k1 * (1.0 - b + b * doc.len as f64 / self.avg_len);
                score += idf * (tf as f64 * (k1 + 1.0)) / denom;
            }
            if score == 0.0 {
                continue;
            }
            score *= 1.0 + 0.5 * (matched as f64 / qterms.len() as f64);
            let title = doc.title.to_ascii_lowercase();
            let tags = doc.tags.join(" ").to_ascii_lowercase();
            for term in &qterms {
                if title.contains(term) {
                    score *= 1.35;
                }
                if tags.contains(term) {
                    score *= 1.15;
                }
            }
            let qlower = query.trim().to_ascii_lowercase();
            let idlower = doc.id.to_ascii_lowercase();
            let first = query
                .split(|c: char| c == '.' || c == ' ' || c == '#' || c == '(')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if !first.is_empty()
                && (title.starts_with(&first)
                    || idlower.contains(&format!("/{first}"))
                    || idlower.ends_with(&format!("/{first}")))
            {
                score *= 1.4;
            }
            if qlower.len() > 2 && (title.contains(&qlower) || idlower.contains(&qlower)) {
                score += 3.0;
            }
            if title == qlower {
                score += 4.0;
            }
            hits.push((score, i));
        }
        hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        hits.truncate(k);
        hits.into_iter()
            .map(|(score, i)| {
                let doc = &self.docs[i];
                SearchHit {
                    id: doc.id.clone(),
                    title: doc.title.clone(),
                    source: doc.source.clone(),
                    version: doc.version.clone(),
                    pack: doc.pack.clone(),
                    kind: doc.kind.clone(),
                    score,
                    snippet: snippet(&doc.text, query),
                }
            })
            .collect()
    }

    /// BM25 retrieval for the first agent turn. Returns `None` when the prompt
    /// has no strong API/security terms or the local packs have no confident
    /// match, so an unrelated task is not padded with documentation.
    pub fn preflight(&self, prompt: &str, budget: usize) -> Option<Preflight> {
        if self.docs.is_empty() {
            return None;
        }
        let (terms, strong) = preflight_terms(prompt);
        if terms.len() < 3 || !strong {
            return None;
        }
        let mut candidates: Vec<(String, PreflightHit, f64, usize, Vec<String>)> = Vec::new();
        for term in &terms {
            // Guideline packs answer "what should this do"; the general docs
            // answer "what does this API do". Prefer the guideline pack when it
            // has a match, but keep the general hit as a fallback.
            for (scoped, boost) in [(true, 1.3f64), (false, 1.0f64)] {
                let scope = if scoped { Some("quality") } else { None };
                for (rank, hit) in self.search(term, scope, 3).into_iter().enumerate() {
                    let base = hit.id.split('#').next().unwrap_or(&hit.id).to_string();
                    let key = hit.pack.clone() + ":" + &base;
                    let rank_score = (3 - rank) as f64 * boost;
                    if let Some(slot) = candidates.iter_mut().find(|(k, _, _, _, _)| *k == key) {
                        slot.2 += rank_score;
                        slot.3 = slot.3.min(rank);
                        if !slot.4.iter().any(|t| t == term) {
                            slot.4.push(term.clone());
                        }
                    } else {
                        candidates.push((
                            key,
                            PreflightHit {
                                id: hit.id,
                                title: hit.title,
                                pack: hit.pack,
                                source: hit.source,
                                version: hit.version,
                                snippet: hit.snippet,
                                matched: 0,
                            },
                            rank_score,
                            rank,
                            vec![term.clone()],
                        ));
                    }
                }
            }
        }
        for (_, hit, _, _, matched) in &mut candidates {
            hit.matched = matched.len();
        }
        candidates.retain(|(_, _, _, _, matched)| {
            let best = matched
                .iter()
                .map(|term| preflight_weight(term))
                .max()
                .unwrap_or(0);
            matched.len() >= 2 || (matched.len() == 1 && best >= 6)
        });
        if candidates.len() < 2 {
            return None;
        }
        // Prefer entries named after a query term, then breadth of matches, then
        // the curated quality packs when the request is a security/design task.
        candidates.sort_by(|a, b| {
            let named = |hit: &PreflightHit| {
                let title = hit.title.to_ascii_lowercase();
                let id = hit.id.to_ascii_lowercase();
                terms
                    .iter()
                    .filter(|term| title.contains(term.as_str()))
                    .count() as f64
                    * 6.0
                    + terms
                        .iter()
                        .filter(|term| id.contains(term.as_str()))
                        .count() as f64
                        * 4.0
            };
            let score = |hit: &PreflightHit, sum: f64| {
                hit.matched as f64 * 10.0
                    + named(hit)
                    + if hit.pack.starts_with("quality") { 8.0 } else { 0.0 }
                    + sum
            };
            score(&b.1, b.2)
                .partial_cmp(&score(&a.1, a.2))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // One entry per requested term first, so a broad BM25 score cannot fill
        // the whole block with four sections of the same document.
        let mut accepted: Vec<PreflightHit> = Vec::new();
        let mut used: HashSet<String> = HashSet::new();
        for term in &terms {
            if accepted.len() >= 5 {
                break;
            }
            let pick = candidates
                .iter()
                .find(|(_, hit, _, _, matched)| {
                    matched.iter().any(|t| t == term)
                        && !used.contains(hit.id.split('#').next().unwrap_or(&hit.id))
                })
                .map(|(_, hit, _, _, _)| hit.clone());
            if let Some(hit) = pick {
                let base = hit.id.split('#').next().unwrap_or(&hit.id).to_string();
                used.insert(base);
                accepted.push(hit);
            }
        }
        for (_, hit, _, _, _) in &candidates {
            if accepted.len() >= 5 {
                break;
            }
            let base = hit.id.split('#').next().unwrap_or(&hit.id);
            if used.insert(base.to_string()) {
                accepted.push(hit.clone());
            }
        }

        let budget = budget.max(900);
        let header = format!(
            "Local hub preflight - auto-retrieved from local documentation packs for: {}.\n",
            terms.join(", ")
        );
        let footer = "\nReference material only. Cite every claim it supports as [pack:doc-id]; \
                      when it does not cover something, say so instead of guessing.\n";
        let room = budget
            .saturating_sub(header.chars().count() + footer.chars().count())
            / accepted.len();
        let mut text = header;
        for (i, hit) in accepted.iter().enumerate() {
            let meta = format!(
                "{}. [{}] {} ({})\n   id: {}\n   source: {} version: {}\n   ",
                i + 1,
                hit.pack,
                hit.title,
                if hit.matched > 2 { "strong match" } else { "match" },
                hit.id,
                hit.source,
                hit.version
            );
            let snippet_room = room.saturating_sub(meta.chars().count()).max(80);
            text.push_str(&meta);
            text.push_str(&clip_chars(&hit.snippet, snippet_room));
            text.push('\n');
        }
        text.push_str(footer);
        if text.chars().count() > budget {
            text = text.chars().take(budget).collect();
        }
        Some(Preflight {
            terms,
            hits: accepted,
            text,
        })
    }

    pub fn read(&self, id: &str, offset: usize, limit: usize) -> Result<String, String> {
        let Some(doc) = self.docs.iter().find(|d| d.id == id) else {
            return Err(format!("no doc with id {id}"));
        };
        let lines: Vec<&str> = doc.text.lines().collect();
        if lines.is_empty() {
            return Ok(format!("{} (empty)", doc.title));
        }
        let start = offset.clamp(1, lines.len());
        let end = (start + limit.clamp(1, MAX_TEXT / 40)).min(lines.len() + 1);
        let mut out = format!(
            "{} [{} {}]\nsource: {}\npack: {} version: {}\n\n",
            doc.title, doc.kind, doc.id, doc.source, doc.pack, doc.version
        );
        for (i, line) in lines[start - 1..end - 1].iter().enumerate() {
            out.push_str(&format!("{:05}| {}\n", start + i, line));
        }
        if end <= lines.len() {
            out.push_str(&format!(
                "(lines {}-{} of {})\n",
                start,
                end - 1,
                lines.len()
            ));
        }
        Ok(out)
    }

    pub fn source_list(&self) -> String {
        if self.manifests.is_empty() {
            return "no documentation packs are installed".into();
        }
        let mut out = String::from("Documentation packs:\n");
        for m in &self.manifests {
            out.push_str(&format!(
                "- {} — {} ({}, {} docs, {})\n",
                m.id,
                m.title,
                m.version,
                m.items,
                if m.kind.is_empty() { "pack" } else { &m.kind }
            ));
        }
        out
    }
}

static DEFAULT: OnceLock<DocsIndex> = OnceLock::new();

/// Load the app-data packs once per process. Packs are static for a session;
/// an update requires an app restart.
pub fn cached_default() -> &'static DocsIndex {
    DEFAULT.get_or_init(DocsIndex::load_default)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("manifest.json"),
            r#"{"id":"blender-test","title":"Blender Test","version":"5.2","kind":"generate","smoke":["bound_box"]}"#,
        )
        .unwrap();
        let docs = [
            r#"{"id":"blender-test/Object.bound_box","title":"Object.bound_box","text":"Object.bound_box is an array of eight object-space bounding-box corners.","kind":"property","source":"bpy.types","tags":["bpy","Object"]}"#,
            r#"{"id":"blender-test/addon_keymap_register","title":"addon_keymap_register","text":"addon_keymap_register(keymap_data) expects keymap items to be three-tuples in Blender 5.2.","kind":"function","source":"bpy_extras.keyconfig_utils","tags":["keymap"]}"#,
        ];
        fs::write(dir.join("docs.jsonl"), docs.join("\n") + "\n").unwrap();
    }

    #[test]
    fn loads_searches_and_reads_a_pack() {
        let dir = std::env::temp_dir().join(format!("docs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        pack(&dir);
        let index = DocsIndex::load_paths(&[dir.clone()]);
        assert!(index.available());
        assert_eq!(index.docs.len(), 2);
        let hits = index.search("Object.bound_box", None, 3);
        assert!(!hits.is_empty(), "no hit");
        assert!(hits[0].id.contains("bound_box"));
        assert!(hits[0].source.contains("bpy.types"));
        let key = index.search("addon_keymap_register", None, 3);
        assert!(key.iter().any(|h| h.id.contains("keymap")));
        let read = index
            .read("blender-test/Object.bound_box", 1, 10)
            .unwrap();
        assert!(read.contains("00001| Object.bound_box"));
        assert!(index.source_list().contains("blender-test"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scope_filters_and_unknown_ids_fail() {
        let dir = std::env::temp_dir().join(format!("docs-scope-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        pack(&dir);
        let index = DocsIndex::load_paths(&[dir.clone()]);
        assert!(index.search("bound_box", Some("other"), 3).is_empty());
        assert!(index.read("missing", 1, 10).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    fn security_pack(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("manifest.json"),
            r#"{"id":"quality-core","title":"Quality Core","version":"2026.1","kind":"guideline"}"#,
        )
        .unwrap();
        let docs = [
            r#"{"id":"quality-core/csrf","title":"Cross-Site Request Forgery","text":"CSRF tokens must be unpredictable and tied to the user session. Reject a POST whose CSRF token is missing or invalid with 403. SameSite=Strict cookies also limit cross-site form posts.","kind":"guideline","source":"OWASP ASVS","tags":["csrf","session","post"]}"#,
            r#"{"id":"quality-core/pbkdf2","title":"PBKDF2 password hashing","text":"PBKDF2-HMAC with a per-user random salt and at least 200000 iterations stores passwords safely. Compare the derived digest in constant time and never log the password or session cookie.","kind":"guideline","source":"OWASP Password Storage","tags":["pbkdf2","password","salt"]}"#,
            r#"{"id":"quality-core/sqli","title":"SQL injection","text":"Use parameterized SQL statements for every query. A string-built query with user input allows SQL injection; validate income and household size server-side as well.","kind":"guideline","source":"OWASP Top 10","tags":["sql","injection","database"]}"#,
            r#"{"id":"quality-core/xss","title":"Cross Site Scripting","text":"Escape all user content for the HTML context. Never assign untrusted values to innerHTML. A stored XSS payload in notes or full name must appear escaped in the dashboard and admin view.","kind":"guideline","source":"OWASP Top 10","tags":["xss","escape","html"]}"#,
            r#"{"id":"quality-core/headers","title":"Security headers","text":"Send Content-Security-Policy without unsafe-inline script, X-Content-Type-Options: nosniff, X-Frame-Options: DENY and Referrer-Policy: no-referrer on every response.","kind":"guideline","source":"OWASP Secure Headers","tags":["csp","headers"]}"#,
        ];
        fs::write(dir.join("docs.jsonl"), docs.join("\n") + "\n").unwrap();
    }

    #[test]
    fn preflight_finds_security_docs_for_a_security_prompt() {
        let dir = std::env::temp_dir().join(format!("docs-preflight-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        security_pack(&dir);
        let index = DocsIndex::load_paths(&[dir.clone()]);
        let prompt = "Build a benefits portal. Every POST needs a CSRF token; passwords use \
                      PBKDF2 with a salt; use parameterized SQL and escape user content to stop \
                      stored XSS. Send security headers and a session cookie.";
        let pre = index.preflight(prompt, 2800).expect("preflight");
        assert!(pre.terms.len() >= 3, "terms: {:?}", pre.terms);
        assert!(!pre.hits.is_empty());
        assert!(pre.text.starts_with("Local hub preflight"));
        assert!(pre.text.contains("id: quality-core/"));
        assert!(pre.text.contains("source: "));
        assert!(pre.text.chars().count() <= 2800);
        assert!(pre.marker().contains("quality-core"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preflight_skips_prompts_with_no_api_or_security_terms() {
        let dir = std::env::temp_dir().join(format!("docs-skip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        security_pack(&dir);
        let index = DocsIndex::load_paths(&[dir.clone()]);
        assert!(index
            .preflight("Write a short poem about the sea and the moon.", 2800)
            .is_none());
        assert!(index.preflight("", 2800).is_none());
        assert!(!preflight_wanted("Write a short poem about the sea and the moon."));
        assert!(preflight_wanted(
            "Use parameterized SQL, escape XSS, and reject a bad CSRF token."
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preflight_respects_the_character_budget() {
        let dir = std::env::temp_dir().join(format!("docs-budget-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        security_pack(&dir);
        let index = DocsIndex::load_paths(&[dir.clone()]);
        let pre = index
            .preflight("csrf pbkdf2 sql injection xss security headers", 1200)
            .expect("preflight");
        assert!(pre.text.chars().count() <= 1200, "{} chars", pre.text.len());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn real_blender_pack_smoke() {
        let index = DocsIndex::load_default();
        assert!(index.available(), "install a Blender pack first");
        for query in ["Object.bound_box", "addon_keymap_register", "WorkSpaceTool"] {
            let hits = index.search(query, None, 3);
            assert!(!hits.is_empty(), "no hit for {query}");
            println!("{query}: {} -> {}", hits.len(), hits[0].id);
        }
    }

    #[test]
    #[ignore]
    fn real_project_pack_smoke() {
        let index = DocsIndex::load_default();
        if !index.manifests.iter().any(|m| m.id == "the-return") {
            println!("the-return pack not installed; skipped");
            return;
        }
        for query in ["MetallicRoughnessMaps", "top-down orthographic", "WetAsphalt"] {
            let hits = index.search(query, Some("the-return"), 3);
            assert!(!hits.is_empty(), "no hit for {query}");
            println!("{query}: {} -> {}", hits.len(), hits[0].id);
        }
    }

    #[test]
    #[ignore]
    fn real_preflight_smoke() {
        let started = std::time::Instant::now();
        let index = DocsIndex::load_default();
        let prompt = "Build a mock government benefits portal in this folder using Python 3 \
                      standard library and sqlite3 only. Every POST needs a CSRF token; passwords \
                      use PBKDF2-HMAC with a per-user salt; escape all user content to stop stored \
                      XSS; use parameterized SQL; send security headers and a session cookie.";
        let pre = index.preflight(prompt, 2800).expect("preflight hit");
        println!(
            "loaded {} docs in {:.1}s",
            index.docs.len(),
            started.elapsed().as_secs_f64()
        );
        println!("terms: {:?}", pre.terms);
        for hit in &pre.hits {
            println!(
                "{} [{}] {} matched {}",
                hit.id, hit.pack, hit.title, hit.matched
            );
        }
        println!("{} chars", pre.text.chars().count());
        assert!(pre.text.chars().count() <= 2800);
    }

    #[test]
    #[ignore]
    fn real_docs_coverage_smoke() {
        let index = DocsIndex::load_default();
        assert!(index.available(), "install documentation packs first");
        let cases = [
            ("Array.prototype.map", "devdocs-javascript"),
            ("interface", "devdocs-typescript"),
            ("fs.readFile", "devdocs-node"),
            ("flex", "devdocs-css"),
            ("canvas", "devdocs-html"),
            ("pathlib.Path", "devdocs-python"),
            ("fmt.Println", "devdocs-go"),
            ("malloc", "devdocs-c"),
            ("CREATE TABLE", "devdocs-sqlite"),
            ("set -e", "devdocs-bash"),
            ("git rebase", "devdocs-git"),
            ("Array#map", "devdocs-ruby"),
            ("SELECT", "devdocs-postgresql"),
            ("Object.bound_box", "blender-5.2"),
            ("Vec::push", "devdocs-rust"),
            ("std::vector", "devdocs-cpp"),
            ("PDO", "devdocs-php"),
            ("data class", "devdocs-kotlin"),
            ("useState", "devdocs-react"),
            ("defineComponent", "devdocs-vue"),
            ("@Component", "devdocs-angular"),
            ("models.Model", "devdocs-django"),
            ("Flask", "devdocs-flask"),
            ("$state", "devdocs-svelte"),
            ("express.json", "devdocs-express"),
            ("string.format", "devdocs-lua"),
            ("defn", "devdocs-clojure"),
            ("@import", "devdocs-zig"),
            ("println", "devdocs-julia"),
            ("Enum.map", "devdocs-elixir"),
            ("List", "devdocs-scala"),
            ("data.frame", "devdocs-r"),
            ("List.map", "devdocs-ocaml"),
            ("echo", "devdocs-nim"),
            ("my", "devdocs-perl"),
            ("spawn", "devdocs-erlang"),
            ("Array", "devdocs-crystal"),
            ("Future", "devdocs-dart"),
            ("map", "devdocs-haskell"),
            ("String", "java-25"),
            ("CompletableFuture", "java-25"),
            ("async await", "csharp-dotnet"),
            ("LINQ", "csharp-dotnet"),
            ("Optional", "swift-book"),
            ("struct", "swift-book"),
            ("JFrame", "java-25"),
            ("Array", "swift-stdlib"),
            ("Get-ChildItem", "powershell"),
            ("subroutine", "fortran-gfortran"),
            ("PROCEDURE DIVISION", "cobol-gnucobol"),
            ("@interface", "objective-c-gnustep"),
            ("matrix", "octave"),
            ("MATLAB", "matlab-links"),
            ("SQL injection", "quality-core"),
            ("Cross Site Scripting", "quality-core"),
            ("Focus Visible", "quality-core"),
            ("performance budget", "quality-core"),
            ("input validation", "quality-core"),
            ("accessible name", "quality-web-design"),
            ("skip link", "quality-web-design"),
            ("media queries", "quality-web-design"),
            ("button component", "quality-web-design"),
        ];
        for (query, pack) in cases {
            let hits = index.search(query, Some(pack), 3);
            assert!(!hits.is_empty(), "no hit for {query} in {pack}");
            println!("{query} [{pack}]: {}", hits[0].id);
        }
    }
}
