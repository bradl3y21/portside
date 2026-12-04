//! App settings on disk: one JSON file, read at startup, written on close.
//!
//! Kept separate from chat sessions so a settings write never touches a
//! transcript. Fields are strings to mirror the web inputs directly;
//! `#[serde(default)]` means an older or partial file still loads.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Settings {
    // llama.cpp fields (the daily driver). Kept exactly as they were so an
    // existing settings.json still round-trips unchanged.
    pub ctx: String,
    pub cache: String,
    pub port: String,
    pub pack: String,
    pub hot: String,
    pub mmproj: String,
    pub web: bool,
    /// Last model picked in the Models page. Empty means "no preference yet".
    pub model: String,
    /// "auto" or an explicit profile id: edge0, coder, small, default.
    #[serde(default = "default_profile")]
    pub profile: String,
    /// Hugging Face access token for gated/private repos. Empty is anonymous.
    #[serde(default)]
    pub hf_token: String,

    // Edge0 fields. Separate from the llama.cpp ones so switching engines does
    // not carry a 131072-token context into a 122B GGUF launch (or the reverse).
    pub e_ctx: String,
    pub e_port: String,
    pub e_conv_cache_mib: String,
    pub e_kv_resident: String,
    pub e_expert_cache_mib: String,
    pub e_vram_reserve_mib: String,
    pub e_verify_timeout_s: String,

    // Haru-4B voice. The reference clip is a separate file the user owns; the
    // app only stores its path and uploads it to the local Haru server when a
    // conversation starts.
    pub voice_port: String,
    pub voice_model: String,
    pub voice_python: String,
    pub voice_ref: String,

    // Coding workspace. `code` is the explicit opt-in for the read-only
    // workspace tools; an empty workspace means they stay off.
    pub workspace: String,
    pub current_project: String,
    pub code: bool,
    /// Reasoning is on by default in code mode; `/think` turns it off.
    #[serde(default = "default_true")]
    pub code_think: bool,
    /// Keep working through an unfinished mission without the user having to
    /// send another message. The mission steps are the stopping contract.
    #[serde(default = "default_true")]
    pub mission_auto_continue: bool,
    /// Flash the taskbar and beep when a turn finishes or fails.
    #[serde(default = "default_true")]
    pub notify_done: bool,
    /// How many `task` children may run at once. Set this to the model
    /// server's parallel slots minus one, so the parent turn keeps a slot.
    #[serde(default = "default_subagent_parallel")]
    pub subagent_parallel: String,
    /// When true, the server's reported slots override the number above.
    #[serde(default = "default_true")]
    pub subagent_auto_slots: bool,
    /// Server slots used while a durable team is running. Normal chat still
    /// starts with one slot so it keeps the full context window.
    #[serde(default = "default_team_parallel")]
    pub team_parallel: String,
    /// Per-task wall-clock and completion-token limits, used when a task does
    /// not carry its own values. Writers get more room than read-only roles.
    #[serde(default = "default_team_writer_secs")]
    pub team_writer_secs: String,
    #[serde(default = "default_team_writer_tokens")]
    pub team_writer_tokens: String,
    #[serde(default = "default_team_read_secs")]
    pub team_read_secs: String,
    #[serde(default = "default_team_read_tokens")]
    pub team_read_tokens: String,
    /// Pre-check the Team form's Edge0 planning handoff for project runs.
    #[serde(default)]
    pub team_edge_plan: bool,
    /// Let the handoff start Edge0 when it is not already running. Off means
    /// the plan uses only an Edge0 server that is already healthy.
    #[serde(default)]
    pub edge_auto_start: bool,
    /// Preferred target for the REA reverse-engineering server. Empty means
    /// the user names the target in the prompt.
    #[serde(default)]
    pub rea_target: String,
    /// Client-wide approvals default for writes when the project does not set
    /// `permissions.writes`. Explicit project modes win.
    #[serde(default = "default_allow_policy")]
    pub permissions_writes: String,
    /// Same for shell commands and `permissions.shell`.
    #[serde(default = "default_allow_policy")]
    pub permissions_shell: String,
    /// Extra user system instructions, appended after Portside's built-in
    /// prompt so the user can tune model behavior without a code change.
    pub system_prompt: String,
}

