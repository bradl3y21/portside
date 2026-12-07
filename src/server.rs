//! llama-server process management.
//!
//! The supervisor owns the child through a Job Object with
//! `KILL_ON_JOB_CLOSE`, so a crashed or closed client never leaves a model
//! running and holding VRAM.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::edge0;
use crate::gguf;
use crate::util;

#[cfg(windows)]
pub(crate) mod job {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject, TerminateJobObject,
        JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job(HANDLE);

    impl Job {
        pub fn new() -> Option<Job> {
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    CloseHandle(h);
                    return None;
                }
                Some(Job(h))
            }
        }

        pub fn assign(&self, child: &std::process::Child) -> bool {
            unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) != 0 }
        }

        pub fn kill(&self) {
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // closing the last handle kills every process still in the job
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    // A Job Object is a single kernel handle. We never Clone/Copy it and only
    // move it between threads while holding a Mutex, so exactly one thread owns
    // it at a time and CloseHandle runs once; assign() is called only at
    // creation, before the Job is shared. Kernel handles are safe to close from
    // any thread, so Send/Sync hold under those rules.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}
}

#[cfg(not(windows))]
mod job {
    pub struct Job;
    impl Job {
        pub fn new() -> Option<Job> {
            Some(Job)
        }
        pub fn assign(&self, _child: &std::process::Child) -> bool {
            true
        }
        pub fn kill(&self) {}
    }
}

/// Re-exported so the GUI can keep an Edge0 front-end alive inside a Job Object
/// and kill the whole `edge0-infer -> python -> strata` tree by dropping it.
pub use job::Job;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub model: String,
    pub port: u16,
    pub ctx: u32,
    pub parallel: u32,
    pub cache_mib: u32,
    pub n_cpu_moe: u32,
    pub pack: Option<String>,
    pub extra: Vec<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
}

impl Profile {
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "-m".into(),
            self.model.clone(),
            "-c".into(),
            self.ctx.to_string(),
            "-ngl".into(),
            "99".into(),
            "-b".into(),
            "1024".into(),
            "-ub".into(),
            "1024".into(),
            "--cache-type-k".into(),
            "q8_0".into(),
            "--cache-type-v".into(),
            "q8_0".into(),
            "--flash-attn".into(),
            "on".into(),
            "--fit".into(),
            "off".into(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            self.port.to_string(),
            "--jinja".into(),
            "--no-warmup".into(),
            // The GLM/Tiel chat template otherwise appends a bare ` thinking`
            // to the prompt. The MoE-tier tokenizer override strips that tag,
            // and that path has crashed the server mid-request in long team
            // runs. The client already resends its transcript, so preserving
            // the model's reasoning across turns buys little.
            "--no-reasoning-preserve".into(),
            "--spec-type".into(),
            "none".into(),
            "--parallel".into(),
            self.parallel.to_string(),
            // Warnings and errors only: the default verbosity wrote a per-token
            // timing line for hours, which is where the 27 GB log came from.
            "-lv".into(),
            "2".into(),
        ];
        if self.n_cpu_moe > 0 {
            a.push("--n-cpu-moe".into());
            a.push(self.n_cpu_moe.to_string());
        }
        if self.cache_mib > 0 {
            a.push("--moe-cache-mib".into());
            a.push(self.cache_mib.to_string());
        }
        if let Some(p) = &self.pack {
            a.push("--moe-pack".into());
            a.push(p.clone());
        }
        a.extend(self.extra.iter().cloned());
        a
    }
}

pub fn state_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = Path::new(&base).join("llm-client");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn log_path(port: u16) -> PathBuf {
    state_dir().join("logs").join(format!("server-{port}.log"))
}

/// A log file that rotates instead of growing without limit. One long run used
/// to write 27 GB into `server-<port>.log`; this keeps the current file under
/// `max` bytes and one previous file at `<path>.1`.
pub struct CappedLog {
    path: PathBuf,
    file: File,
    written: u64,
    max: u64,
}

impl CappedLog {
    pub fn open(path: PathBuf, max: u64) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = File::create(&path)?;
        Ok(Self { path, file, written: 0, max: max.max(4 * 1024) })
    }

    pub fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        if self.written > 0 && self.written.saturating_add(buf.len() as u64) > self.max {
            self.rotate()?;
        }
        self.file.write_all(buf)?;
        self.written = self.written.saturating_add(buf.len() as u64);
        Ok(())
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        let _ = self.file.flush();
        let old = self.path.with_extension("log.1");
        let _ = fs::remove_file(&old);
        let _ = fs::rename(&self.path, &old);
        self.file = File::create(&self.path)?;
        self.written = 0;
        Ok(())
    }
}

/// 32 MiB per file, 64 MiB total, unless `LLM_LOG_MAX_MB` overrides it.
fn log_max_bytes() -> u64 {
    std::env::var("LLM_LOG_MAX_MB")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
        .map(|n| n.saturating_mul(1024 * 1024))
        .unwrap_or(32 * 1024 * 1024)
}

fn pump_log<R: Read>(mut src: R, log: Arc<Mutex<CappedLog>>) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Ok(mut l) = log.lock() {
                    let _ = l.write_all(&buf[..n]);
                }
            }
            Err(_) => break,
        }
    }
}

pub fn state_path() -> PathBuf {
    state_dir().join("running.json")
}

#[derive(Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    pub port: u16,
    pub model: String,
    pub started: u64,
    pub free_mib_min: u32,
}

pub fn free_vram_mib() -> Option<u32> {
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=memory.free", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()
}

