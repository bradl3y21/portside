//! Streaming chat against a running llama-server.
//!
//! The stream function takes a callback rather than printing, so the terminal
//! front end and the future GUI share one implementation.

use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Image {
    /// e.g. image/png
    pub mime: String,
    /// base64 of the file bytes (or a BMP we built from the clipboard)
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Msg {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub images: Vec<Image>,
    /// Raw `tool_calls` array on an assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<serde_json::Value>,
    /// Set on `role: "tool"` results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Reasoning text, persisted so the Thought chip survives a reload.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    /// Milliseconds spent thinking, shown as "Thought for Ns".
    #[serde(default, skip_serializing_if = "is_zero")]
    pub thought_ms: u64,
    /// A pinned workspace context block. Hidden from the visible transcript,
    /// still sent to the model and counted in the context ledger.
    #[serde(default, skip_serializing_if = "is_false")]
    pub context: bool,
    /// Context that is only needed for the current turn (project memory, a
    /// resume checkpoint). Stripped before the turn is saved.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ephemeral: bool,
    /// A background subagent report. Sent to the model as an assistant message
    /// but rendered with its own role in the transcript.
    #[serde(default, skip_serializing_if = "is_false")]
    pub subagent: bool,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Msg {
    fn base(role: &str, content: String) -> Msg {
        Msg {
            role: role.into(),
            content,
            images: Vec::new(),
            tool_calls: None,
            tool_call_id: None,
            reasoning: String::new(),
            thought_ms: 0,
            context: false,
            ephemeral: false,
            subagent: false,
        }
    }
    pub fn user(s: impl Into<String>) -> Msg {
        Msg::base("user", s.into())
    }
    pub fn user_with_image(s: impl Into<String>, image: Image) -> Msg {
        let mut m = Msg::base("user", s.into());
        m.images = vec![image];
        m
    }
    pub fn assistant(s: impl Into<String>) -> Msg {
        Msg::base("assistant", s.into())
    }
    /// A background child report. It is a user-role message for the model, but
    /// rendered with its own role in the transcript so it does not look like a
    /// human turn.
    pub fn subagent_report(s: impl Into<String>) -> Msg {
        let mut m = Msg::base("user", s.into());
        m.subagent = true;
        m
    }
    pub fn system(s: impl Into<String>) -> Msg {
        Msg::base("system", s.into())
    }
    /// A user-visible turn carries the request; a context block is hidden from
    /// the transcript but sent to the model (e.g. `@file` contents).
    pub fn context(s: impl Into<String>) -> Msg {
        let mut m = Msg::base("user", s.into());
        m.context = true;
        m
    }
    /// Context for this turn only. It is stripped from the history when the
    /// answer completes, so repeated memory briefs do not accumulate.
    pub fn ephemeral_context(s: impl Into<String>) -> Msg {
        let mut m = Msg::context(s);
        m.ephemeral = true;
        m
    }
    /// Assistant message that requested tools.
    pub fn assistant_tool_calls(content: String, calls: serde_json::Value) -> Msg {
        let mut m = Msg::base("assistant", content);
        m.tool_calls = Some(calls);
        m
    }
    /// Result of one tool call.
    pub fn tool_result(id: String, content: String) -> Msg {
        let mut m = Msg::base("tool", content);
        m.tool_call_id = Some(id);
        m
    }
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub completion_tokens: u32,
    pub first_token_ms: u64,
    pub total_ms: u64,
    pub approx_prompt_tokens: u32,
}

impl Stats {
    /// Decode rate, excluding the wait for the first token.
    pub fn tok_per_s(&self) -> f64 {
        let gen_ms = self.total_ms.saturating_sub(self.first_token_ms);
        if gen_ms == 0 || self.completion_tokens == 0 {
            return 0.0;
        }
        self.completion_tokens as f64 * 1000.0 / gen_ms as f64
    }
}

#[derive(Deserialize)]
struct Chunk {
    choices: Vec<Choice>,
    #[serde(default)]
    usage: Option<Usage>,
    /// Edge0 marker for tool calls its template refused (undeclared name or an
    /// unreadable form). Sent once, on the last chunk.
    #[serde(default, rename = "strata_rejected_tool_calls")]
    rejected_tool_calls: Vec<RejectedCall>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RejectedCall {
    #[serde(default)]
    pub name: String,
}

#[derive(Deserialize)]
struct Choice {
    delta: Delta,
}

#[derive(Deserialize, Default)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ToolDelta>,
}

#[derive(Deserialize)]
struct ToolDelta {
    #[serde(default)]
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<FnDelta>,
}

#[derive(Deserialize)]
struct FnDelta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

/// A tool call the model asked for.
#[derive(Debug, Clone, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// One assistant turn: its text, its reasoning, and any tool calls.
#[derive(Debug, Default)]
pub struct Turn {
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub rejected_tool_calls: Vec<RejectedCall>,
    pub stats: Stats,
}

/// The tools offered to the model.
pub fn web_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Search the web for facts, news or anything you are unsure of. \
                                Returns titles, URLs and snippets. Cite the URLs you use.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Search terms"}
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "web_fetch",
                "description": "Fetch one URL and return its readable text (capped). Use it on \
                                a search result when you need the full page rather than a \
                                snippet. Cite the URL.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": {"type": "string", "description": "Absolute http(s) URL"}
                    },
                    "required": ["url"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "research",
                "description": "Search the web and read the top results. Use it for current API \
                                docs, library behavior, errors or facts you are unsure of. \
                                Returns snippets and capped page text with URLs; cite them.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "What to research"},
                        "depth": {"type": "integer", "description": "1-3 sources, default 2"}
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "torrent_search",
                "description": "Search public BitTorrent indexes (Knaben, Torrents-CSV) for \
                                releases by name. Use it only when the user asks to find or \
                                download a torrent. Returns name, size, seeders, category, \
                                source and info hash. Nothing is downloaded.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Release name to look for"},
                        "category": {
                            "type": "string",
                            "enum": ["any", "books", "games", "software", "movies", "tv", "music"],
                            "description": "Optional bucket to narrow the search"
                        }
                    },
                    "required": ["query"]
                }
            }
        }
    ])
}

