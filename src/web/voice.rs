//! Local Haru-4B voice server: process, reference upload, session and WebRTC
//! signalling.
//!
//! Audio never passes through this module. The WebView owns the microphone and
//! the peer connection, and Haru answers it directly over UDP; Rust only does
//! the HTTP steps that a page loaded from `portside://` cannot do itself
//! (cross-origin and mixed-content requests).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use super::UserEvent;

/// The character card Haru speaks from. It is rendered in the exact layout the
/// model was trained on (`haru.prompt.render_card`, English template).
pub const CARD: &str = "\
You are the person described below, talking with the other person by voice.
[Your Persona]
Haru is warm, curious and a little wry. She talks in a calm, even voice and keeps replies short. She asks a follow-up when something sounds interesting, and she never claims to see the screen or to have done something unless she is told.
[Your Name]
Haru
[Your Gender]
female
[Your Backchannels]
moderate
[Relationship]
Haru is a voice companion who lives in the Portside app, and the two talk often.
[Situation]
A casual voice chat at the computer. There is no fixed topic; the conversation goes wherever it goes.";

#[derive(Clone)]
pub struct Config {
    pub port: u16,
    pub python: PathBuf,
    pub model: PathBuf,
    pub reference: PathBuf,
}

pub struct Voice {
    child: Option<Child>,
    /// Keeps the whole Python tree inside a KILL_ON_JOB_CLOSE job, so a crash
    /// or Task Manager kill cannot leave a 13 GB server holding the GPU.
    job: Option<crate::server::Job>,
    started: Option<Instant>,
    error: Option<String>,
}

impl Voice {
    pub fn new() -> Voice {
        Voice {
            child: None,
            job: None,
            started: None,
            error: None,
        }
    }

    fn base(cfg: &Config) -> String {
        format!("http://127.0.0.1:{}", cfg.port)
    }