pub fn find_server_exe() -> Option<PathBuf> {
    for key in ["PORTSIDE_SERVER_EXE", "LLM_SERVER_EXE"] {
        if let Ok(p) = std::env::var(key) {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    let mut candidates = vec![
        PathBuf::from(r"..\moe-tier-mixed\build-mixed\bin\llama-server.exe"),
        PathBuf::from(r"..\llama.cpp\build\bin\llama-server.exe"),
        PathBuf::from(r"C:\llama.cpp\build\bin\llama-server.exe"),
    ];
    if let Ok(home) = std::env::var("USERPROFILE") {
        candidates.push(
            Path::new(&home)
                .join("llama.cpp")
                .join("build")
                .join("bin")
                .join("llama-server.exe"),
        );
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let root = Path::new(&base).join("Portside");
        candidates.push(root.join("bin").join("llama-server.exe"));
        candidates.push(root.join("engines").join("llama-moe-tier").join("build").join("bin").join("llama-server.exe"));
        candidates.push(root.join("engines").join("llama.cpp").join("build").join("bin").join("llama-server.exe"));
    }
    for p in candidates {
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn health(port: u16) -> bool {
    let url = format!("http://127.0.0.1:{port}/health");
    match ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(400))
        .timeout_read(Duration::from_millis(1200))
        .build()
        .get(&url)
        .call()
    {
        Ok(r) => r.status() == 200,
        Err(_) => false,
    }
}

/// Fields the client shows from `/health`. Tolerant of both engines: llama
/// answers with a small JSON body, Edge0 adds `max_context`, `model`, `images`
/// and `service`.
///
/// `images` is `Option<bool>` so the client can tell "the server reported no
/// vision" (`Some(false)`, Edge0) apart from "the server said nothing about
/// vision" (`None`, stock llama.cpp `/health` is just `{status:ok}`). The
/// caller derives vision per engine in that case; it must never assume the
/// daily-driver llama path lost a capability that simply isn't reported.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HealthInfo {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub max_context: u32,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub images: Option<bool>,
    #[serde(default)]
    pub loaded: bool,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub api_key: bool,
    #[serde(default)]
    pub image_generation: bool,
}

/// GET /health and parse the body. None when there is no server or the body is
/// unreadable — callers fall back to `health()`'s bare 200 check.
pub fn health_info(port: u16) -> Option<HealthInfo> {
    let url = format!("http://127.0.0.1:{port}/health");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(400))
        .timeout_read(Duration::from_millis(1500))
        .build();
    let body = match agent.get(&url).call() {
        Ok(r) if r.status() == 200 => r.into_string().ok()?,
        _ => return None,
    };
    let mut info: HealthInfo = serde_json::from_str(&body).ok()?;
    if info.images.is_none() {
        // llama.cpp's /health only reports status. /props reports whether a
        // projector is loaded, which is what the vision flag actually means.
        let props = format!("http://127.0.0.1:{port}/props");
        if let Ok(response) = agent.get(&props).call() {
            if let Ok(text) = response.into_string() {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(vision) = value
                        .pointer("/modalities/vision")
                        .and_then(|value| value.as_bool())
                    {
                        info.images = Some(vision);
                    }
                }
            }
        }
    }
    Some(info)
}

fn slots_from_json(value: &serde_json::Value) -> Option<u32> {
    for key in ["total_slots", "n_parallel", "parallel", "slots"] {
        if let Some(n) = value.get(key).and_then(|v| v.as_u64()) {
            if n > 0 {
                return Some(n as u32);
            }
        }
    }
    if let Some(n) = value
        .pointer("/default_generation_settings/n_parallel")
        .and_then(|v| v.as_u64())
    {
        if n > 0 {
            return Some(n as u32);
        }
    }
    if let Some(items) = value.as_array() {
        if !items.is_empty() {
            return Some(items.len() as u32);
        }
    }
    None
}

/// Ask the running server how many request slots it has. llama.cpp exposes
/// `/props` (`total_slots`); Edge0-style servers may expose `parallel` or
/// `slots` in `/health`. `/slots` is the last fallback. None means the server
/// did not report it, so callers use the configured value.
pub fn parallel_slots(port: u16) -> Option<u32> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(300))
        .timeout_read(Duration::from_millis(800))
        .build();
    for path in ["/props", "/health", "/slots"] {
        let url = format!("http://127.0.0.1:{port}{path}");
        let Ok(response) = agent.get(&url).call() else {
            continue;
        };
        if response.status() != 200 {
            continue;
        }
        let Ok(body) = response.into_string() else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        if let Some(n) = slots_from_json(&value) {
            return Some(n);
        }
    }
    None
}

/// The context the running server was actually started with. llama.cpp reports
/// `default_generation_settings.n_ctx` in `/props`; Edge0-style servers may put
/// `max_context` in `/health`. None means unknown, so callers keep the setting.
pub fn context_size(port: u16) -> Option<u32> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(400))
        .timeout_read(Duration::from_millis(1500))
        .build();
    for path in ["/props", "/health"] {
        let url = format!("http://127.0.0.1:{port}{path}");
        let Ok(response) = agent.get(&url).call() else {
            continue;
        };
        if response.status() != 200 {
            continue;
        }
        let Ok(body) = response.into_string() else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        for pointer in [
            "/default_generation_settings/n_ctx",
            "/n_ctx",
            "/max_context",
            "/context",
        ] {
            if let Some(n) = value.pointer(pointer).and_then(|v| v.as_u64()) {
                if n > 0 {
                    return Some(n as u32);
                }
            }
        }
    }
    None
}