/// Tools for a coding workspace. Paths are relative to the workspace root; the
/// host enforces that boundary, caps every result, and gates writes/commands
/// behind explicit user approval.
pub fn workspace_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "read",
                "description": "Read a file, or list a directory. Use offset and limit to page through a large file. Read before editing; never invent contents.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative file or folder"},
                        "offset": {"type": "integer", "description": "First line, 1-based"},
                        "limit": {"type": "integer", "description": "Maximum lines to return"}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "write",
                "description": "Create or completely replace a file. Missing parent folders inside the workspace are created. The user sees the diff and must approve it.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative path"},
                        "content": {"type": "string", "description": "Complete file content"}
                    },
                    "required": ["path", "content"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "edit",
                "description": "Replace exact text in an existing file. oldString must occur exactly once. Read the file first. The user sees the diff and must approve it.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative path"},
                        "oldString": {"type": "string", "description": "Exact current text"},
                        "newString": {"type": "string", "description": "Replacement text"},
                        "base_hash": {"type": "string", "description": "Optional sha256 from read"}
                    },
                    "required": ["path", "oldString", "newString"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "apply_patch",
                "description": "Apply several exact old/new replacements to one file atomically. Prefer this over rewriting a large file: send only the hunks that change. Read the file first; each old block must occur exactly once. The user sees the diff and must approve it.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative path"},
                        "base_hash": {"type": "string", "description": "Optional sha256 from read"},
                        "edits": {
                            "type": "array",
                            "description": "Ordered exact replacements",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "old": {"type": "string", "description": "Exact current text, once"},
                                    "new": {"type": "string", "description": "Replacement text"}
                                },
                                "required": ["old", "new"]
                            }
                        }
                    },
                    "required": ["path", "edits"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "shell",
                "description": "Run a command in cmd.exe in the workspace and return its exit code and capped output. Use it to inspect the environment, run tests, builds and git. The user sees and approves the exact command first.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string", "description": "Command line to run"},
                        "workdir": {"type": "string", "description": "Optional workspace-relative folder"},
                        "timeout": {"type": "integer", "description": "Seconds, 1-120, default 60"}
                    },
                    "required": ["command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "request_render",
                "description": "Ask the external render lease to render a raea composition after this turn. Writes out/render-request.json and does not run raea or touch the GPU. Call it as the last action, then end the turn.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "config": {"type": "string", "description": "Lease config path, e.g. tools/render-lease.road-section.json"},
                        "request": {"type": "string", "description": "Optional request path, default out/render-request.json"}
                    },
                    "required": ["config"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "grep",
                "description": "Search workspace text files. Literal by default; set regex=true for a regular expression. include accepts a path fragment or a glob such as src/**/*.rs. Returns path:line previews, capped.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "pattern": {"type": "string", "description": "Text or regular expression to find"},
                        "path": {"type": "string", "description": "Optional path fragment"},
                        "include": {"type": "string", "description": "Optional path fragment or glob, e.g. .rs or src/**/*.rs"},
                        "regex": {"type": "boolean", "description": "Treat pattern as a regular expression"},
                        "case_sensitive": {"type": "boolean", "description": "Match case exactly"},
                        "limit": {"type": "integer", "description": "Maximum matches, default 40"}
                    },
                    "required": ["pattern"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "glob",
                "description": "List workspace files matching a glob. Supports *, **, ? and [abc]. Use it to locate files before reading.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "pattern": {"type": "string", "description": "Glob such as src/**/*.rs"},
                        "limit": {"type": "integer", "description": "Maximum paths, default 200"}
                    },
                    "required": ["pattern"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "repo_map",
                "description": "Ranked inventory of workspace files. With query, ranks files by path and body matches so the model gets the likely files first; without it, returns a compact inventory. Use it once, then read or grep the top files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Task terms or identifiers to rank by"},
                        "limit": {"type": "integer", "description": "Maximum files, default 400 without query, 40 with query"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "see_image",
                "description": "Attach a workspace image (PNG/JPG) to the conversation for a vision model. Use it to review a raea render or a saved screenshot. Never use read on an image.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative image path"}
                    },
                    "required": ["path"]
                }
            }
        }
    ])
}

/// Curated Blender actions for local models that cannot reliably emit a long,
/// newline-escaped Python string in a tool call. Each one maps to the Blender
/// MCP server with a fixed script; `blender_run_file` is the escape hatch.
pub fn blender_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "blender_scene",
                "description": "Show the live Blender scene: objects, selection and active object. Read-only. Use it before changing anything.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "blender_objects",
                "description": "List every Blender mesh with its world bounds, dimensions, materials, modifiers and UV maps. Read-only.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "blender_export",
                "description": "Export the named Blender objects to a GLB inside the workspace, with modifiers applied and Y-up. Use compositions/media/NAME.glb for raea.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "objects": {"type": "string", "description": "Comma-separated Blender object names"},
                        "path": {"type": "string", "description": "Workspace-relative .glb path"},
                        "apply": {"type": "boolean", "description": "Apply modifiers, default true"}
                    },
                    "required": ["objects", "path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "blender_look",
                "description": "Render a review view of the Blender scene and save it; a vision model sees the image next turn. Views: top, front, back, left, right, three_quarter or [x,y,z].",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target": {"type": "string", "description": "Optional object name to frame"},
                        "view": {"type": "string", "description": "top, three_quarter, front, ... or an [x,y,z] direction"},
                        "shading": {"type": "string", "description": "solid, material or rendered"},
                        "distance": {"type": "number", "description": "Camera distance in metres"},
                        "max_size": {"type": "integer", "description": "Image size, default 900"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "blender_run_file",
                "description": "Run a workspace Python file with bpy in the live Blender. Use it only after reading the script; it has full bpy access and can change the user's scene.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative .py file"}
                    },
                    "required": ["path"]
                }
            }
        }
    ])
}

/// The project's configured verification gate. It is offered only when
/// `.portside.json` defines one. The command is fixed by the user's config, so
/// this tool takes no arguments and is not an arbitrary shell.
pub fn gate_tool() -> serde_json::Value {
    use serde_json::json;
    json!([{
        "type": "function",
        "function": {
            "name": "run_gate",
            "description": "Run the project's configured verification gate and return PASS, \
                            FAIL or UNKNOWN with the command output. Use it after changing files \
                            and before declaring the task complete. The gate command is defined \
                            by the project; it takes no arguments.",
            "parameters": {
                "type": "object",
                "properties": {}
            }
        }
    }])
}

/// One item in the agent's task list. The list is model-maintained: the model
/// calls `todo` with the full list, and the harness keeps it in front of the
/// model on every request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TodoItem {
    pub text: String,
    pub status: String,
}

pub fn todo_tool() -> serde_json::Value {
    use serde_json::json;
    json!([{
        "type": "function",
        "function": {
            "name": "todo",
            "description": "Replace the task list with the given items. Use it for tasks with \
                            three or more steps, keep exactly one item in_progress, and mark \
                            items completed as soon as they are done. Call it again with the \
                            full updated list. After a gate failure, the failing repair must \
                            be the in_progress item.",
            "parameters": {
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array",
                        "description": "The complete current task list",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": {"type": "string", "description": "Short task"},
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "completed"]
                                }
                            },
                            "required": ["text", "status"]
                        }
                    }
                },
                "required": ["items"]
            }
        }
    }])
}

pub fn mission_tool() -> serde_json::Value {
    use serde_json::json;
    json!([{
        "type": "function",
        "function": {
            "name": "mission",
            "description": "Set or update the durable mission for this chat. Goal and acceptance \
                            criteria should be set before a long task. steps replaces the plan; \
                            acceptance replaces the criteria; evidence appends one or more verified \
                            results. Call with no arguments to read the current mission.",
            "parameters": {
                "type": "object",
                "properties": {
                    "goal": {"type": "string", "description": "The outcome this chat must deliver"},
                    "steps": {
                        "type": "array",
                        "description": "Complete plan, replacing the old one",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": {"type": "string"},
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "completed"]
                                }
                            },
                            "required": ["text", "status"]
                        }
                    },
                    "acceptance": {
                        "type": "array",
                        "description": "Commands or criteria that prove the mission is done",
                        "items": {"type": "string"}
                    },
                    "features": {
                        "type": "array",
                        "description": "Numbered, testable features; the completion contract. Set passes only with evidence.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": {"type": "string", "description": "Stable feature id, e.g. F1"},
                                "text": {"type": "string"},
                                "passes": {"type": "boolean", "description": "True only with evidence"},
                                "evidence": {"type": "string", "description": "Test, gate or observation proving it"}
                            },
                            "required": ["text"]
                        }
                    },
                    "progress": {
                        "type": "string",
                        "description": "Durable progress note: what works, what is broken, next action"
                    },
                    "baseline": {
                        "type": "string",
                        "description": "Git commit or workspace hash the mission started from"
                    },
                    "evidence": {
                        "type": "array",
                        "description": "Verified results to append, e.g. GATE PASS or a test summary",
                        "items": {"type": "string"}
                    }
                }
            }
        }
    }])
}

