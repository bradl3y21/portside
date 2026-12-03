//! Project instructions and discoverable skills.
//!
//! `AGENTS.md` and `.portside/rules/*.md` are small enough to keep in the
//! prompt. Skills are progressive disclosure: only name + description are
//! listed; the body loads when the model calls the `skill` tool.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_INSTRUCTIONS: usize = 6000;
const MAX_RULES: usize = 5000;
const MAX_DESCRIPTION: usize = 320;
const MAX_SKILL_BODY: usize = 8000;
const MAX_CLAUDE_MD: usize = 8000;
const MAX_IMPORT_DEPTH: usize = 4;
const MAX_IMPORT_BYTES: usize = 24_000;

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectContext {
    pub instructions: String,
    pub rules: String,
    pub skills: Vec<Skill>,
}

impl ProjectContext {
    pub fn is_empty(&self) -> bool {
        self.instructions.trim().is_empty()
            && self.rules.trim().is_empty()
            && self.skills.is_empty()
    }

    pub fn prompt_block(&self) -> String {
        let mut out = String::new();
        if !self.instructions.trim().is_empty() {
            out.push_str("Project instructions (follow these):\n");
            out.push_str(&head(&self.instructions, MAX_INSTRUCTIONS));
            out.push_str("\n\n");
        }
        if !self.rules.trim().is_empty() {
            out.push_str("Project rules from .portside/rules:\n");
            out.push_str(&head(&self.rules, MAX_RULES));
            out.push_str("\n\n");
        }
        if !self.skills.is_empty() {
            out.push_str(
                "Project skills are available. The descriptions are short on purpose; load a \
                 skill body with skill(name) when the task matches.\n",
            );
            for skill in &self.skills {
                out.push_str(&format!("- {}: {}\n", skill.name, skill.description));
            }
            out.push_str("Use skill(name) before following a multi-step project procedure.\n");
        }
        out
    }
}

fn head(text: &str, cap: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let mut out: String = text.chars().take(cap).collect();
    out.push_str("\n[... truncated]");
    out
}

fn frontmatter(text: &str) -> (String, String, String) {
    let trimmed = text.trim_start();
    if !trimmed.starts_with("---") {
        return (String::new(), String::new(), text.to_string());
    }
    let mut lines = trimmed.lines();
    lines.next();
    let mut name = String::new();
    let mut description = String::new();
    let mut body = Vec::new();
    let mut in_header = true;
    for line in lines {
        if in_header && line.trim() == "---" {
            in_header = false;
            continue;
        }
        if in_header {
            if let Some(value) = line.strip_prefix("name:") {
                name = value.trim().trim_matches(['"', '\'']).to_string();
            } else if let Some(value) = line.strip_prefix("description:") {
                description = value.trim().trim_matches(['"', '\'']).to_string();
            }
        } else {
            body.push(line);
        }
    }
    (name, description, body.join("\n"))
}

fn load_skill(path: &Path) -> Option<Skill> {
    let text = fs::read_to_string(path).ok()?;
    let (mut name, mut description, body) = frontmatter(&text);
    if name.trim().is_empty() {
        name = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    if description.trim().is_empty() {
        description = body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("project skill")
            .to_string();
    }
    if name.trim().is_empty() {
        return None;
    }
    Some(Skill {
        name: head(&name, 80),
        description: head(&description, MAX_DESCRIPTION),
        path: path.to_path_buf(),
    })
}

fn load_skills(root: &Path) -> Vec<Skill> {
    let mut skills = Vec::new();
    let mut dirs = vec![
        root.join(".portside").join("skills"),
        root.join(".claude").join("skills"),
        root.join(".agents").join("skills"),
    ];
    dirs.extend(crate::plugins::skill_dirs(root));
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path().join("SKILL.md"))
            .filter(|path| path.is_file())
            .collect();
        paths.sort();
        for path in paths {
            if let Some(skill) = load_skill(&path) {
                if skills.iter().any(|s: &Skill| s.name == skill.name) {
                    continue;
                }
                skills.push(skill);
            }
        }
    }
    skills
}

fn user_home() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok())
        .map(PathBuf::from)
}

fn expand_imports(
    text: &str,
    base: &Path,
    depth: usize,
    seen: &mut HashSet<PathBuf>,
) -> String {
    if depth > MAX_IMPORT_DEPTH {
        return text.to_string();
    }
    let mut out = String::new();
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence || line.contains('`') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let bytes = line.as_bytes();
        let mut rendered = String::new();
        let mut last = 0;
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] != b'@' || (index > 0 && !bytes[index - 1].is_ascii_whitespace()) {
                index += 1;
                continue;
            }
            let mut end = index + 1;
            while end < bytes.len() {
                if bytes[end].is_ascii_whitespace() && bytes[end - 1] != b'\\' {
                    break;
                }
                end += 1;
            }
            let raw = line[index + 1..end].trim_matches(['"', '\'']);
            let cleaned = raw.replace("\\ ", " ");
            let path = if let Some(rest) = cleaned.strip_prefix('~') {
                user_home().map(|home| {
                    home.join(rest.trim_start_matches(['\\', '/']))
                })
            } else {
                Some(base.join(&cleaned))
            };
            let Some(path) = path else {
                index = end;
                continue;
            };
            let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !path.is_file() || seen.contains(&key) {
                index = end;
                continue;
            }
            let Ok(imported) = fs::read_to_string(&path) else {
                index = end;
                continue;
            };
            seen.insert(key);
            rendered.push_str(&line[last..index]);
            let expanded = expand_imports(
                imported.trim_start_matches('\u{feff}'),
                path.parent().unwrap_or(base),
                depth + 1,
                seen,
            );
            rendered.push_str(&head(&expanded, MAX_IMPORT_BYTES));
            if !rendered.ends_with('\n') {
                rendered.push('\n');
            }
            last = end;
            index = end;
        }
        rendered.push_str(&line[last..]);
        out.push_str(&rendered);
        out.push('\n');
    }
    out
}

