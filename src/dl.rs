//! Resumable downloads from the Hugging Face CDN, with sha256 verification.

use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::{hf, util};

pub struct Outcome {
    pub path: PathBuf,
    pub bytes: u64,
    pub resumed_from: u64,
    pub verified: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
    pub speed: f64,
    pub eta: f64,
    pub elapsed: f64,
    pub final_sample: bool,
}

/// Download repo/path into dest_dir/repo/path, resuming a `.part` file when
/// present. `on_progress` runs on the downloading thread; the web UI forwards it
/// to the event loop, while the CLI prints it.
pub fn fetch_with<F>(
    repo: &str,
    rev: &str,
    path: &str,
    dest_dir: &Path,
    expected_sha: Option<&str>,
    verify: bool,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<Outcome, String>
where
    F: FnMut(Progress),
{
    let dest = dest_dir.join(repo).join(path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let partial = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));

    let url = hf::download_url(repo, rev, path);

    let mut start = match fs::metadata(&partial) {
        Ok(m) => m.len(),
        Err(_) => 0,
    };
    let resumed_from = start;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .user_agent("llm-client/0.1")
        .build();

    let mut req = agent.get(&url);
    if let Some(header) = hf::auth_header() {
        req = req.set("Authorization", &header);
    }
    if start > 0 {
        req = req.set("Range", &format!("bytes={start}-"));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => return Err(format!("HTTP {code} for {url}")),
        Err(e) => return Err(format!("{e} for {url}")),
    };

    let status = resp.status();
    let mut total: Option<u64> = None;
    if let Some(cr) = resp.header("content-range") {
        // bytes START-END/TOTAL
        if let Some((_, rest)) = cr.split_once('/') {
            total = rest.parse().ok();
        }
    }
    if let Some(cl) = resp.header("content-length").and_then(|v| v.parse::<u64>().ok()) {
        total = Some(if status == 206 { start + cl } else { cl });
    }
    if status == 200 && start > 0 {
        // server ignored the range: restart cleanly
        start = 0;
    }

    let mut out = if start > 0 {
        let mut f = OpenOptions::new()
            .append(true)
            .open(&partial)
            .map_err(|e| format!("open {}: {e}", partial.display()))?;
        f.seek(SeekFrom::End(0)).ok();
        f
    } else {
        File::create(&partial).map_err(|e| format!("create {}: {e}", partial.display()))?
    };

    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = start;
    let t0 = Instant::now();
    let mut last = Instant::now();
    let mut last_done = done;

    loop {
        if cancel.load(Ordering::Relaxed) {
            out.flush().ok();
            return Err("download cancelled".into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("write: {e}"))?;
        done += n as u64;
        if last.elapsed() >= Duration::from_millis(250) {
            let dt = last.elapsed().as_secs_f64();
            let speed = (done - last_done) as f64 / dt;
            last = Instant::now();
            last_done = done;
            let eta = match total {
                Some(t) if speed > 1.0 && t > done => (t - done) as f64 / speed,
                _ => f64::NAN,
            };
            on_progress(Progress {
                done,
                total,
                speed,
                eta,
                elapsed: t0.elapsed().as_secs_f64(),
                final_sample: false,
            });
        }
    }
    out.flush().ok();
    drop(out);
    on_progress(Progress {
        done,
        total,
        speed: 0.0,
        eta: 0.0,
        elapsed: t0.elapsed().as_secs_f64(),
        final_sample: true,
    });

    if let Some(t) = total {
        if done != t {
            return Err(format!(
                "incomplete: {done} of {t} bytes (left {})",
                partial.display()
            ));
        }
    }

    let verified = if verify {
        let want = expected_sha.ok_or("no sha256 published for this file")?;
        let got = sha256_file(&partial)?;
        let ok = got.eq_ignore_ascii_case(want);
        if !ok {
            return Err(format!("sha256 mismatch: want {want}, got {got}"));
        }
        Some(true)
    } else {
        None
    };

    fs::rename(&partial, &dest).map_err(|e| format!("rename to {}: {e}", dest.display()))?;
    Ok(Outcome {
        path: dest,
        bytes: done,
        resumed_from,
        verified,
    })
}

/// CLI download path: same resumable transfer, with the terminal progress line.
pub fn fetch(
    repo: &str,
    rev: &str,
    path: &str,
    dest_dir: &Path,
    expected_sha: Option<&str>,
    verify: bool,
) -> Result<Outcome, String> {
    let cancel = AtomicBool::new(false);
    fetch_with(
        repo,
        rev,
        path,
        dest_dir,
        expected_sha,
        verify,
        &cancel,
        |p| {
            if p.final_sample {
                util::progress_done(p.done, p.total, p.elapsed);
            } else {
                util::progress(p.done, p.total, p.speed, p.eta);
            }
        },
    )
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// All shards of a split GGUF, given any one shard's path.
pub fn split_set<'a>(files: &'a [hf::RepoFile], any_shard: &str) -> Vec<&'a hf::RepoFile> {
    let Some(pos) = any_shard.rfind("-of-") else {
        return files
            .iter()
            .filter(|f| f.path == any_shard)
            .collect();
    };
    // name-00001-of-00004.gguf -> prefix "name-", suffix "-of-00004.gguf"
    let head = &any_shard[..pos];
    let prefix = match head.rfind('-') {
        Some(p) => &head[..=p],
        None => "",
    };
    let suffix = &any_shard[head.len()..];
    files
        .iter()
        .filter(|f| f.path.starts_with(prefix) && f.path.ends_with(suffix))
        .collect()
}

pub fn free_space(path: &Path) -> Option<u64> {
    // walk up to the first existing ancestor
    let mut p = path.to_path_buf();
    loop {
        if let Ok(meta) = fs::metadata(&p) {
            if meta.is_dir() {
                break;
            }
        }
        if !p.pop() {
            return None;
        }
    }
    // std has no disk-free API; ask the shell lazily and cache nothing
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                "(Get-PSDrive -Name {}).Free",
                p.components()
                    .next()
                    .map(|c| c.as_os_str().to_string_lossy().trim_end_matches(':').to_string())
                    .unwrap_or_default()
            ),
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