pub fn skill_tool() -> serde_json::Value {
    use serde_json::json;
    json!([{
        "type": "function",
        "function": {
            "name": "skill",
            "description": "Load one of the project's skill bodies by name. The system prompt lists the available names and short descriptions; use this when the task matches a skill, before following its multi-step procedure.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Skill name from the project skill list"}
                },
                "required": ["name"]
            }
        }
    }])
}

pub fn mobile_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "mobile_info",
                "description": "Detect the mobile project and toolchain: Android/Flutter/React Native, SDK, adb, emulator, Gradle module, package, activity and connected devices.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_devices",
                "description": "List connected Android devices and emulators. Use the serial with the other mobile tools.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_emulator",
                "description": "List or start/stop an Android emulator. Starting is detached; wait with mobile_wait.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["list", "start", "stop"]},
                        "name": {"type": "string", "description": "AVD name, required for start/stop"},
                        "serial": {"type": "string", "description": "Device serial, required for stop"}
                    },
                    "required": ["action"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_wait",
                "description": "Wait for a device to boot or an app/package to appear. Boot checks sys.boot_completed.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "serial": {"type": "string", "description": "Optional device serial"},
                        "timeout_secs": {"type": "integer", "description": "Default 60, max 300"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_build",
                "description": "Build an Android APK or Flutter build. Uses the workspace Gradle wrapper or flutter; returns capped compiler output.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "variant": {"type": "string", "description": "debug or release, default debug"},
                        "module": {"type": "string", "description": "Gradle module, default app"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_test",
                "description": "Run the narrowest mobile test: Gradle unit tests, flutter test, or react-native npm test.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "module": {"type": "string", "description": "Gradle module, default app"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_analyze",
                "description": "Run flutter analyze or Android lint. Use before the gate when the compiler is not enough.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_install",
                "description": "Install the newest workspace APK with adb install -r, or a given workspace-relative APK.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "serial": {"type": "string", "description": "Optional device serial"},
                        "apk": {"type": "string", "description": "Optional workspace-relative APK path"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_launch",
                "description": "Launch a package with an activity or the launcher intent. Package comes from mobile_info unless given.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "package": {"type": "string"},
                        "activity": {"type": "string", "description": "Optional activity component"},
                        "serial": {"type": "string"}
                    },
                    "required": ["package"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_stop",
                "description": "Force-stop a package.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "package": {"type": "string"},
                        "serial": {"type": "string"}
                    },
                    "required": ["package"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_clear",
                "description": "Clear a package's app data with pm clear. Destructive; use deliberately.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "package": {"type": "string"},
                        "serial": {"type": "string"}
                    },
                    "required": ["package"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_logs",
                "description": "Read logcat, optionally only crash buffers or lines matching a filter.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "filter": {"type": "string", "description": "Case-insensitive substring"},
                        "crash": {"type": "boolean", "description": "Read the crash buffer"},
                        "serial": {"type": "string"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_shell",
                "description": "Run one adb shell command such as dumpsys, am, pm, settings or wm. Use mobile_shell sparingly; prefer the focused tools.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string", "description": "adb shell arguments without the adb prefix"},
                        "serial": {"type": "string"}
                    },
                    "required": ["command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_snapshot",
                "description": "Dump the current Android UI hierarchy (uiautomator) and save it. Use it to locate text, ids and bounds before clicking.",
                "parameters": {
                    "type": "object",
                    "properties": {"serial": {"type": "string"}}
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_click",
                "description": "Tap a screen coordinate in pixels.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "x": {"type": "integer"},
                        "y": {"type": "integer"},
                        "serial": {"type": "string"}
                    },
                    "required": ["x", "y"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_type",
                "description": "Type text into the focused field.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string"},
                        "serial": {"type": "string"}
                    },
                    "required": ["text"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_press",
                "description": "Send a key: back, home, enter, tab, appswitch or a keycode number.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "key": {"type": "string"},
                        "serial": {"type": "string"}
                    },
                    "required": ["key"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mobile_screenshot",
                "description": "Capture the current Android screen to a PNG and return its path. Attach it to task(agent=\"review\", images=[...]) for a visual review.",
                "parameters": {
                    "type": "object",
                    "properties": {"serial": {"type": "string"}}
                }
            }
        }
    ])
}

pub fn lsp_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "lsp_status",
                "description": "Show configured/detected language servers and running instances.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_diagnostics",
                "description": "Get compiler/type diagnostics for one file from the language server. Run this after edits instead of guessing.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative file"},
                        "timeout_secs": {"type": "integer", "description": "Default 8, max 30"}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_definition",
                "description": "Find the definition at a 1-based line and column.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "line": {"type": "integer"},
                        "column": {"type": "integer"}
                    },
                    "required": ["path", "line", "column"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_references",
                "description": "Find references to the symbol at a 1-based line and column.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "line": {"type": "integer"},
                        "column": {"type": "integer"}
                    },
                    "required": ["path", "line", "column"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_hover",
                "description": "Show the type/signature/docs at a 1-based line and column.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "line": {"type": "integer"},
                        "column": {"type": "integer"}
                    },
                    "required": ["path", "line", "column"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_symbols",
                "description": "Search workspace symbols by name; useful before broad grep.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string"}
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_rename",
                "description": "Rename the symbol at a 1-based line/column through the language server. Applies the server's workspace edit with the project write policy and undo records. Set preview=true to inspect the diff without writing.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Workspace-relative file"},
                        "line": {"type": "integer"},
                        "column": {"type": "integer"},
                        "new_name": {"type": "string"},
                        "preview": {"type": "boolean", "description": "Only return the diff"}
                    },
                    "required": ["path", "line", "column", "new_name"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_format",
                "description": "Format one file through the language server. Applies by default with the project write policy and undo records; preview=true only returns the diff.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "tab_size": {"type": "integer", "description": "Default 4"},
                        "insert_spaces": {"type": "boolean", "description": "Default true"},
                        "preview": {"type": "boolean"}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lsp_code_actions",
                "description": "List language-server code actions at a 1-based position or range. Pass apply=true and a 1-based index to apply one that has an edit. Command-only actions are listed but not executed.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "line": {"type": "integer"},
                        "column": {"type": "integer"},
                        "end_line": {"type": "integer"},
                        "end_column": {"type": "integer"},
                        "apply": {"type": "boolean"},
                        "index": {"type": "integer"},
                        "preview": {"type": "boolean"}
                    },
                    "required": ["path", "line", "column"]
                }
            }
        }
    ])
}

pub fn process_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "process_start",
                "description": "Start a long-lived background process in the workspace, such as a dev server, Metro, Gradle daemon or local API. Returns a name and PID; use process_logs to read it.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "Stable short name, e.g. dev-server"},
                        "command": {"type": "string", "description": "Command line to run in cmd.exe"},
                        "cwd": {"type": "string", "description": "Optional workspace-relative folder"}
                    },
                    "required": ["name", "command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "process_logs",
                "description": "Read the tail of a managed process's combined stdout/stderr.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string"},
                        "tail": {"type": "integer", "description": "Lines, default 80, max 500"}
                    },
                    "required": ["name"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "process_stop",
                "description": "Stop one managed process by name, or every managed process.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string"},
                        "all": {"type": "boolean"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "process_list",
                "description": "List managed background processes with status, PID, age and command.",
                "parameters": {"type": "object", "properties": {}}
            }
        }
    ])
}

pub fn mcp_catalog_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "mcp_tool_search",
                "description": "Search the connected MCP servers' catalogs for a capability not in the current tool list. Returns tool names, servers, short descriptions and required arguments. Enable a match with mcp_tool_enable; the full schema is offered on the next round.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Capability, tool name or keyword"},
                        "limit": {"type": "integer", "description": "Maximum results, default 8"}
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "mcp_tool_enable",
                "description": "Enable one or more discovered MCP tools for the rest of this chat session. The tools become callable with their full schemas on the next round. Only tools in the server's catalog can be enabled.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "tools": {
                            "type": "array",
                            "items": {"type": "string"},
                            "description": "Exposed names from mcp_tool_search, e.g. mcp__rea__list_strings"
                        }
                    },
                    "required": ["tools"]
                }
            }
        }
    ])
}

