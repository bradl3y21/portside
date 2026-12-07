//! Edge0 pack discovery and launch-template editing.
//!
//! An Edge0 "model" is a directory (not a `.gguf`) whose `model.json` is the
//! launch template: an `exe` (strata) plus an `args` array plus an `env` block.
//! `edge0-infer` reads that template at launch and builds the real engine
//! config from it, which is why every knob has to live in the file and NOT in
//! a `--strata-arg` (the front end refuses any flag the template already sets).
//!
//! This module only touches `model.json`: it never reads or moves the weights.
//! We rewrite the handful of flags we own by key (never append a bare flag),
//! and keep a snapshot of the template as we first found it so a user can undo.

use std::fs;
use std::path::Path;

use serde_json::Value;

/// A pack directory that has a readable strata launch template.
pub fn is_pack(dir: &Path) -> bool {
    read_template(dir).map(|v| looks_like_pack(&v)).unwrap_or(false)
}

/// Fields we want to show in the model list, parsed once at scan time. The
/// file is a few KiB so this is as cheap as reading a GGUF header.
pub struct PackInfo {
    pub name: String,
    pub model_id: String,
    pub params: String,
    /// Configured context: the template's `--max-context`, else the `context`
    /// field, else 0. This is what the engine actually runs at (and what
    /// `/health` will report), not the pack's hard ceiling.
    pub context: u32,
}

pub fn read_info(dir: &Path) -> Result<PackInfo, String> {
    let v = read_template(dir)?;
    let args: &[Value] = v
        .get("args")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let context = flag_value(args, "--max-context")
        .and_then(|s| s.parse::<u32>().ok())
        .or_else(|| v.get("context").and_then(Value::as_u64).map(|x| x as u32))
        .unwrap_or(0);
    Ok(PackInfo {
        name: v
            .get("display_name")
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "?".into()),
        model_id: v
            .get("model_name")
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_default(),
        params: v
            .get("params")
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_default(),
        context,
    })
}

/// Every knob the client owns, as the value the user asked for. `None` means
/// "leave the template alone". The CLI passes an all-`None` set so it never
/// rewrites a pack it did not tune; the GUI passes the full settings.
#[derive(Default, Clone)]
pub struct Overrides {
    pub context: Option<u32>,
    pub conv_cache_mib: Option<u32>,
    pub kv_resident: Option<u32>,
    pub expert_cache_mib: Option<u32>,
    pub vram_reserve_mib: Option<u32>,
    /// Written as the `STRATA_VERIFY_TIMEOUT_S` environment variable, the one
    /// sanctioned local-patch knob (`local/serving-knobs`).
    pub verify_timeout_s: Option<u64>,
}

/// Rewrite the template in place with the requested overrides, then return the
/// `env` block to launch the front end with. `model.json` already carries the
/// latent paths the engine needs, so this is also how the child gets them.
///
/// Returns the env as (key, value) for the spawn, and errors if the template
/// is unreadable or not a pack. A pristine snapshot is written to
/// `model.json.orig` once, before the first edit.
pub fn apply_overrides(dir: &Path, ov: &Overrides) -> Result<Vec<(String, String)>, String> {
    apply_overrides_to(dir, "model.json", ov)
}