/// Directories beside the executable and its ancestors. Edge0 lives beside the
/// repository (`..\edge0`), but the GUI may be launched from `target\release`,
/// from an installed folder, or from a shortcut with any working directory.
/// Discovery must not depend on the process CWD.
fn exe_ancestors() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let Ok(exe) = std::env::current_exe() else {
        return roots;
    };
    let mut current = exe.parent().map(Path::to_path_buf);
    for _ in 0..5 {
        let Some(dir) = current else {
            break;
        };
        roots.push(dir.clone());
        current = dir.parent().map(Path::to_path_buf);
    }
    roots
}

/// Locate the Edge0 front end. Overridable with LLM_EDGE0_INFER_EXE, then the
/// known build path beside the executable or the repository; the engine binary
/// (strata) is resolved from model.json at launch, so only this front end needs
/// to be found here.
pub fn find_edge0_infer() -> Option<PathBuf> {
    for key in ["PORTSIDE_EDGE0_INFER_EXE", "LLM_EDGE0_INFER_EXE"] {
        if let Ok(p) = std::env::var(key) {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    let mut candidates = vec![PathBuf::from(
        r"..\edge0\edge0-infer\build\windows\bin\edge0-infer.exe",
    )];
    for root in exe_ancestors() {
        candidates.push(
            root.join("edge0")
                .join("edge0-infer")
                .join("build")
                .join("windows")
                .join("bin")
                .join("edge0-infer.exe"),
        );
        candidates.push(
            root.join("edge0-infer")
                .join("build")
                .join("windows")
                .join("bin")
                .join("edge0-infer.exe"),
        );
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        candidates.push(
            Path::new(&home)
                .join("edge0")
                .join("edge0-infer")
                .join("build")
                .join("windows")
                .join("bin")
                .join("edge0-infer.exe"),
        );
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let root = Path::new(&base).join("Portside");
        candidates.push(root.join("bin").join("edge0-infer.exe"));
        candidates.push(
            root.join("engines")
                .join("edge0-strata")
                .join("edge0-infer")
                .join("build")
                .join("windows")
                .join("bin")
                .join("edge0-infer.exe"),
        );
    }
    for p in candidates {
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// The vision-capable front end: edge0-strata's `serve/server.py` under its venv.
/// This is the daily-driver path; `edge0-infer` rejects image blocks.
pub fn find_edge0_strata() -> Option<(PathBuf, PathBuf)> {
    let mut roots = Vec::new();
    if let Ok(root) = std::env::var("LLM_EDGE0_STRATA") {
        roots.push(PathBuf::from(root));
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let portside = Path::new(&base).join("Portside");
        roots.push(portside.join("engines").join("edge0-strata").join("edge0-strata"));
        roots.push(portside.join("engines").join("edge0-strata"));
        roots.push(portside.join("edge0-strata").join("edge0-strata"));
        roots.push(portside.join("edge0-strata"));
    }
    for root in exe_ancestors() {
        roots.push(root.join("edge0").join("edge0-strata"));
        roots.push(root.join("edge0").join("edge0-strata").join("edge0-strata"));
        roots.push(root.join("edge0-strata"));
        roots.push(root.join("edge0-strata").join("edge0-strata"));
    }
    roots.push(PathBuf::from(r"..\edge0\edge0-strata"));
    roots.push(PathBuf::from(r"..\edge0\edge0-strata\edge0-strata"));
    let py_keys = ["PORTSIDE_EDGE0_PY", "LLM_EDGE0_PY"];
    let srv_keys = ["PORTSIDE_EDGE0_SERVER", "LLM_EDGE0_SERVER"];
    let py = py_keys
        .iter()
        .find_map(|key| std::env::var(key).ok().map(PathBuf::from))
        .or_else(|| {
            roots
                .iter()
                .map(|root| root.join(".venv").join("Scripts").join("python.exe"))
                .find(|p| p.is_file())
        })
        .filter(|path| path.is_file())
        .and_then(|path| fs::canonicalize(path).ok());
    let srv = srv_keys
        .iter()
        .find_map(|key| std::env::var(key).ok().map(PathBuf::from))
        .or_else(|| {
            roots
                .iter()
                .map(|root| root.join("serve").join("server.py"))
                .find(|p| p.is_file())
        })
        .filter(|path| path.is_file())
        .and_then(|path| fs::canonicalize(path).ok());
    match (py, srv) {
        (Some(py), Some(srv)) => Some((py, srv)),
        _ => None,
    }
}

/// The environment the launcher script sets. Without CUDA_PATH/PATH the engine
/// dies on cublas64_13.dll (0xC0000135) before it can answer /health; the 300 s
/// watchdog is what keeps a long image prefill from being killed.
fn edge0_env(cmd: &mut Command, pack: &Path, verify_timeout_s: u64) {
    let mut llama = std::env::var("PORTSIDE_LLAMA_DIR")
        .or_else(|_| std::env::var("LLM_LLAMA_DIR"))
        .or_else(|_| {
            std::env::var("USERPROFILE")
                .map(|home| format!("{home}\\llama.cpp\\b12210"))
        })
        .unwrap_or_else(|_| r"C:\llama.cpp\b12210".into());
    let mut cuda = std::env::var("PORTSIDE_CUDA_DIR")
        .or_else(|_| std::env::var("LLM_CUDA_DIR"))
        .or_else(|_| std::env::var("CUDA_PATH"))
        .or_else(|_| {
            std::env::var("USERPROFILE")
                .map(|home| format!("{home}\\llama.cpp\\cuda\\toolkit13"))
        })
        .unwrap_or_else(|_| r"C:\llama.cpp\cuda\toolkit13".into());
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let root = Path::new(&base).join("Portside");
        if !Path::new(&llama).is_dir() {
            let candidate = root.join("engines").join("llama-moe-tier").join("build");
            if candidate.is_dir() {
                llama = candidate.display().to_string();
            }
        }
        if !Path::new(&cuda).is_dir() {
            let candidate = root.join("cuda");
            if candidate.is_dir() {
                cuda = candidate.display().to_string();
            } else {
                let edge0_build = root
                    .join("engines")
                    .join("edge0-strata")
                    .join("edge0-strata")
                    .join("build");
                let bundled = root
                    .join("engines")
                    .join("llama-moe-tier")
                    .join("build");
                if edge0_build.join("cublas64_13.dll").is_file() {
                    cuda = edge0_build.display().to_string();
                } else if bundled.join("bin").join("cublas64_13.dll").is_file() {
                    cuda = bundled.display().to_string();
                }
            }
        }
    }
    let path = std::env::var("PATH").unwrap_or_default();
    cmd.env(
        "PATH",
        format!("{llama};{llama}\\bin;{cuda};{cuda}\\bin\\x64;{cuda}\\bin;{path}"),
    );
    cmd.env("CUDA_PATH", &cuda);
    cmd.env("STRATA_VERIFY_TIMEOUT_S", verify_timeout_s.to_string());
    cmd.env("STRATA_WATCHDOG_S", "300");

    // Mirror the config's env block (latent absolute paths). `server.py` reads it
    // itself; edge0-infer does not reliably forward it.
    for name in ["model-vision.json", "model.json"] {
        let Ok(body) = std::fs::read_to_string(pack.join(name)) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        if let Some(env) = v.get("env").and_then(|e| e.as_object()) {
            for (k, val) in env {
                if let Some(s) = val.as_str() {
                    cmd.env(k, s);
                }
            }
            break;
        }
    }
}

/// Spawn the pack through the vision server and own the tree with a Job.
fn launch_edge0_vision(
    py: &Path,
    srv: &Path,
    pack: &Path,
    port: u16,
    verify_timeout_s: u64,
) -> Result<(Child, job::Job), String> {
    let log = log_path(port);
    if let Some(parent) = log.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let out = File::create(&log).map_err(|e| format!("create log: {e}"))?;
    let err = out.try_clone().map_err(|e| format!("clone log: {e}"))?;

    let mut cmd = Command::new(py);
    cmd.arg(srv)
        .arg("--engine")
        .arg("strata")
        .arg("--config")
        .arg("model-vision.json")
        .arg("--port")
        .arg(port.to_string())
        .current_dir(pack)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .stdin(Stdio::null());
    edge0_env(&mut cmd, pack, verify_timeout_s);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("spawn edge0 server.py: {e}"))?;
    let job = job::Job::new().ok_or("could not create a Job Object")?;
    if !job.assign(&child) {
        println!("warning: could not assign edge0 server to a Job Object");
    }
    Ok((child, job))
}

/// Split MoE experts between GPU and CPU. A model that fits keeps every expert
/// on the GPU. When it does not, place as many expert layers as the free VRAM
/// allows after attention, KV and a working cache, and leave the rest on CPU.
/// This is what turns Qwen4 Q4 from 20 tok/s (all experts on CPU) into ~42
/// tok/s (a third of the expert layers on the GPU) without changing weights.
fn plan_expert_offload(
    free_mib: u32,
    model_mib: u32,
    expert_mib: u32,
    block_count: u32,
    ctx: u32,
    cache_want: u32,
) -> (u32, u32) {
    if block_count == 0 || expert_mib == 0 {
        return (0, 0);
    }
    if free_mib > model_mib.saturating_add(1536) {
        return (0, 0);
    }
    let per_layer = (expert_mib / block_count).max(1);
    let non_expert = model_mib.saturating_sub(expert_mib);
    // Qwen4's hybrid attention keeps only every fourth layer's KV; 1 MiB per
    // 128 tokens is a safe upper bound at q8_0 for the models this client runs.
    let kv_mib = (ctx / 128).min(4096);
    let room = free_mib.saturating_sub(1200 + 900 + kv_mib + non_expert);
    // Prefer fixed expert layers over a huge hot cache: the benchmarks put
    // 13 layers + 3 GiB and 8 layers + 4 GiB within 0.2 tok/s of each other.
    let cache = cache_want.min(4096).min(room);
    let budget = room.saturating_sub(cache);
    let gpu_layers = (budget / per_layer).min(block_count);
    let n_cpu_moe = block_count - gpu_layers;
    (n_cpu_moe, if n_cpu_moe == 0 { 0 } else { cache })
}

/// Build a profile from a GGUF plus user overrides, then launch it.
pub fn launch(
    model: &Path,
    port: u16,
    ctx: u32,
    parallel: u32,
    cache_override: Option<u32>,
    pack: Option<PathBuf>,
    host_mib: u32,
    hot_file: Option<PathBuf>,
    extra: Vec<String>,
) -> Result<(Profile, Child, job::Job), String> {
    let g = gguf::read(model).map_err(|e| format!("{}: {e}", model.display()))?;
    let (n_expert, per_expert) = match (g.expert_count(), g.expert_summary()) {
        (Some(ne), Some((_, per, _))) => (ne, per),
        _ => (0, 0),
    };

    let free = free_vram_mib();
    let rail: u32 = 1200; // leave this much to the desktop; below ~800 decode collapses
    // MoE experts: keep every layer on the GPU when the whole model fits. If it
    // does not, split the expert layers so the attention, KV and a working hot
    // cache still fit; all-CPU experts cost ~2x decode on a 16 GB card.
    let model_mib = std::fs::metadata(model)
        .map(|m| (m.len() / (1024 * 1024)) as u32)
        .unwrap_or(u32::MAX);
    let block_count = g.block_count().unwrap_or(0) as u32;
    let expert_mib = g
        .expert_summary()
        .map(|(_, _, total)| (total / (1024 * 1024)) as u32)
        .unwrap_or(0);
    let (n_cpu_moe, cache) = match free {
        Some(free_mib) if n_expert > 0 && expert_mib > 0 => plan_expert_offload(
            free_mib,
            model_mib,
            expert_mib,
            block_count,
            ctx,
            cache_override.unwrap_or(4096),
        ),
        Some(_) if n_expert > 0 => (block_count, cache_override.unwrap_or(4096)),
        Some(_) => (0, 0),
        None if n_expert > 0 => (block_count, cache_override.unwrap_or(4096)),
        None => (0, 0),
    };

    let mut extra = extra;
    if g.tensors.iter().any(|t| t.name.contains("per_layer_token_embd")) {
        println!("opt       per_layer_token_embd -> CPU (sparse lookup tensor)");
        extra.push("-ot".into());
        extra.push("per_layer_token_embd.*=CPU".into());
    }

    let mut profile = Profile {
        model: model.display().to_string(),
        port,
        ctx,
        parallel,
        cache_mib: cache,
        n_cpu_moe,
        pack: pack.map(|p| p.display().to_string()),
        extra,
        env: Vec::new(),
    };

    if let Some(p) = &profile.pack {
        // the pack's fast paths are opt-in on the server side
        let mut set = |k: &str, v: String| profile.env.push((k.to_string(), v));
        set("LLAMA_MOE_PACK_ASYNC", "1".into());
        set("LLAMA_MOE_PACK_QD8", "1".into());
        set("LLAMA_MOE_PACK_UNBUFFERED", "1".into());
        set("LLAMA_MOE_SPLIT", "1".into());
        set("LLAMA_LAYER_MAJOR", "1".into());
        set("LLAMA_MOE_PIN_HOT", "0".into());
        if host_mib > 0 {
            set("LLAMA_MOE_PACK_HOST_MIB", host_mib.to_string());
            set("LLAMA_MOE_PACK_CUDA_HOST_PIN", "1".into());
            if let Some(h) = hot_file {
                set("LLAMA_MOE_PACK_HOT_FILE", h.display().to_string());
            }
        }
        println!("pack      {p}");
        println!("env       async=1 qd8=1 unbuffered=1 layer_major=1 host_mib={host_mib}");
    }

    println!("model     {}", model.display());
    if n_expert > 0 {
        if n_cpu_moe > 0 {
            println!(
                "experts   {n_expert} per layer, {} each -> cache {cache} MiB holds ~{}",
                util::human_bytes(per_expert),
                if per_expert > 0 { cache as u64 * 1024 * 1024 / per_expert } else { 0 }
            );
        } else {
            println!("experts   {n_expert} per layer, {} each (all on GPU)", util::human_bytes(per_expert));
        }
    }
    match free {
        Some(f) => {
            println!("vram      {f} MiB free, cache {cache} MiB, rail {rail} MiB");
            if f < rail {
                println!("warning: free VRAM is under the {} MiB rail; decode may collapse", rail);
            }
        }
        None => println!("vram      nvidia-smi unavailable, cache {cache} MiB (assumed)"),
    }

    let exe = find_server_exe().ok_or("llama-server.exe not found; set LLM_SERVER_EXE")?;
    println!("server    {}", exe.display());
    let args = profile.args();
    println!("args      {}", args.join(" "));

    let log = log_path(port);
    let cap = match CappedLog::open(log.clone(), log_max_bytes()) {
        Ok(c) => Arc::new(Mutex::new(c)),
        Err(e) => return Err(format!("create log: {e}")),
    };

    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    for (k, v) in &profile.env {
        cmd.env(k, v);
    }
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    // llama-server needs its CUDA runtime DLLs on PATH; the build dirs do not ship them
    let mut path_dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe.parent() {
        path_dirs.push(dir.to_path_buf());
    }
    for key in ["PORTSIDE_CUDA_DIR", "LLM_CUDA_DIR", "CUDA_PATH"] {
        if let Ok(d) = std::env::var(key) {
            let root = PathBuf::from(d);
            path_dirs.push(root.join("bin").join("x64"));
            path_dirs.push(root.join("bin"));
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        for rel in [
            r"llama.cpp\b12210",
            r"llama.cpp\cuda\toolkit13\bin\x64",
            r"llama.cpp\cuda\toolkit13\bin",
            r"llama.cpp\cuda\toolkit\bin",
        ] {
            path_dirs.push(Path::new(&home).join(rel));
        }
    }
    for cand in [
        r"C:\llama.cpp\b12210",
        r"C:\llama.cpp\cuda\toolkit13\bin\x64",
        r"C:\llama.cpp\cuda\toolkit\bin",
    ] {
        let p = PathBuf::from(cand);
        if p.is_dir() {
            path_dirs.push(p);
        }
    }
    if !path_dirs.is_empty() {
        let mut joined = std::env::var_os("PATH").unwrap_or_default();
        for d in path_dirs.iter().rev() {
            let mut next = d.clone().into_os_string();
            next.push(";");
            next.push(&joined);
            joined = next;
        }
        cmd.env("PATH", joined);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;

    // Drain both pipes into the capped log. Without this the child's output is
    // whatever file it was handed, with no upper bound.
    if let Some(out) = child.stdout.take() {
        let l = cap.clone();
        thread::spawn(move || pump_log(out, l));
    }
    if let Some(err) = child.stderr.take() {
        let l = cap.clone();
        thread::spawn(move || pump_log(err, l));
    }

    let job = job::Job::new().ok_or("could not create a Job Object")?;
    if !job.assign(&child) {
        println!("warning: could not assign the process to a Job Object");
    }

    Ok((profile, child, job))
}

/// Launch an "external" server: run the bundled `serve` supervisor fully
/// detached so the client never owns or kills it. Closing the client (or
/// pressing Stop) therefore leaves the server running while you develop it.
///
/// The supervisor still owns its own Job Object (so the llama tree stays
/// isolated, and `llm-client stop` can reap it later) but the *client* keeps no
/// child handle and no Job of its own, so the client is never on the kill path.
/// This is the one sanctioned way to run a server the client does not manage.
pub fn launch_external(
    model: &Path,
    port: u16,
    ctx: &str,
    cache: &str,
    pack: &str,
    hot: &str,
    mmproj: &str,
) -> Result<(), String> {
    // Run the supervisor from a private copy. Spawning this build's exe would
    // keep `target\release\llm-client.exe` mapped for the server's whole life,
    // so `cargo build` could not replace it -- exactly the reload-on-restart
    // problem the external mode exists to avoid. Copies are pruned on each
    // launch; one that is still running simply cannot be deleted and is left.
    let exe = {
        let cur = std::env::current_exe().map_err(|e| format!("no exe: {e}"))?;
        let dir = state_dir().join("supervisors");
        let _ = fs::create_dir_all(&dir);
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                let stale = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.elapsed().ok())
                    .map(|age| age > Duration::from_secs(3600))
                    .unwrap_or(false);
                if stale {
                    let _ = fs::remove_file(&p);
                }
            }
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let copy = dir.join(format!("llm-client-serve-{stamp}.exe"));
        fs::copy(&cur, &copy).map_err(|e| format!("copy supervisor: {e}"))?;
        copy
    };

    let mut cmd = Command::new(&exe);
    cmd.args(["serve"])
        .arg(model)
        .args(["--port", &port.to_string()])
        .args(["--ctx", ctx])
        .args(["--cache-mib", cache]);
    // A saved path can go stale (moved/deleted pack, hot list, projector).
    // Passing a bad path makes the detached supervisor exit with an opaque
    // error and take the server down, so pass only what actually exists.
    if !pack.is_empty() && Path::new(pack).is_file() {
        cmd.args(["--pack", pack]);
    }
    if !hot.is_empty() && Path::new(hot).is_file() {
        cmd.args(["--hot-file", hot]);
    }
    if !mmproj.is_empty() && Path::new(mmproj).is_file() {
        cmd.args(["--mmproj", mmproj]);
    }

    // Detached from the client: a new process group plus CREATE_DETACHED_PROCESS
    // (0x208) so the supervisor's lifetime is not tied to the client's console
    // or process group. Its output goes to its own file: `serve` opens the
    // port's engine log itself, and pointing both at server-<port>.log makes the
    // second open fail with a sharing violation.
    let log = log_path(port).with_file_name(format!("supervisor-{port}.log"));
    if let Some(parent) = log.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let out = File::create(&log).map_err(|e| format!("create log: {e}"))?;
    let err = out.try_clone().map_err(|e| format!("clone log: {e}"))?;
    cmd.stdout(Stdio::from(out));
    cmd.stderr(Stdio::from(err));
    cmd.stdin(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_PROCESS_GROUP | CREATE_DETACHED_PROCESS
        cmd.creation_flags(0x0000_0208);
    }

    // Drop the child immediately: the client never owns, tracks, or kills this
    // tree. It is the user's server now.
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("spawn failed: {e}"))?;
    Ok(())
}

/// Spawn an Edge0 pack through `edge0-infer serve` and put it in a Job Object
/// so the whole tree (edge0-infer -> python -> strata) dies with the client.
/// The launch template is rewritten first, so every knob lives in `model.json`
/// (the one sanctioned way); the engine's own env is mirrored onto the child
/// because `edge0-infer` does not reliably forward the `model.json` env block.
pub fn launch_edge0(
    pack: &Path,
    port: u16,
    ctx: u32,
    ov: &edge0::Overrides,
) -> Result<(Child, job::Job), String> {
    // The daily driver is server.py with model-vision.json: it supports images
    // and matches the launcher's CUDA/watchdog environment. edge0-infer is the
    // fallback for packs without that config (text only).
    // Edge0 has two front ends. edge0-infer is the fast text path (the source
    // session measured 36.5, and the 40.4/41.3 table), while server.py +
    // strata-vision is the image path and is ~15% slower even with vision off.
    // Portside must therefore default to edge0-infer. The vision server is only
    // selected when LLM_EDGE0_VISION=1 (or the caller uses the vision script).
    let want_vision = std::env::var("LLM_EDGE0_VISION")
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false);
    if want_vision && pack.join("model-vision.json").is_file() {
        if let Some((py, srv)) = find_edge0_strata() {
            println!("edge0     {}", pack.display());
            println!("engine    strata vision port {port}");
            return launch_edge0_vision(
                &py,
                &srv,
                pack,
                port,
                ov.verify_timeout_s.unwrap_or(120),
            );
        }
    }

    let env = edge0::apply_overrides(pack, ov)?;
    println!("edge0     {}", pack.display());
    println!("engine    context {ctx} port {port}");

    let exe = match find_edge0_infer() {
        Some(e) => e,
        None => return Err("edge0-infer.exe not found; set LLM_EDGE0_INFER_EXE".into()),
    };
    println!("front end {}", exe.display());

    let args = [
        "serve".to_string(),
        "--model".to_string(),
        pack.display().to_string(),
        "--port".to_string(),
        port.to_string(),
        "--context".to_string(),
        ctx.to_string(),
    ];
    println!("args      {}", args.join(" "));

    let log = log_path(port);
    if let Some(parent) = log.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let out = File::create(&log).map_err(|e| format!("create log: {e}"))?;
    let err = out.try_clone().map_err(|e| format!("clone log: {e}"))?;

    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .stdin(Stdio::null())
        .current_dir(pack);
    // model.json env, mirrored onto the child: the engine needs the latent
    // absolute paths and does not get them from the front end reliably.
    for (k, v) in &env {
        cmd.env(k, v);
    }
    edge0_env(&mut cmd, pack, ov.verify_timeout_s.unwrap_or(120));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = cmd.spawn().map_err(|e| format!("spawn edge0-infer: {e}"))?;

    let job = job::Job::new().ok_or("could not create a Job Object")?;
    // The front end's python and strata descendants inherit the job, so
    // dropping the job later ends the whole tree, not just edge0-infer.
    if !job.assign(&child) {
        println!("warning: could not assign edge0-infer to a Job Object");
    }
    Ok((child, job))
}