#[allow(dead_code)]
pub fn task_tool() -> serde_json::Value {
    task_tool_with_agents(&[])
}

/// A coordinated team: one tool call fans out to several subagents with named
/// roles. The host runs read-only research first, then writers one at a time,
/// then read-only review, carrying a shared report board across the phases.
pub fn team_tool_with_agents(_extra_agents: &[String]) -> serde_json::Value {
    use serde_json::json;
    json!([{
        "type": "function",
        "function": {
            "name": "team",
            "description": "Run a small team of subagents around one goal. Prefer preset=\"web\" or \
                            preset=\"app\" for whole apps/websites; the host builds the roles and \
                            keeps them coordinated. Advanced callers may pass members explicitly. \
                            Use one short-line goal and never put raw newlines in JSON strings.",
            "parameters": {
                "type": "object",
                "properties": {
                    "goal": {
                        "type": "string",
                        "description": "The shared team goal in one line"
                    },
                    "preset": {
                        "type": "string",
                        "enum": ["web", "app", "review"],
                        "description": "web: landing site or frontend; app: app with backend; review: read-only audit"
                    }
                },
                "required": ["goal"]
            }
        }
    }])
}

/// The task schema with user-defined subagent IDs appended to the agent enum.
/// Only names are added, so the listing stays cheap.
pub fn task_tool_with_agents(extra_agents: &[String]) -> serde_json::Value {
    use serde_json::json;
    let mut agents = vec!["explore".to_string(), "review".to_string(), "general".to_string()];
    for id in extra_agents {
        if !agents.iter().any(|existing| existing == id) {
            agents.push(id.clone());
        }
    }
    json!([{
        "type": "function",
        "function": {
            "name": "task",
            "description": "Launch a subagent with a fresh context. explore is read-only broad \
                            research. review is a read-only second opinion. general is a \
                            write-capable worker in an isolated git worktree: it can edit and run \
                            commands there and returns the worktree path, its status/diff summary \
                            and a report. The parent must review the worktree diff before merging. \
                            Independent task calls in one turn run concurrently. Named project \
                            agents are read-only unless they say otherwise in their instructions.",
            "parameters": {
                "type": "object",
                "properties": {
                    "description": {
                        "type": "string",
                        "description": "Short label shown in the parent UI"
                    },
                    "prompt": {
                        "type": "string",
                        "description": "A complete, self-contained task. Include the diff summary, \
                                        the quality report and the rubric for review. The child \
                                        cannot see the parent conversation."
                    },
                    "images": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Browser capture paths from browser_screenshot or \
                                        quality_report; review only, at most two."
                    },
                    "agent": {
                        "type": "string",
                        "enum": agents,
                        "description": "explore for research, review for a read-only second \
                                        opinion, general for a write-capable worktree worker, or \
                                        a project subagent ID"
                    },
                    "background": {
                        "type": "boolean",
                        "description": "Start the child and return immediately with an id. Use this \
                                        to delegate independent work and keep working. Collect it \
                                        with task_wait or let its report inject at the next round."
                    }
                },
                "required": ["description", "prompt"]
            }
        }
    }])
}

pub fn subagent_control_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "task_status",
                "description": "List background subagents for this chat with status, age and worktree.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "description": "Optional child id"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "task_wait",
                "description": "Wait for one or all background subagents and return the finished \
                                report(s). Use it when the next step depends on the result.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "description": "Optional child id; omit to wait \
                                                                  for any finished child"},
                        "timeout_secs": {"type": "integer", "description": "Default 120, max 600"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "task_cancel",
                "description": "Stop a background subagent, or every background child in this chat.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "description": "Child id"},
                        "all": {"type": "boolean", "description": "Cancel every background child"}
                    }
                }
            }
        }
    ])
}

pub fn docs_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "docs_search",
                "description": "Search the installed local documentation packs. Use this before \
                                probing an installed toolchain or guessing an API. Returns ids, \
                                source paths, pack versions and snippets; cite them.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Identifiers or words to find"},
                        "scope": {"type": "string", "description": "Optional pack id or doc id fragment"},
                        "k": {"type": "integer", "description": "Maximum results, default 5"}
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "docs_read",
                "description": "Read one local documentation entry by its docs_search id. Returns \
                                line-numbered text and the exact source and pack version.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "description": "Documentation id from docs_search"},
                        "offset": {"type": "integer", "description": "First line, 1-based"},
                        "limit": {"type": "integer", "description": "Maximum lines"}
                    },
                    "required": ["id"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "docs_sources",
                "description": "List the installed local documentation packs and versions.",
                "parameters": {"type": "object", "properties": {}}
            }
        }
    ])
}

pub fn quality_tool() -> serde_json::Value {
    use serde_json::json;
    json!([{
        "type": "function",
        "function": {
            "name": "quality_report",
            "description": "Run the local quality gate: secrets, forbidden patterns, size and \
                            dependency budgets, lint/test/audit commands, a startup/memory probe, \
                            axe/Lighthouse accessibility and, for a web UI open in the browser, \
                            desktop/mobile screenshots plus console and resource failures. Returns \
                            pass/fail/unknown/n/a with evidence. Use it after a passing correctness \
                            gate and before declaring the task done. Unknown is not a pass.",
            "parameters": {"type": "object", "properties": {}}
        }
    }])
}