    /// Inspect the process and the server's `/api/ready`. Cheap enough to poll.
    pub fn status(&mut self, cfg: &Config) -> Value {
        let mut running = false;
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(None) => running = true,
                Ok(Some(status)) => {
                    self.child = None;
                    self.job = None;
                    self.error = Some(format!(
                        "the voice server exited ({status}); see {}",
                        log_path().display()
                    ));
                }
                Err(error) => {
                    self.child = None;
                    self.job = None;
                    self.error = Some(format!("could not check the voice server: {error}"));
                }
            }
        }

        let (ready, _server_error) = match get_json(&format!("{}/api/ready", Self::base(cfg)), 1200) {
            Ok(value) => (value.get("ready").and_then(|x| x.as_bool()).unwrap_or(false), None),
            Err(error) => (false, Some(error)),
        };
        let reachable = _server_error.is_none();

        // A refused connection with no child is the normal "stopped" state. A
        // real startup failure is recorded by the child-exit branch above.
        if ready {
            self.error = None;
        }

        json!({
            "running": running,
            "ready": ready,
            "starting": (running || reachable) && !ready,
            "external": !running && reachable,
            "port": cfg.port,
            "model": cfg.model,
            "reference": cfg.reference,
            "elapsed": self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0),
            "error": self.error.clone(),
            "log": log_path(),
        })
    }

    pub fn start(&mut self, cfg: &Config) -> Result<Value, String> {
        let current = self.status(cfg);
        if current.get("ready").and_then(|x| x.as_bool()).unwrap_or(false)
            || current.get("starting").and_then(|x| x.as_bool()).unwrap_or(false)
            || self.child.is_some()
        {
            return Ok(current);
        }

        if !cfg.python.is_file() {
            return Err(format!(
                "the voice Python was not found: {}",
                cfg.python.display()
            ));
        }
        if !cfg.model.join("config.json").is_file() || !cfg.model.join("model.safetensors").is_file() {
            return Err(format!(
                "the Haru-4B checkpoint was not found in {} (need config.json and model.safetensors)",
                cfg.model.display()
            ));
        }

        let log = log_path();
        if let Some(parent) = log.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .map_err(|e| format!("{}: {e}", log.display()))?;
        let _ = writeln!(
            out,
            "\n--- {} starting Haru on :{} ---",
            now_label(),
            cfg.port
        );
        let err = out
            .try_clone()
            .map_err(|e| format!("{}: {e}", log.display()))?;

        let mut cmd = Command::new(&cfg.python);
        cmd.arg("-m")
            .arg("haru.server")
            .arg("--model")
            .arg(&cfg.model)
            .arg("--port")
            .arg(cfg.port.to_string())
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--webrtc")
            .arg("on")
            .arg("--max-sessions")
            .arg("1")
            .arg("--network-profile")
            .arg("local");
        cmd.stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .env("PYTHONUNBUFFERED", "1")
            .env("HF_HUB_OFFLINE", "1");
        // Do not run from the checkout root: `-m` puts the working directory
        // on sys.path, and the repo's top-level `haru/` folder shadows the
        // installed package. The model folder is a safe, existing cwd.
        cmd.current_dir(if cfg.model.is_dir() {
            cfg.model.clone()
        } else {
            std::env::temp_dir()
        });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let job = crate::server::Job::new();
        match cmd.spawn() {
            Ok(mut child) => {
                let assigned = job.as_ref().map(|j| j.assign(&child)).unwrap_or(false);
                if job.is_some() && !assigned {
                    let pid = child.id();
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        let _ = Command::new("taskkill")
                            .args(["/PID", &pid.to_string(), "/T", "/F"])
                            .creation_flags(0x0800_0000)
                            .output();
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    self.error =
                        Some("could not put the voice server in a job object".into());
                    return Err(self.error.clone().unwrap_or_default());
                }
                self.job = job;
                self.child = Some(child);
                self.started = Some(Instant::now());
                self.error = None;
                Ok(self.status(cfg))
            }
            Err(error) => {
                self.error = Some(format!("could not start the voice server: {error}"));
                Err(self.error.clone().unwrap_or_default())
            }
        }
    }

    pub fn stop(&mut self) -> Value {
        if let Some(job) = self.job.take() {
            job.kill();
        }
        if let Some(mut child) = self.child.take() {
            let pid = child.id();
            // The venv `python.exe` is a launcher: the interpreter that owns
            // the model is a child of it. Kill the tree, not just the shim.
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .creation_flags(0x0800_0000)
                    .output();
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        self.started = None;
        self.error = None;
        json!({ "running": false, "ready": false })
    }

    /// Upload the reference and register a conversation. Runs on a thread
    /// because the first session runs Haru's prompt and can take seconds.
    pub fn begin(&self, cfg: &Config, proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
        if !cfg.reference.is_file() {
            return Err(format!(
                "the reference voice clip was not found: {}",
                cfg.reference.display()
            ));
        }
        let cfg = cfg.clone();
        std::thread::spawn(move || {
            let result = begin_inner(&cfg);
            let payload = match result {
                Ok(value) => value,
                Err(error) => json!({ "kind": "error", "message": error }),
            };
            let _ = proxy.send_event(UserEvent::Voice(payload));
        });
        Ok(())
    }

    pub fn offer(
        &self,
        cfg: &Config,
        session_id: String,
        sdp: String,
        kind: String,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<(), String> {
        let cfg = cfg.clone();
        std::thread::spawn(move || {
            let result = offer_inner(&cfg, &session_id, &sdp, &kind);
            let payload = match result {
                Ok(answer) => json!({ "kind": "answer", "answer": answer }),
                Err(error) => json!({ "kind": "error", "message": error }),
            };
            let _ = proxy.send_event(UserEvent::Voice(payload));
        });
        Ok(())
    }

    pub fn cancel(&self, cfg: &Config, session_id: &str) {
        let url = format!(
            "{}/api/webrtc/cancel?session_id={}",
            Self::base(cfg),
            session_id
        );
        let _ = post_json(&url, &json!({}), 3000);
    }
}

fn begin_inner(cfg: &Config) -> Result<Value, String> {
    let bytes = fs::read(&cfg.reference)
        .map_err(|e| format!("{}: {e}", cfg.reference.display()))?;
    let content_type = match cfg
        .reference
        .extension()
        .and_then(|x| x.to_str())
        .map(|x| x.to_ascii_lowercase())
        .as_deref()
    {
        Some("wav") => "audio/wav",
        Some("flac") => "audio/flac",
        Some("ogg") => "audio/ogg",
        Some("mp3") => "audio/mpeg",
        _ => "application/octet-stream",
    };
    let upload = post_bytes(
        &format!("{}/api/reference_audio", Voice::base(cfg)),
        &bytes,
        content_type,
        120_000,
    )?;
    let reference_id = upload
        .get("id")
        .and_then(|x| x.as_str())
        .ok_or("the voice server did not return a reference id")?;
    let session = post_json(
        &format!("{}/api/session", Voice::base(cfg)),
        &json!({
            "system_prompt": CARD,
            "reference_audio_id": reference_id,
            "guidance_scale": 1.5,
        }),
        180_000,
    )?;
    let session_id = session
        .get("id")
        .and_then(|x| x.as_str())
        .ok_or("the voice server did not return a session id")?;
    let ice = get_json(&format!("{}/api/webrtc/config", Voice::base(cfg)), 5000)
        .unwrap_or_else(|_| json!({ "enabled": true, "ice_servers": [] }));
    Ok(json!({
        "kind": "session",
        "session_id": session_id,
        "ice_servers": ice.get("ice_servers").cloned().unwrap_or_else(|| json!([])),
        "seconds": upload.get("seconds").cloned().unwrap_or(Value::Null),
    }))
}

fn offer_inner(cfg: &Config, session_id: &str, sdp: &str, kind: &str) -> Result<Value, String> {
    let url = format!(
        "{}/api/webrtc/offer?session_id={}",
        Voice::base(cfg),
        session_id
    );
    post_json(
        &url,
        &json!({ "sdp": sdp, "type": kind, "dcid": 4 }),
        60_000,
    )
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(timeout).build()
}

fn get_json(url: &str, timeout_ms: u64) -> Result<Value, String> {
    let response = agent(Duration::from_millis(timeout_ms))
        .get(url)
        .call()
        .map_err(error_text)?;
    response
        .into_json::<Value>()
        .map_err(|e| format!("{url}: {e}"))
}

fn post_json(url: &str, body: &Value, timeout_ms: u64) -> Result<Value, String> {
    let response = agent(Duration::from_millis(timeout_ms))
        .post(url)
        .set("Content-Type", "application/json")
        .send_json(body.clone())
        .map_err(error_text)?;
    response
        .into_json::<Value>()
        .map_err(|e| format!("{url}: {e}"))
}

fn post_bytes(url: &str, bytes: &[u8], content_type: &str, timeout_ms: u64) -> Result<Value, String> {
    let response = agent(Duration::from_millis(timeout_ms))
        .post(url)
        .set("Content-Type", content_type)
        .send_bytes(bytes)
        .map_err(error_text)?;
    response
        .into_json::<Value>()
        .map_err(|e| format!("{url}: {e}"))
}

fn error_text(error: ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, response) => {
            let body = response.into_string().unwrap_or_default();
            format!("HTTP {code}: {body}")
        }
        ureq::Error::Transport(transport) => transport.to_string(),
    }
}

pub fn log_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    Path::new(&base).join("llm-client").join("haru.log")
}

fn now_label() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix {secs}")
}
