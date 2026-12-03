//! Managed background processes.
//!
//! The one-shot shell is right for builds and tests, but dev servers need to
//! stay alive while the agent works. These processes are owned by the app:
//! stdout/stderr go to a bounded ring buffer, Stop kills the whole tree, and
//! app shutdown stops everything.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

const MAX_LINES: usize = 500;

#[derive(Clone, Debug, Serialize)]
pub struct ProcView {
    pub name: String,
    pub command: String,
    pub pid: u32,
    pub status: String,
    pub started: u64,
    pub age: u64,
}

struct Proc {
    name: String,
    command: String,
    pid: u32,
    child: Child,
    status: String,
    started: u64,
    logs: Arc<Mutex<VecDeque<String>>>,
}

static PROCS: OnceLock<Mutex<HashMap<String, Arc<Mutex<Proc>>>>> = OnceLock::new();

fn procs() -> &'static Mutex<HashMap<String, Arc<Mutex<Proc>>>> {
    PROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 60
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn reader<R: std::io::Read + Send + 'static>(reader: R, logs: Arc<Mutex<VecDeque<String>>>) {
    std::thread::spawn(move || {
        let reader = BufReader::new(reader);
        for line in reader.lines().map_while(Result::ok) {
            let mut logs = logs.lock().unwrap();
            if logs.len() >= MAX_LINES {
                logs.pop_front();
            }
            logs.push_back(line);
        }
    });
}

pub fn start(
    root: &Path,
    cwd: Option<&str>,
    name: &str,
    command: &str,
) -> Result<String, String> {
    if command.trim().is_empty() {
        return Err("command is empty".into());
    }
    if !valid_name(name) {
        return Err("name must be letters, digits, '-', '_' or '.'".into());
    }
    if procs().lock().unwrap().contains_key(name) {
        return Err(format!("process {name:?} already exists"));
    }
    let dir = match cwd.map(str::trim).filter(|s| !s.is_empty()) {
        Some(cwd) => {
            let path = root.join(cwd);
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            path
        }
        None => root.to_path_buf(),
    };
    let raw = if command.trim_start().starts_with('"') {
        format!("\"{command}\"")
    } else {
        command.to_string()
    };
    let mut cmd = Command::new("cmd");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.arg("/C").raw_arg(&raw);
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    {
        cmd.arg("/C").arg(&raw);
    }
    cmd.current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn {name}: {e}"))?;
    let pid = child.id();
    let logs = Arc::new(Mutex::new(VecDeque::new()));
    if let Some(out) = child.stdout.take() {
        reader(out, logs.clone());
    }
    if let Some(err) = child.stderr.take() {
        reader(err, logs.clone());
    }
    let proc = Proc {
        name: name.to_string(),
        command: command.to_string(),
        pid,
        child,
        status: "running".into(),
        started: now(),
        logs,
    };
    procs()
        .lock()
        .unwrap()
        .insert(name.to_string(), Arc::new(Mutex::new(proc)));
    let cwd_display = dir.display().to_string();
    let cwd_display = cwd_display
        .strip_prefix("\\\\?\\")
        .unwrap_or(&cwd_display);
    Ok(format!(
        "process_start: {name} running (pid {pid})\ncommand: {command}\ncwd: {cwd_display}"
    ))
}

fn status_of(proc: &mut Proc) -> String {
    if proc.status == "running" {
        match proc.child.try_wait() {
            Ok(Some(status)) => {
                proc.status = match status.code() {
                    Some(0) => "exited 0".into(),
                    Some(code) => format!("failed {code}"),
                    None => "exited".into(),
                };
            }
            Ok(None) => {}
            Err(_) => proc.status = "unknown".into(),
        }
    }
    proc.status.clone()
}

pub fn list() -> String {
    let map = procs().lock().unwrap();
    if map.is_empty() {
        return "no managed processes".into();
    }
    let mut out = format!("managed processes ({}):\n", map.len());
    for proc in map.values() {
        let mut guard = proc.lock().unwrap();
        let status = status_of(&mut guard);
        out.push_str(&format!(
            "- {} [{}] pid {} · {}s · {}\n",
            guard.name,
            status,
            guard.pid,
            now().saturating_sub(guard.started),
            guard.command
        ));
    }
    out
}

pub fn snapshot() -> Vec<ProcView> {
    let map = procs().lock().unwrap();
    let mut out = Vec::new();
    for proc in map.values() {
        let mut guard = proc.lock().unwrap();
        let status = status_of(&mut guard);
        out.push(ProcView {
            name: guard.name.clone(),
            command: guard.command.clone(),
            pid: guard.pid,
            status,
            started: guard.started,
            age: now().saturating_sub(guard.started),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn logs(name: &str, tail: usize) -> String {
    let Some(proc) = procs().lock().unwrap().get(name).cloned() else {
        return format!("process_logs failed: unknown process {name:?}");
    };
    let mut guard = proc.lock().unwrap();
    let status = status_of(&mut guard);
    let tail = tail.clamp(1, 500);
    let logs = guard.logs.lock().unwrap();
    let skip = logs.len().saturating_sub(tail);
    let lines: Vec<&String> = logs.iter().skip(skip).collect();
    if lines.is_empty() {
        return format!("process {name} [{status}]: no output yet");
    }
    let mut out = format!("process {name} [{status}], last {} line(s):\n", lines.len());
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

pub fn stop(name: &str) -> String {
    let Some(proc) = procs().lock().unwrap().get(name).cloned() else {
        return format!("process_stop failed: unknown process {name:?}");
    };
    let mut guard = proc.lock().unwrap();
    if status_of(&mut guard) != "running" {
        return format!("process {name} is already {}", guard.status);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &guard.pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-9", &guard.pid.to_string()])
            .status();
    }
    let _ = guard.child.wait();
    guard.status = "stopped".into();
    format!("process_stop: {name} stopped (pid {})", guard.pid)
}

pub fn stop_all() -> usize {
    let map = procs().lock().unwrap();
    let mut count = 0;
    for proc in map.values() {
        let mut guard = proc.lock().unwrap();
        if status_of(&mut guard) == "running" {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill")
                    .args(["/PID", &guard.pid.to_string(), "/T", "/F"])
                    .creation_flags(0x0800_0000)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(not(windows))]
            {
                let _ = Command::new("kill")
                    .args(["-9", &guard.pid.to_string()])
                    .status();
            }
            let _ = guard.child.wait();
            guard.status = "stopped".into();
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe() {
        assert!(valid_name("dev-server"));
        assert!(valid_name("metro_1"));
        assert!(!valid_name(""));
        assert!(!valid_name("a b"));
        assert!(!valid_name("../x"));
    }
}
