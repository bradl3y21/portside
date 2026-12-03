//! Project-level configuration, loaded from `.portside.json` at the project
//! root.
//!
//! The first supported feature is a verification gate: one command, a success
//! token and optional failure tokens. A gate is evidence, not an exit code.
//! Blender, for example, exits 0 even when a `--python` script raises.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const FILE: &str = ".portside.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LspServerConfig {
    /// Language server executable or command name.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QualityConfig {
    /// Optional build artifact whose size is checked.
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub max_artifact_mb: Option<f64>,
    #[serde(default)]
    pub max_workspace_mb: Option<f64>,
    /// Case-insensitive source patterns that fail the quality report.
    #[serde(default)]
    pub forbidden: Vec<String>,
    #[serde(default)]
    pub lint: Option<String>,
    #[serde(default)]
    pub test: Option<String>,
    #[serde(default)]
    pub audit: Option<String>,
    /// Direct dependency count budget, read from the project manifest.
    #[serde(default)]
    pub max_dependencies: Option<usize>,
    /// Optional probe that prints STARTUP_MS=... and RSS_MB=... lines.
    #[serde(default)]
    pub perf: Option<String>,
    #[serde(default)]
    pub startup_ms: Option<u64>,
    #[serde(default)]
    pub max_rss_mb: Option<f64>,
    /// Optional axe or Lighthouse JSON command. Violations fail the report.
    #[serde(default)]
    pub a11y: Option<String>,
    /// Timeout for quality commands, default 180 seconds.
    #[serde(default)]
    pub command_timeout: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProjectConfig {
    #[serde(default)]
    pub gate: Option<GateConfig>,
    #[serde(default)]
    pub test: Option<String>,
    #[serde(default)]
    pub lint: Option<String>,
    /// Fast compile/typecheck command run after edits, before the full gate.
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub build: Option<String>,
    /// Project conventions for the model. Kept here so a new chat does not
    /// have to rediscover them.
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub quality: QualityConfig,
    /// Named local folders or files for `@name` prompt mentions.
    #[serde(default)]
    pub references: BTreeMap<String, String>,
    /// Optional language servers keyed by language id (rust, python, …).
    #[serde(default)]
    pub lsp: BTreeMap<String, LspServerConfig>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Rule {
    pub action: String,
    pub resource: String,
    pub effect: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Permissions {
    /// Default for shell commands: allow, ask or deny. A project that sets the
    /// key wins over the client's Settings default.
    #[serde(default = "default_allow")]
    pub shell: String,
    /// Default for write/edit tools: allow, ask or deny.
    #[serde(default = "default_allow")]
    pub writes: String,
    /// Default for MCP tool calls: allow, ask or deny. MCP servers can execute
    /// code in another app (Blender), so this is deny unless the project opts in.
    #[serde(default = "default_deny")]
    pub mcp: String,
    /// Optional subset of configured MCP servers offered to the model. Empty
    /// means every enabled server. Cuts tool context for slow local models.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Case-insensitive command prefixes that are allowed without a prompt.
    #[serde(default)]
    pub allow: Vec<String>,
    /// Case-insensitive command prefixes that are refused outright.
    #[serde(default)]
    pub deny: Vec<String>,
    /// Ordered allow/ask/deny rules. The last matching rule wins.
    #[serde(default)]
    pub rules: Vec<Rule>,
}

fn default_allow() -> String {
    "allow".into()
}

fn default_deny() -> String {
    "deny".into()
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            shell: default_allow(),
            writes: default_allow(),
            mcp: default_deny(),
            mcp_servers: Vec::new(),
            allow: Vec::new(),
            deny: Vec::new(),
            rules: Vec::new(),
        }
    }
}

/// Client Settings values are free-form strings; only the three modes are
/// accepted. An unknown value asks rather than silently allowing.
pub fn normalize_policy(value: &str) -> String {
    let value = value.trim().to_lowercase();
    match value.as_str() {
        "allow" | "ask" | "deny" => value,
        _ => "ask".into(),
    }
}

