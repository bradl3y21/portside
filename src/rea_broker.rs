//! Host-side REA broker: serialize REA MCP calls and cache raw results by
//! target hash + tool + canonical arguments. The cache is a first step; a
//! future pass can move the queue and blobs into the context engine.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn broker_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn cache_root() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    Path::new(&base)
        .join("llm-client")
        .join("rea-cache")
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let body = keys
                .iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_default(),
                        canonical(&map[*key])
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{body}}}")
        }
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        _ => value.to_string(),
    }
}

fn cache_key(target: &str, tool: &str, args: &Value) -> String {
    let body = format!("{}\n{}\n{}", target.trim(), tool.trim(), canonical(args));
    sha256_hex(body.as_bytes())
}

fn cache_path(target: &str, tool: &str, args: &Value) -> PathBuf {
    cache_root().join(format!("{}.json", cache_key(target, tool, args)))
}

fn cache_get(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn cache_put(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

/// The target is the file or folder the REA tool is inspecting. A real file
/// contributes its content hash; anything else contributes its path.
pub fn target_from_args(args: &Value, workspace: Option<&crate::workspace::Workspace>) -> String {
    let value = ["target", "path", "file", "binary", "application"]
        .iter()
        .find_map(|key| args.get(*key).and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(value) = value else {
        return String::new();
    };
    let path = if let Some(ws) = workspace {
        ws.file(value).unwrap_or_else(|_| PathBuf::from(value))
    } else {
        PathBuf::from(value)
    };
    if path.is_file() {
        if let Ok(hash) = crate::workspace::hash_file(&path) {
            return hash;
        }
    }
    path.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

pub fn stats() -> (u64, u64) {
    (
        HITS.load(Ordering::Relaxed),
        MISSES.load(Ordering::Relaxed),
    )
}

/// Serialized, cached REA call. Returns the raw MCP result; the normal model
/// summarizer runs after it so large evidence stays out of prompts.
pub fn call(tool: &str, args: &Value, target: &str) -> String {
    let path = cache_path(target, tool, args);
    let _guard = broker_lock().lock().unwrap();
    if let Some(text) = cache_get(&path) {
        HITS.fetch_add(1, Ordering::Relaxed);
        return text;
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    let text = crate::mcp::call(tool, args);
    if !text.starts_with("error:")
        && !text.starts_with("MCP call failed")
        && !text.starts_with("unknown MCP tool")
        && !text.starts_with("MCP is disabled")
    {
        cache_put(&path, &text);
    }
    text
}

fn find_command(name: &str) -> Option<PathBuf> {
    if Path::new(name).is_file() {
        return Some(PathBuf::from(name));
    }
    #[cfg(windows)]
    let probe = ("where", name);
    #[cfg(not(windows))]
    let probe = ("which", name);
    let mut cmd = std::process::Command::new(probe.0);
    cmd.arg(probe.1);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(PathBuf::from)
}

/// Native tools REA can use as a provider. Portside only reports what is on
/// PATH; REA still chooses and configures its own provider.
pub fn providers() -> Vec<Value> {
    let groups: &[(&str, &[&str])] = &[
        ("Hopper", &["hopper", "Hopper"]),
        ("Ghidra", &["analyzeHeadless", "ghidraRun"]),
        ("IDA", &["ida64", "ida", "idat64"]),
        ("Kuna", &["kuna"]),
        ("Rizin", &["rizin"]),
        ("radare2", &["radare2", "r2"]),
        ("GDB", &["gdb"]),
        ("LLDB", &["lldb"]),
        ("Node/npx", &["npx", "node"]),
    ];
    groups
        .iter()
        .map(|(name, commands)| {
            let found = commands.iter().find_map(|command| {
                find_command(command).map(|path| (command.to_string(), path))
            });
            json!({
                "name": name,
                "commands": commands,
                "found": found.is_some(),
                "command": found.as_ref().map(|(command, _)| command.clone()).unwrap_or_default(),
                "path": found.as_ref().map(|(_, path)| path.display().to_string()).unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cache_keys_are_stable_across_argument_order() {
        let a = json!({"path":"a.bin","offset":1});
        let b = json!({"offset":1,"path":"a.bin"});
        assert_eq!(cache_key("hash", "inspect_pe_imports", &a), cache_key("hash", "inspect_pe_imports", &b));
        assert_ne!(
            cache_key("hash-a", "inspect_pe_imports", &a),
            cache_key("hash-b", "inspect_pe_imports", &a)
        );
        assert_ne!(
            cache_key("hash", "inspect_pe_imports", &a),
            cache_key("hash", "inspect_binary_hardening", &a)
        );
    }

    #[test]
    fn cache_round_trip() {
        let dir = std::env::temp_dir().join(format!("portside-rea-cache-{}", crate::store::new_id()));
        let path = dir.join("entry.json");
        cache_put(&path, "{\"evidence_id\":\"e1\"}");
        assert_eq!(cache_get(&path).as_deref(), Some("{\"evidence_id\":\"e1\"}"));
        let _ = fs::remove_dir_all(&dir);
    }
}
