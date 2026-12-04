//! Hugging Face Hub: search, file listing, resolve URLs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use regex::Regex;

const BASE: &str = "https://huggingface.co";

static TOKEN: OnceLock<Mutex<String>> = OnceLock::new();

fn token_slot() -> &'static Mutex<String> {
    TOKEN.get_or_init(|| Mutex::new(String::new()))
}

/// Set the Hub token used by API calls and downloads. An empty value restores
/// anonymous access. The environment remains a fallback for CLI use.
pub fn set_token(token: &str) {
    *token_slot().lock().unwrap() = token.trim().to_string();
}

pub fn token() -> Option<String> {
    let stored = token_slot().lock().unwrap().clone();
    let token = if stored.trim().is_empty() {
        std::env::var("HF_TOKEN")
            .or_else(|_| std::env::var("HUGGING_FACE_HUB_TOKEN"))
            .unwrap_or_default()
    } else {
        stored
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

pub fn auth_header() -> Option<String> {
    token().map(|token| format!("Bearer {token}"))
}

fn request(url: &str) -> ureq::Request {
    let req = agent().get(url);
    match auth_header() {
        Some(header) => req.set("Authorization", &header),
        None => req,
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelHit {
    pub id: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub likes: u64,
    #[serde(default, rename = "lastModified", alias = "last_modified")]
    pub last_modified: Option<String>,
}

/// The model card metadata the Models tab shows before a download. The Hub
/// keeps most of it in `cardData`; the shape varies by repo, so the card is
/// passed through as JSON and rendered defensively.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub likes: u64,
    #[serde(default, rename = "pipeline_tag")]
    pub pipeline_tag: Option<String>,
    #[serde(default, rename = "library_name")]
    pub library_name: Option<String>,
    #[serde(default, rename = "lastModified")]
    pub last_modified: Option<String>,
    #[serde(default, rename = "createdAt")]
    pub created_at: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, rename = "cardData")]
    pub card: Value,
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// README body, fetched separately from the API metadata.
    #[serde(default)]
    pub readme: String,
    /// Images referenced by the README or the repo card.
    #[serde(default)]
    pub images: Vec<String>,
    /// The Hub's gated value (false, true, "auto" or "manual").
    #[serde(default)]
    pub gated: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Lfs {
    pub oid: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RepoFile {
    #[serde(rename = "type")]
    pub kind: String,
    pub path: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub lfs: Option<Lfs>,
}

impl RepoFile {
    /// sha256 of the content when HF stores it as LFS, which covers every weight file.
    pub fn sha256(&self) -> Option<&str> {
        self.lfs.as_ref().map(|l| l.oid.as_str())
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent("llm-client/0.1")
        .build()
}

fn get_json(url: &str) -> Result<String, String> {
    match request(url).call() {
        Ok(resp) => resp.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(401 | 403, _)) => Err(format!(
            "HTTP {url} was denied; add a Hugging Face token in Settings for gated/private repos"
        )),
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code} for {url}")),
        Err(e) => Err(format!("{e} for {url}")),
    }
}

fn get_text(url: &str) -> Result<String, String> {
    match request(url).call() {
        Ok(resp) => resp.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(404, _)) => Ok(String::new()),
        Err(ureq::Error::Status(401 | 403, _)) => Err(format!(
            "HTTP {url} was denied; add a Hugging Face token in Settings for gated/private repos"
        )),
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code} for {url}")),
        Err(e) => Err(format!("{e} for {url}")),
    }
}

pub fn search(query: &str, limit: usize) -> Result<Vec<ModelHit>, String> {
    let url = format!(
        "{BASE}/api/models?search={}&filter=gguf&sort=downloads&direction=-1&limit={limit}",
        urlencode(query)
    );
    let body = get_json(&url)?;
    serde_json::from_str(&body).map_err(|e| format!("bad search response: {e}"))
}

pub fn files(repo: &str, rev: &str) -> Result<Vec<RepoFile>, String> {
    let url = format!("{BASE}/api/models/{repo}/tree/{rev}?recursive=true&blobs=true");
    let body = get_json(&url)?;
    serde_json::from_str(&body).map_err(|e| format!("bad tree response: {e}"))
}

pub fn download_url(repo: &str, rev: &str, path: &str) -> String {
    format!("{BASE}/{repo}/resolve/{rev}/{path}")
}

/// Model card metadata plus the author's Hub avatar. The avatar is the closest
/// stable "model emblem": a repo can ship its own image, but most GGUF repos do
/// not, while the author/organization avatar is always available.
pub fn model_info(repo: &str) -> Result<ModelInfo, String> {
    let body = get_json(&format!("{BASE}/api/models/{repo}"))?;
    let mut info: ModelInfo =
        serde_json::from_str(&body).map_err(|e| format!("bad model response: {e}"))?;
    if info.author.trim().is_empty() {
        info.author = repo.split('/').next().unwrap_or("").to_string();
    }
    info.avatar_url = avatar_url(&info.author);
    info.readme = readme(repo).unwrap_or_default();
    info.images = readme_images(repo, &info.readme);
    Ok(info)
}

