//! Hugging Face Hub: search, file listing, resolve URLs.

use serde::Deserialize;
use std::time::Duration;

const BASE: &str = "https://huggingface.co";

#[derive(Debug, Clone, Deserialize)]
pub struct ModelHit {
    pub id: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub likes: u64,
    #[serde(default)]
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Lfs {
    pub oid: String,
}

#[derive(Debug, Clone, Deserialize)]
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
