//! BitTorrent index search: Knaben (Globe + categories) and Torrents-CSV.
//!
//! Metadata only: names, sizes, seeds and info hashes. Nothing is downloaded.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::util;

#[derive(Debug, Clone, Serialize)]
pub struct Torrent {
    pub title: String,
    pub size: u64,
    pub seeders: u64,
    pub peers: u64,
    pub category: String,
    pub hash: Option<String>,
    pub details: Option<String>,
    pub magnet: Option<String>,
    pub source: String,
}

impl Torrent {
    /// Compact line handed to the model.
    pub fn as_prompt_line(&self, n: usize) -> String {
        let mut s = format!(
            "{n}. {} | {} | {} seeders | {} | {}",
            self.title.trim(),
            util::human_bytes(self.size),
            self.seeders,
            self.category,
            self.source
        );
        if let Some(h) = &self.hash {
            s.push_str(&format!(" | hash {h}"));
        }
        s.push('\n');
        s
    }

    /// Line shown in the transcript.
    pub fn as_ui_line(&self, n: usize) -> String {
        format!(
            "{}. {} - {}, {} seeders [{}] ({})\n",
            n,
            self.title.trim(),
            util::human_bytes(self.size),
            self.seeders,
            self.category,
            self.source
        )
    }
}

/// Knaben category ids for our coarse buckets. `None` means "search everything".
fn knaben_categories(category: &str) -> Option<&'static [u64]> {
    match category.to_ascii_lowercase().as_str() {
        "books" | "book" | "ebooks" => Some(&[9_000_000]),
        "games" | "game" => Some(&[4_001_000]),
        "software" | "apps" | "applications" => Some(&[4_000_000]),
        "movies" | "movie" | "film" => Some(&[3_000_000]),
        "tv" | "series" => Some(&[2_000_000]),
        "music" | "audio" => Some(&[1_000_000]),
        _ => None,
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(20))
        .build()
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Search every applicable index, merge, dedupe, best-seeded first.
pub fn search(query: &str, category: &str, limit: usize) -> Result<Vec<Torrent>, String> {
    if query.trim().is_empty() {
        return Err("empty query".into());
    }
    let cats = knaben_categories(category);
    let mut out: Vec<Torrent> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    match knaben(query, cats, limit) {
        Ok(mut v) => out.append(&mut v),
        Err(e) => errors.push(e),
    }
    // Torrents-CSV has no category metadata, so it only joins unfiltered searches.
    if cats.is_none() {
        match torrents_csv(query, limit) {
            Ok(mut v) => out.append(&mut v),
            Err(e) => errors.push(e),
        }
    }

    // Dedupe by info hash (or title when a source has no hash).
    out.sort_by(|a, b| {
        b.seeders
            .cmp(&a.seeders)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    out.dedup_by(|a, b| match (&a.hash, &b.hash) {
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        _ => a.title.to_lowercase() == b.title.to_lowercase(),
    });
    out.truncate(limit.clamp(1, 20));

    if out.is_empty() {
        return Err(if errors.is_empty() {
            format!("no torrents found for \"{query}\"")
        } else {
            errors.join("; ")
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- Knaben

#[derive(Deserialize)]
struct KnabenResponse {
    #[serde(default)]
    hits: Vec<KnabenHit>,
}

#[derive(Deserialize)]
struct KnabenHit {
    #[serde(default)]
    title: String,
    #[serde(default)]
    bytes: u64,
    #[serde(default)]
    seeders: u64,
    #[serde(default)]
    peers: u64,
    #[serde(default)]
    category: String,
    #[serde(default)]
    hash: Option<String>,
    #[serde(default)]
    details: Option<String>,
    #[serde(default, rename = "magnetUrl")]
    magnet: Option<String>,
}

fn knaben(query: &str, cats: Option<&[u64]>, limit: usize) -> Result<Vec<Torrent>, String> {
    let first = knaben_api(query, cats, limit)?;
    // Percentage search is an all-terms match; a phrase like "ubuntu 24.04"
    // returns almost nothing. Retry with the longest word when thin or dead.
    let alive = first.iter().take(3).any(|h| h.seeders > 0);
    if first.len() >= 3 && alive {
        return Ok(first);
    }
    let longest = query
        .split_whitespace()
        .max_by_key(|w| w.chars().count())
        .unwrap_or(query)
        .trim();
    if longest != query.trim() && longest.chars().count() >= 3 {
        if let Ok(more) = knaben_api(longest, cats, limit) {
            if more.len() > first.len() {
                return Ok(more);
            }
        }
    }
    Ok(first)
}

fn knaben_api(query: &str, cats: Option<&[u64]>, limit: usize) -> Result<Vec<Torrent>, String> {
    let mut body = serde_json::json!({
        "search_type": "100%",
        "search_field": "title",
        "query": query,
        "order_by": "seeders",
        "order_direction": "desc",
        "from": 0,
        "size": limit.clamp(1, 20),
        "hide_unsafe": true,
        "hide_xxx": true,
    });
    if let Some(cats) = cats {
        body["categories"] = serde_json::json!(cats);
    }

    let text = match agent()
        .post("https://api.knaben.org/v1")
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", "llm-client/0.1")
        .send_string(&body.to_string())
    {
        Ok(r) => r.into_string().map_err(|e| format!("knaben body: {e}"))?,
        Err(ureq::Error::Status(code, r)) => {
            let t = r.into_string().unwrap_or_default();
            return Err(format!(
                "knaben HTTP {code}: {}",
                t.chars().take(160).collect::<String>()
            ));
        }
        Err(e) => return Err(format!("knaben: {e}")),
    };
    let resp: KnabenResponse =
        serde_json::from_str(&text).map_err(|e| format!("knaben json: {e}"))?;

    Ok(resp
        .hits
        .into_iter()
        .filter(|h| !h.title.is_empty())
        .map(|h| Torrent {
            title: h.title,
            size: h.bytes,
            seeders: h.seeders,
            peers: h.peers,
            category: if h.category.is_empty() {
                "unknown".into()
            } else {
                h.category
            },
            hash: h.hash,
            details: h.details,
            magnet: h.magnet,
            source: "knaben".into(),
        })
        .collect())
}

// ---------------------------------------------------------- Torrents-CSV

#[derive(Deserialize)]
struct CsvResponse {
    #[serde(default)]
    torrents: Vec<CsvHit>,
}

#[derive(Deserialize)]
struct CsvHit {
    #[serde(default)]
    infohash: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default)]
    seeders: u64,
    #[serde(default)]
    leechers: u64,
}

fn torrents_csv(query: &str, limit: usize) -> Result<Vec<Torrent>, String> {
    let url = format!(
        "https://torrents-csv.com/service/search?q={}&size={}",
        encode(query),
        limit.clamp(1, 20)
    );
    let text = agent()
        .get(&url)
        .set("User-Agent", "llm-client/0.1")
        .call()
        .map_err(|e| format!("torrents-csv: {e}"))?
        .into_string()
        .map_err(|e| format!("torrents-csv body: {e}"))?;
    let resp: CsvResponse =
        serde_json::from_str(&text).map_err(|e| format!("torrents-csv json: {e}"))?;

    Ok(resp
        .torrents
        .into_iter()
        .filter(|h| !h.name.is_empty() && !h.infohash.is_empty())
        .map(|h| Torrent {
            magnet: Some(format!(
                "magnet:?xt=urn:btih:{}&dn={}",
                h.infohash,
                encode(&h.name)
            )),
            title: h.name,
            size: h.size_bytes,
            seeders: h.seeders,
            peers: h.leechers,
            category: "unknown".into(),
            hash: Some(h.infohash),
            details: None,
            source: "torrents-csv".into(),
        })
        .collect())
}