/// Detached vision launch for the External button. No Job: it outlives the app.
fn launch_edge0_vision_external(
    py: &Path,
    srv: &Path,
    pack: &Path,
    port: u16,
    verify_timeout_s: u64,
) -> Result<(), String> {
    let log = log_path(port).with_file_name(format!("supervisor-{port}.log"));
    if let Some(parent) = log.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let out = File::create(&log).map_err(|e| format!("create log: {e}"))?;
    let err = out.try_clone().map_err(|e| format!("clone log: {e}"))?;

    let mut cmd = Command::new(py);
    cmd.arg(srv)
        .arg("--engine")
        .arg("strata")
        .arg("--config")
        .arg("model-vision.json")
        .arg("--port")
        .arg(port.to_string())
        .current_dir(pack)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .stdin(Stdio::null());
    edge0_env(&mut cmd, pack, verify_timeout_s);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0208);
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("spawn edge0 server.py: {e}"))?;
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    write_state(&Running {
        pid: child.id(),
        port,
        model: pack.display().to_string(),
        started,
        free_mib_min: free_vram_mib().unwrap_or(0),
    });
    Ok(())
}

/// Spawn an Edge0 pack through `edge0-infer serve` and put it in a Job Object so
/// the whole tree (edge0-infer -> python -> strata) dies with the client.
/// The launch template is rewritten first via `apply_overrides`, so every knob lives
/// in `model.json`. Unlike `launch_external`, this does NOT keep a child handle or
/// assign a Job: the process outlives this app and only `llm-client stop <port>`
/// (or taskkill) can take it down. Output goes to `supervisor-<port>.log` for the
/// front end + engine log sharing; the supervisor copy is pruned on each launch so
/// cargo can replace locked exes.
pub fn launch_edge0_external(
    pack: &Path,
    port: u16,
    ctx: u32,
    ov: &edge0::Overrides,
) -> Result<(), String> {
    if pack.join("model-vision.json").is_file() {
        if let Some((py, srv)) = find_edge0_strata() {
            return launch_edge0_vision_external(
                &py,
                &srv,
                pack,
                port,
                ov.verify_timeout_s.unwrap_or(120),
            );
        }
    }

    let env = edge0::apply_overrides(pack, ov)?;
    
    let exe = match find_edge0_infer() {
        Some(e) => e,
        None => return Err("edge0-infer.exe not found; set LLM_EDGE0_INFER_EXE".into()),
    };

    // Args for edge0-infer serve: --model <pack> --port <port> --context <ctx>.
    let args = [
        "serve".to_string(),
        "--model".to_string(),
        pack.display().to_string(),
        "--port".to_string(),
        port.to_string(),
        "--context".to_string(),
        ctx.to_string(),
    ];

    // Log while never being rotated. When stdout is redirected the lines are already
    // in the capped engine log, so there is nothing to duplicate.
    let log = log_path(port).with_file_name(format!("supervisor-{port}.log"));
    if let Some(parent) = log.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let out = File::create(&log).map_err(|e| format!("create log: {e}"))?;
    let err = out.try_clone().map_err(|e| format!("clone log: {e}"))?;

    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .stdin(Stdio::null())
        .current_dir(pack);
    // Mirror the env block from model.json onto the child (latent paths).
    for (k, v) in &env {
        cmd.env(k, v);
    }
    edge0_env(&mut cmd, pack, ov.verify_timeout_s.unwrap_or(120));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_PROCESS_GROUP | CREATE_DETACHED_PROCESS so this process outlives
        // the client.
        cmd.creation_flags(0x0000_0208);
    }

    // Spawn detached; the client never owns, tracks, or kills this tree. It is the
    // user's server now. Record it so `llm-client stop <port>` can reap the whole
    // tree (taskkill /T on the front end's PID), the same contract as the llama
    // external path. Dropping the Child closes our handle but does not kill it.
    let child = cmd
        .spawn()
        .map_err(|e| format!("spawn edge0-infer: {e}"))?;
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    write_state(&Running {
        pid: child.id(),
        port,
        model: pack.display().to_string(),
        started,
        free_mib_min: free_vram_mib().unwrap_or(0),
    });
    Ok(())
}