pub fn browser_tool() -> serde_json::Value {
    use serde_json::json;
    json!([
        {
            "type": "function",
            "function": {
                "name": "browser_navigate",
                "description": "Open a URL in the visible browser panel and wait for the page to \
                                load. Bare hosts get https://; localhost and 127.0.0.1 get http://. \
                                Use this to test a running local web app.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": {"type": "string", "description": "URL or host[:port] to open"}
                    },
                    "required": ["url"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_snapshot",
                "description": "Read the current page as text plus interactive elements with stable \
                                refs (e1, e2, ...). Take a snapshot before clicking or typing, and \
                                again after each action that changes the page.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_click",
                "description": "Click an element by its ref from the last browser_snapshot. Refs \
                                go stale after navigation or a large DOM change.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "Element ref such as e3"}
                    },
                    "required": ["ref"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_type",
                "description": "Focus an element by ref and set its value, firing input and change. \
                                Set submit to press Enter or submit its form.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "Element ref such as e4"},
                        "text": {"type": "string", "description": "Text to enter"},
                        "submit": {"type": "boolean", "description": "Submit after typing"}
                    },
                    "required": ["ref", "text"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_upload",
                "description": "Attach a workspace-relative file to a file input ref from the last \
                                snapshot. External origins ask for upload approval.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "File input ref such as e4"},
                        "path": {"type": "string", "description": "Workspace-relative file path"}
                    },
                    "required": ["ref", "path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_press",
                "description": "Dispatch a key such as Enter, Tab, Escape or ArrowDown to the \
                                focused element.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "key": {"type": "string", "description": "KeyboardEvent key"}
                    },
                    "required": ["key"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_eval",
                "description": "Run JavaScript in the current page and return its JSON value. The \
                                input is an expression, not a statement block, for example \
                                document.title or document.querySelector('#out').textContent. \
                                The script runs in the page origin.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "js": {"type": "string", "description": "JavaScript expression"}
                    },
                    "required": ["js"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_screenshot",
                "description": "Capture the visible page as a PNG under the client data folder and \
                                return its path. Use it for visual checks and evidence.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_console",
                "description": "Return console errors, warnings and unhandled rejections captured \
                                since the browser panel opened.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_scroll",
                "description": "Scroll the page by delta_y pixels, or scroll a ref into the center.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "Optional element ref"},
                        "delta_y": {"type": "number", "description": "Pixels to scroll; default 600"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_wait_for",
                "description": "Poll until a selector exists or the page text contains a string. \
                                Returns when the condition is met or the timeout expires.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "selector": {"type": "string", "description": "CSS selector to wait for"},
                        "text": {"type": "string", "description": "Page text to wait for"},
                        "timeout_ms": {"type": "integer", "description": "Default 5000, max 15000"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_network",
                "description": "List recent resource loads from the Performance API with status, \
                                duration and decoded size. Useful for failed or slow assets.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_viewport",
                "description": "Override the page viewport for responsive checks, then take a \
                                screenshot. Width and height 0 clear the override. Use 375x800 \
                                mobile for a phone, 768x1024 for a tablet and 1440x900 for desktop.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "width": {"type": "integer", "description": "Viewport width; 0 clears"},
                        "height": {"type": "integer", "description": "Viewport height; 0 clears"},
                        "mobile": {"type": "boolean", "description": "Mobile emulation"}
                    },
                    "required": ["width", "height"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_handoff",
                "description": "Hand the browser to the user for login, 2FA, payment or other \
                                sensitive steps. Agent browser tools are paused until the user \
                                resumes in the panel.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "reason": {"type": "string", "description": "Why the user needs control"}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_tabs",
                "description": "List, open, select or close browser tabs. The active tab is the \
                                target of all other browser tools.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["list", "new", "select", "close"],
                            "description": "Tab action"
                        },
                        "id": {"type": "integer", "description": "Tab id for select/close"},
                        "url": {"type": "string", "description": "URL for a new tab"}
                    },
                    "required": ["action"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_comment",
                "description": "Attach a note to an element ref from the last snapshot. Comments \
                                appear in the browser panel for the user and last for the session.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "Element ref such as e3"},
                        "note": {"type": "string", "description": "Comment text"},
                        "name": {"type": "string", "description": "Optional element label"}
                    },
                    "required": ["ref", "note"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_comments",
                "description": "List element comments from the current browser session.",
                "parameters": {"type": "object", "properties": {}}
            }
        },
        {
            "type": "function",
            "function": {
                "name": "browser_nav",
                "description": "Navigate browser history: back, forward or reload.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["back", "forward", "reload"],
                            "description": "History action"
                        }
                    },
                    "required": ["action"]
                }
            }
        }
    ])
}

/// Some models write tool-call XML into the content instead of using the tool
/// interface (llama-server only converts calls to tools it knows). Strip those
/// blocks and recover what we can.
pub fn parse_text_tool_calls(text: &str) -> (String, Vec<(String, String)>) {
    const OPEN: &str = "<tool_call>";
    const CLOSE: &str = "</tool_call>";
    let mut clean = String::with_capacity(text.len());
    let mut calls = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        clean.push_str(&rest[..start]);
        let after = &rest[start + OPEN.len()..];
        let Some(end) = after.find(CLOSE) else {
            // Unterminated block: keep it visible instead of dropping it.
            clean.push_str(&rest[start..]);
            return (clean.trim().to_string(), calls);
        };
        let block_end = end + CLOSE.len();
        let full = &rest[start..start + OPEN.len() + block_end];
        let block = &after[..end];
        let mut name = String::new();
        if let Some(f) = block.find("<function=") {
            let a = &block[f + "<function=".len()..];
            if let Some(gt) = a.find('>') {
                name = a[..gt].trim().to_string();
            }
        }
        if name.is_empty() {
            // A `<tool_call>` we cannot read is model output, not a tool call.
            // Put it back so the turn cannot end with an empty bubble.
            clean.push_str(full);
            rest = &after[block_end..];
            continue;
        }
        let mut args = serde_json::Map::new();
        let mut b = block;
        while let Some(p) = b.find("<parameter=") {
            let a = &b[p + "<parameter=".len()..];
            let Some(gt) = a.find('>') else { break };
            let key = a[..gt].trim().to_string();
            let value = &a[gt + 1..];
            let end = value.find("</parameter>").unwrap_or(value.len());
            args.insert(
                key,
                serde_json::Value::String(value[..end].trim().to_string()),
            );
            b = &value[end..];
        }
        calls.push((name, serde_json::Value::Object(args).to_string()));
        rest = &after[block_end..];
    }
    clean.push_str(rest);
    (clean.trim().to_string(), calls)
}
pub fn stream<F>(
    port: u16,
    messages: &[Msg],
    temperature: f32,
    max_tokens: Option<u32>,
    on_delta: F,
) -> Result<Stats, String>
where
    F: FnMut(&str, bool),
{
    // No cancellation on the terminal / blocking paths: only the GUI drives Stop.
    stream_turn(
        port,
        messages,
        Some(temperature),
        max_tokens,
        None,
        false,
        None,
        None,
        on_delta,
    )
    .map(|t| t.stats)
}

fn tool_call_json_error(text: &str) -> bool {
    text.contains("Failed to parse tool call arguments as JSON")
        || (text.contains("parse error") && text.contains("control character"))
}

/// The real model context in tokens, set by the app or CLI when it knows the
/// server. Zero leaves requests uncapped (unit tests and mechanical calls).
static PROMPT_CTX: AtomicU32 = AtomicU32::new(0);

pub fn set_prompt_ctx(tokens: u32) {
    PROMPT_CTX.store(tokens, Ordering::Relaxed);
}

fn prompt_budget(max_tokens: Option<u32>) -> Option<usize> {
    let ctx = PROMPT_CTX.load(Ordering::Relaxed) as usize;
    if ctx == 0 {
        return None;
    }
    // Leave room for the answer, the tool catalog, the template and tokenizer
    // drift. A 106k prompt against a 65k server is what killed a long team run.
    let reserve = max_tokens.unwrap_or(4096) as usize + 2048 + 4096;
    Some(ctx.saturating_sub(reserve).max(4096))
}

fn message_chars(message: &Msg) -> usize {
    let mut chars = message.content.chars().count();
    if let Some(calls) = &message.tool_calls {
        chars += calls.to_string().len();
    }
    // A base64 image is not one token per three characters. Vision costs a
    // small fixed budget per image.
    chars + message.images.len() * 2_000
}

fn message_cost(message: &Msg) -> usize {
    message_chars(message) / 3 + 8
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let head = max_chars / 2;
    let tail = max_chars - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text
        .chars()
        .rev()
        .take(tail)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{start}\n…[truncated]…\n{end}")
}

/// Keep an assistant tool call and its results together. A lone tool result is
/// invalid for most chat templates.
fn message_groups(messages: &[Msg]) -> Vec<Vec<Msg>> {
    let mut groups = Vec::new();
    let mut index = 0;
    while index < messages.len() {
        if messages[index].role == "assistant" && messages[index].tool_calls.is_some() {
            let mut group = vec![messages[index].clone()];
            index += 1;
            while index < messages.len() && messages[index].role == "tool" {
                group.push(messages[index].clone());
                index += 1;
            }
            groups.push(group);
        } else {
            groups.push(vec![messages[index].clone()]);
            index += 1;
        }
    }
    groups
}

