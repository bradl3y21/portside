//! Web search for the `/search` command.
//!
//! Default is DuckDuckGo's HTML endpoint: no key, no JSON API, but the markup is
//! stable enough. If `SEARXNG_URL` is set, that instance's JSON API is used
//! instead. Both return the same shape, so swapping in a paid API later only
//! touches this file.

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

impl Hit {
    /// Compact block handed to the model. Snippets are trimmed: prompt
    /// processing is the expensive part on this hardware.
    pub fn as_prompt_block(&self, n: usize) -> String {
        let snip: String = self.snippet.trim().chars().take(200).collect();
        format!("{n}. {}\n   {}\n   {}\n", self.title.trim(), self.url.trim(), snip)
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(20))
        .build()
}

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                  Chrome/131.0 Safari/537.36";

/// Readable text from an HTML document: scripts/styles/comments dropped, block
/// tags turned into line breaks, entities decoded, whitespace collapsed.
/// Remove every `<tag ...> ... </tag>` block.
fn drop_block(s: &str, tag: &str) -> String {
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}>");
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(i) = lower.find(&open_pat) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let after_lower = after.to_ascii_lowercase();
        let Some(j) = after_lower.find(&close_pat) else {
            // Unterminated block: keep the text rather than truncating the page.
            out.push_str(after);
            break;
        };
        rest = &after[j + close_pat.len()..];
    }
    out
}

/// The first `<tag ...> ... </tag>` block, if the page has one.
fn extract_block<'a>(html: &'a str, tag: &str) -> Option<&'a str> {
    let lower = html.to_ascii_lowercase();
    let i = lower.find(&format!("<{tag}"))?;
    let j = lower[i..].find(&format!("</{tag}>"))?;
    Some(&html[i..i + j + tag.len() + 3])
}

fn html_to_text(html: &str) -> String {
    let mut html = html.to_string();
    for tag in ["script", "style", "noscript", "svg", "head"] {
        html = drop_block(&html, tag);
    }

    // comments
    while let Some(i) = html.find("<!--") {
        match html[i..].find("-->") {
            Some(j) => html.replace_range(i..i + j + 3, " "),
            None => {
                html.truncate(i);
                break;
            }
        }
    }

    // line breaks for block elements
    for t in [
        "</p>", "</div>", "</li>", "</tr>", "</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>",
        "</section>", "</article>", "</blockquote>", "<br>", "<br/>", "<br />",
    ] {
        html = html.replace(t, "\n");
    }
    html = html.replace("<li>", "\n- ");

    // strip the rest of the tags
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }

    let text = unescape(&out);
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            if lines.last().map(|x: &String| x.is_empty()).unwrap_or(true) {
                continue;
            }
            lines.push(String::new());
        } else {
            lines.push(l);
        }
    }
    lines.join("\n").trim().to_string()
}

/// Fetch a page and return readable text, capped.
pub fn fetch_page(url: &str, max_chars: usize) -> Result<String, String> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("only absolute http(s) URLs are supported".into());
    }
    let resp = agent()
        .get(url)
        .set("User-Agent", UA)
        .set("Accept", "text/html,text/plain;q=0.9,*/*;q=0.1")
        .call()
        .map_err(|e| format!("fetch: {e}"))?;
    let ct = resp
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    if !(ct.is_empty() || ct.contains("text/") || ct.contains("json") || ct.contains("xml")) {
        return Err(format!("unsupported content type: {ct}"));
    }
    let body = resp.into_string().map_err(|e| format!("fetch body: {e}"))?;
    let text = if ct.contains("html") {
        // Prefer the main content: navigation and language lists otherwise eat
        // the whole budget.
        let main = extract_block(&body, "main").or_else(|| extract_block(&body, "article"));
        html_to_text(main.unwrap_or(&body))
    } else {
        body.trim().to_string()
    };
    let mut out: String = text.chars().take(max_chars).collect();
    if out.chars().count() == max_chars {
        out.push_str("\n[truncated]");
    }
    if out.trim().is_empty() {
        return Err("page had no readable text".into());
    }
    Ok(out)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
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

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unescape(s: &str) -> String {
    let mut out = s
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ");
    // strip any remaining tags
    while let (Some(a), Some(b)) = (out.find('<'), out.find('>')) {
        if b > a {
            out.replace_range(a..=b, "");
        } else {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Search the web. `limit` results at most.
pub fn search(query: &str, limit: usize) -> Result<Vec<Hit>, String> {
    if let Ok(base) = std::env::var("SEARXNG_URL") {
        let base = base.trim().trim_end_matches('/');
        if !base.is_empty() {
            return searxng(base, query, limit);
        }
    }
    duckduckgo(query, limit)
}

fn searxng(base: &str, query: &str, limit: usize) -> Result<Vec<Hit>, String> {
    let url = format!("{base}/search?q={}&format=json", percent_encode(query));
    let body = agent()
        .get(&url)
        .set("Accept", "application/json")
        .call()
        .map_err(|e| format!("searxng: {e}"))?
        .into_string()
        .map_err(|e| format!("searxng body: {e}"))?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("searxng json: {e}"))?;
    let hits = v["results"]
        .as_array()
        .ok_or("searxng: no results array")?
        .iter()
        .take(limit)
        .map(|r| Hit {
            title: r["title"].as_str().unwrap_or("").to_string(),
            url: r["url"].as_str().unwrap_or("").to_string(),
            snippet: r["content"].as_str().unwrap_or("").to_string(),
        })
        .filter(|h| !h.url.is_empty())
        .collect();
    Ok(hits)
}

fn duckduckgo(query: &str, limit: usize) -> Result<Vec<Hit>, String> {
    let url = format!("https://html.duckduckgo.com/html/?q={}", percent_encode(query));
    let body = agent()
        .get(&url)
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/131.0 Safari/537.36",
        )
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
        .map_err(|e| format!("ddg: {e}"))?
        .into_string()
        .map_err(|e| format!("ddg body: {e}"))?;

    let mut hits = Vec::new();
    let mut rest = body.as_str();
    while hits.len() < limit {
        let Some(pos) = rest.find("class=\"result__a\"") else {
            break;
        };
        rest = &rest[pos..];
        // The href follows the class attribute, then the title up to </a>.
        let Some(h) = rest.find("href=\"") else { break };
        let after = &rest[h + 6..];
        let Some(q) = after.find('"') else { break };
        let href = &after[..q];
        let Some(t0) = after.find('>') else { break };
        let after_tag = &after[t0 + 1..];
        let Some(t1) = after_tag.find("</a>") else { break };
        let title = unescape(after_tag[..t1].trim());

        let url = if let Some(u) = href.split("uddg=").nth(1) {
            percent_decode(u.split('&').next().unwrap_or(u))
        } else if href.starts_with("//") {
            format!("https:{}", href)
        } else {
            href.to_string()
        };

        // Snippet sits after the link, inside the same result block.
        let tail = &after_tag[t1..];
        let snippet = match tail.find("result__snippet") {
            Some(s) => {
                let after = &tail[s..];
                let after = &after[after.find('>').map(|i| i + 1).unwrap_or(0)..];
                let end = after
                    .find("</a>")
                    .or_else(|| after.find("</div>"))
                    .unwrap_or(after.len().min(400));
                unescape(&after[..end])
            }
            None => String::new(),
        };

        if !url.is_empty() && !title.is_empty() {
            hits.push(Hit {
                title,
                url,
                snippet,
            });
        }
        rest = tail;
    }

    if hits.is_empty() {
        return Err("search returned nothing (DuckDuckGo may be rate limiting)".into());
    }
    Ok(hits)
}