fn readme(repo: &str) -> Result<String, String> {
    for rev in ["main", "master"] {
        let body = get_text(&format!("{BASE}/{repo}/resolve/{rev}/README.md"))?;
        if !body.trim().is_empty() {
            return Ok(strip_front_matter(&body).chars().take(24_000).collect());
        }
    }
    Ok(String::new())
}

fn strip_front_matter(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if !text.starts_with("---") {
        return text.to_string();
    }
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return text.to_string();
    }
    let mut body = String::new();
    let mut closed = false;
    for line in lines {
        if !closed {
            if line.trim() == "---" {
                closed = true;
            }
            continue;
        }
        body.push_str(line);
        body.push('\n');
    }
    if closed {
        body
    } else {
        text.to_string()
    }
}

fn resolve_image(repo: &str, raw: &str) -> Option<String> {
    let src = raw.trim().trim_matches(|c| c == '"' || c == '\'');
    if src.is_empty() || src.starts_with("data:") {
        return None;
    }
    if src.starts_with("https://") || src.starts_with("http://") {
        if src.contains("img.shields.io") {
            return None;
        }
        return Some(src.to_string());
    }
    if src.starts_with("//") {
        return Some(format!("https:{src}"));
    }
    let path = src.trim_start_matches('/');
    Some(format!("{BASE}/{repo}/resolve/main/{path}"))
}

fn readme_images(repo: &str, readme: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(markdown) = Regex::new(r#"!\[[^\]]*\]\(\s*([^)\s]+)"#) else {
        return out;
    };
    let Ok(html) = Regex::new(r#"(?i)<img[^>]+src=["']([^"']+)"#) else {
        return out;
    };
    for cap in markdown.captures_iter(readme) {
        if let Some(url) = cap.get(1).and_then(|m| resolve_image(repo, m.as_str())) {
            if !out.contains(&url) {
                out.push(url);
            }
        }
        if out.len() >= 4 {
            return out;
        }
    }
    for cap in html.captures_iter(readme) {
        if let Some(url) = cap.get(1).and_then(|m| resolve_image(repo, m.as_str())) {
            if !out.contains(&url) {
                out.push(url);
            }
        }
        if out.len() >= 4 {
            break;
        }
    }
    out
}

fn avatar_url(author: &str) -> Option<String> {
    let author = author.trim();
    if author.is_empty() {
        return None;
    }
    for kind in ["users", "organizations"] {
        let url = format!("{BASE}/api/{kind}/{author}/avatar");
        let Ok(body) = get_json(&url) else { continue };
        let Ok(value) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        if let Some(avatar) = value.get("avatarUrl").and_then(Value::as_str) {
            if !avatar.trim().is_empty() {
                return Some(avatar.to_string());
            }
        }
    }
    None
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_hit_accepts_the_hub_last_modified_key() {
        let hit: ModelHit = serde_json::from_str(
            r#"{"id":"bartowski/Qwen-GGUF","downloads":12,"likes":3,"lastModified":"2024-09-19T14:54:16.000Z"}"#,
        )
        .unwrap();
        assert_eq!(hit.id, "bartowski/Qwen-GGUF");
        assert_eq!(hit.last_modified.as_deref(), Some("2024-09-19T14:54:16.000Z"));
    }

    #[test]
    fn readme_front_matter_and_images_are_resolved() {
        let readme = strip_front_matter("---\nlicense: apache-2.0\n---\n# Model\n![shot](images/shot.png)\n<img src=\"docs/arch.png\">\n");
        assert!(readme.starts_with("# Model"));
        assert!(!readme.contains("license:"));
        let images = readme_images("acme/model", &readme);
        assert!(images.contains(&format!("{BASE}/acme/model/resolve/main/images/shot.png")));
        assert!(images.contains(&format!("{BASE}/acme/model/resolve/main/docs/arch.png")));
        let badges = readme_images("acme/model", "![b](https://img.shields.io/badge/x)");
        assert!(badges.is_empty());
    }

    #[test]
    fn token_sets_the_bearer_header() {
        set_token("hf_test_token");
        assert_eq!(auth_header().as_deref(), Some("Bearer hf_test_token"));
        set_token("");
        assert!(auth_header().is_none());
    }

    #[test]
    fn model_info_keeps_the_card_metadata() {
        let info: ModelInfo = serde_json::from_str(
            r#"{"id":"bartowski/Qwen-GGUF","author":"bartowski","downloads":7,"likes":2,"tags":["gguf"],"cardData":{"license":"apache-2.0","base_model":"Qwen/Qwen"}}"#,
        )
        .unwrap();
        assert_eq!(info.author, "bartowski");
        assert_eq!(info.card["license"], "apache-2.0");
        assert_eq!(info.card["base_model"], "Qwen/Qwen");
    }
}
