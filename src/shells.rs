//! Live shell process registry.
//!
//! A long build can hold its stdout pipe open through a grandchild (the Gradle
//! daemon is the usual culprit). The per-card Stop button calls this registry,
//! which kills the command tree by PID and lets the blocked reader finish.

use std::collections::HashSet;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

static ACTIVE: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();

fn active() -> &'static Mutex<HashSet<u32>> {
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

pub struct Guard(u32);

impl Guard {
    pub fn new(pid: u32) -> Guard {
        active().lock().unwrap().insert(pid);
        Guard(pid)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        active().lock().unwrap().remove(&self.0);
    }
}

/// Kill every shell currently owned by the app. Returns the number of trees
/// targeted. `taskkill /T` is important: a wrapper can exit while its daemon
/// child keeps the output pipe alive.
pub fn kill_all() -> usize {
    let pids: Vec<u32> = active().lock().unwrap().iter().copied().collect();
    for pid in &pids {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x0800_0000)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill")
                .args(["-9", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    active().lock().unwrap().clear();
    pids.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_remove_only_their_own_pid() {
        let a = Guard::new(1);
        let b = Guard::new(2);
        assert!(active().lock().unwrap().contains(&1));
        drop(a);
        assert!(!active().lock().unwrap().contains(&1));
        assert!(active().lock().unwrap().contains(&2));
        drop(b);
        assert!(active().lock().unwrap().is_empty());
    }
}