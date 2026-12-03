//! Model-family profiles.
//!
//! One set of defaults cannot serve a 145B reasoning model, a coder model and a
//! 3B model. A profile changes only harness-visible behavior: sampling, whether
//! the model supports a thinking pass, the tool-round budget, the output cap,
//! the soft context cap used for compaction and an optional prompt appendix.
//! It never changes the user's model choice or the server parameters.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelProfile {
    pub id: &'static str,
    pub label: &'static str,
    /// `None` means use the model's own sampling default.
    pub temperature: Option<f32>,
    /// False forces the no-thinking path even if the user has thinking on.
    pub thinking: bool,
    pub max_rounds: u32,
    pub turn_cap: Option<u32>,
    /// Soft cap for compaction; the server's real context remains the limit.
    pub context_cap: Option<u32>,
    /// Whether the "you changed files, run a test" nudge is used.
    pub verify_nudge: bool,
    pub system_append: &'static str,
}

pub const EDGE0: ModelProfile = ModelProfile {
    id: "edge0",
    label: "Edge0",
    temperature: None,
    thinking: true,
    max_rounds: 1024,
    turn_cap: Some(32_768),
    context_cap: None,
    verify_nudge: true,
    system_append: "",
};

pub const CODER: ModelProfile = ModelProfile {
    id: "coder",
    label: "coder",
    temperature: Some(0.2),
    thinking: true,
    max_rounds: 1024,
    turn_cap: Some(32_768),
    context_cap: None,
    verify_nudge: true,
    system_append: "",
};

pub const SMALL: ModelProfile = ModelProfile {
    id: "small",
    label: "small",
    temperature: Some(0.2),
    thinking: false,
    max_rounds: 384,
    turn_cap: Some(8_192),
    context_cap: Some(32_768),
    verify_nudge: true,
    system_append: "Work in small steps. Prefer one file at a time. Keep answers short and run \
                    the project gate before stopping.",
};

pub const DEFAULT: ModelProfile = ModelProfile {
    id: "default",
    label: "default",
    temperature: Some(0.7),
    thinking: true,
    max_rounds: 1024,
    turn_cap: Some(32_768),
    context_cap: None,
    verify_nudge: true,
    system_append: "",
};

/// An explicit profile id wins; "auto", empty and unknown values fall back to
/// label detection.
pub fn select_with_override(
    model_name: &str,
    is_edge0: bool,
    override_id: &str,
) -> ModelProfile {
    match override_id.trim().to_lowercase().as_str() {
        "edge0" => EDGE0,
        "coder" => CODER,
        "small" => SMALL,
        "default" => DEFAULT,
        _ => select(model_name, is_edge0),
    }
}

/// Auto-select from the model label and engine. Edge0 is checked first because
/// its name also contains "flash" and "145b".
pub fn select(model_name: &str, is_edge0: bool) -> ModelProfile {
    if is_edge0 {
        return EDGE0;
    }
    let name = model_name.to_lowercase();
    if name.contains("coder")
        || name.contains("codestral")
        || name.contains("devstral")
        || name.contains("deepseek")
    {
        return CODER;
    }
    if name.contains("mini")
        || name.contains("small")
        || name.contains("1b")
        || name.contains("2b")
        || name.contains("3b")
        || name.contains("4b")
    {
        return SMALL;
    }
    DEFAULT
}

/// A profile that does not support a thinking pass forces no-think in code
/// mode; otherwise the user's `/think` setting decides.
pub fn effective_no_think(code: bool, user_think: bool, profile: &ModelProfile) -> bool {
    code && (!user_think || !profile.thinking)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge0_wins_even_when_the_name_matches_another_bucket() {
        assert_eq!(select("edge0-145b", true).id, "edge0");
        assert_eq!(select("qwen3-coder-30b", false).id, "coder");
        assert_eq!(select("qwen3-4b", false).id, "small");
        assert_eq!(select("llama-3.1-8b", false).id, "default");
    }

    #[test]
    fn explicit_override_wins_over_label_detection() {
        assert_eq!(select_with_override("qwen3-4b", false, "edge0").id, "edge0");
        assert_eq!(select_with_override("edge0-145b", true, "small").id, "small");
        assert_eq!(select_with_override("qwen3-4b", false, "auto").id, "small");
        assert_eq!(select_with_override("qwen3-4b", false, "").id, "small");
    }

    #[test]
    fn small_profile_forces_no_think() {
        assert!(effective_no_think(true, true, &SMALL));
        assert!(!effective_no_think(true, true, &EDGE0));
        assert!(effective_no_think(true, false, &EDGE0));
        assert!(!effective_no_think(false, false, &EDGE0));
    }

    #[test]
    fn small_has_smaller_budgets_than_edge0() {
        assert!(SMALL.max_rounds < EDGE0.max_rounds);
        assert!(SMALL.turn_cap.unwrap() < EDGE0.turn_cap.unwrap());
        assert!(SMALL.context_cap.unwrap() < 131_072);
    }
}