/// Bound a request to the model's real context. The task request, the system
/// prompt and the newest tool round are kept; older rounds are dropped and
/// oversized messages are truncated. This is the last line of defence before a
/// long run can overshoot the server window.
pub fn fit_messages(messages: &[Msg], budget: usize) -> Vec<Msg> {
    if messages.is_empty() || budget == 0 {
        return messages.to_vec();
    }
    let mut capped = messages.to_vec();
    for message in &mut capped {
        message.content = truncate_chars(&message.content, 12_000);
        if !message.reasoning.is_empty() {
            message.reasoning = truncate_chars(&message.reasoning, 2_000);
        }
    }
    let groups = message_groups(&capped);
    let group_cost = |group: &Vec<Msg>| group.iter().map(message_cost).sum::<usize>();
    let total: usize = groups.iter().map(group_cost).sum();
    if total <= budget {
        return capped;
    }

    let mut keep = vec![false; groups.len()];
    let mut used = 0usize;
    if let Some(first) = groups.first() {
        if first.first().map(|m| m.role == "system").unwrap_or(false) {
            keep[0] = true;
            used += group_cost(first);
        }
    }
    if let Some(index) = groups
        .iter()
        .position(|group| group.first().map(|m| m.role != "system").unwrap_or(false))
    {
        if !keep[index] {
            keep[index] = true;
            used += group_cost(&groups[index]);
        }
    }
    let last = groups.len() - 1;
    if !keep[last] {
        keep[last] = true;
        used += group_cost(&groups[last]);
    }
    for index in (0..groups.len()).rev() {
        if keep[index] {
            continue;
        }
        let cost = group_cost(&groups[index]);
        if used + cost <= budget {
            keep[index] = true;
            used += cost;
        }
    }
    let mut out = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        if keep[index] {
            out.extend(group.clone());
        }
    }
    // The mandatory system/request/newest groups can still exceed a tiny
    // budget. Shrink every message except the last, then drop from the front.
    if out.iter().map(message_cost).sum::<usize>() > budget {
        let per = (budget.saturating_mul(3) / out.len().max(1)).clamp(240, 6_000);
        let last_index = out.len().saturating_sub(1);
        for (index, message) in out.iter_mut().enumerate() {
            if index == last_index {
                break;
            }
            message.content = truncate_chars(&message.content, per);
        }
        while out.iter().map(message_cost).sum::<usize>() > budget && out.len() > 3 {
            let remove = if out.first().map(|m| m.role == "system").unwrap_or(false) {
                1
            } else {
                0
            };
            if remove >= out.len().saturating_sub(2) {
                break;
            }
            out.remove(remove);
        }
    }
    out
}

/// Stream one assistant turn, optionally advertising tools. Text is delivered to
/// `on_delta` as it arrives; tool calls are accumulated and returned.
///
/// `cancel` is an optional stop flag checked between streamed lines. When it is
/// set the read loop breaks and the response reader is dropped on return, which
/// closes the TCP connection and so ends generation server-side. The partial turn
/// accumulated so far is still returned. `None` (the CLI and blocking paths) never
/// cancels. This window can only react between lines: a turn that has not yet
/// emitted its first token cannot be interrupted mid-request, a known limitation
/// of a blocking HTTP client.
pub fn stream_turn<F>(
    port: u16,
    messages: &[Msg],
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    tools: Option<&serde_json::Value>,
    no_think: bool,
    think_budget: Option<u32>,
    cancel: Option<Arc<AtomicBool>>,
    mut on_delta: F,
) -> Result<Turn, String>
where
    F: FnMut(&str, bool),
{
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        // A bounded or no-think turn should stream or finish well inside five
        // minutes. A longer silence means the server stalled, so fail the turn
        // instead of waiting 15 minutes.
        .timeout_read(Duration::from_secs(
            if no_think || think_budget.is_some() {
                300
            } else {
                900
            },
        ))
        .build();

    let mut req_messages = match prompt_budget(max_tokens) {
        Some(budget) => fit_messages(messages, budget),
        None => messages.to_vec(),
    };
    let mut retried_tool_json = false;
    let t0 = Instant::now();
    let resp = loop {
        let payload = body(
            &req_messages,
            temperature,
            max_tokens,
            tools,
            no_think,
            think_budget,
        );
        match agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&payload)
        {
            Ok(r) => break r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                if code >= 500 && !retried_tool_json && tool_call_json_error(&text) {
                    // Small models sometimes put raw newlines inside tool-call
                    // argument strings. llama-server rejects that generation
                    // before streaming anything, so retry once with a strict
                    // one-line JSON reminder.
                    retried_tool_json = true;
                    req_messages.push(Msg::user(
                        "Tool-call JSON reminder: your previous tool call could not be parsed, \
                         usually because a long write was cut off. Retry the same step with valid \
                         JSON and much smaller arguments. For write/edit, send at most 2,000 \
                         characters of new content, then use edit to append. Every string must \
                         stay on one line; escape line breaks as \\n. Do not add extra fields.",
                    ));
                    continue;
                }
                return Err(format!("HTTP {code}: {}", text.chars().take(300).collect::<String>()));
            }
            Err(e) => return Err(format!("request failed: {e}")),
        }
    };

    let mut turn = Turn::default();
    turn.stats.approx_prompt_tokens =
        req_messages.iter().map(|m| m.content.len() / 4).sum::<usize>() as u32;
    let mut first: Option<Instant> = None;
    let mut calls: std::collections::BTreeMap<usize, ToolCall> = Default::default();

    let cancelled = |flag: &Option<Arc<AtomicBool>>| {
        flag.as_ref()
            .map(|c| c.load(Ordering::Relaxed))
            .unwrap_or(false)
    };
    // Stop may have been pressed while the request was still in flight.
    if cancelled(&cancel) {
        return Ok(turn);
    }

    let reader = BufReader::new(resp.into_reader());
    for line in reader.lines() {
        if cancelled(&cancel) {
            break;
        }
        let line = line.map_err(|e| format!("stream read: {e}"))?;
        let Some(payload) = line.strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        if payload == "[DONE]" {
            break;
        }
        let chunk: Chunk = match serde_json::from_str(payload) {
            Ok(c) => c,
            Err(_) => continue,
        };
        turn.rejected_tool_calls
            .extend(chunk.rejected_tool_calls);
        if let Some(u) = chunk.usage {
            if u.completion_tokens > 0 {
                turn.stats.completion_tokens = u.completion_tokens;
            }
            if u.prompt_tokens > 0 {
                turn.stats.approx_prompt_tokens = u.prompt_tokens;
            }
        }
        for c in chunk.choices {
            for tc in c.delta.tool_calls {
                let e = calls.entry(tc.index).or_default();
                if let Some(id) = tc.id {
                    e.id = id;
                }
                if let Some(f) = tc.function {
                    if let Some(n) = f.name {
                        e.name = n;
                    }
                    if let Some(a) = f.arguments {
                        e.arguments.push_str(&a);
                    }
                }
            }
            let r = c.delta.reasoning_content.unwrap_or_default();
            let t = c.delta.content.unwrap_or_default();
            if !r.is_empty() {
                if first.is_none() {
                    first = Some(Instant::now());
                }
                turn.stats.completion_tokens += 1;
                turn.reasoning.push_str(&r);
                on_delta(&r, true);
            }
            if !t.is_empty() {
                if first.is_none() {
                    first = Some(Instant::now());
                }
                turn.stats.completion_tokens += 1;
                turn.text.push_str(&t);
                on_delta(&t, false);
            }
        }
    }

    turn.stats.total_ms = t0.elapsed().as_millis() as u64;
    turn.stats.first_token_ms = first
        .map(|f| f.saturating_duration_since(t0).as_millis() as u64)
        .unwrap_or(0);
    turn.tool_calls = calls.into_values().collect();
    Ok(turn)
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
}