/// Apply the same knobs to another launch template (the vision server uses
/// `model-vision.json`). The app's Edge0 settings must not be silently ignored
/// just because the vision front end was selected.
fn apply_overrides_to(
    dir: &Path,
    file: &str,
    ov: &Overrides,
) -> Result<Vec<(String, String)>, String> {
    let mut v = read_config(dir, file)?;
    let changed = has_changes(&v, ov);
    if !changed {
        // Nothing to persist, but still hand the caller the env so the spawn
        // is identical to the rewrite path.
        return Ok(env_pairs(&v));
    }

    let args = v
        .get_mut("args")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("{file} has no args array"))?;

    // Snapshot before we touch anything. Only on first edit.
    let orig = dir.join(format!("{file}.orig"));
    let path = dir.join(file);
    let raw = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // `is_file`, not `exists`: a directory sitting at the snapshot path is not
    // an undo point, and treating it as one skipped the snapshot silently.
    if !orig.is_file() {
        // Refuse to rewrite without an undo point: swallowing this left a user
        // with a modified template and no way back, and no message saying so.
        fs::write(&orig, &raw).map_err(|e| {
            format!(
                "{}: {e} (undo snapshot; refusing to rewrite the template without one)",
                orig.display()
            )
        })?;
    }

    if let Some(n) = ov.context {
        set_flag(args, "--max-context", &n.to_string());
    }
    if let Some(n) = ov.conv_cache_mib {
        set_flag(args, "--conversation-cache-mib", &n.to_string());
    }
    if let Some(n) = ov.kv_resident {
        set_flag(args, "--kv-resident", &n.to_string());
    }
    if let Some(n) = ov.expert_cache_mib {
        set_flag(args, "--expert-cache", &n.to_string());
    }
    if let Some(n) = ov.vram_reserve_mib {
        set_flag(args, "--vram-reserve-mib", &n.to_string());
    }

    if let Some(n) = ov.verify_timeout_s {
        let obj = v
            .as_object_mut()
            .ok_or_else(|| format!("{file} is not an object"))?;
        let env = obj
            .entry("env".to_string())
            .or_insert_with(|| Value::Object(Default::default()));
        env.as_object_mut()
            .ok_or_else(|| format!("{file} env is not an object"))?
            .insert("STRATA_VERIFY_TIMEOUT_S".into(), Value::String(n.to_string()));
    }

    let body = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(env_pairs(&v))
}

/// True when any knob was requested at all — the "cannot tell" answer.
fn any_override(ov: &Overrides) -> bool {
    ov.context.is_some()
        || ov.conv_cache_mib.is_some()
        || ov.kv_resident.is_some()
        || ov.expert_cache_mib.is_some()
        || ov.vram_reserve_mib.is_some()
        || ov.verify_timeout_s.is_some()
}

fn has_changes(v: &Value, ov: &Overrides) -> bool {
    let args = match v.get("args").and_then(Value::as_array) {
        Some(a) => a,
        // No args array: nothing can match, so report "changed" whenever an
        // override was asked for. apply_overrides then fails with "model.json
        // has no args array" instead of silently dropping the knobs this
        // branch used not to consider (kv-resident, expert-cache, vram-reserve).
        None => return any_override(ov),
    };
    if matches_flag(args, "--max-context", ov.context.map(|x| x.to_string())) {
        return true;
    }
    if matches_flag(args, "--conversation-cache-mib", ov.conv_cache_mib.map(|x| x.to_string())) {
        return true;
    }
    if matches_flag(args, "--kv-resident", ov.kv_resident.map(|x| x.to_string())) {
        return true;
    }
    if matches_flag(args, "--expert-cache", ov.expert_cache_mib.map(|x| x.to_string())) {
        return true;
    }
    if matches_flag(args, "--vram-reserve-mib", ov.vram_reserve_mib.map(|x| x.to_string())) {
        return true;
    }
    if let Some(n) = ov.verify_timeout_s {
        let cur = v
            .get("env")
            .and_then(Value::as_object)
            .and_then(|m| m.get("STRATA_VERIFY_TIMEOUT_S"))
            .and_then(Value::as_str);
        if cur.map(|s| s.to_string()) != Some(n.to_string()) {
            return true;
        }
    }
    false
}

fn matches_flag(args: &[Value], flag: &str, want: Option<String>) -> bool {
    let Some(want) = want else { return false };
    let Some(cur) = flag_value(args, flag) else { return true }; // flag not set yet
    cur != want
}

fn read_template(dir: &Path) -> Result<Value, String> {
    read_config(dir, "model.json")
}

fn read_config(dir: &Path, file: &str) -> Result<Value, String> {
    let p = dir.join(file);
    let raw = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    serde_json::from_str::<Value>(&raw).map_err(|e| format!("{}: {e}", p.display()))
}

fn looks_like_pack(v: &Value) -> bool {
    let m = match v.as_object() {
        Some(m) => m,
        None => return false,
    };
    m.get("exe").and_then(Value::as_str).is_some()
        && m.get("args").and_then(Value::as_array).is_some()
        // The strata template always names the pack; other model.json files
        // (Hugging Face configs, editor manifests) do not. Accept both the
        // `--pack .` and `--pack=.` token forms.
        && m.get("args").and_then(Value::as_array).map(|a| {
            a.iter().any(|x| {
                x.as_str()
                    .map(|s| s == "--pack" || s.starts_with("--pack="))
                    .unwrap_or(false)
            })
        }).unwrap_or(false)
}