/// Poll health until the server answers, sampling free VRAM as it loads.
/// Returns Err on timeout or when the child exits first.
pub fn wait_ready(
    port: u16,
    timeout: Duration,
    child: &mut Child,
) -> Result<Option<u32>, String> {
    let start = Instant::now();
    let mut min_free = u32::MAX;
    let mut last_print = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "server exited during startup with {}",
                status
                    .code()
                    .map(|c| format!("code {c}"))
                    .unwrap_or_else(|| "a signal".into())
            ));
        }
        if let Some(f) = free_vram_mib() {
            min_free = min_free.min(f);
        }
        if health(port) {
            return Ok(Some(if min_free == u32::MAX { 0 } else { min_free }));
        }
        if start.elapsed() > timeout {
            return Ok(None);
        }
        if last_print.elapsed() >= Duration::from_secs(2) {
            last_print = Instant::now();
            let f = free_vram_mib().unwrap_or(0);
            println!("  loading... {}s, {} MiB free", start.elapsed().as_secs(), f);
        }
        thread::sleep(Duration::from_millis(500));
    }
}

/// Stream the server log to stdout, prefixed, until the child exits.
///
/// Only when stdout is a terminal. The detached supervisor is spawned with its
/// stdout redirected to `supervisor-<port>.log`, and mirroring the engine log
/// there for the whole session made that file grow in lockstep with the engine
/// log while never being rotated. When stdout is redirected the lines are
/// already in the capped engine log, so there is nothing to duplicate.
pub fn tail_log(path: &Path, child: &mut Child) -> i32 {
    use std::io::IsTerminal;
    let echo = std::io::stdout().is_terminal();
    let f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return child.wait().ok().and_then(|s| s.code()).unwrap_or(-1),
    };
    let reader = BufReader::new(f);
    let mut lines = reader.lines();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                // drain what is left
                for line in lines.by_ref().flatten() {
                    if echo {
                        println!("  | {line}");
                    }
                }
                return status.code().unwrap_or(-1);
            }
            Ok(None) => {
                if let Some(Ok(line)) = lines.next() {
                    if echo {
                        println!("  | {line}");
                    }
                } else {
                    thread::sleep(Duration::from_millis(120));
                }
            }
            Err(_) => return -1,
        }
    }
}