fn body(
    messages: &[Msg],
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    tools: Option<&serde_json::Value>,
    no_think: bool,
    think_budget: Option<u32>,
) -> String {
    use serde_json::json;
    let msgs: Vec<serde_json::Value> = messages
        .iter()
        .map(|m| {
            let mut v = if m.images.is_empty() {
                json!({"role": m.role, "content": m.content})
            } else {
                let mut parts = vec![json!({"type": "text", "text": m.content})];
                for img in &m.images {
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": {"url": format!("data:{};base64,{}", img.mime, img.data)},
                    }));
                }
                json!({"role": m.role, "content": parts})
            };
            if let Some(calls) = &m.tool_calls {
                v["tool_calls"] = calls.clone();
            }
            if let Some(id) = &m.tool_call_id {
                v["tool_call_id"] = json!(id);
            }
            v
        })
        .collect();
    let mut v = json!({
        "model": "local",
        "messages": msgs,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    if let Some(t) = temperature {
        v["temperature"] = json!(t);
    }
    if no_think {
        v["chat_template_kwargs"] = json!({"enable_thinking": false});
    } else if let Some(n) = think_budget {
        // Edge0 ends the thinking pass at this many tokens and answers from
        // there. It is below the 8192-token reasoning-loop detector.
        v["reasoning_budget_tokens"] = json!(n);
    }
    if let Some(tools) = tools {
        v["tools"] = tools.clone();
        v["tool_choice"] = json!("auto");
    }
    if let Some(n) = max_tokens {
        v["max_tokens"] = json!(n);
    }
    v.to_string()
}

/// Blocking answer with reasoning disabled. Compaction and other mechanical
/// summaries use this: a small output cap must all go to the answer, not to a
/// thinking pass that can consume the whole budget and return nothing.
pub fn complete_no_think(
    port: u16,
    messages: &[Msg],
    temperature: f32,
    max_tokens: Option<u32>,
) -> Result<(String, Stats), String> {
    let mut out = String::new();
    let turn = stream_turn(
        port,
        messages,
        Some(temperature),
        max_tokens,
        None,
        true,
        None,
        None,
        |t, is_reason| {
            if !is_reason {
                out.push_str(t);
            }
        },
    )?;
    Ok((out, turn.stats))
}

/// One streaming turn to stdout, with reasoning dimmed. Returns the answer text.
pub fn stream_to_stdout(
    port: u16,
    messages: &[Msg],
    temperature: f32,
    show_reasoning: bool,
) -> Result<(String, Stats), String> {
    let mut in_reasoning = false;
    let mut content = String::new();
    let mut stdout = std::io::stdout();
    let stats = stream(port, messages, temperature, None, |text, is_reason| {        if is_reason {
            if !show_reasoning {
                return;
            }
            if !in_reasoning {
                let _ = write!(stdout, "\x1b[2m"); // dim
                in_reasoning = true;
            }
        } else {
            if in_reasoning {
                let _ = write!(stdout, "\x1b[0m\n\n");
                in_reasoning = false;
            }
            content.push_str(text);
        }
        let _ = write!(stdout, "{text}");
        let _ = stdout.flush();
    })?;
    if in_reasoning {
        let _ = write!(stdout, "\x1b[0m\n\n");
        let _ = stdout.flush();
    }
    println!();
    Ok((content, stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_tools_include_apply_patch() {
        let tool = workspace_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"apply_patch"));
        let patch = tool
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["function"]["name"] == "apply_patch")
            .unwrap();
        assert_eq!(
            patch["function"]["parameters"]["required"][1],
            "edits"
        );
    }

    #[test]
    fn fit_messages_bounds_a_long_tool_conversation() {
        let mut msgs = vec![Msg::system("system prompt"), Msg::user("task request")];
        for round in 0..30 {
            msgs.push(Msg::assistant_tool_calls(
                format!("round {round} {}", "x".repeat(30_000)),
                serde_json::json!([{
                    "id": format!("c{round}"),
                    "type": "function",
                    "function": {"name": "read_file", "arguments": "{}"}
                }]),
            ));
            msgs.push(Msg::tool_result(
                format!("c{round}"),
                format!("result {round} {}", "y".repeat(30_000)),
            ));
        }
        let budget = 12_000;
        let fitted = fit_messages(&msgs, budget);
        assert_eq!(fitted.first().unwrap().role, "system");
        assert!(fitted.iter().any(|m| m.content == "task request"));
        assert_eq!(fitted.last().unwrap().role, "tool");
        assert!(fitted.iter().map(message_cost).sum::<usize>() <= budget);
        for (index, message) in fitted.iter().enumerate() {
            if message.role == "tool" {
                assert!(index > 0);
                assert_eq!(fitted[index - 1].role, "assistant");
                assert!(fitted[index - 1].tool_calls.is_some());
            }
        }
    }

    #[test]
    fn no_think_adds_the_chat_template_switch() {
        let msgs = vec![Msg::user("hi")];
        let payload = body(&msgs, Some(0.7), Some(8192), None, true, None);
        let v: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(v["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(v["max_tokens"], 8192);
        assert!(v.get("reasoning_budget_tokens").is_none());
    }

    #[test]
    fn think_leaves_the_server_default_alone() {
        let msgs = vec![Msg::user("hi")];
        let payload = body(&msgs, Some(0.7), None, None, false, None);
        let v: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert!(v.get("chat_template_kwargs").is_none());
        assert!(v.get("max_tokens").is_none());
        assert!(v.get("reasoning_budget_tokens").is_none());
    }

    #[test]
    fn think_budget_is_sent_without_disabling_reasoning() {
        let msgs = vec![Msg::user("hi")];
        let payload = body(&msgs, Some(0.7), Some(16_384), None, false, Some(4096));
        let v: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(v["reasoning_budget_tokens"], 4096);
        assert_eq!(v["max_tokens"], 16_384);
        assert!(v.get("chat_template_kwargs").is_none());
    }
}

#[cfg(test)]
mod text_tool_tests {
    use super::*;

    #[test]
    fn a_malformed_tool_call_stays_visible() {
        let text = "before <tool_call>{\"name\":\"run_command\"}</tool_call> after";
        let (clean, calls) = parse_text_tool_calls(text);
        assert!(calls.is_empty());
        assert!(clean.contains("<tool_call>"));
        assert!(clean.contains("after"));
    }

    #[test]
    fn a_well_formed_text_call_is_parsed_and_removed() {
        let text = "one <tool_call><function=run_command><parameter=command>dir</parameter></function></tool_call> two";
        let (clean, calls) = parse_text_tool_calls(text);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "run_command");
        assert!(clean.starts_with("one"));
        assert!(clean.ends_with("two"));
        assert!(!clean.contains("<tool_call>"));
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn read_request(stream: &mut TcpStream) -> String {
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => data.extend_from_slice(&buf[..n]),
            }
            let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let headers = String::from_utf8_lossy(&data[..end]);
            let len = headers
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if data.len() >= end + 4 + len {
                break;
            }
        }
        String::from_utf8_lossy(&data).to_string()
    }

    fn server(status: &'static str, body: &'static str) -> (u16, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            request
        });
        (port, handle)
    }

    #[test]
    fn stream_parses_text_reasoning_tools_and_usage() {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"think \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"world\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\
             \"function\":{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\
             \"function\":{\"arguments\":\"\\\"a.py\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{}}],\"usage\":{\"prompt_tokens\":42,\
             \"completion_tokens\":7}}\n\n",
            "data: [DONE]\n\n"
        );
        let (port, handle) = server("200 OK", sse);
        let turn = stream_turn(
            port,
            &[Msg::user("hi")],
            None,
            Some(64),
            None,
            false,
            None,
            None,
            |_, _| {},
        )
        .unwrap();
        let request = handle.join().unwrap();
        assert_eq!(turn.text, "hello world");
        assert_eq!(turn.reasoning, "think ");
        assert_eq!(turn.tool_calls.len(), 1);
        assert_eq!(turn.tool_calls[0].id, "call_1");
        assert_eq!(turn.tool_calls[0].name, "read");
        assert_eq!(turn.tool_calls[0].arguments, "{\"path\":\"a.py\"}");
        assert_eq!(turn.stats.approx_prompt_tokens, 42);
        assert_eq!(turn.stats.completion_tokens, 7);
        assert!(request.contains("\"stream\":true"));
        assert!(request.contains("hi"));
    }

    #[test]
    fn retries_once_when_tool_call_json_is_invalid() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let request1 = read_request(&mut first);
            let error = r#"{"error":{"code":500,"message":"Failed to parse tool call arguments as JSON: control character U+000A (LF) must be escaped"}}"#;
            let response = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                error.len(),
                error
            );
            first.write_all(response.as_bytes()).unwrap();

            let (mut second, _) = listener.accept().unwrap();
            let request2 = read_request(&mut second);
            let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            second.write_all(response.as_bytes()).unwrap();
            (request1, request2)
        });
        let turn = stream_turn(
            port,
            &[Msg::user("hi")],
            None,
            None,
            None,
            false,
            None,
            None,
            |_, _| {},
        )
        .unwrap();
        let (request1, request2) = handle.join().unwrap();
        assert_eq!(turn.text, "ok");
        assert!(!request1.contains("Tool-call JSON reminder"));
        assert!(request2.contains("Tool-call JSON reminder"));
    }

    #[test]
    fn rejected_tool_calls_are_parsed_from_the_last_chunk() {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"<tool_call>shell</tool_call>\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{}}],\"strata_rejected_tool_calls\":\
             [{\"name\":\"shell\",\"reason\":\"undeclared\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let (port, handle) = server("200 OK", sse);
        let turn = stream_turn(
            port,
            &[Msg::user("hi")],
            None,
            None,
            None,
            false,
            None,
            None,
            |_, _| {},
        )
        .unwrap();
        let _ = handle.join();
        assert_eq!(turn.rejected_tool_calls.len(), 1);
        assert_eq!(turn.rejected_tool_calls[0].name, "shell");
    }

    #[test]
    fn complete_no_think_sends_the_no_thinking_flag() {
        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
        let (port, handle) = server("200 OK", sse);
        let (text, _) = complete_no_think(
            port,
            &[Msg::user("summarise this")],
            0.3,
            Some(1200),
        )
        .unwrap();
        let request = handle.join().unwrap();
        assert_eq!(text, "ok");
        assert!(request.contains("\"enable_thinking\":false"));
        assert!(request.contains("\"max_tokens\":1200"));
    }

    #[test]
    fn http_errors_keep_the_status_and_body() {
        let (port, handle) = server("500 Internal Server Error", "boom");
        let error = stream_turn(
            port,
            &[Msg::user("hi")],
            None,
            None,
            None,
            false,
            None,
            None,
            |_, _| {},
        )
        .unwrap_err();
        let _ = handle.join();
        assert!(error.contains("HTTP 500"), "{error}");
        assert!(error.contains("boom"), "{error}");
    }

    #[test]
    fn todo_tool_has_the_three_states() {
        let tool = todo_tool();
        let text = tool.to_string();
        for status in ["pending", "in_progress", "completed"] {
            assert!(text.contains(status), "{text}");
        }
        assert_eq!(tool[0]["function"]["name"], "todo");
    }

    #[test]
    fn skill_tool_takes_a_name() {
        let tool = skill_tool();
        assert_eq!(tool[0]["function"]["name"], "skill");
        assert_eq!(
            tool[0]["function"]["parameters"]["required"][0],
            "name"
        );
    }

    #[test]
    fn mcp_catalog_tools_search_and_enable() {
        let tool = mcp_catalog_tool();
        assert_eq!(tool[0]["function"]["name"], "mcp_tool_search");
        assert_eq!(tool[1]["function"]["name"], "mcp_tool_enable");
        assert!(tool[0]["function"]["parameters"]["required"][0] == "query");
        assert!(tool[1]["function"]["parameters"]["required"][0] == "tools");
    }

    #[test]
    fn task_tool_offers_explore_review_and_general() {
        let tool = task_tool();
        assert_eq!(tool[0]["function"]["name"], "task");
        assert_eq!(
            tool[0]["function"]["parameters"]["properties"]["agent"]["enum"],
            serde_json::json!(["explore", "review", "general"])
        );
        assert_eq!(
            tool[0]["function"]["parameters"]["properties"]["background"]["type"],
            "boolean"
        );
    }

    #[test]
    fn task_tool_lists_custom_subagents() {
        let tool = task_tool_with_agents(&["reviewer".into(), "explore".into()]);
        assert_eq!(
            tool[0]["function"]["parameters"]["properties"]["agent"]["enum"],
            serde_json::json!(["explore", "review", "general", "reviewer"])
        );
    }

    #[test]
    fn subagent_control_tools_cover_status_wait_and_cancel() {
        let tool = subagent_control_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["task_status", "task_wait", "task_cancel"]);
        assert_eq!(tool[1]["function"]["parameters"]["properties"]["timeout_secs"]["type"], "integer");
    }

    #[test]
    fn mobile_tools_cover_the_device_loop() {
        let tool = mobile_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        for required in [
            "mobile_info",
            "mobile_devices",
            "mobile_build",
            "mobile_install",
            "mobile_launch",
            "mobile_logs",
            "mobile_snapshot",
            "mobile_click",
            "mobile_screenshot",
        ] {
            assert!(names.contains(&required), "missing {required}: {names:?}");
        }
    }

    #[test]
    fn lsp_tools_cover_the_surface() {
        let tool = lsp_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        for required in [
            "lsp_status",
            "lsp_diagnostics",
            "lsp_definition",
            "lsp_references",
            "lsp_hover",
            "lsp_symbols",
            "lsp_rename",
            "lsp_format",
            "lsp_code_actions",
        ] {
            assert!(names.contains(&required), "missing {required}: {names:?}");
        }
    }

    #[test]
    fn process_tools_cover_start_logs_stop_list() {
        let tool = process_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            ["process_start", "process_logs", "process_stop", "process_list"]
        );
    }

    #[test]
    fn docs_tools_cover_search_read_and_sources() {
        let tool = docs_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["docs_search", "docs_read", "docs_sources"]);
        assert_eq!(tool[0]["function"]["parameters"]["required"][0], "query");
        assert_eq!(tool[1]["function"]["parameters"]["required"][0], "id");
    }

    #[test]
    fn quality_tool_names_the_evidence_rule() {
        let tool = quality_tool();
        assert_eq!(tool[0]["function"]["name"], "quality_report");
        assert!(tool.to_string().contains("Unknown is"));
    }

    #[test]
    fn browser_tools_cover_navigation_snapshot_and_actions() {
        let tool = browser_tool();
        let names: Vec<&str> = tool
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"browser_navigate"));
        assert!(names.contains(&"browser_snapshot"));
        assert!(names.contains(&"browser_click"));
        assert!(names.contains(&"browser_type"));
        assert!(names.contains(&"browser_upload"));
        assert!(names.contains(&"browser_screenshot"));
        assert!(names.contains(&"browser_nav"));
        assert!(names.contains(&"browser_scroll"));
        assert!(names.contains(&"browser_wait_for"));
        assert!(names.contains(&"browser_network"));
        assert!(names.contains(&"browser_viewport"));
        assert!(names.contains(&"browser_handoff"));
        assert!(names.contains(&"browser_comment"));
        assert!(names.contains(&"browser_comments"));
        assert!(names.contains(&"browser_tabs"));
        assert_eq!(names.len(), 18);
    }
}