fn env_pairs(v: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(m) = v.get("env").and_then(Value::as_object) {
        for (k, val) in m {
            if let Some(s) = val.as_str() {
                out.push((k.clone(), s.to_string()));
            }
        }
    }
    out.sort();
    out
}

/// Current value of a `--flag` token, handling both `--flag VALUE` and
/// `--flag=VALUE`. The template uses separate tokens, but a hand-edited file
/// may not, so support both.
fn flag_value(args: &[Value], flag: &str) -> Option<String> {
    let eq = format!("{flag}=");
    for (i, x) in args.iter().enumerate() {
        let Some(s) = x.as_str() else { continue };
        if s == flag {
            return args.get(i + 1).and_then(Value::as_str).map(|s| s.to_string());
        }
        if let Some(rest) = s.strip_prefix(&eq) {
            return Some(rest.to_string());
        }
    }
    None
}

/// Set a flag to `value`, keeping the token form that is already there. If the
/// flag is absent, append `--flag VALUE` as two tokens. Never emit a bare flag:
/// an empty value in the template makes the engine print usage and exit 1.
fn set_flag(args: &mut Vec<Value>, flag: &str, value: &str) {
    let eq = format!("{flag}=");
    for (i, x) in args.iter_mut().enumerate() {
        if let Some(s) = x.as_str() {
            if s == flag {
                // Replace the value token that follows. If there is no value
                // token (a bare flag, which should not happen in a valid
                // template), append one rather than leaving the flag dangling.
                if i + 1 < args.len() {
                    args[i + 1] = Value::String(value.to_string());
                } else {
                    args.push(Value::String(value.to_string()));
                }
                return;
            }
            if s.starts_with(&eq) {
                args[i] = Value::String(format!("{flag}={value}"));
                return;
            }
        }
    }
    args.push(Value::String(flag.to_string()));
    args.push(Value::String(value.to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // --- flag_value: both token forms, and absent -------------------------

    #[test]
    fn flag_value_reads_separate_and_equals_forms() {
        let a = vec![json!("--max-context"), json!("65536"), json!("--kv=int8")];
        assert_eq!(flag_value(&a, "--max-context"), Some("65536".into()));
        assert_eq!(flag_value(&a, "--kv"), Some("int8".into()));
        assert_eq!(flag_value(&a, "--absent"), None);
    }

    // --- set_flag: never grows the token list when it can replace ---------

    #[test]
    fn set_flag_replaces_the_value_token() {
        let mut a = vec![json!("--pack"), json!("."), json!("--max-context"), json!("65536")];
        set_flag(&mut a, "--max-context", "131072");
        assert_eq!(a.len(), 4);
        assert_eq!(a[3], json!("131072"));
    }

    #[test]
    fn set_flag_keeps_the_equals_form() {
        let mut a = vec![json!("--kv=int8")];
        set_flag(&mut a, "--kv", "q4_0");
        assert_eq!(a, vec![json!("--kv=q4_0")]);
    }

    #[test]
    fn set_flag_appends_two_tokens_when_absent() {
        let mut a = vec![json!("--pack"), json!(".")];
        set_flag(&mut a, "--kv-resident", "32768");
        assert_eq!(a.len(), 4);
        assert_eq!(a[2], json!("--kv-resident"));
        assert_eq!(a[3], json!("32768"));
    }

    /// The regression that cost an hour: a trailing bare flag passed through to
    /// serve/server.py makes the engine print usage and exit 1. set_flag must
    /// fill it rather than leave it dangling.
    #[test]
    fn set_flag_fills_a_dangling_bare_flag() {
        let mut a = vec![json!("--pack"), json!("."), json!("--spec")];
        set_flag(&mut a, "--spec", "4");
        assert_eq!(a, vec![json!("--pack"), json!("."), json!("--spec"), json!("4")]);
        // No empty string may ever be written into the template.
        assert!(!a.iter().any(|x| x.as_str() == Some("")));
    }

    // --- has_changes ------------------------------------------------------

    #[test]
    fn has_changes_is_false_when_the_value_already_matches() {
        let v = json!({ "args": ["--pack", ".", "--max-context", "65536"] });
        assert!(!has_changes(&v, &Overrides { context: Some(65536), ..Default::default() }));
        assert!(!has_changes(&v, &Overrides::default()));
    }

    #[test]
    fn has_changes_sees_every_knob() {
        let v = json!({ "args": ["--pack", "."] });
        for ov in [
            Overrides { context: Some(131072), ..Default::default() },
            Overrides { conv_cache_mib: Some(1024), ..Default::default() },
            Overrides { kv_resident: Some(32768), ..Default::default() },
            Overrides { expert_cache_mib: Some(3200), ..Default::default() },
            Overrides { vram_reserve_mib: Some(700), ..Default::default() },
            Overrides { verify_timeout_s: Some(90), ..Default::default() },
        ] {
            assert!(has_changes(&v, &ov), "a set override must count as a change");
        }
    }

    /// With no args array we cannot compare, so any requested knob must report
    /// a change: apply_overrides then errors instead of dropping it silently.
    #[test]
    fn has_changes_without_args_reports_any_override() {
        let v = json!({ "exe": "strata" });
        assert!(!has_changes(&v, &Overrides::default()));
        assert!(has_changes(&v, &Overrides { kv_resident: Some(1), ..Default::default() }));
        assert!(has_changes(&v, &Overrides { vram_reserve_mib: Some(1), ..Default::default() }));
        assert!(has_changes(&v, &Overrides { expert_cache_mib: Some(1), ..Default::default() }));
        assert!(has_changes(&v, &Overrides { verify_timeout_s: Some(1), ..Default::default() }));
    }

    // --- pack detection ---------------------------------------------------

    #[test]
    fn looks_like_pack_accepts_both_pack_forms_only() {
        assert!(looks_like_pack(&json!({ "exe": "strata", "args": ["--pack", "."] })));
        assert!(looks_like_pack(&json!({ "exe": "strata", "args": ["--pack=."] })));
        assert!(!looks_like_pack(&json!({ "exe": "strata", "args": ["--model", "x"] })));
        assert!(!looks_like_pack(&json!({ "args": ["--pack", "."] })));      // no exe
        assert!(!looks_like_pack(&json!({ "exe": "strata" })));              // no args
    }

    // --- env block --------------------------------------------------------

    #[test]
    fn env_pairs_are_strings_only_and_sorted() {
        let v = json!({ "env": { "B": "2", "A": "1", "N": 3 } });
        assert_eq!(env_pairs(&v), vec![("A".into(), "1".into()), ("B".into(), "2".into())]);
    }
    // --- template rewrite: order preserved, snapshot written -------------

    fn temp_pack(tag: &str, body: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("edge0-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("model.json"), body).unwrap();
        dir
    }

    /// The template is rewritten on launch; without preserve_order serde_json
    /// sorts the keys and every user diff becomes a whole-file change.
    #[test]
    fn apply_overrides_preserves_key_order_and_snapshots() {
        let body = r#"{"zeta": 1, "exe": "strata", "args": ["--pack", ".", "--max-context", "65536"], "alpha": 2}"#;
        let dir = temp_pack("order", body);
        let env = apply_overrides(&dir, &Overrides { context: Some(131072), ..Default::default() }).unwrap();
        let out = std::fs::read_to_string(dir.join("model.json")).unwrap();
        assert!(out.contains("131072"), "the context override must be written");
        let z = out.find("zeta").expect("zeta kept");
        let a = out.find("alpha").expect("alpha kept");
        assert!(z < a, "key order must survive the rewrite (zeta before alpha)");
        // The pristine snapshot exists and holds the pre-edit text.
        let orig = std::fs::read_to_string(dir.join("model.json.orig")).unwrap();
        assert_eq!(orig, body);
        assert!(env.iter().all(|(k, _)| !k.is_empty()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The snapshot is the undo path: if it cannot be written, the rewrite must
    /// fail rather than proceed without one.
    #[test]
    fn apply_overrides_fails_when_the_snapshot_cannot_be_written() {
        let body = r#"{"exe": "strata", "args": ["--pack", ".", "--max-context", "65536"]}"#;
        let dir = temp_pack("nosnap", body);
        // A directory where the snapshot file must go makes the write fail.
        std::fs::create_dir_all(dir.join("model.json.orig")).unwrap();
        let err = apply_overrides(&dir, &Overrides { context: Some(131072), ..Default::default() }).unwrap_err();
        assert!(err.contains("undo snapshot"), "error must explain the refusal: {err}");
        let after = std::fs::read_to_string(dir.join("model.json")).unwrap();
        assert_eq!(after, body, "the template must be untouched when the snapshot fails");
        let _ = std::fs::remove_dir_all(&dir);
    }
}