/// Apply the client-wide Settings modes. The client is authoritative so a
/// deliberate "never ask" setting cannot be undone by a project file. Shell
/// deny prefixes still win over the mode.
pub fn apply_client_defaults(permissions: &mut Permissions, writes: &str, shell: &str) {
    permissions.writes = normalize_policy(writes);
    permissions.shell = normalize_policy(shell);
}

/// Apply one of Claude's permission modes to the defaults. Rules are left
/// alone, so an explicit allow can still cut through an `ask` default.
pub fn apply_mode(permissions: &mut Permissions, mode: &str) {
    match mode.trim().to_ascii_lowercase().as_str() {
        "plan" => {
            permissions.shell = "deny".into();
            permissions.writes = "deny".into();
            permissions.mcp = "deny".into();
        }
        "acceptedits" => {
            permissions.shell = "ask".into();
            permissions.writes = "allow".into();
            permissions.mcp = "deny".into();
        }
        "bypasspermissions" => {
            permissions.shell = "allow".into();
            permissions.writes = "allow".into();
            permissions.mcp = "allow".into();
        }
        _ => {}
    }
}

/// Translate Claude `allowed-tools` specs into one-turn permissions. A bare
/// `Bash` or `Write` grants the whole tool; a pattern such as
/// `Bash(git status)` adds only that rule.
pub fn grant_tools(permissions: &mut Permissions, specs: &[String]) {
    for spec in specs {
        let Some(rule) = claude_rule(spec, "allow") else {
            continue;
        };
        if spec.contains('(') || spec.starts_with("mcp__") {
            if spec.starts_with("mcp__") {
                permissions.mcp = "allow".into();
                permissions.rules.push(Rule {
                    action: "mcp".into(),
                    resource: "*".into(),
                    effect: "deny".into(),
                });
            }
            permissions.rules.push(rule);
            continue;
        }
        match rule.action.as_str() {
            "shell" => permissions.shell = "allow".into(),
            "write" | "edit" => permissions.writes = "allow".into(),
            "mcp" => permissions.mcp = "allow".into(),
            _ => permissions.rules.push(rule),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Allow,
    Ask,
    Deny,
}

fn policy_from_mode(mode: &str) -> Policy {
    match mode.trim().to_lowercase().as_str() {
        "allow" => Policy::Allow,
        "deny" => Policy::Deny,
        _ => Policy::Ask,
    }
}

pub fn check_command(cfg: &ProjectConfig) -> Option<&str> {
    cfg.check
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn glob_match(pattern: &str, value: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let value: Vec<char> = value.to_lowercase().chars().collect();
    let mut dp = vec![false; value.len() + 1];
    dp[0] = true;
    for ch in pattern {
        let mut next = vec![false; value.len() + 1];
        if ch == '*' {
            next[0] = dp[0];
            for index in 1..=value.len() {
                next[index] = dp[index] || next[index - 1];
            }
        } else {
            for index in 1..=value.len() {
                next[index] = dp[index - 1] && (ch == '?' || ch == value[index - 1]);
            }
        }
        dp = next;
    }
    dp[value.len()]
}

fn resource_matches(pattern: &str, resource: &str) -> bool {
    let pattern = pattern.replace('\\', "/");
    let resource = resource.replace('\\', "/");
    if glob_match(&pattern, &resource) {
        return true;
    }
    // OpenCode's `git status *` also matches `git status`.
    if let Some(prefix) = pattern.trim_end().strip_suffix('*') {
        let prefix = prefix.trim_end();
        if !prefix.is_empty() && glob_match(prefix, &resource) {
            return true;
        }
    }
    false
}

/// Last matching rule wins. `action: "*"` matches every action.
pub fn rule_policy(rules: &[Rule], action: &str, resource: &str) -> Option<Policy> {
    let mut matched = None;
    for rule in rules {
        if !rule.action.eq_ignore_ascii_case(action) && rule.action != "*" {
            continue;
        }
        if resource_matches(&rule.resource, resource) {
            matched = Some(policy_from_mode(&rule.effect));
        }
    }
    matched
}

pub fn mcp_policy(permissions: &Permissions) -> Policy {
    policy_from_mode(&permissions.mcp)
}

pub fn mcp_policy_for(permissions: &Permissions, tool: &str) -> Policy {
    rule_policy(&permissions.rules, "mcp", tool)
        .or_else(|| rule_policy(&permissions.rules, "mcp", "*"))
        .unwrap_or_else(|| mcp_policy(permissions))
}

/// Deny wins in every layer, then rules follow last-match-wins, then allow
/// prefixes, then the default shell mode. A project cannot accidentally allow
/// a destructive command it also listed in `deny`, and a Claude allow rule
/// cannot cut through that deny prefix.
pub fn shell_policy(permissions: &Permissions, command: &str) -> Policy {
    let command = command.trim().to_lowercase();
    if rule_policy(&permissions.rules, "shell", &command) == Some(Policy::Deny) {
        return Policy::Deny;
    }
    if permissions
        .deny
        .iter()
        .any(|prefix| !prefix.trim().is_empty() && command.starts_with(&prefix.trim().to_lowercase()))
    {
        return Policy::Deny;
    }
    if let Some(policy) = rule_policy(&permissions.rules, "shell", &command) {
        return policy;
    }
    if permissions
        .allow
        .iter()
        .any(|prefix| !prefix.trim().is_empty() && command.starts_with(&prefix.trim().to_lowercase()))
    {
        return Policy::Allow;
    }
    policy_from_mode(&permissions.shell)
}

pub fn writes_policy(permissions: &Permissions) -> Policy {
    rule_policy(&permissions.rules, "edit", "*")
        .or_else(|| rule_policy(&permissions.rules, "write", "*"))
        .or_else(|| rule_policy(&permissions.rules, "*", "*"))
        .unwrap_or_else(|| policy_from_mode(&permissions.writes))
}

pub fn writes_policy_for(permissions: &Permissions, path: &str) -> Policy {
    rule_policy(&permissions.rules, "edit", path)
        .or_else(|| rule_policy(&permissions.rules, "write", path))
        .or_else(|| rule_policy(&permissions.rules, "*", path))
        .unwrap_or_else(|| writes_policy(permissions))
}

pub(crate) fn claude_rule(spec: &str, effect: &str) -> Option<Rule> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    let (action, resource) = if let Some(rest) = spec
        .strip_prefix("Bash(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let rest = rest.trim();
        let resource = if let Some(prefix) = rest.strip_suffix(":*") {
            format!("{}*", prefix.trim_end_matches(':'))
        } else {
            rest.to_string()
        };
        ("shell", resource)
    } else if let Some(rest) = spec
        .strip_prefix("Edit(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        ("edit", rest.trim().to_string())
    } else if let Some(rest) = spec
        .strip_prefix("Write(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        ("write", rest.trim().to_string())
    } else if let Some(rest) = spec
        .strip_prefix("NotebookEdit(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        ("write", rest.trim().to_string())
    } else if spec.starts_with("mcp__") {
        ("mcp", spec.to_string())
    } else if spec == "Bash" {
        ("shell", "*".into())
    } else if spec == "Edit" || spec == "Write" || spec == "MultiEdit" {
        ("edit", "*".into())
    } else {
        // Unknown tool names are kept as a narrow wildcard rule. Deny and ask
        // still apply; an allow that never matches is harmless.
        ("*", spec.to_string())
    };
    Some(Rule {
        action: action.to_string(),
        resource: resource.replace('\\', "/"),
        effect: effect.to_string(),
    })
}

/// Merge Claude's `permissions.allow/deny/ask` rules into the Portside model.
/// Deny runs last so it wins over allow and ask, matching Claude's precedence.
/// The committed project file only contributes rules when the project is
/// trusted, so a cloned repository cannot grant itself shell access.
pub fn merge_claude_permissions(permissions: &mut Permissions, root: &Path) {
    let mut allow = Vec::new();
    let mut ask = Vec::new();
    let mut deny = Vec::new();
    for path in crate::hooks::settings_files(root) {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(settings) = serde_json::from_str::<serde_json::Value>(
            text.trim_start_matches('\u{feff}'),
        ) else {
            continue;
        };
        let Some(rules) = settings.get("permissions") else {
            continue;
        };
        for (key, bucket) in [
            ("allow", &mut allow),
            ("ask", &mut ask),
            ("deny", &mut deny),
        ] {
            let Some(items) = rules.get(key).and_then(|value| value.as_array()) else {
                continue;
            };
            for spec in items.iter().filter_map(|value| value.as_str()) {
                if let Some(rule) = claude_rule(spec, key) {
                    bucket.push(rule);
                }
            }
        }
    }
    permissions.rules.extend(allow);
    permissions.rules.extend(ask);
    permissions.rules.extend(deny);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GateConfig {
    pub command: String,
    /// Token that proves success, e.g. `TEST_PASS`.
    #[serde(default)]
    pub pass: Option<String>,
    /// Tokens that prove failure, e.g. `TEST_FAIL` or a traceback header.
    #[serde(default)]
    pub fail: Vec<String>,
    #[serde(default = "default_timeout")]
    pub timeout: u64,
}

fn default_timeout() -> u64 {
    300
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
    Unknown,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
            Verdict::Unknown => "unknown",
        }
    }
}

/// Read the config next to the project. A missing file is not an error; a
/// malformed file is, so the user can see why the gate is unavailable.
pub fn load(root: &str) -> Result<ProjectConfig, String> {
    if root.trim().is_empty() {
        return Ok(ProjectConfig::default());
    }
    let path = Path::new(root).join(FILE);
    if !path.exists() {
        return Ok(ProjectConfig::default());
    }
    let body = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let body = body.trim_start_matches('\u{feff}');
    let cfg: ProjectConfig =
        serde_json::from_str(body).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut cfg = normalize(cfg, &path.display().to_string())?;
    merge_claude_permissions(&mut cfg.permissions, Path::new(root));
    Ok(cfg)
}

fn normalize(mut cfg: ProjectConfig, label: &str) -> Result<ProjectConfig, String> {
    if cfg.permissions.shell.trim().is_empty() {
        cfg.permissions.shell = default_allow();
    }
    if cfg.permissions.writes.trim().is_empty() {
        cfg.permissions.writes = default_allow();
    }
    cfg.permissions.shell = normalize_mode(&cfg.permissions.shell, label, "permissions.shell")?;
    cfg.permissions.writes = normalize_mode(&cfg.permissions.writes, label, "permissions.writes")?;
    cfg.permissions.allow.retain(|prefix| !prefix.trim().is_empty());
    cfg.permissions.deny.retain(|prefix| !prefix.trim().is_empty());
    if let Some(gate) = cfg.gate.as_mut() {
        gate.command = gate.command.trim().to_string();
        if gate.command.is_empty() {
            return Err(format!("{label}: gate.command is empty"));
        }
        gate.timeout = gate.timeout.clamp(1, 900);
        gate.fail.retain(|s| !s.trim().is_empty());
        if let Some(pass) = gate.pass.as_mut() {
            *pass = pass.trim().to_string();
            if pass.is_empty() {
                gate.pass = None;
            }
        }
    }
    let quality = &mut cfg.quality;
    for command in [
        &mut quality.lint,
        &mut quality.test,
        &mut quality.audit,
        &mut quality.perf,
        &mut quality.a11y,
        &mut cfg.check,
    ] {
        if let Some(value) = command.as_mut() {
            *value = value.trim().to_string();
            if value.is_empty() {
                *command = None;
            }
        }
    }
    quality.forbidden.retain(|s| !s.trim().is_empty());
    quality.command_timeout = Some(quality.command_timeout.unwrap_or(180).clamp(5, 1800));
    for server in cfg.lsp.values_mut() {
        server.command = server.command.trim().to_string();
        server.args.retain(|arg| !arg.trim().is_empty());
    }
    cfg.lsp.retain(|_, server| !server.command.is_empty());
    Ok(cfg)
}

fn normalize_mode(value: &str, label: &str, field: &str) -> Result<String, String> {
    let value = value.trim().to_lowercase();
    match value.as_str() {
        "allow" | "ask" | "deny" => Ok(value),
        _ => Err(format!("{label}: {field} must be allow, ask or deny")),
    }
}

/// A gate passes only on evidence.
///
/// Precedence: a failure token or a Python traceback wins; otherwise a
/// configured pass token must be present and the command must exit 0. With no
/// pass token, the exit code is the fallback. A configured pass token that is
/// absent with exit 0 is `Unknown`, not a pass.
pub fn verdict(output: &str, exit: i32, pass: Option<&str>, fail: &[String]) -> Verdict {
    const TRACEBACK: &str = "Traceback (most recent call last)";
    let failed = output.contains(TRACEBACK)
        || fail
            .iter()
            .any(|token| !token.trim().is_empty() && output.contains(token));
    if failed {
        return Verdict::Fail;
    }
    match pass.map(str::trim).filter(|p| !p.is_empty()) {
        Some(token) => {
            if output.contains(token) {
                if exit == 0 {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                }
            } else {
                Verdict::Unknown
            }
        }
        None => {
            if exit == 0 {
                Verdict::Pass
            } else {
                Verdict::Fail
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_gate_and_applies_defaults() {
        let cfg: ProjectConfig = serde_json::from_str(
            r#"{
                "gate": {
                    "command": "  blender --background --python test.py  ",
                    "pass": "TEST_PASS"
                }
            }"#,
        )
        .unwrap();
        let cfg = normalize(cfg, "test").unwrap();
        let gate = cfg.gate.unwrap();
        assert_eq!(gate.command, "blender --background --python test.py");
        assert_eq!(gate.pass.as_deref(), Some("TEST_PASS"));
        assert_eq!(gate.timeout, 300);
    }

    #[test]
    fn traceback_is_failure_even_on_exit_zero() {
        let output = "BLENDER 5.2.2\nTraceback (most recent call last):\n  File ...";
        assert_eq!(verdict(output, 0, Some("TEST_PASS"), &[]), Verdict::Fail);
    }

    #[test]
    fn pass_token_is_required_when_configured() {
        assert_eq!(verdict("ran fine", 0, Some("TEST_PASS"), &[]), Verdict::Unknown);
        assert_eq!(verdict("TEST_PASS", 0, Some("TEST_PASS"), &[]), Verdict::Pass);
        assert_eq!(verdict("TEST_PASS", 1, Some("TEST_PASS"), &[]), Verdict::Fail);
    }

    #[test]
    fn failure_tokens_win_over_a_pass_token() {
        let fail = vec!["TEST_FAIL".to_string()];
        assert_eq!(
            verdict("TEST_PASS\nTEST_FAIL", 0, Some("TEST_PASS"), &fail),
            Verdict::Fail
        );
    }

    #[test]
    fn exit_code_is_the_fallback_without_a_pass_token() {
        assert_eq!(verdict("ok", 0, None, &[]), Verdict::Pass);
        assert_eq!(verdict("bad", 2, None, &[]), Verdict::Fail);
    }

    #[test]
    fn permissions_default_to_allow() {
        let cfg: ProjectConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.permissions.shell, "allow");
        assert_eq!(cfg.permissions.writes, "allow");
        assert_eq!(shell_policy(&cfg.permissions, "dir"), Policy::Allow);
        assert_eq!(writes_policy(&cfg.permissions), Policy::Allow);
    }

    #[test]
    fn agent_rules_use_last_match_wins() {
        let permissions = Permissions {
            rules: vec![
                Rule {
                    action: "edit".into(),
                    resource: "*".into(),
                    effect: "allow".into(),
                },
                Rule {
                    action: "edit".into(),
                    resource: "src/*".into(),
                    effect: "deny".into(),
                },
                Rule {
                    action: "shell".into(),
                    resource: "git push *".into(),
                    effect: "deny".into(),
                },
                Rule {
                    action: "shell".into(),
                    resource: "git *".into(),
                    effect: "allow".into(),
                },
            ],
            ..Permissions::default()
        };
        assert_eq!(writes_policy_for(&permissions, "src/main.rs"), Policy::Deny);
        assert_eq!(writes_policy_for(&permissions, "README.md"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "git status --short"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "git push origin"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "cargo test"), Policy::Allow);
        let denied = Permissions {
            rules: vec![Rule {
                action: "shell".into(),
                resource: "git push *".into(),
                effect: "deny".into(),
            }],
            ..Permissions::default()
        };
        assert_eq!(shell_policy(&denied, "git push origin"), Policy::Deny);
        assert_eq!(shell_policy(&denied, "git status"), Policy::Allow);
    }

    #[test]
    fn client_modes_override_project_modes() {
        let mut permissions = Permissions {
            writes: "deny".into(),
            shell: "ask".into(),
            ..Permissions::default()
        };
        apply_client_defaults(&mut permissions, "allow", "allow");
        assert_eq!(permissions.writes, "allow");
        assert_eq!(permissions.shell, "allow");
        apply_client_defaults(&mut permissions, "ask", "deny");
        assert_eq!(permissions.writes, "ask");
        assert_eq!(permissions.shell, "deny");
    }

    #[test]
    fn project_modes_load_but_client_settings_win() {
        let dir = std::env::temp_dir().join(format!("portside-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE), r#"{"permissions":{"writes":"ask"}}"#).unwrap();
        let mut cfg = load(dir.to_str().unwrap()).unwrap();
        assert_eq!(cfg.permissions.writes, "ask");
        assert_eq!(cfg.permissions.shell, "allow");
        apply_client_defaults(&mut cfg.permissions, "allow", "deny");
        assert_eq!(cfg.permissions.writes, "allow");
        assert_eq!(cfg.permissions.shell, "deny");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn deny_prefix_wins_over_allow_and_mode() {
        let mut permissions = Permissions {
            shell: "allow".into(),
            writes: "ask".into(),
            ..Permissions::default()
        };
        permissions.allow = vec!["del".into(), "git status".into()];
        permissions.deny = vec!["del /s".into()];
        assert_eq!(shell_policy(&permissions, "DEL /S quiet"), Policy::Deny);
        assert_eq!(shell_policy(&permissions, "del file.txt"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "git status --short"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "git push"), Policy::Allow);
        permissions.shell = "ask".into();
        assert_eq!(shell_policy(&permissions, "git push"), Policy::Ask);
    }

    #[test]
    fn write_mode_controls_writes() {
        let mut permissions = Permissions::default();
        assert_eq!(writes_policy(&permissions), Policy::Allow);
        permissions.writes = "ask".into();
        assert_eq!(writes_policy(&permissions), Policy::Ask);
        permissions.writes = "allow".into();
        assert_eq!(writes_policy(&permissions), Policy::Allow);
        permissions.writes = "deny".into();
        assert_eq!(writes_policy(&permissions), Policy::Deny);
    }

    #[test]
    fn parses_quality_budgets_patterns_and_commands() {
        let cfg: ProjectConfig = serde_json::from_str(
            r#"{
                "quality": {
                    "artifact": "target/release/app.exe",
                    "max_artifact_mb": 30,
                    "max_workspace_mb": 12.5,
                    "forbidden": [" eval(", "innerHTML"],
                    "lint": "cargo clippy",
                    "test": "cargo test",
                    "audit": "cargo audit",
                    "max_dependencies": 40,
                    "perf": "target/release/probe.exe",
                    "startup_ms": 500,
                    "max_rss_mb": 256,
                    "a11y": "node axe.js",
                    "command_timeout": 300
                }
            }"#,
        )
        .unwrap();
        let cfg = normalize(cfg, "test").unwrap();
        assert_eq!(
            cfg.quality.artifact.as_deref(),
            Some("target/release/app.exe")
        );
        assert_eq!(cfg.quality.max_artifact_mb, Some(30.0));
        assert_eq!(cfg.quality.max_workspace_mb, Some(12.5));
        assert_eq!(cfg.quality.forbidden, [" eval(", "innerHTML"]);
        assert_eq!(cfg.quality.lint.as_deref(), Some("cargo clippy"));
        assert_eq!(cfg.quality.test.as_deref(), Some("cargo test"));
        assert_eq!(cfg.quality.audit.as_deref(), Some("cargo audit"));
        assert_eq!(cfg.quality.max_dependencies, Some(40));
        assert_eq!(cfg.quality.perf.as_deref(), Some("target/release/probe.exe"));
        assert_eq!(cfg.quality.startup_ms, Some(500));
        assert_eq!(cfg.quality.max_rss_mb, Some(256.0));
        assert_eq!(cfg.quality.a11y.as_deref(), Some("node axe.js"));
        assert_eq!(cfg.quality.command_timeout, Some(300));
    }

    #[test]
    fn check_command_is_optional_and_trimmed() {
        let cfg: ProjectConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(check_command(&cfg), None);
        let cfg: ProjectConfig =
            serde_json::from_str(r#"{"check":"  cargo check  "}"#).unwrap();
        let cfg = normalize(cfg, "test").unwrap();
        assert_eq!(check_command(&cfg), Some("cargo check"));
        let cfg: ProjectConfig = serde_json::from_str(r#"{"check":"   "}"#).unwrap();
        let cfg = normalize(cfg, "test").unwrap();
        assert_eq!(check_command(&cfg), None);
    }

    #[test]
    fn claude_permissions_merge_and_deny_wins() {
        let dir = std::env::temp_dir().join(format!(
            "portside-claude-perms-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(".claude/settings.local.json"),
            r#"{
                "permissions": {
                    "allow": ["Bash(git status:*)", "Edit(src/**)"],
                    "ask": ["Bash(cargo publish:*)"],
                    "deny": ["Bash(rm -rf:*)"]
                }
            }"#,
        )
        .unwrap();
        let mut permissions = Permissions::default();
        merge_claude_permissions(&mut permissions, &dir);
        assert_eq!(shell_policy(&permissions, "git status"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "git status --short"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "cargo publish"), Policy::Ask);
        assert_eq!(shell_policy(&permissions, "rm -rf target"), Policy::Deny);
        assert_eq!(writes_policy_for(&permissions, "src/main.rs"), Policy::Allow);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn untrusted_project_claude_allow_is_ignored() {
        let dir = std::env::temp_dir().join(format!(
            "portside-claude-perms-untrusted-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(".claude/settings.json"),
            r#"{"permissions":{"allow":["Bash(git push:*)"]}}"#,
        )
        .unwrap();
        let mut permissions = Permissions::default();
        permissions.shell = "deny".into();
        merge_claude_permissions(&mut permissions, &dir);
        assert_eq!(shell_policy(&permissions, "git push"), Policy::Deny);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deny_prefix_wins_over_claude_allow_rule() {
        let mut permissions = Permissions::default();
        permissions.deny.push("rm -rf".into());
        grant_tools(&mut permissions, &["Bash(rm -rf:*)".into()]);
        assert_eq!(shell_policy(&permissions, "rm -rf target"), Policy::Deny);
    }

    #[test]
    fn grant_tools_adds_pattern_rules_without_opening_the_mode() {
        let mut permissions = Permissions::default();
        permissions.shell = "ask".into();
        permissions.writes = "ask".into();
        grant_tools(
            &mut permissions,
            &["Bash(git status)".into(), "Edit(src/**)".into()],
        );
        assert_eq!(shell_policy(&permissions, "git status"), Policy::Allow);
        assert_eq!(shell_policy(&permissions, "cargo publish"), Policy::Ask);
        assert_eq!(writes_policy_for(&permissions, "src/main.rs"), Policy::Allow);
        assert_eq!(writes_policy_for(&permissions, "README.md"), Policy::Ask);
    }

    #[test]
    fn parses_named_references() {
        let cfg: ProjectConfig = serde_json::from_str(
            r#"{"references":{"docs":"C:/docs","api":"api"}}"#,
        )
        .unwrap();
        assert_eq!(cfg.references.get("docs").map(String::as_str), Some("C:/docs"));
        assert_eq!(cfg.references.get("api").map(String::as_str), Some("api"));
    }
}
