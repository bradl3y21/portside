//! Hugging Face Hub: search, file listing, resolve URLs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const BASE: &str = "https://huggingface.co";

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
    match agent().get(url).call() {
        Ok(resp) => resp.into_string().map_err(|e| e.to_string()),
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
    Ok(info)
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