fn default_allow_policy() -> String {
    "allow".into()
}

fn default_true() -> bool {
    true
}

fn default_profile() -> String {
    "auto".into()
}

fn default_subagent_parallel() -> String {
    "4".into()
}

fn default_team_parallel() -> String {
    "2".into()
}

fn default_team_writer_secs() -> String {
    "1200".into()
}

fn default_team_writer_tokens() -> String {
    "30000".into()
}

fn default_team_read_secs() -> String {
    "600".into()
}

fn default_team_read_tokens() -> String {
    "15000".into()
}

fn budget_pair(raw_secs: &str, raw_tokens: &str, secs: u64, tokens: u32) -> (u64, u32) {
    let secs = raw_secs
        .trim()
        .parse::<u64>()
        .unwrap_or(secs)
        .clamp(60, 24 * 60 * 60);
    let tokens = raw_tokens
        .trim()
        .parse::<u32>()
        .unwrap_or(tokens)
        .clamp(1_000, 1_000_000);
    (secs, tokens)
}

impl Settings {
    /// Clamp the UI string to a safe worker count. A missing or malformed
    /// value falls back to four, which is useful on a multi-slot server and
    /// still safe on a single-slot one because requests simply queue.
    pub fn subagent_limit(&self) -> usize {
        self.subagent_parallel
            .trim()
            .parse::<usize>()
            .unwrap_or(4)
            .clamp(1, 8)
    }

    /// Effective worker count. In auto mode the server's advertised slot count
    /// wins (leaving one slot for the parent), still capped at 8. Without a
    /// reported slot count, the configured number is used.
    pub fn subagent_limit_for(&self, slots: Option<u32>) -> usize {
        if self.subagent_auto_slots {
            if let Some(n) = slots {
                return (n.saturating_sub(1).max(1) as usize).clamp(1, 8);
            }
        }
        self.subagent_limit()
    }

    /// Team runs use all of their server slots; the team has no separate parent
    /// turn to reserve one. Normal chat never calls this.
    pub fn team_parallel_limit(&self) -> u32 {
        self.team_parallel
            .trim()
            .parse::<u32>()
            .unwrap_or(2)
            .clamp(1, 4)
    }

    /// Default wall-clock and completion-token window for a writer task.
    pub fn team_writer_budget(&self) -> (u64, u32) {
        budget_pair(
            &self.team_writer_secs,
            &self.team_writer_tokens,
            1200,
            30_000,
        )
    }

    /// Default window for research, verification and review tasks.
    pub fn team_read_budget(&self) -> (u64, u32) {
        budget_pair(&self.team_read_secs, &self.team_read_tokens, 600, 15_000)
    }
}

fn path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let d = Path::new(&base).join("llm-client");
    let _ = fs::create_dir_all(&d);
    d.join("settings.json")
}

fn parse(body: &str) -> Option<Settings> {
    // A settings file saved by Notepad or Windows PowerShell may start with a
    // UTF-8 BOM; serde does not skip it.
    serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()
}

pub fn load() -> Option<Settings> {
    parse(&fs::read_to_string(path()).ok()?)
}