fn load_claude_md(root: &Path) -> String {
    let mut out = String::new();
    let mut seen = HashSet::new();
    let push = |path: &Path, out: &mut String, seen: &mut HashSet<PathBuf>| {
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let expanded = expand_imports(
            text.trim_start_matches('\u{feff}'),
            path.parent().unwrap_or(root),
            0,
            seen,
        );
        if expanded.trim().is_empty() {
            return;
        }
        out.push_str(&format!("From {}:\n", path.display()));
        out.push_str(expanded.trim());
        out.push_str("\n\n");
    };

    if let Some(home) = user_home() {
        let global = home.join(".claude").join("CLAUDE.md");
        if global.is_file() {
            push(&global, &mut out, &mut seen);
        }
    }

    let mut dirs: Vec<PathBuf> = root.ancestors().take(6).map(Path::to_path_buf).collect();
    dirs.reverse();
    for dir in dirs {
        for rel in ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"] {
            let path = dir.join(rel);
            if path.is_file() {
                push(&path, &mut out, &mut seen);
            }
        }
    }
    head(&out, MAX_CLAUDE_MD)
}

fn load_rules(root: &Path) -> String {
    let dir = root.join(".portside").join("rules");
    let Ok(entries) = fs::read_dir(&dir) else {
        return String::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("md"))
        .collect();
    paths.sort();
    let mut out = String::new();
    for path in paths {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        out.push_str(&format!(
            "### {}\n{}\n",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("rule"),
            text.trim()
        ));
    }
    out
}

pub fn load(root: &Path) -> ProjectContext {
    let agents = fs::read_to_string(root.join("AGENTS.md"))
        .map(|text| text.trim().to_string())
        .unwrap_or_default();
    let claude = load_claude_md(root);
    let mut instructions = String::new();
    if !agents.is_empty() {
        instructions.push_str("From AGENTS.md:\n");
        instructions.push_str(&agents);
        instructions.push_str("\n\n");
    }
    if !claude.trim().is_empty() {
        instructions.push_str("From CLAUDE.md files:\n");
        instructions.push_str(claude.trim());
    }
    ProjectContext {
        instructions,
        rules: load_rules(root),
        skills: load_skills(root),
    }
}

pub fn read_skill(root: &Path, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("skill needs a name".into());
    }
    let skill = load_skills(root)
        .into_iter()
        .find(|skill| skill.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("unknown skill {name}"))?;
    let text = fs::read_to_string(&skill.path)
        .map_err(|e| format!("{}: {e}", skill.path.display()))?;
    let (_, _, body) = frontmatter(&text);
    Ok(head(&body, MAX_SKILL_BODY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_agents_rules_and_skills() {
        let dir = std::env::temp_dir().join(format!("portside-inst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".portside/rules")).unwrap();
        fs::create_dir_all(dir.join(".portside/skills/deploy")).unwrap();
        fs::create_dir_all(dir.join(".claude/skills/review")).unwrap();
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::write(dir.join("AGENTS.md"), "Use tabs, not spaces.\n").unwrap();
        fs::write(
            dir.join("CLAUDE.md"),
            "Prefer small diffs.\nSee @docs/testing.md for tests.\n",
        )
        .unwrap();
        fs::write(
            dir.join("docs/testing.md"),
            "Run cargo test before declaring done.\n",
        )
        .unwrap();
        fs::write(dir.join(".portside/rules/testing.md"), "Run cargo test before done.\n").unwrap();
        fs::write(
            dir.join(".portside/skills/deploy/SKILL.md"),
            "---\nname: deploy\ndescription: Ship the app safely\n---\n1. Run the gate.\n2. Commit.\n",
        )
        .unwrap();
        fs::write(
            dir.join(".claude/skills/review/SKILL.md"),
            "# Review\nCheck the diff.\n",
        )
        .unwrap();
        let ctx = load(&dir);
        assert!(ctx.instructions.contains("Use tabs"));
        assert!(ctx.instructions.contains("Prefer small diffs"));
        assert!(ctx.instructions.contains("Run cargo test before declaring done"));
        assert!(ctx.rules.contains("cargo test"));
        assert_eq!(ctx.skills.len(), 2);
        let block = ctx.prompt_block();
        assert!(block.contains("deploy: Ship the app safely"), "{block}");
        assert!(block.contains("review:"), "{block}");
        let body = read_skill(&dir, "deploy").unwrap();
        assert!(body.contains("Run the gate"), "{body}");
        assert!(read_skill(&dir, "missing").is_err());
        let _ = fs::remove_dir_all(dir);
    }
}