pub fn write_state(r: &Running) {
    if let Ok(s) = serde_json::to_string_pretty(r) {
        let _ = fs::write(state_path(), s);
    }
}

pub fn read_state() -> Option<Running> {
    let s = fs::read_to_string(state_path()).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn clear_state() {
    let _ = fs::remove_file(state_path());
}

pub fn pid_alive(pid: u32) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
            // tasklist answers "INFO: No tasks are running as a result of the
            // current log on the object." when the PID is gone; anything else
            // means the process (edge0-infer or llama-server) is alive. Do not
            // key on the image name: the two engines use different front ends.
            !s.contains("info: no tasks") && !s.trim().is_empty()
        }
        _ => false,
    }
}

pub fn stop_pid(pid: u32) -> bool {
    Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/F", "/T"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod log_tests {
    use super::*;

    #[test]
    fn slots_parse_llama_and_edge0_shapes() {
        let llama = serde_json::json!({"total_slots": 6});
        assert_eq!(slots_from_json(&llama), Some(6));
        let nested = serde_json::json!({"default_generation_settings": {"n_parallel": 3}});
        assert_eq!(slots_from_json(&nested), Some(3));
        let edge = serde_json::json!({"parallel": 5});
        assert_eq!(slots_from_json(&edge), Some(5));
        let list = serde_json::json!([{"id": 0}, {"id": 1}]);
        assert_eq!(slots_from_json(&list), Some(2));
        assert_eq!(slots_from_json(&serde_json::json!({"status": "ok"})), None);
    }

    #[test]
    fn server_args_disable_reasoning_preserve() {
        let profile = Profile {
            model: "m.gguf".into(),
            port: 8081,
            ctx: 1024,
            parallel: 1,
            cache_mib: 0,
            n_cpu_moe: 0,
            pack: None,
            extra: Vec::new(),
            env: Vec::new(),
        };
        let args = profile.args();
        assert!(args.iter().any(|arg| arg == "--no-reasoning-preserve"));
        assert!(!args.iter().any(|arg| arg == "--moe-cache-mib"));

        let with_cache = Profile {
            cache_mib: 1024,
            n_cpu_moe: 2,
            ..profile
        };
        assert!(with_cache
            .args()
            .iter()
            .any(|arg| arg == "--moe-cache-mib"));
    }

    #[test]
    fn capped_log_rotates_and_stays_bounded() {
        let dir = std::env::temp_dir().join(format!("llm-log-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("server-9999.log");
        let mut log = CappedLog::open(path.clone(), 64 * 1024).unwrap();
        let chunk = vec![b'x'; 8 * 1024];
        for _ in 0..64 {
            log.write_all(&chunk).unwrap();
        }
        let cur = fs::metadata(&path).unwrap().len();
        let old = fs::metadata(path.with_extension("log.1")).unwrap().len();
        assert!(cur <= 64 * 1024, "current log grew to {cur}");
        assert!(old <= 64 * 1024, "rotated log grew to {old}");
        assert!(cur > 0 && old > 0, "both files should hold data");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn expert_split_keeps_a_fitting_model_on_the_gpu() {
        assert_eq!(
            plan_expert_offload(16_000, 12_000, 9_000, 40, 32_768, 6_144),
            (0, 0)
        );
    }

    #[test]
    fn expert_split_offloads_only_what_does_not_fit() {
        let (n_cpu, cache) = plan_expert_offload(13_919, 22_568, 19_744, 41, 102_400, 6_144);
        assert!(n_cpu > 0 && n_cpu < 41, "n_cpu={n_cpu}");
        assert!(cache > 0 && cache <= 4096, "cache={cache}");
    }

    #[test]
    fn expert_split_falls_back_to_all_cpu_when_vram_is_tiny() {
        let (n_cpu, cache) = plan_expert_offload(3_000, 22_568, 19_744, 41, 32_768, 6_144);
        assert_eq!(n_cpu, 41);
        assert!(cache < 6_144, "cache={cache}");
    }
}