pub fn save(s: &Settings) -> Result<(), String> {
    let p = path();
    let body = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    fs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_defaults_on_and_can_be_turned_off() {
        let s = parse("{}").unwrap();
        assert!(s.code_think);
        let s = parse(r#"{"code_think": false}"#).unwrap();
        assert!(!s.code_think);
    }

    #[test]
    fn parse_accepts_a_utf8_bom() {
        let s = parse("\u{feff}{\"code_think\": false}").unwrap();
        assert!(!s.code_think);
    }

    #[test]
    fn subagent_parallel_defaults_and_clamps() {
        let s = parse("{}").unwrap();
        assert_eq!(s.subagent_limit(), 4);
        assert_eq!(s.subagent_limit_for(None), 4);
        assert_eq!(s.subagent_limit_for(Some(6)), 5);
        assert_eq!(s.subagent_limit_for(Some(1)), 1);
        assert_eq!(s.subagent_limit_for(Some(20)), 8);
        assert_eq!(s.team_parallel_limit(), 2);
        let s = parse(r#"{"team_parallel": "9"}"#).unwrap();
        assert_eq!(s.team_parallel_limit(), 4);
        let s = parse(r#"{"team_parallel": "0"}"#).unwrap();
        assert_eq!(s.team_parallel_limit(), 1);
        let s = parse(r#"{"subagent_parallel": "7"}"#).unwrap();
        assert_eq!(s.subagent_limit(), 7);
        let s = parse(r#"{"subagent_parallel": "99"}"#).unwrap();
        assert_eq!(s.subagent_limit(), 8);
        let s = parse(r#"{"subagent_parallel": "0"}"#).unwrap();
        assert_eq!(s.subagent_limit(), 1);
        let s = parse(r#"{"subagent_parallel": "junk"}"#).unwrap();
        assert_eq!(s.subagent_limit(), 4);
        let s = parse(r#"{"subagent_auto_slots": false, "subagent_parallel": "3"}"#).unwrap();
        assert_eq!(s.subagent_limit_for(Some(8)), 3);
    }

    #[test]
    fn team_budgets_default_and_clamp() {
        let s = parse("{}").unwrap();
        assert_eq!(s.team_writer_budget(), (1200, 30_000));
        assert_eq!(s.team_read_budget(), (600, 15_000));
        let s = parse(
            r#"{"team_writer_secs":"900","team_writer_tokens":"42000",
                "team_read_secs":"300","team_read_tokens":"12000"}"#,
        )
        .unwrap();
        assert_eq!(s.team_writer_budget(), (900, 42_000));
        assert_eq!(s.team_read_budget(), (300, 12_000));
        let s = parse(
            r#"{"team_writer_secs":"1","team_writer_tokens":"1",
                "team_read_secs":"999999","team_read_tokens":"99999999"}"#,
        )
        .unwrap();
        assert_eq!(s.team_writer_budget(), (60, 1_000));
        assert_eq!(s.team_read_budget(), (86_400, 1_000_000));
        let s = parse(
            r#"{"team_writer_secs":"junk","team_writer_tokens":"junk"}"#,
        )
        .unwrap();
        assert_eq!(s.team_writer_budget(), (1200, 30_000));
    }

    #[test]
    fn edge_plan_and_auto_start_default_off() {
        let s = parse("{}").unwrap();
        assert!(!s.team_edge_plan);
        assert!(!s.edge_auto_start);
        let s = parse(r#"{"team_edge_plan":true,"edge_auto_start":true}"#).unwrap();
        assert!(s.team_edge_plan);
        assert!(s.edge_auto_start);
    }

    #[test]
    fn profile_defaults_to_auto_and_accepts_an_override() {
        let s = parse("{}").unwrap();
        assert_eq!(s.profile, "auto");
        let s = parse(r#"{"profile": "small"}"#).unwrap();
        assert_eq!(s.profile, "small");
    }

    #[test]
    fn rea_target_defaults_empty_and_round_trips() {
        let s = parse("{}").unwrap();
        assert!(s.rea_target.is_empty());
        let s = parse(r#"{"rea_target":"C:\\tools\\app.exe"}"#).unwrap();
        assert_eq!(s.rea_target, r"C:\tools\app.exe");
    }

    #[test]
    fn mission_mode_and_notifications_default_on() {
        let s = parse("{}").unwrap();
        assert!(s.mission_auto_continue);
        assert!(s.notify_done);
        let s = parse(r#"{"mission_auto_continue":false,"notify_done":false}"#).unwrap();
        assert!(!s.mission_auto_continue);
        assert!(!s.notify_done);
    }

    #[test]
    fn approvals_default_to_allow_and_can_be_set() {
        let s = parse("{}").unwrap();
        assert_eq!(s.permissions_writes, "allow");
        assert_eq!(s.permissions_shell, "allow");
        let s = parse(r#"{"permissions_writes":"ask","permissions_shell":"deny"}"#).unwrap();
        assert_eq!(s.permissions_writes, "ask");
        assert_eq!(s.permissions_shell, "deny");
    }
}
