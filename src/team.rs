//! Durable team runs for long-horizon work.
//!
//! A team is not a single tool call. It is a persisted task graph with a
//! scheduler, a board and a resume point. The runner in `web::app` executes one
//! bounded task at a time through the existing subagent machinery; this module
//! owns the state machine so it can survive a closed turn or an app restart.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::store;

pub const TEAM_VERSION: u32 = 1;
/// A hard ceiling even if a hand-edited budget asks for more. A task graph
/// larger than this is almost certainly a planner loop, not a project.
pub const MAX_TASKS: usize = 500;
/// Maximum tasks accepted from one planner report. The prompt asks for 4-24;
/// the extra room tolerates a model that overshoots slightly.
pub const MAX_PLAN_TASKS: usize = 32;
/// Maximum tasks a replanner may add in one extension. The prompt asks for
/// 1-12; the extra room tolerates an added review task or a small overshoot.
pub const MAX_REPLAN_TASKS: usize = 16;
/// A writer task is a vertical slice, not a sweep. More than this many owned
/// files is rejected and must be split; the blocked 10-file "apply all
/// security fixes" task is exactly what this prevents.
pub const MAX_WRITER_FILES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    #[default]
    Planning,
    Running,
    Paused,
    Blocked,
    Done,
    Failed,
    Stopped,
}

impl RunStatus {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            RunStatus::Planning | RunStatus::Running | RunStatus::Paused
        )
    }

    /// A blocked run is exactly what the Resume button exists for; it needs
    /// one fresh attempt after a harness-side failure.
    pub fn is_resumable(self) -> bool {
        self.is_active() || matches!(self, RunStatus::Blocked)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Pending,
    Ready,
    Running,
    Done,
    Failed,
    Blocked,
    Skipped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Research,
    Implement,
    Review,
    Verify,
    Fix,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TeamBudget {
    /// Total wall clock for the run; 0 means no team-level limit.
    #[serde(default = "default_wall_secs")]
    pub max_wall_secs: u64,
    #[serde(default = "default_max_tasks")]
    pub max_tasks: u32,
    #[serde(default = "default_attempts")]
    pub max_attempts_per_task: u32,
    #[serde(default = "default_failures")]
    pub max_consecutive_failures: u32,
    /// Supervisor cycles after the planned tasks are done.
    #[serde(default = "default_cycles")]
    pub max_cycles: u32,
    /// Replanning passes after a passing review. Zero disables replanning.
    #[serde(default = "default_replans")]
    pub max_replans: u32,
    /// A run with no completed task for this long is blocked.
    #[serde(default = "default_idle_secs")]
    pub max_idle_secs: u64,
}

fn default_wall_secs() -> u64 {
    7 * 24 * 60 * 60
}
fn default_max_tasks() -> u32 {
    MAX_TASKS as u32
}
fn default_attempts() -> u32 {
    3
}
fn default_failures() -> u32 {
    3
}
fn default_cycles() -> u32 {
    20
}
fn default_replans() -> u32 {
    3
}
fn default_idle_secs() -> u64 {
    60 * 60
}

fn default_planned() -> bool {
    true
}

fn default_parallel() -> u32 {
    1
}

impl Default for TeamBudget {
    fn default() -> Self {
        Self {
            max_wall_secs: default_wall_secs(),
            max_tasks: default_max_tasks(),
            max_attempts_per_task: default_attempts(),
            max_consecutive_failures: default_failures(),
            max_cycles: default_cycles(),
            max_replans: default_replans(),
            max_idle_secs: default_idle_secs(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TeamTask {
    pub id: String,
    pub title: String,
    pub phase: Phase,
    pub agent: String,
    pub prompt: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    /// Per-task wall-clock and completion-token budgets. Zero means use the
    /// phase default from `budget()`.
    #[serde(default)]
    pub max_secs: u64,
    #[serde(default)]
    pub max_tokens: u32,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub report: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub started: u64,
    #[serde(default)]
    pub finished: u64,
}

impl TeamTask {
    pub fn is_writer(&self) -> bool {
        self.phase == Phase::Implement || self.phase == Phase::Fix
    }

    /// The most recent host-classified failure code, stored in evidence so old
    /// run files remain compatible.
    pub fn failure_code(&self) -> String {
        self.evidence
            .iter()
            .rev()
            .find_map(|entry| entry.strip_prefix("failure:").map(str::trim))
            .unwrap_or("")
            .to_string()
    }

    /// Resolve the task budget. Writers get the longest window because they
    /// edit and test; planners, researchers and reviewers are bounded tighter.
    pub fn budget(&self) -> (u64, u32) {
        let (default_secs, default_tokens) = match self.phase {
            Phase::Implement | Phase::Fix => (1200, 30_000),
            Phase::Review | Phase::Verify | Phase::Research => (600, 15_000),
        };
        (
            if self.max_secs > 0 {
                self.max_secs
            } else {
                default_secs
            },
            if self.max_tokens > 0 {
                self.max_tokens
            } else {
                default_tokens
            },
        )
    }

    pub fn is_ready(&self, done: &HashSet<String>) -> bool {
        self.status == TaskStatus::Pending
            && self.depends_on.iter().all(|dep| done.contains(dep))
    }
}

/// Phase 1 plan contract: a writer owns a small vertical slice, and the final
/// review must see every writer. This is enforced by the host, not trusted to
/// the planner prompt.
pub fn validate_plan_scope(tasks: &[TeamTask]) -> Result<(), String> {
    for task in tasks.iter().filter(|task| task.is_writer()) {
        if task.files.len() > MAX_WRITER_FILES {
            return Err(format!(
                "writer {} owns {} files; split it into tasks of at most {} files",
                task.id,
                task.files.len(),
                MAX_WRITER_FILES
            ));
        }
        if let Some(file) = task.files.iter().find(|file| is_test_path(file)) {
            let named_test = task.title.to_ascii_lowercase().contains("test")
                || task.prompt.to_ascii_lowercase().contains("test");
            if !named_test {
                return Err(format!(
                    "writer {} owns test file {file}; create a dedicated test task instead",
                    task.id
                ));
            }
        }
    }
    let map: HashMap<&str, &TeamTask> = tasks
        .iter()
        .map(|task| (task.id.as_str(), task))
        .collect();
    if let Some(review) = tasks
        .iter()
        .filter(|task| task.phase == Phase::Review)
        .max_by_key(|task| task.id.as_str())
    {
        for writer in tasks.iter().filter(|task| task.is_writer()) {
            if !TeamRun::depends_on_task(&map, &review.id, &writer.id) {
                return Err(format!(
                    "review {} does not depend on writer {}; the final review must see every writer",
                    review.id, writer.id
                ));
            }
        }
    }
    Ok(())
}

/// A steering note addressed to one task instead of the whole run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskSteering {
    pub task: String,
    pub text: String,
    pub at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BoardEntry {
    pub task: String,
    pub phase: Phase,
    pub owner: String,
    pub summary: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    pub at: u64,
}

/// Normalize an owned-file path for overlap checks: separators, `./`, `..`,
/// repeated slashes and Windows case differences should not make two writers
/// look disjoint. Returns an empty string for an empty or root-only path.
pub fn normalize_owned_file(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/").to_lowercase()
}

fn normalized_paths(files: &[String]) -> Vec<String> {
    files
        .iter()
        .map(|file| normalize_owned_file(file))
        .filter(|file| !file.is_empty())
        .collect()
}

/// The first path in `a` that touches a path in `b`, including a directory
/// entry and a file below it. Returns the original spelling from `a` for a
/// useful error message. Used by the planner validation, scheduler and runner
/// guard so they cannot disagree about ownership.
pub fn overlapping_owned_file(a: &[String], b: &[String]) -> Option<String> {
    let left: Vec<(usize, String)> = a
        .iter()
        .enumerate()
        .map(|(index, file)| (index, normalize_owned_file(file)))
        .filter(|(_, file)| !file.is_empty())
        .collect();
    let right: Vec<String> = normalized_paths(b);
    for (index, left) in &left {
        for right in &right {
            if left == right
                || left.starts_with(&format!("{right}/"))
                || right.starts_with(&format!("{left}/"))
            {
                return Some(a[*index].clone());
            }
        }
    }
    None
}

/// True when two writers touch the same path, including a directory entry and
/// a file below it.
pub fn file_sets_overlap(a: &[String], b: &[String]) -> bool {
    overlapping_owned_file(a, b).is_some()
}

/// Test files are the acceptance contract. A team writer may not own or edit
/// them; test-only work needs an explicit separate task type. Match common
/// Python, Rust, JS/TS and Go conventions.
pub fn is_test_path(path: &str) -> bool {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    // Build outputs under a tests/ directory are not test sources. Without
    // this, `dotnet build` creating tests/bin/...dll looks like tampering.
    if path.contains("/bin/")
        || path.starts_with("bin/")
        || path.contains("/obj/")
        || path.starts_with("obj/")
        || path.contains("/target/")
        || path.contains("/node_modules/")
        || path.contains("/build/")
        || path.contains("/dist/")
        || path.contains("/testresults/")
        || path.contains("/coverage/")
    {
        return false;
    }
    let base = path.rsplit('/').next().unwrap_or(&path);
    base.starts_with("test_")
        || base.ends_with("_test.py")
        || base.ends_with("_test.rs")
        || base.ends_with("_test.go")
        || base.ends_with(".test.js")
        || base.ends_with(".test.ts")
        || base.ends_with(".spec.js")
        || base.ends_with(".spec.ts")
        || path.starts_with("tests/")
        || path.contains("/tests/")
        || path.contains("/__tests__/")
}

/// A lightweight content snapshot of the workspace, used to verify a
/// shared-workspace writer actually changed its owned files and did not touch
/// tests. Worktree writers are checked from their git diff instead.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceSnapshot {
    files: HashMap<String, String>,
}

impl WorkspaceSnapshot {
    pub fn changed_tests(&self, after: &Self) -> Vec<String> {
        let mut changed = Vec::new();
        // Lock the tests that already existed. A writer may create new tests
        // (a test project is a deliverable); it may not edit, delete or weaken
        // an existing one.
        for (path, hash) in &self.files {
            if !is_test_path(path) {
                continue;
            }
            if after.files.get(path) != Some(hash) {
                changed.push(path.clone());
            }
        }
        changed.sort();
        changed
    }

    pub fn owned_changed(&self, after: &Self, owned: &[String]) -> bool {
        if owned.is_empty() {
            return self.files != after.files;
        }
        let owned: Vec<String> = owned.iter().map(|file| normalize_owned_file(file)).collect();
        let matches = |path: &str| {
            let path = normalize_owned_file(path);
            owned
                .iter()
                .any(|file| path == *file || path.ends_with(&format!("/{file}")))
        };
        self.files.iter().any(|(path, hash)| {
            matches(path) && after.files.get(path) != Some(hash)
        }) || after
            .files
            .iter()
            .any(|(path, _)| matches(path) && !self.files.contains_key(path))
    }
}

fn collect_snapshot_files(root: &Path, prefix: &str, out: &mut HashMap<String, String>) {
    if out.len() >= 1000 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= 1000 {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if matches!(
            name.as_str(),
            "target"
                | "node_modules"
                | "dist"
                | "build"
                | "bin"
                | "obj"
                | "__pycache__"
                | "venv"
                | ".venv"
                | "coverage"
                | "TestResults"
                | "testresults"
        ) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if meta.is_dir() {
            collect_snapshot_files(&path, &rel, out);
        } else if meta.is_file() && meta.len() <= 2_000_000 {
            if let Ok(hash) = crate::workspace::hash_file(&path) {
                out.insert(rel, hash);
            }
        }
    }
}

pub fn workspace_snapshot(root: &Path) -> WorkspaceSnapshot {
    let mut files = HashMap::new();
    collect_snapshot_files(root, "", &mut files);
    WorkspaceSnapshot { files }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TeamRun {
    pub id: String,
    pub project: String,
    pub chat: String,
    pub goal: String,
    pub preset: String,
    /// A review preset only inspects and reports. A FAIL blocks the run with
    /// the findings instead of spawning a fix writer, so the verdict cannot be
    /// turned into an unreviewed edit.
    #[serde(default)]
    pub review_only: bool,
    pub workspace: String,
    /// Commit captured before the first task. The clean-context reviewer gets
    /// the diff from here, not the writers' accumulated board.
    #[serde(default)]
    pub base_commit: String,
    #[serde(default)]
    pub status: RunStatus,
    pub created: u64,
    pub updated: u64,
    #[serde(default)]
    pub budget: TeamBudget,
    #[serde(default)]
    pub tasks: Vec<TeamTask>,
    /// False until the planner has produced a task graph. Preset runs start
    /// planned; a project run starts with one read-only planner task.
    #[serde(default = "default_planned")]
    pub planned: bool,
    /// The project planner may run on Edge0, then the app ejects it and loads
    /// the main Tiel model for writers and review.
    #[serde(default)]
    pub plan_with_edge0: bool,
    #[serde(default)]
    pub edge_planned: bool,
    /// Long-run budgets: task time/token limits are multiplied and idle time is
    /// extended, for multi-hour team work.
    #[serde(default)]
    pub long_run: bool,
    /// Run a second independent clean-context review on the main model and
    /// merge the two verdicts deterministically. Needs a healthy Edge0 so the
    /// two reviews are actually different models. The second reviewer is
    /// `review_local` (Tiel); the primary review uses Edge0.
    #[serde(default)]
    pub debate_reviews: bool,
    /// True once the debate review has been scheduled; prevents a second
    /// debate loop.
    #[serde(default)]
    pub debate_done: bool,
    /// Server slots reserved for this run; persisted so a restart knows what
    /// the run expected.
    #[serde(default = "default_parallel")]
    pub max_parallel: u32,
    /// Per-run default task budgets copied from Settings at start/resume.
    /// Zero falls back to the built-in phase budget.
    #[serde(default)]
    pub writer_secs: u64,
    #[serde(default)]
    pub writer_tokens: u32,
    #[serde(default)]
    pub read_secs: u64,
    #[serde(default)]
    pub read_tokens: u32,
    /// Writers run in isolated git worktrees and their patches are applied to
    /// the main tree one at a time. Default false keeps the shared-workspace
    /// path, which needs no clean tree and no commits.
    #[serde(default)]
    pub isolate_writers: bool,
    #[serde(default)]
    pub board: Vec<BoardEntry>,
    #[serde(default)]
    pub gate: String,
    /// Host-run acceptance command captured from the project gate at start.
    /// Every isolated writer is checked against it before it is marked Done.
    #[serde(default)]
    pub acceptance: Option<crate::project_config::GateConfig>,
    #[serde(default)]
    pub gate_pending: bool,
    #[serde(default)]
    pub gate_passed: bool,
    #[serde(default)]
    pub review: String,
    /// Host-generated summary shown when the run finishes or blocks.
    #[serde(default)]
    pub final_summary: String,
    #[serde(default)]
    pub steering: Vec<String>,
    #[serde(default)]
    pub task_steering: Vec<TaskSteering>,
    #[serde(default)]
    pub last_error: String,
    #[serde(default)]
    pub resume_count: u32,
    #[serde(default)]
    pub cycles: u32,
    #[serde(default)]
    pub replans: u32,
    #[serde(default)]
    pub replan_done: bool,
    #[serde(default)]
    pub consecutive_failures: u32,
    #[serde(default)]
    pub last_progress: u64,
    #[serde(default)]
    pub version: u32,
}

impl TeamRun {
    pub fn new(project: &str, chat: &str, goal: &str, preset: &str, workspace: &str) -> Self {
        let now = store::now();
        let preset = match preset {
            "app" | "review" | "project" => preset,
            _ => "web",
        };
        let (tasks, planned) = if preset == "project" {
            (vec![plan_task(goal)], false)
        } else {
            (preset_tasks(goal, preset), true)
        };
        Self {
            id: new_id(preset),
            project: project.to_string(),
            chat: chat.to_string(),
            goal: goal.trim().to_string(),
            preset: preset.to_string(),
            review_only: preset == "review",
            workspace: workspace.to_string(),
            base_commit: String::new(),
            status: RunStatus::Planning,
            created: now,
            updated: now,
            budget: TeamBudget::default(),
            tasks,
            planned,
            plan_with_edge0: false,
            edge_planned: false,
            long_run: false,
            debate_reviews: false,
            debate_done: false,
            max_parallel: 1,
            writer_secs: 0,
            writer_tokens: 0,
            read_secs: 0,
            read_tokens: 0,
            isolate_writers: false,
            board: Vec::new(),
            gate: String::new(),
            acceptance: None,
            gate_pending: false,
            gate_passed: false,
            review: String::new(),
            final_summary: String::new(),
            steering: Vec::new(),
            task_steering: Vec::new(),
            last_error: String::new(),
            resume_count: 0,
            cycles: 0,
            replans: 0,
            replan_done: false,
            consecutive_failures: 0,
            last_progress: now,
            version: TEAM_VERSION,
        }
    }

    pub fn task(&self, id: &str) -> Option<&TeamTask> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn task_mut(&mut self, id: &str) -> Option<&mut TeamTask> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    pub fn all_done(&self) -> bool {
        !self.tasks.is_empty()
            && self
                .tasks
                .iter()
                .all(|task| matches!(task.status, TaskStatus::Done | TaskStatus::Skipped))
    }

    pub fn has_blocked(&self) -> bool {
        self.tasks
            .iter()
            .any(|task| task.status == TaskStatus::Blocked)
    }

    pub fn done_ids(&self) -> HashSet<String> {
        self.tasks
            .iter()
            .filter(|task| matches!(task.status, TaskStatus::Done | TaskStatus::Skipped))
            .map(|task| task.id.clone())
            .collect()
    }

    /// Pick the next work. Read-only tasks may run together. Writers run in
    /// parallel only when the run uses isolated worktrees and every selected
    /// writer names a non-empty, disjoint set of files; otherwise one writer
    /// runs alone so two tasks cannot edit the same workspace at once.
    pub fn next_batch(&self, max_parallel: usize) -> Vec<String> {
        if self.tasks.iter().any(|task| task.status == TaskStatus::Running) {
            return Vec::new();
        }
        let done = self.done_ids();
        let ready: Vec<&TeamTask> = self
            .tasks
            .iter()
            .filter(|task| task.is_ready(&done) && task.attempts < self.max_attempts())
            .collect();
        if ready.is_empty() {
            return Vec::new();
        }
        let writers: Vec<&TeamTask> = ready
            .iter()
            .copied()
            .filter(|task| task.is_writer())
            .collect();
        if !writers.is_empty() {
            if !self.isolate_writers {
                return vec![writers[0].id.clone()];
            }
            let limit = max_parallel.clamp(1, 8);
            let mut chosen: Vec<&TeamTask> = Vec::new();
            for writer in writers.iter().copied() {
                if writer
                    .files
                    .iter()
                    .all(|file| normalize_owned_file(file).is_empty())
                {
                    break;
                }
                if chosen
                    .iter()
                    .any(|other| file_sets_overlap(&writer.files, &other.files))
                {
                    continue;
                }
                if chosen.len() >= limit {
                    break;
                }
                chosen.push(writer);
            }
            if !chosen.is_empty() {
                return chosen.iter().map(|task| task.id.clone()).collect();
            }
            return vec![writers[0].id.clone()];
        }
        ready
            .into_iter()
            .take(max_parallel.clamp(1, 8))
            .map(|task| task.id.clone())
            .collect()
    }

    fn max_attempts(&self) -> u32 {
        self.budget.max_attempts_per_task.max(1)
    }

    /// A task that cannot run because a dependency is blocked. Used for the
    /// blocked reason shown in the Team tab.
    pub fn blocked_reason(&self) -> String {
        if self.has_blocked() {
            let task = self
                .tasks
                .iter()
                .find(|task| task.status == TaskStatus::Blocked)
                .map(|task| task.title.as_str())
                .unwrap_or("a task");
            return format!("{task} is blocked");
        }
        let pending = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Pending)
            .count();
        if pending > 0 {
            "no ready task; a dependency is blocked or the graph has a cycle".into()
        } else if self.all_done() {
            "all tasks are done".into()
        } else {
            "the task graph is empty".into()
        }
    }

    pub fn budget_exceeded(&self, now: u64) -> Option<String> {
        if self.budget.max_wall_secs > 0
            && now.saturating_sub(self.created) >= self.budget.max_wall_secs
        {
            return Some(format!(
                "team wall-clock budget reached ({}s)",
                self.budget.max_wall_secs
            ));
        }
        if self.budget.max_tasks > 0 && self.tasks.len() as u32 >= self.budget.max_tasks {
            return Some(format!("team task budget reached ({})", self.budget.max_tasks));
        }
        if self.budget.max_cycles > 0 && self.cycles >= self.budget.max_cycles {
            return Some(format!("team cycle budget reached ({})", self.budget.max_cycles));
        }
        if self.budget.max_idle_secs > 0
            && now.saturating_sub(self.last_progress) >= self.budget.max_idle_secs
        {
            return Some(format!(
                "no task finished for {}s",
                self.budget.max_idle_secs
            ));
        }
        None
    }

    pub fn start(&mut self) {
        self.status = RunStatus::Running;
        self.updated = store::now();
        self.last_progress = self.updated;
    }

    pub fn mark_running(&mut self, id: &str) {
        if let Some(task) = self.task_mut(id) {
            task.status = TaskStatus::Running;
            task.started = store::now();
            task.attempts += 1;
            task.finished = 0;
            task.report.clear();
        }
        self.updated = store::now();
    }

    pub fn finish_task(&mut self, id: &str, report: &str, evidence: Vec<String>) {
        let now = store::now();
        let mut entry = None;
        let mut writer = false;
        if let Some(task) = self.task_mut(id) {
            task.status = TaskStatus::Done;
            task.report = report.trim().to_string();
            task.evidence.retain(|entry| !entry.starts_with("failure:"));
            task.evidence.extend(evidence);
            task.finished = now;
            writer = task.is_writer();
            entry = Some(BoardEntry {
                task: task.id.clone(),
                phase: task.phase,
                owner: task.owner.clone(),
                summary: head_chars(task.report.trim(), 2400),
                files: task.files.clone(),
                evidence: task.evidence.clone(),
                at: now,
            });
        }
        if let Some(entry) = entry {
            self.board.push(entry);
        }
        if writer {
            self.gate_pending = true;
        }
        self.consecutive_failures = 0;
        self.last_progress = now;
        self.updated = now;
    }

    /// A failed attempt either returns to Pending for a bounded retry or
    /// blocks the task and the run. The caller saves after every call.
    pub fn skip_task(&mut self, id: &str, reason: &str) {
        let now = store::now();
        let mut entry = None;
        if let Some(task) = self.task_mut(id) {
            task.status = TaskStatus::Skipped;
            task.report = reason.trim().to_string();
            task.finished = now;
            task.evidence.push(format!("skipped: {}", head_chars(reason, 600)));
            entry = Some(BoardEntry {
                task: task.id.clone(),
                phase: task.phase,
                owner: task.owner.clone(),
                summary: head_chars(reason, 2400),
                files: task.files.clone(),
                evidence: vec!["skipped: gate already green".into()],
                at: now,
            });
        }
        if let Some(entry) = entry {
            self.board.push(entry);
        }
        self.updated = now;
    }

    pub fn fail_task(&mut self, id: &str, report: &str) {
        let now = store::now();
        let max = self.max_attempts();
        let max_failures = self.budget.max_consecutive_failures.max(1);
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let failures = self.consecutive_failures;
        let mut blocked = false;
        if let Some(task) = self.task_mut(id) {
            task.report = head_chars(report.trim(), 4000);
            task.finished = now;
            if task.attempts < max && failures < max_failures {
                task.status = TaskStatus::Pending;
                task.evidence
                    .push(format!("attempt {} failed: {}", task.attempts, head_chars(report, 600)));
            } else {
                task.status = TaskStatus::Blocked;
                blocked = true;
            }
        }
        if blocked || failures >= max_failures {
            self.status = RunStatus::Blocked;
            self.last_error = format!(
                "team blocked after {} consecutive failure(s): {}",
                failures,
                head_chars(report.trim(), 500)
            );
        }
        self.updated = now;
    }

    pub fn block(&mut self, reason: &str) {
        self.status = RunStatus::Blocked;
        self.last_error = reason.trim().to_string();
        self.updated = store::now();
    }

    pub fn complete(&mut self, review: &str) {
        self.status = RunStatus::Done;
        self.review = review.trim().to_string();
        self.updated = store::now();
        self.last_progress = self.updated;
    }

    /// A deterministic completion report for the Team tab. It is not a model
    /// answer: it lists the goal, task outcomes, gate/review lines, changed
    /// files and each task's first report line.
    pub fn completion_summary(&self, changed: &str) -> String {
        let total = self.tasks.len();
        let done = self
            .tasks
            .iter()
            .filter(|task| matches!(task.status, TaskStatus::Done | TaskStatus::Skipped))
            .count();
        let mut out = format!(
            "TEAM {}\nGoal: {}\nTasks: {done}/{total} done | replans {} | cycles {}\nWorkspace: {}\nDuration: {}s\n",
            run_status_name(self.status).to_uppercase(),
            if self.goal.trim().is_empty() {
                "(none)"
            } else {
                self.goal.trim()
            },
            self.replans,
            self.cycles,
            self.workspace,
            self.updated.saturating_sub(self.created)
        );
        if !self.gate.trim().is_empty() {
            let line = self
                .gate
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("");
            out.push_str(&format!("Gate: {}\n", line.trim()));
        }
        if !self.review.trim().is_empty() {
            let line = self
                .review
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("");
            out.push_str(&format!("Review: {}\n", line.trim()));
        }
        if !self.last_error.trim().is_empty() {
            out.push_str(&format!("Reason: {}\n", self.last_error.trim()));
        }
        let failures: Vec<String> = self
            .tasks
            .iter()
            .filter_map(|task| {
                let code = task.failure_code();
                if code.is_empty() {
                    None
                } else {
                    Some(format!("{} ({code})", task.id))
                }
            })
            .collect();
        if !failures.is_empty() {
            out.push_str(&format!("Failures: {}\n", failures.join(", ")));
        }
        if !changed.trim().is_empty() {
            out.push_str("\nChanged files:\n");
            out.push_str(&head_chars(changed.trim(), 3000));
            out.push('\n');
        }
        out.push_str("\nTask reports:\n");
        for task in &self.tasks {
            let line = task
                .report
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("(no report)");
            out.push_str(&format!(
                "- {} [{}] {}: {}\n",
                task.id,
                task_status_name(task.status),
                task.title,
                head_chars(line.trim(), 220)
            ));
        }
        out
    }

    pub fn push_steering(&mut self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || self.steering.iter().any(|old| old == text) {
            return false;
        }
        self.steering.push(head_chars(text, 4000));
        if self.steering.len() > 50 {
            let drop = self.steering.len() - 50;
            self.steering.drain(..drop);
        }
        self.updated = store::now();
        true
    }

    pub fn steering_text(&self) -> String {
        self.steering.join("\n\n")
    }

    pub fn push_task_steering(&mut self, task: &str, text: &str) -> bool {
        let task = task.trim();
        let text = text.trim();
        if task.is_empty() || text.is_empty() {
            return false;
        }
        if self
            .task_steering
            .iter()
            .any(|note| note.task == task && note.text == text)
        {
            return false;
        }
        self.task_steering.push(TaskSteering {
            task: task.to_string(),
            text: head_chars(text, 4000),
            at: store::now(),
        });
        if self.task_steering.len() > 100 {
            let drop = self.task_steering.len() - 100;
            self.task_steering.drain(..drop);
        }
        self.updated = store::now();
        true
    }

    pub fn task_steering_text(&self, task: &str) -> String {
        let mut notes: Vec<String> = self
            .task_steering
            .iter()
            .filter(|note| note.task == task)
            .rev()
            .take(8)
            .map(|note| note.text.clone())
            .collect();
        notes.reverse();
        notes.join("\n\n")
    }

    pub fn clear_task_steering(&mut self, task: &str) {
        self.task_steering.retain(|note| note.task != task);
    }

    pub fn record_gate(&mut self, text: &str, passed: bool) {
        self.gate = text.trim().to_string();
        self.gate_passed = passed;
        self.gate_pending = false;
        let now = store::now();
        self.board.push(BoardEntry {
            task: "gate".into(),
            phase: Phase::Verify,
            owner: "host".into(),
            summary: head_chars(text.trim(), 2400),
            files: Vec::new(),
            evidence: vec![if passed { "gate pass" } else { "gate fail" }.into()],
            at: now,
        });
        self.updated = now;
    }

    pub fn last_writer_id(&self) -> Option<String> {
        self.tasks
            .iter()
            .rev()
            .find(|task| task.is_writer())
            .map(|task| task.id.clone())
    }

    pub fn pause(&mut self, reason: &str) {
        if self.status.is_active() {
            self.status = RunStatus::Paused;
            self.last_error = reason.trim().to_string();
            self.updated = store::now();
        }
    }

    pub fn stop(&mut self) {
        self.status = RunStatus::Stopped;
        self.updated = store::now();
    }

    /// Mark tasks left Running by a closed process as interrupted. On resume
    /// they return to Pending and count the interrupted attempt.
    pub fn recover(&mut self) -> usize {
        let mut count = 0;
        for task in &mut self.tasks {
            if task.status == TaskStatus::Running {
                task.status = TaskStatus::Pending;
                task.evidence.push("interrupted by app exit".into());
                count += 1;
            }
        }
        if self.status == RunStatus::Running || self.status == RunStatus::Planning {
            self.status = RunStatus::Paused;
            self.last_error = if count > 0 {
                format!("{count} task(s) interrupted; ready to resume")
            } else {
                "app closed while the team was active".into()
            };
            self.resume_count = self.resume_count.saturating_add(1);
        }
        self.updated = store::now();
        count
    }

    /// An explicit resume gives tasks blocked by a harness-side failure one
    /// fresh attempt. Integrity and patch-conflict blocks stay blocked: those
    /// need a human, not another model turn.
    pub fn reset_retryable_blocked(&mut self, extra_attempts: u32) -> usize {
        let max = self.max_attempts();
        let mut count = 0;
        for task in &mut self.tasks {
            if task.status != TaskStatus::Blocked {
                continue;
            }
            if !matches!(
                task.failure_code().as_str(),
                "no_patch" | "subagent_failed" | "budget" | "tool_loop" | "empty_report"
                    | "build_failed" | "degenerate_report" | "unverified_claim"
                    | "incomplete_report" | "plan_scope" | "research_evidence"
            ) {
                continue;
            }
            task.status = TaskStatus::Pending;
            task.attempts = max.saturating_sub(extra_attempts.max(1));
            task.finished = 0;
            task.evidence.push("retry after explicit resume".into());
            if !task.prompt.contains("A previous attempt already wrote") {
                task.prompt.push_str(
                    "\n\nA previous attempt already wrote the files for this task. Verify them, \
                     fix only what is broken, and report the actual state; do not rewrite \
                     completed work.",
                );
            }
            count += 1;
        }
        if count > 0 {
            self.status = RunStatus::Running;
            self.last_error.clear();
            self.consecutive_failures = 0;
        }
        self.updated = store::now();
        count
    }

    #[allow(dead_code)]
    pub fn add_task(&mut self, mut task: TeamTask) -> Result<String, String> {
        if self.tasks.len() >= MAX_TASKS {
            return Err(format!("team task limit reached ({MAX_TASKS})"));
        }
        if task.id.trim().is_empty() {
            task.id = self.next_id("task");
        }
        if self.tasks.iter().any(|old| old.id == task.id) {
            task.id = self.next_id(&task.id);
        }
        let id = task.id.clone();
        self.tasks.push(task);
        self.updated = store::now();
        Ok(id)
    }

    fn next_id(&self, prefix: &str) -> String {
        let mut n = self.tasks.len() + 1;
        loop {
            let id = format!("{prefix}-{n}");
            if !self.tasks.iter().any(|task| task.id == id) {
                return id;
            }
            n += 1;
        }
    }

    pub fn add_fix_task(
        &mut self,
        title: &str,
        prompt: &str,
        depends_on: &[String],
        files: &[String],
        acceptance: &[String],
    ) -> Result<String, String> {
        let id = self.next_id("fix");
        self.tasks.push(TeamTask {
            id: id.clone(),
            title: title.to_string(),
            phase: Phase::Fix,
            agent: "general".into(),
            prompt: prompt.to_string(),
            depends_on: depends_on.to_vec(),
            files: files.to_vec(),
            acceptance: acceptance.to_vec(),
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner: "fixer".into(),
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        });
        self.cycles = self.cycles.saturating_add(1);
        self.updated = store::now();
        Ok(id)
    }

    /// Add the next reviewer after a fix or a failed review. Keeps the
    /// supervisor loop explicit in the task graph.
    pub fn add_review_task(&mut self, depends_on: &[String], goal: &str) -> Result<String, String> {
        let id = self.next_id("review");
        self.tasks.push(TeamTask {
            id: id.clone(),
            title: "review the finished run".into(),
            phase: Phase::Review,
            agent: "review".into(),
            prompt: review_prompt(goal),
            depends_on: depends_on.to_vec(),
            files: Vec::new(),
            acceptance: vec![
                "Return VERDICT: PASS, VERDICT: FAIL or VERDICT: UNKNOWN".into(),
                "Cite files and lines for every finding".into(),
            ],
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner: "reviewer".into(),
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        });
        self.cycles = self.cycles.saturating_add(1);
        self.updated = store::now();
        Ok(id)
    }

    /// A read-only evidence task used when a review returns UNKNOWN.
    pub fn add_verify_task(
        &mut self,
        title: &str,
        prompt: &str,
        depends_on: &[String],
    ) -> Result<String, String> {
        let id = self.next_id("verify");
        self.tasks.push(TeamTask {
            id: id.clone(),
            title: title.to_string(),
            phase: Phase::Verify,
            agent: "explore".into(),
            prompt: prompt.to_string(),
            depends_on: depends_on.to_vec(),
            files: Vec::new(),
            acceptance: vec![
                "Return exact paths, commands and results".into(),
                "Do not edit files".into(),
            ],
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner: "verifier".into(),
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        });
        self.cycles = self.cycles.saturating_add(1);
        self.updated = store::now();
        Ok(id)
    }

    /// Replace a planner-only run with a concrete task graph. If the plan is
    /// empty or invalid the caller falls back to the preset. A review task is
    /// always present, so the run cannot finish without a verdict.
    pub fn apply_plan(&mut self, tasks: Vec<TeamTask>) -> Result<(), String> {
        self.apply_plan_inner(tasks, false)
    }

    /// Add tasks after a milestone review. Always adds a fresh review for the
    /// new work, even though the old review is still in the graph.
    pub fn apply_extension(&mut self, tasks: Vec<TeamTask>) -> Result<(), String> {
        self.apply_plan_inner(tasks, true)
    }

    /// Reject overlapping writer ownership inside one planner report and
    /// against earlier planner batches. Host `fix-*` writers are exempt: they
    /// intentionally touch whatever a failed task or review named.
    /// True when `from` can reach `target` through `depends_on`. A later writer
    /// may reuse a file when an earlier writer is in its dependency chain; the
    /// scheduler serializes them. Two independent writers may not.
    fn depends_on_task(
        tasks: &HashMap<&str, &TeamTask>,
        from: &str,
        target: &str,
    ) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(task) = tasks.get(id) else {
                continue;
            };
            for dep in &task.depends_on {
                if dep == target {
                    return true;
                }
                stack.push(dep.as_str());
            }
        }
        false
    }

    fn validate_planner_ownership(
        existing: &[TeamTask],
        added: &[TeamTask],
    ) -> Result<(), String> {
        let all: HashMap<&str, &TeamTask> = existing
            .iter()
            .chain(added.iter())
            .map(|task| (task.id.as_str(), task))
            .collect();
        let writers: Vec<&TeamTask> = added.iter().filter(|task| task.is_writer()).collect();
        for (index, writer) in writers.iter().enumerate() {
            for other in &writers[index + 1..] {
                if let Some(file) = overlapping_owned_file(&writer.files, &other.files) {
                    if !Self::depends_on_task(&all, &writer.id, &other.id)
                        && !Self::depends_on_task(&all, &other.id, &writer.id)
                    {
                        return Err(format!(
                            "planner writers {} and {} both own {file} without a dependency",
                            writer.id, other.id
                        ));
                    }
                }
            }
        }
        for writer in &writers {
            for prior in existing
                .iter()
                .filter(|task| task.is_writer() && !task.id.starts_with("fix-"))
            {
                if let Some(file) = overlapping_owned_file(&writer.files, &prior.files) {
                    if !Self::depends_on_task(&all, &writer.id, &prior.id) {
                        return Err(format!(
                            "replanned writer {} owns {file}, already owned by {} without a dependency",
                            writer.id, prior.id
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn apply_plan_inner(
        &mut self,
        tasks: Vec<TeamTask>,
        force_review: bool,
    ) -> Result<(), String> {
        if tasks.is_empty() {
            return Err("the planner returned no tasks".into());
        }
        if force_review && tasks.len() > MAX_REPLAN_TASKS {
            return Err(format!(
                "the replanner returned {} tasks; the limit is {MAX_REPLAN_TASKS}",
                tasks.len()
            ));
        }
        validate_plan_scope(&tasks)?;
        let mut candidate = self.clone();
        let mut ids: HashSet<String> = candidate.tasks.iter().map(|task| task.id.clone()).collect();
        let mut added = Vec::new();
        for task in &tasks {
            if !ids.insert(task.id.clone()) {
                return Err(format!("planner task id {} is duplicated", task.id));
            }
            added.push(task.id.clone());
        }
        Self::validate_planner_ownership(&candidate.tasks, &tasks)?;
        for task in tasks {
            candidate.add_task(task)?;
        }
        let has_review = candidate.tasks.iter().any(|task| task.phase == Phase::Review);
        if force_review || !has_review {
            let mut deps: Vec<String> = if force_review {
                candidate
                    .tasks
                    .iter()
                    .filter(|task| added.contains(&task.id) && task.is_writer())
                    .map(|task| task.id.clone())
                    .collect()
            } else {
                candidate
                    .tasks
                    .iter()
                    .filter(|task| task.is_writer())
                    .map(|task| task.id.clone())
                    .collect()
            };
            if deps.is_empty() {
                deps = added.clone();
            }
            let goal = candidate.goal.clone();
            candidate.add_review_task(&deps, &goal)?;
        }
        candidate.validate()?;
        candidate.planned = true;
        candidate.updated = store::now();
        *self = candidate;
        Ok(())
    }

    /// Add the read-only replan pass that runs after a passing review. It sees
    /// every completed task and returns either new tasks or an empty plan.
    /// Schedule one second, independent clean-context review on the main model.
    /// The primary review uses Edge0 when available; the caller must have
    /// already established that the two models differ.
    pub fn add_debate_review(&mut self, goal: &str) -> Result<String, String> {
        if self.debate_done || !self.debate_reviews {
            return Err("the debate review is not enabled or already scheduled".into());
        }
        let deps: Vec<String> = self
            .tasks
            .iter()
            .filter(|task| {
                task.is_writer() && matches!(task.status, TaskStatus::Done | TaskStatus::Skipped)
            })
            .map(|task| task.id.clone())
            .collect();
        let id = self.next_id("review-debate");
        self.tasks.push(TeamTask {
            id: id.clone(),
            title: "second independent review (Tiel)".into(),
            phase: Phase::Review,
            agent: "review_local".into(),
            prompt: review_prompt(goal),
            depends_on: deps,
            files: Vec::new(),
            acceptance: default_acceptance(Phase::Review),
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner: "reviewer-2".into(),
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        });
        self.debate_done = true;
        self.status = RunStatus::Running;
        self.updated = store::now();
        Ok(id)
    }

    pub fn add_replan_task(&mut self, goal: &str) -> Result<String, String> {
        if self.replans >= self.budget.max_replans.max(1) {
            return Err("the replan budget is exhausted".into());
        }
        let deps: Vec<String> = self
            .tasks
            .iter()
            .filter(|task| matches!(task.status, TaskStatus::Done | TaskStatus::Skipped))
            .map(|task| task.id.clone())
            .collect();
        let existing: Vec<String> = self.tasks.iter().map(|task| task.id.clone()).collect();
        let id = self.next_id("replan");
        self.tasks.push(TeamTask {
            id: id.clone(),
            title: "replan the remaining work".into(),
            phase: Phase::Research,
            agent: "explore".into(),
            prompt: replan_prompt(goal, &self.review, &existing),
            depends_on: deps,
            files: Vec::new(),
            acceptance: vec![
                "Return {\"tasks\":[]} when the goal is fully met".into(),
                "Return only additional tasks with new ids".into(),
            ],
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner: "replanner".into(),
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        });
        self.replans = self.replans.saturating_add(1);
        self.replan_done = false;
        self.status = RunStatus::Running;
        self.updated = store::now();
        Ok(id)
    }

    /// The safe path when the planner is unavailable or its JSON is invalid.
    pub fn apply_fallback_plan(&mut self) -> Result<(), String> {
        // A project run must never fall back to the web-page tasks. Use a
        // generic research/implement/review plan so the goal is still worked
        // on, and keep the preset-specific tasks for the other presets.
        let tasks = match self.preset.as_str() {
            "project" => project_fallback_tasks(&self.goal),
            "app" => preset_tasks(&self.goal, "app"),
            "review" => preset_tasks(&self.goal, "review"),
            _ => preset_tasks(&self.goal, "web"),
        };
        self.apply_plan(tasks)
    }

    /// Validate ids, dependencies, cycles and the task ceiling. The planner
    /// output is untrusted; a bad graph must fall back, not run.
    pub fn validate(&self) -> Result<(), String> {
        if self.tasks.is_empty() {
            return Err("team has no tasks".into());
        }
        if self.tasks.len() > MAX_TASKS {
            return Err(format!("team has more than {MAX_TASKS} tasks"));
        }
        let mut ids = HashSet::new();
        for task in &self.tasks {
            if task.id.trim().is_empty() {
                return Err("a task has an empty id".into());
            }
            if !ids.insert(task.id.clone()) {
                return Err(format!("duplicate task id {}", task.id));
            }
        }
        for task in &self.tasks {
            for dep in &task.depends_on {
                if dep == &task.id {
                    return Err(format!("task {} depends on itself", task.id));
                }
                if !ids.contains(dep) {
                    return Err(format!("task {} depends on unknown {dep}", task.id));
                }
            }
        }
        let mut by_id: HashMap<&str, &TeamTask> = HashMap::new();
        for task in &self.tasks {
            by_id.insert(task.id.as_str(), task);
        }
        let mut visiting = HashSet::new();
        let mut visited = HashSet::new();
        for task in &self.tasks {
            visit(&task.id, &by_id, &mut visiting, &mut visited)?;
        }
        Ok(())
    }

    /// Compact board text for a task prompt. Direct dependencies are returned
    /// separately in full by `dependency_context`.
    /// The board for one task prompt: dependency reports first, then entries
    /// that share a task file, then newest. Summaries are compacted and the
    /// rendered text stays within `max_tokens`.
    pub fn board_context_for(&self, task: Option<&TeamTask>, max_tokens: usize) -> String {
        if self.board.is_empty() {
            return "(no teammate has reported yet)".into();
        }
        let entries = context_board_entries(&self.board);
        let dependencies = task.map(|task| task.depends_on.as_slice()).unwrap_or(&[]);
        let files = task.map(|task| task.files.as_slice()).unwrap_or(&[]);
        crate::context::render_board(
            &entries,
            task.map(|task| task.id.as_str()),
            dependencies,
            files,
            max_tokens,
        )
    }

    pub fn dependency_context(&self, task: &TeamTask) -> String {
        let mut out = String::new();
        for dep in &task.depends_on {
            let Some(done) = self.task(dep) else {
                continue;
            };
            if done.status != TaskStatus::Done {
                continue;
            }
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&format!(
                "## {} ({})\n{}",
                done.id,
                done.owner,
                head_chars(done.report.trim(), 5000)
            ));
        }
        if out.is_empty() {
            "(no dependency report yet)".into()
        } else {
            out
        }
    }

    pub fn summary(&self) -> String {
        let done = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Done)
            .count();
        let running = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Running)
            .count();
        let blocked = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Blocked)
            .count();
        let pending = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Pending)
            .count();
        let mut out = format!(
            "{} · {done}/{} done · {running} running · {pending} pending · {blocked} blocked",
            run_status_name(self.status),
            self.tasks.len()
        );
        if self.replans > 0 {
            out.push_str(&format!(" · {} replan(s)", self.replans));
        }
        out
    }
}

fn visit<'a>(
    id: &'a str,
    by_id: &HashMap<&'a str, &'a TeamTask>,
    visiting: &mut HashSet<&'a str>,
    visited: &mut HashSet<&'a str>,
) -> Result<(), String> {
    if visited.contains(id) {
        return Ok(());
    }
    if !visiting.insert(id) {
        return Err(format!("dependency cycle at {id}"));
    }
    if let Some(task) = by_id.get(id) {
        for dep in &task.depends_on {
            visit(dep, by_id, visiting, visited)?;
        }
    }
    visiting.remove(id);
    visited.insert(id);
    Ok(())
}

/// The first task of a project run. It is read-only and returns a JSON task
/// graph; the host validates it before adding work.
pub fn plan_task(goal: &str) -> TeamTask {
    TeamTask {
        id: "plan".into(),
        title: "plan the project".into(),
        phase: Phase::Research,
        agent: "explore".into(),
        prompt: planner_prompt(goal),
        depends_on: Vec::new(),
        files: Vec::new(),
        acceptance: vec![
            "Return a JSON object with a tasks array".into(),
            "Use ids t1..tN and dependency ids from the same plan".into(),
            "End with a review task that depends on every writer".into(),
        ],
        max_secs: 0,
        max_tokens: 0,
        status: TaskStatus::Pending,
        attempts: 0,
        owner: "planner".into(),
        report: String::new(),
        evidence: Vec::new(),
        started: 0,
        finished: 0,
    }
}

pub fn replan_prompt(goal: &str, review: &str, existing: &[String]) -> String {
    format!(
        "You are the replanner for a long-horizon Portside team. The planned tasks are complete \
         and the reviewer passed. Use the supplied goal, last review, board and existing ids; you \
         have no tools.\n\nGoal: {goal}\n\n\
         Last review:\n{}\n\nExisting task ids: {}\n\nReturn ONE compact JSON object and nothing \
         else:\n{{\"tasks\":[]}} when the goal is fully met, or\n\
         {{\"tasks\":[{{\"id\":\"r1\",\"title\":\"short title\",\"phase\":\"research|implement|review|verify|fix\",\"agent\":\"explore|general|review\",\"depends_on\":[\"t1\"],\"files\":[\"path\"]}}]}}\n\n\
         Rules:\n\
         - Return 1 to 12 additional tasks (including any review), or an empty tasks array to finish.\n\
         - Use new ids r1..rN that do not collide with the existing ids.\n\
         - Do not repeat completed work. Depend only on completed ids or earlier new ids.\n\
         - Writers must name the files they own; do not overlap another writer.\n\
         - Include a final review task only if you added writer tasks; the host also adds one.\n\
         - Do not include prompt, acceptance, owner or prose fields.\n\
         - Never truncate the JSON. Do not edit files.",
        head_chars(review, 4000),
        existing.join(", ")
    )
}

pub fn planner_prompt(goal: &str) -> String {
    format!(
        "You are the planner for a long-horizon Portside team. Use the workspace map and planning \
         notes supplied in this request; you have no tools. Return ONE compact JSON object and \
         nothing else.\n\nGoal: {goal}\n\nJSON shape:\n\
         {{\"tasks\":[{{\"id\":\"t1\",\"title\":\"short title\",\"phase\":\"research|implement|review|verify|fix\",\"agent\":\"explore|general|review\",\"depends_on\":[\"t0\"],\"files\":[\"path\"]}}]}}\n\nRules:\n\
         - Return 4 to 24 tasks. Use unique ids t1..tN; never use \"plan\" as a task id.\n\
         - depends_on may only name ids in this plan, and must not form a cycle.\n\
         - Use explore for read-only research, general for writes, review for the final verdict.\n\
         - Use rea only for read-only reverse-engineering tasks; it exposes the mcp__rea__ tools.\n\
         - Writers must name every file they create or edit and must not overlap another writer. A \
           writer may create NEW test files when the task is explicitly to add tests; never modify, \
           delete or weaken an existing test file. Include a dedicated test task when the goal \
           requires tests, with the new test project paths in its files list.\n\
         - Every implement task must produce real edits. A task that only inspects existing files \
           is a failure; if the work is already done, say so in the research task and do not create \
           a no-op implement task.\n\
         - An implement/fix task must own at most 3 files and one defect. Split larger work into multiple tasks, each with its own test or gate; a writer that names more than 3 files is rejected.
         - A research task must cite every finding as path:line. A plan-only report is a failure.
         - The final review task must depend on every writer.\n\
         - Do NOT include prompt, acceptance, owner or prose fields; the host writes them.\n\
         - Keep titles under 80 characters. If the JSON would get long, use fewer tasks.\n\
         - If the planning notes are insufficient, add a read-only research task instead of guessing.\n\
         - Never truncate the JSON; an incomplete object is rejected.\n\
         - Do not edit files."
    )
}

/// Parse the planner report. Prose around the object is tolerated; an invalid
/// or empty object returns no tasks so the caller can use the preset fallback.
pub fn parse_plan(report: &str, goal: &str) -> Vec<TeamTask> {
    let Some((raw, complete, rest)) = extract_json_object(report) else {
        return Vec::new();
    };
    let strict = serde_json::from_str::<serde_json::Value>(raw).ok();
    let repaired_tail = strict.is_none() && !complete;
    let value = strict.or_else(|| {
        if complete {
            // A repaired prefix must not hide later tasks. If another object
            // follows, the early close was not the end of the plan.
            if rest.contains('{') || rest.contains('}') {
                return None;
            }
        } else if !(raw.trim_end().ends_with('}') || raw.trim_end().ends_with(']')) {
            // Do not auto-close a report cut off mid-token.
            return None;
        }
        let fixed = repair_json_delimiters(raw)?;
        let trimmed = fixed.trim();
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            return None;
        }
        serde_json::from_str(trimmed).ok()
    });
    let Some(value) = value else {
        return Vec::new();
    };
    let Some(list) = value.get("tasks").and_then(|tasks| tasks.as_array()) else {
        return Vec::new();
    };
    if repaired_tail {
        // A repaired tail that stops after a partial last task is a truncated
        // planner report, not a plan.
        let last_well_formed = list
            .last()
            .map(|item| {
                item.get("title")
                    .and_then(|v| v.as_str())
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
                    && item
                        .get("phase")
                        .and_then(|v| v.as_str())
                        .map(|v| !v.trim().is_empty())
                        .unwrap_or(false)
            })
            .unwrap_or(false);
        if !last_well_formed {
            return Vec::new();
        }
    }
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    for item in list.iter().take(MAX_TASKS.min(MAX_PLAN_TASKS)) {
        let Some(id) = item.get("id").and_then(|id| id.as_str()).map(str::trim) else {
            continue;
        };
        if id.is_empty() || id == "plan" || !ids.insert(id.to_string()) {
            continue;
        }
        let title = item
            .get("title")
            .and_then(|title| title.as_str())
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or(id);
        let phase = match item
            .get("phase")
            .and_then(|phase| phase.as_str())
            .unwrap_or("implement")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "research" | "plan" => Phase::Research,
            "review" => Phase::Review,
            "verify" | "test" => Phase::Verify,
            "fix" => Phase::Fix,
            _ => Phase::Implement,
        };
        let agent = match phase {
            Phase::Research | Phase::Verify => {
                let requested = item
                    .get("agent")
                    .and_then(|agent| agent.as_str())
                    .map(str::trim)
                    .unwrap_or("explore");
                if requested.eq_ignore_ascii_case("rea") {
                    "rea".to_string()
                } else {
                    "explore".to_string()
                }
            }
            Phase::Review => "review".to_string(),
            Phase::Implement | Phase::Fix => item
                .get("agent")
                .and_then(|agent| agent.as_str())
                .map(str::trim)
                .filter(|agent| !agent.is_empty())
                .unwrap_or("general")
                .to_string(),
        };
        let strings = |key: &str| -> Vec<String> {
            item.get(key)
                .and_then(|value| value.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|value| value.as_str())
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let depends_on = strings("depends_on");
        let files = strings("files");
        let mut acceptance = strings("acceptance");
        if acceptance.is_empty() {
            acceptance = default_acceptance(phase);
        }
        let owner = item
            .get("owner")
            .and_then(|owner| owner.as_str())
            .map(str::trim)
            .filter(|owner| !owner.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default_owner(phase).to_string());
        let prompt = item
            .get("prompt")
            .and_then(|prompt| prompt.as_str())
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| synthesized_prompt(phase, title, goal, &files));
        out.push(TeamTask {
            id: id.to_string(),
            title: title.to_string(),
            phase,
            agent,
            prompt,
            depends_on,
            files,
            acceptance,
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner,
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        });
    }
    out
}

fn default_owner(phase: Phase) -> &'static str {
    match phase {
        Phase::Research => "architect",
        Phase::Implement => "implementer",
        Phase::Review => "reviewer",
        Phase::Verify => "verifier",
        Phase::Fix => "fixer",
    }
}

fn default_acceptance(phase: Phase) -> Vec<String> {
    match phase {
        Phase::Research => vec![
            "Return exact file paths and findings".into(),
            "Cite every finding as path:line".into(),
            "Do not edit files".into(),
        ],
        Phase::Implement => vec![
            "The change is implemented in the owned files".into(),
            "The narrowest check was run".into(),
            "Report files changed and evidence".into(),
        ],
        Phase::Review => vec![
            "Return VERDICT: PASS, VERDICT: FAIL or VERDICT: UNKNOWN".into(),
            "Cite files and lines for every finding".into(),
        ],
        Phase::Verify => vec![
            "Return exact paths, commands and results".into(),
            "Do not edit files".into(),
        ],
        Phase::Fix => vec![
            "The reported failure is fixed".into(),
            "The narrowest check was run".into(),
        ],
    }
}

fn synthesized_prompt(phase: Phase, title: &str, goal: &str, files: &[String]) -> String {
    let owned = if files.is_empty() {
        String::new()
    } else {
        format!(" Own only these files: {}.", files.join(", "))
    };
    match phase {
        Phase::Research => format!(
            "Research {title} for this team goal: {goal}. Inspect the workspace and return exact \
             paths, findings and a plan. Cite every finding as path:line. Do not edit."
        ),
        Phase::Implement => format!(
            "Implement {title} for this team goal: {goal}.{owned} Run the narrowest check and \
             report the files changed, commands and evidence."
        ),
        Phase::Review => format!(
            "Review {title} for this team goal: {goal}. Check correctness, acceptance, \
             accessibility and security risks. Do not edit. Return exactly one report that starts \
             with VERDICT: PASS, VERDICT: FAIL or VERDICT: UNKNOWN, then findings."
        ),
        Phase::Verify => format!(
            "Verify {title} for this team goal: {goal}. Inspect the result and the host gate/evidence. \
             You are read-only and have no shell; do not claim to run a command. Report exact paths \
             and what the gate output shows. Do not edit."
        ),
        Phase::Fix => format!(
            "Fix {title} for this team goal: {goal}.{owned} Run the narrowest check and report the \
             files changed and evidence."
        ),
    }
}

/// Return the first JSON object and whether it was balanced. Unbalanced input
/// returns the tail and an empty rest so `parse_plan` can try a repair; it must
/// not be accepted blindly.
fn extract_json_object(text: &str) -> Option<(&str, bool, &str)> {
    let start = text.find('{')?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    for (index, byte) in text.bytes().enumerate().skip(start) {
        let ch = byte as char;
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&text[start..=index], true, &text[index + 1..]));
                }
            }
            _ => {}
        }
    }
    if depth > 0 {
        Some((&text[start..], false, ""))
    } else {
        None
    }
}

/// Repair common delimiter slips in a planner's JSON: a stray closing bracket
/// or a missing one before an object close. Strings are copied verbatim, so
/// braces and quotes inside content never affect the stack. Used only after a
/// strict parse has already failed; it never rewrites a valid plan.
fn repair_json_delimiters(text: &str) -> Option<String> {
    fn closer(open: char) -> char {
        if open == '{' {
            '}'
        } else {
            ']'
        }
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escape = false;
    for ch in text.chars() {
        if in_string {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                out.push(ch);
            }
            '{' | '[' => {
                stack.push(ch);
                out.push(ch);
            }
            '}' | ']' => {
                let want = if ch == '}' { '{' } else { '[' };
                if stack.last() == Some(&want) {
                    stack.pop();
                    out.push(ch);
                } else if stack.contains(&want) {
                    // A nested opener of the other kind is still open: close
                    // it first, then apply this closer.
                    while let Some(&top) = stack.last() {
                        if top == want {
                            break;
                        }
                        out.push(closer(top));
                        stack.pop();
                    }
                    stack.pop();
                    out.push(ch);
                }
                // A closer with no matching opener is a stray; drop it.
            }
            _ => out.push(ch),
        }
    }
    if in_string {
        return None;
    }
    while let Some(top) = stack.pop() {
        out.push(closer(top));
    }
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn project_fallback_tasks(goal: &str) -> Vec<TeamTask> {
    vec![
        task(
            "research",
            "research the workspace and plan",
            Phase::Research,
            "explore",
            "architect",
            research_prompt(goal),
            &[],
            &[],
        ),
        task(
            "implement",
            "implement the goal",
            Phase::Implement,
            "general",
            "implementer",
            implement_prompt(goal),
            &["research"],
            &[],
        ),
        task(
            "review",
            "review the finished work",
            Phase::Review,
            "review",
            "reviewer",
            review_prompt(goal),
            &["implement"],
            &[],
        ),
    ]
}

pub fn preset_tasks(goal: &str, preset: &str) -> Vec<TeamTask> {
    let goal = if goal.trim().is_empty() {
        "Build the requested app or website"
    } else {
        goal.trim()
    };
    let research = task(
        "research",
        "research the workspace and plan",
        Phase::Research,
        "explore",
        "architect",
        research_prompt(goal),
        &[],
        &[],
    );
    let mut tasks = vec![research];
    match preset {
        "review" => {
            tasks.push(task(
                "review",
                "review the workspace",
                Phase::Review,
                "review",
                "reviewer",
                review_prompt(goal),
                &["research"],
                &[],
            ));
        }
        "app" => {
            tasks.push(task(
                "implement",
                "implement the core",
                Phase::Implement,
                "general",
                "implementer",
                implement_prompt(goal),
                &["research"],
                &[],
            ));
            tasks.push(task(
                "backend",
                "add the data and server layer",
                Phase::Implement,
                "general",
                "backend",
                backend_prompt(goal),
                &["implement"],
                &[],
            ));
            tasks.push(task(
                "tester",
                "validate the app end to end",
                Phase::Implement,
                "general",
                "tester",
                tester_prompt(goal),
                &["backend"],
                &[],
            ));
            tasks.push(task(
                "review",
                "review the finished app",
                Phase::Review,
                "review",
                "reviewer",
                review_prompt(goal),
                &["implement", "backend", "tester"],
                &[],
            ));
        }
        _ => {
            tasks.push(task(
                "implement",
                "implement the core page",
                Phase::Implement,
                "general",
                "implementer",
                implement_prompt(goal),
                &["research"],
                &[],
            ));
            tasks.push(task(
                "frontend",
                "build the user-facing page",
                Phase::Implement,
                "general",
                "frontend",
                frontend_prompt(goal),
                &["implement"],
                &[],
            ));
            tasks.push(task(
                "review",
                "review the finished page",
                Phase::Review,
                "review",
                "reviewer",
                review_prompt(goal),
                &["implement", "frontend"],
                &[],
            ));
        }
    }
    tasks
}

#[allow(clippy::too_many_arguments)]
fn task(
    id: &str,
    title: &str,
    phase: Phase,
    agent: &str,
    owner: &str,
    prompt: String,
    depends_on: &[&str],
    files: &[&str],
) -> TeamTask {
    TeamTask {
        id: id.into(),
        title: title.into(),
        phase,
        agent: agent.into(),
        prompt,
        depends_on: depends_on.iter().map(|dep| dep.to_string()).collect(),
        files: files.iter().map(|file| file.to_string()).collect(),
        acceptance: Vec::new(),
        max_secs: 0,
        max_tokens: 0,
        status: TaskStatus::Pending,
        attempts: 0,
        owner: owner.into(),
        report: String::new(),
        evidence: Vec::new(),
        started: 0,
        finished: 0,
    }
}

pub fn research_prompt(goal: &str) -> String {
    format!(
        "Inspect the workspace for this team goal: {goal}. Return the existing structure, the file \
         layout you recommend, the implementation order, the acceptance checks, and the exact files \
         each implementer should own. Do not edit."
    )
}

pub fn implement_prompt(goal: &str) -> String {
    format!(
        "Implement the core of this team goal: {goal}. Work in the shared workspace. Build the \
         smallest complete working version, keep files self-contained, and run the narrowest \
         available check. Do not touch files outside your assigned area."
    )
}

pub fn frontend_prompt(goal: &str) -> String {
    format!(
        "Build the user-facing page for this team goal: {goal}. Own HTML/CSS/JS or the equivalent \
         frontend files, make it responsive and accessible, and check the result in the local \
         preview when available."
    )
}

pub fn backend_prompt(goal: &str) -> String {
    format!(
        "Add the data, server or persistence layer needed for this team goal: {goal}. Own only \
         backend or data files. Keep the API small and document every route. Run the narrowest \
         available check."
    )
}

pub fn tester_prompt(goal: &str) -> String {
    format!(
        "Validate this team goal end to end: {goal}. Inspect the implementation, add or run the \
         narrowest tests and gate command, and report exact failures. Fix only test files unless \
         the failure is a one-line integration issue."
    )
}

pub fn review_prompt(goal: &str) -> String {
    format!(
        "Review the finished workspace for this team goal: {goal}. Check correctness, missing \
         acceptance checks, accessibility and security risks in severity order. Do not edit. Always \
         return a non-empty report that starts with VERDICT: PASS, VERDICT: FAIL or VERDICT: \
         UNKNOWN, then your findings; if you agree with the board, say so explicitly."
    )
}

pub fn run_status_name(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Planning => "planning",
        RunStatus::Running => "running",
        RunStatus::Paused => "paused",
        RunStatus::Blocked => "blocked",
        RunStatus::Done => "done",
        RunStatus::Failed => "failed",
        RunStatus::Stopped => "stopped",
    }
}

pub fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Research => "research",
        Phase::Implement => "implement",
        Phase::Review => "review",
        Phase::Verify => "verify",
        Phase::Fix => "fix",
    }
}

pub fn task_status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => "pending",
        TaskStatus::Ready => "ready",
        TaskStatus::Running => "running",
        TaskStatus::Done => "done",
        TaskStatus::Failed => "failed",
        TaskStatus::Blocked => "blocked",
        TaskStatus::Skipped => "skipped",
    }
}

fn head_chars(text: &str, cap: usize) -> String {
    let mut out: String = text.chars().take(cap).collect();
    if text.chars().count() > cap {
        out.push('…');
    }
    out
}

fn new_id(preset: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    format!(
        "team-{}-{preset}-{}",
        store::now(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn dir(project: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    dir_at(Path::new(&base), project)
}

pub fn dir_at(base: &Path, project: &str) -> PathBuf {
    let dir = base
        .join("llm-client")
        .join("projects")
        .join(project)
        .join("teams");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// One stable owner id for this process. The runner and every GUI mutation in
/// the same process share it, so a GUI action can write while the runner owns
/// the lease without stealing or releasing it.
pub fn process_owner() -> String {
    format!("pid-{}", std::process::id())
}

/// Guard one GUI mutation. A live lease held by another process is refused; a
/// lease held by this process is reused and not released on drop.
pub fn guard(run: &TeamRun) -> Result<crate::team_db::WriteGuard, String> {
    guard_at(&dir(&run.project), run)
}

pub fn guard_at(dir: &Path, run: &TeamRun) -> Result<crate::team_db::WriteGuard, String> {
    crate::team_db::guard_write(dir, &run.id, &process_owner(), 3600)
}

#[derive(Clone, Debug)]
pub struct EvidenceFile {
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
}

fn safe_segment(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        "task".into()
    } else {
        out
    }
}

fn write_evidence(
    dir: &Path,
    run: &TeamRun,
    name: &str,
    kind: &str,
    task_id: Option<&str>,
    body: &serde_json::Value,
) -> Result<EvidenceFile, String> {
    let folder = dir.join("artifacts").join(safe_segment(&run.id));
    fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(format!("{}.json", safe_segment(name)));
    let text = serde_json::to_string_pretty(body).map_err(|e| e.to_string())?;
    let tmp = folder.join(format!("{}.json.tmp", safe_segment(name)));
    fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (sha256, bytes) =
        crate::team_db::record_artifact(dir, &run.id, task_id, &path, kind)?;
    Ok(EvidenceFile {
        path,
        sha256,
        bytes,
    })
}

/// Persist one task's report, evidence, gate and review context as a
/// content-addressed JSON artifact. This is what makes a verdict auditable
/// after the chat transcript is gone.
pub fn save_task_evidence(
    dir: &Path,
    run: &TeamRun,
    task: &TeamTask,
    model: Option<&str>,
    screenshots: &[String],
) -> Result<EvidenceFile, String> {
    let body = serde_json::json!({
        "schema": "portside.team.evidence.v1",
        "saved": store::now(),
        "run": {
            "id": run.id,
            "goal": run.goal,
            "preset": run.preset,
            "status": run_status_name(run.status),
            "workspace": run.workspace,
            "gate": run.gate,
            "gate_passed": run.gate_passed,
            "review": run.review,
        },
        "model": model,
        "task": task,
        "screenshots": screenshots,
    });
    let name = format!(
        "task-{}-a{}-{}",
        task.id,
        task.attempts,
        task.finished.max(store::now())
    );
    write_evidence(dir, run, &name, "evidence", Some(&task.id), &body)
}

/// Persist the final run view. Called once when the runner leaves its loop so
/// the workbench still has a complete artifact for a stopped/blocked run.
pub fn save_run_evidence(
    dir: &Path,
    run: &TeamRun,
    changed: &str,
    screenshots: &[String],
) -> Result<EvidenceFile, String> {
    let tasks: Vec<serde_json::Value> = run
        .tasks
        .iter()
        .map(|task| {
            serde_json::json!({
                "id": task.id,
                "title": task.title,
                "phase": phase_name(task.phase),
                "owner": task.owner,
                "status": task_status_name(task.status),
                "attempts": task.attempts,
                "failure": task.failure_code(),
                "evidence": task.evidence,
                "report": task.report,
                "started": task.started,
                "finished": task.finished,
            })
        })
        .collect();
    let body = serde_json::json!({
        "schema": "portside.team.run.v1",
        "saved": store::now(),
        "run": run,
        "tasks": tasks,
        "changed": changed,
        "screenshots": screenshots,
    });
    let name = format!("run-{}-{}", run_status_name(run.status), run.updated);
    write_evidence(dir, run, &name, "run", None, &body)
}

pub fn save(run: &TeamRun) -> Result<(), String> {
    save_at(&dir(&run.project), run)
}

pub fn load(project: &str, id: &str) -> Option<TeamRun> {
    load_at(&dir(project), id)
}

pub fn list(project: &str) -> Vec<TeamRun> {
    list_at(&dir(project))
}

pub fn for_chat(project: &str, chat: &str) -> Option<TeamRun> {
    list(project)
        .into_iter()
        .filter(|run| run.chat == chat)
        .max_by_key(|run| run.updated)
}

pub fn active(project: &str) -> Vec<TeamRun> {
    list(project)
        .into_iter()
        .filter(|run| run.status.is_active())
        .collect()
}

/// Runs the Resume button may pick up, including a blocked run. The active
/// filter alone excluded exactly the runs that need resuming when the user is
/// not sitting on the run's chat.
pub fn resumable(project: &str) -> Vec<TeamRun> {
    list(project)
        .into_iter()
        .filter(|run| run.status.is_resumable())
        .collect()
}

/// Move the finished team runs attached to a chat into another project.
/// Runs that are still active, or that still own a kept writer worktree, block
/// the chat move: both are tied to the old checkout.
pub fn move_chat_runs(
    from_project: &str,
    to_project: &str,
    chat: &str,
    workspace: &str,
) -> Result<usize, String> {
    move_chat_runs_at(
        &dir(from_project),
        &dir(to_project),
        to_project,
        chat,
        workspace,
    )
}

/// Validate the team-run side of a chat move without changing anything. The
/// app calls this before moving the transcript so a blocked team run cannot
/// leave a half-moved chat.
pub fn check_chat_runs(from_project: &str, to_project: &str, chat: &str) -> Result<usize, String> {
    check_chat_runs_at(&dir(from_project), &dir(to_project), chat).map(|runs| runs.len())
}

fn check_chat_runs_at(
    source: &Path,
    destination: &Path,
    chat: &str,
) -> Result<Vec<TeamRun>, String> {
    let runs: Vec<TeamRun> = list_at(source)
        .into_iter()
        .filter(|run| run.chat == chat)
        .collect();
    for run in &runs {
        if run.status != RunStatus::Done {
            return Err(
                "the team run must be finished before moving this chat; stop or discard it first"
                    .into(),
            );
        }
        for task in &run.tasks {
            for entry in &task.evidence {
                if let Some(path) = entry.strip_prefix("writer worktree: ") {
                    if !path.trim().is_empty() && Path::new(path.trim()).exists() {
                        return Err(
                            "the team run still has a kept writer worktree; resolve or discard it \
                             before moving the chat"
                                .into(),
                        );
                    }
                }
            }
        }
        if destination.join(format!("{}.json", run.id)).exists() {
            return Err(format!(
                "the destination project already has team run {}",
                run.id
            ));
        }
    }
    Ok(runs)
}

fn move_chat_runs_at(
    source: &Path,
    destination: &Path,
    to_project: &str,
    chat: &str,
    workspace: &str,
) -> Result<usize, String> {
    let runs = check_chat_runs_at(source, destination, chat)?;
    if runs.is_empty() {
        return Ok(0);
    }

    let count = runs.len();
    let ids: Vec<String> = runs.iter().map(|run| run.id.clone()).collect();
    for mut run in runs {
        run.project = to_project.to_string();
        run.workspace = workspace.to_string();
        // The old repository's base commit is meaningless in the new project.
        run.base_commit.clear();
        run.final_summary = run.completion_summary("");
        save_at(destination, &run)?;
    }
    // The run is safely in the destination; clean up the old files.
    for id in &ids {
        let _ = fs::remove_file(source.join(format!("{id}.json")));
        let _ = fs::remove_file(source.join(format!("{id}.json.bak")));
        let _ = crate::team_db::delete_run(source, id);
        for ledger in ["feature_list.json", "progress.json"] {
            let _ = fs::remove_file(
                source
                    .join("ledgers")
                    .join(format!("{id}.{ledger}")),
            );
        }
    }
    Ok(count)
}

/// Mark every run left active by a closed process as paused and interrupted.
/// Returns the runs the caller may auto-resume.
#[allow(dead_code)]
pub fn recover(project: &str) -> Vec<TeamRun> {
    let mut out = Vec::new();
    let dir = dir(project);
    let owner = process_owner();
    let now = store::now();
    for mut run in list(project) {
        if !run.status.is_active() {
            continue;
        }
        // Another live process owns this run. Do not clear its lease or mark
        // its tasks interrupted; it is still working.
        if let Some((holder, expires)) = crate::team_db::lease_holder(&dir, &run.id) {
            if holder != owner && expires > now {
                continue;
            }
        }
        run.recover();
        if let Ok(_guard) = guard_at(&dir, &run) {
            let _ = save(&run);
        }
        out.push(run);
    }
    out
}

impl TeamRun {
    /// Compact feature/progress summary injected into every task prompt. The
    /// full ledger is written beside the run state for inspection.
    pub fn ledger_summary(&self) -> String {
        let total = self.tasks.len();
        let done = self
            .tasks
            .iter()
            .filter(|task| matches!(task.status, TaskStatus::Done | TaskStatus::Skipped))
            .count();
        let running = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Running)
            .count();
        let blocked = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Blocked)
            .count();
        let next: Vec<&str> = self
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Pending)
            .take(4)
            .map(|task| task.id.as_str())
            .collect();
        format!(
            "Feature ledger: {done}/{total} done, {running} running, {blocked} blocked.{}",
            if next.is_empty() {
                String::new()
            } else {
                format!(" Next: {}.", next.join(", "))
            }
        )
    }
}

fn context_board_entries(entries: &[BoardEntry]) -> Vec<crate::context::TeamBoardEntry> {
    entries
        .iter()
        .map(|entry| crate::context::TeamBoardEntry {
            task: entry.task.clone(),
            owner: entry.owner.clone(),
            phase: phase_name(entry.phase).to_string(),
            summary: crate::context::summarize_text(entry.summary.trim(), 1800),
            files: entry.files.clone(),
            evidence: entry.evidence.clone(),
            created: entry.at,
        })
        .collect()
}

fn first_line(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Write the feature list and progress view beside the run state. These are
/// intentionally outside the workspace: writing them into the user's repo would
/// make the main tree dirty and break worktree apply.
fn write_ledger_at(dir: &Path, run: &TeamRun) {
    let ledger_dir = dir.join("ledgers");
    if fs::create_dir_all(&ledger_dir).is_err() {
        return;
    }
    let features: Vec<serde_json::Value> = run
        .tasks
        .iter()
        .map(|task| {
            serde_json::json!({
                "id": task.id,
                "title": task.title,
                "phase": phase_name(task.phase),
                "owner": task.owner,
                "status": task_status_name(task.status),
                "passes": matches!(task.status, TaskStatus::Done | TaskStatus::Skipped),
                "attempts": task.attempts,
                "depends_on": task.depends_on,
                "files": task.files,
                "evidence": task.evidence,
                "report": head_chars(task.report.trim(), 500),
            })
        })
        .collect();
    let done = run
        .tasks
        .iter()
        .filter(|task| matches!(task.status, TaskStatus::Done | TaskStatus::Skipped))
        .count();
    let running: Vec<&str> = run
        .tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Running)
        .map(|task| task.id.as_str())
        .collect();
    let blocked: Vec<&str> = run
        .tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Blocked)
        .map(|task| task.id.as_str())
        .collect();
    let next: Vec<&str> = run
        .tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Pending)
        .take(5)
        .map(|task| task.id.as_str())
        .collect();
    let feature_list = serde_json::json!({
        "run": run.id,
        "goal": run.goal,
        "status": run_status_name(run.status),
        "updated": run.updated,
        "features": features,
    });
    let progress = serde_json::json!({
        "run": run.id,
        "goal": run.goal,
        "status": run_status_name(run.status),
        "done": done,
        "total": run.tasks.len(),
        "running": running,
        "blocked": blocked,
        "next": next,
        "gate": first_line(&run.gate),
        "review": first_line(&run.review),
        "last_error": run.last_error,
        "updated": run.updated,
    });
    let feature_path = ledger_dir.join(format!("{}.feature_list.json", run.id));
    let progress_path = ledger_dir.join(format!("{}.progress.json", run.id));
    if let Ok(body) = serde_json::to_string_pretty(&feature_list) {
        let _ = fs::write(feature_path, body);
    }
    if let Ok(body) = serde_json::to_string_pretty(&progress) {
        let _ = fs::write(progress_path, body);
    }
}

fn save_at(dir: &Path, run: &TeamRun) -> Result<(), String> {
    if !valid_id(&run.id) {
        return Err("invalid team id".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let body = serde_json::to_string_pretty(run).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", run.id));
    let backup = dir.join(format!("{}.json.bak", run.id));
    if path.exists() {
        let _ = fs::copy(&path, &backup);
    }
    let tmp = dir.join(format!("{}.json.tmp", run.id));
    fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    fs::rename(&tmp, &path).map_err(|e| {
        format!(
            "{}: {e}; previous state is in {}",
            path.display(),
            backup.display()
        )
    })?;
    write_ledger_at(dir, run);
    // Phase 0 shadow store: the JSON remains the compatibility export, but the
    // normalized rows and append-only event log are queryable. A DB failure
    // must not lose the run that was just written.
    if let Err(e) = crate::team_db::record(dir, run) {
        eprintln!("team.db: {e}");
    }
    Ok(())
}

fn load_at(dir: &Path, id: &str) -> Option<TeamRun> {
    if !valid_id(id) {
        return None;
    }
    // Phase 0: the database is authoritative when present; the JSON and its
    // backup remain the recovery path for a pre-team.db project.
    if crate::team_db::path(dir).is_file() {
        if let Ok(Some(run)) = crate::team_db::load_run(dir, id) {
            return Some(run);
        }
    }
    let path = dir.join(format!("{id}.json"));
    if let Ok(body) = fs::read_to_string(&path) {
        if let Ok(run) = serde_json::from_str::<TeamRun>(body.trim_start_matches('\u{feff}')) {
            return Some(run);
        }
    }
    let backup = dir.join(format!("{id}.json.bak"));
    let body = fs::read_to_string(backup).ok()?;
    serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()
}

fn list_at(dir: &Path) -> Vec<TeamRun> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut merged: HashMap<String, TeamRun> = HashMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".json") || name.ends_with(".tmp") || name.ends_with(".bak") {
            continue;
        }
        let Ok(body) = fs::read_to_string(entry.path()) else {
            continue;
        };
        if let Ok(run) = serde_json::from_str::<TeamRun>(body.trim_start_matches('\u{feff}')) {
            merged.insert(run.id.clone(), run);
        }
    }
    // On the first list of a pre-team.db project, import the JSON runs so the
    // UI/eval layer can query the normalized rows.
    if !crate::team_db::path(dir).is_file() {
        let _ = crate::team_db::import_dir(dir);
    }
    // The database can hold runs whose JSON export was removed or is being
    // written by another process. Prefer the newer copy when both exist.
    if crate::team_db::path(dir).is_file() {
        if let Ok(runs) = crate::team_db::list_runs(dir) {
            for run in runs {
                match merged.get(&run.id) {
                    Some(old) if old.updated >= run.updated => {}
                    _ => {
                        merged.insert(run.id.clone(), run);
                    }
                }
            }
        }
    }
    let mut out: Vec<TeamRun> = merged.into_values().collect();
    out.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    out
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portside-team-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample(goal: &str, preset: &str) -> TeamRun {
        let mut run = TeamRun::new("p-team", "chat-team", goal, preset, "C:\\work");
        run.id = format!("team-test-{preset}");
        run
    }

    #[test]
    fn a_finished_team_run_moves_with_its_chat() {
        let base = temp("team-move");
        let from = dir_at(&base, "from");
        let to = dir_at(&base, "to");
        let mut run = sample("move this team", "web");
        run.id = "team-move".into();
        run.chat = "chat-move".into();
        run.status = RunStatus::Done;
        run.base_commit = "old-base".into();
        run.workspace = "C:\\old".into();
        save_at(&from, &run).unwrap();
        let ledger = from
            .join("ledgers")
            .join(format!("{}.feature_list.json", run.id));
        assert!(ledger.exists());

        let count = move_chat_runs_at(&from, &to, "to", "chat-move", "C:\\new").unwrap();
        assert_eq!(count, 1);
        let moved = load_at(&to, "team-move").unwrap();
        assert_eq!(moved.project, "to");
        assert_eq!(moved.workspace, "C:\\new");
        assert!(moved.base_commit.is_empty());
        assert!(moved.final_summary.contains("C:\\new"));
        assert!(!from.join("team-move.json").exists());
        assert!(to
            .join("ledgers")
            .join("team-move.feature_list.json")
            .exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn an_active_team_run_blocks_a_chat_move() {
        let base = temp("team-move-active");
        let from = dir_at(&base, "from");
        let to = dir_at(&base, "to");
        let mut run = sample("move this team", "web");
        run.id = "team-active".into();
        run.chat = "chat-move".into();
        run.status = RunStatus::Running;
        save_at(&from, &run).unwrap();
        assert!(check_chat_runs_at(&from, &to, "chat-move").is_err());
        assert!(move_chat_runs_at(&from, &to, "to", "chat-move", "C:\\new").is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_kept_writer_worktree_blocks_a_chat_move() {
        let base = temp("team-move-worktree");
        let from = dir_at(&base, "from");
        let to = dir_at(&base, "to");
        let wt = base.join("wt");
        fs::create_dir_all(&wt).unwrap();
        let mut run = sample("move this team", "web");
        run.id = "team-worktree".into();
        run.chat = "chat-move".into();
        run.status = RunStatus::Done;
        run.task_mut("implement")
            .unwrap()
            .evidence
            .push(format!("writer worktree: {}", wt.display()));
        save_at(&from, &run).unwrap();
        assert!(check_chat_runs_at(&from, &to, "chat-move").is_err());
        let _ = fs::remove_dir_all(&base);
    }

    fn writer_task(id: &str, files: &[&str]) -> TeamTask {
        TeamTask {
            id: id.into(),
            title: id.into(),
            phase: Phase::Implement,
            agent: "general".into(),
            prompt: "write".into(),
            depends_on: Vec::new(),
            files: files.iter().map(|file| file.to_string()).collect(),
            acceptance: Vec::new(),
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Pending,
            attempts: 0,
            owner: "builder".into(),
            report: String::new(),
            evidence: Vec::new(),
            started: 0,
            finished: 0,
        }
    }

    #[test]
    fn parse_plan_rejects_a_stray_early_close_that_would_drop_tasks() {
        // The first task closes the root early; a repair must not accept the
        // one-task prefix and silently drop t2.
        let plan = r#"{"tasks":[{"id":"t1","title":"a","phase":"implement","files":["a.txt"]}}, {"id":"t2","title":"b","phase":"implement","files":["b.txt"]}]}"#;
        let tasks = parse_plan(plan, "goal");
        assert!(tasks.is_empty(), "{tasks:?}");
    }

    #[test]
    fn parse_plan_rejects_a_report_cut_off_mid_token() {
        let plan = r#"{"tasks":[{"id":"t1","title":"a","phase":"implement","files":["a.txt"#;
        let tasks = parse_plan(plan, "goal");
        assert!(tasks.is_empty(), "{tasks:?}");
    }

    #[test]
    fn parse_plan_rejects_a_truncated_tail_without_a_complete_task() {
        let plan = r#"{"tasks":[{"id":"t1","title":"a","phase":"implement","files":["a.txt"]},{"id":"t2","files":["b.txt"]}"#;
        let tasks = parse_plan(plan, "goal");
        assert!(tasks.is_empty(), "{tasks:?}");
    }

    #[test]
    fn owned_file_overlap_normalizes_windows_paths() {
        assert!(file_sets_overlap(
            &["./a.js".to_string()],
            &["a.js".to_string()]
        ));
        assert!(file_sets_overlap(
            &["SRC\\a.js".to_string()],
            &["src/a.js".to_string()]
        ));
        assert!(file_sets_overlap(
            &["src".to_string()],
            &["src/a.js".to_string()]
        ));
        assert!(!file_sets_overlap(
            &["src/a.js".to_string()],
            &["src/b.js".to_string()]
        ));
        assert!(!file_sets_overlap(
            &["src/a.js".to_string()],
            &["srca.js".to_string()]
        ));
    }

    #[test]
    fn a_writer_can_own_a_new_test_file() {
        let mut run = sample("build an app", "web");
        if let Some(task) = run.task_mut("implement") {
            task.files = vec!["tests/test_app.py".into()];
        }
        assert!(run.validate().is_ok());
    }

    #[test]
    fn task_contract_schema_is_valid_json() {
        let body = include_str!("../docs/team-task.schema.json");
        let schema: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(schema["title"], "Portside team task contract");
        assert!(schema["properties"]["files"].is_object());
    }

    #[test]
    fn a_debate_review_is_scheduled_on_the_local_reviewer() {
        let mut run = sample("goal", "web");
        run.debate_reviews = true;
        run.start();
        for id in ["research", "implement", "frontend"] {
            run.mark_running(id);
            run.finish_task(id, "done", vec![]);
        }
        let id = run.add_debate_review("goal").unwrap();
        let task = run.task(&id).unwrap();
        assert_eq!(task.agent, "review_local");
        assert_eq!(task.phase, Phase::Review);
        assert!(run.debate_done);
        assert!(task.depends_on.iter().any(|dep| dep == "implement"));
        assert!(!run.add_debate_review("goal").is_ok());
    }

    #[test]
    fn a_noop_writer_is_skipped_after_a_green_gate() {
        let mut run = sample("goal", "web");
        run.gate_passed = true;
        run.skip_task("frontend", "gate already green");
        let task = run.task("frontend").unwrap();
        assert_eq!(task.status, TaskStatus::Skipped);
        assert!(task.report.contains("gate already green"));
        assert!(run.board.iter().any(|entry| entry.task == "frontend"));
    }

    #[test]
    fn a_successful_retry_clears_the_failure_code() {
        let mut run = sample("goal", "web");
        if let Some(task) = run.task_mut("research") {
            task.evidence.push("failure: no_patch".into());
        }
        run.mark_running("research");
        run.finish_task("research", "done", vec![]);
        assert_eq!(run.task("research").unwrap().failure_code(), "");
    }

    #[test]
    fn failure_codes_are_read_from_evidence() {
        let mut task = writer_task("w", &["a.py"]);
        task.evidence.push("failure: no_patch".into());
        assert_eq!(task.failure_code(), "no_patch");
        task.evidence.push("failure: test_integrity".into());
        assert_eq!(task.failure_code(), "test_integrity");
    }

    #[test]
    fn workspace_snapshot_detects_owned_and_test_changes() {
        let dir = temp("snapshot");
        fs::write(dir.join("app.py"), "one").unwrap();
        fs::write(dir.join("test_app.py"), "test").unwrap();
        let before = workspace_snapshot(&dir);
        assert!(!before.owned_changed(&before.clone(), &["app.py".into()]));
        fs::write(dir.join("app.py"), "two").unwrap();
        let after = workspace_snapshot(&dir);
        assert!(before.owned_changed(&after, &["app.py".into()]));
        assert!(!before.owned_changed(&after, &["other.py".into()]));
        assert!(before.changed_tests(&after).is_empty());
        fs::write(dir.join("test_app.py"), "changed").unwrap();
        let after_tests = workspace_snapshot(&dir);
        assert_eq!(
            before.changed_tests(&after_tests),
            vec!["test_app.py".to_string()]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_test_files_are_allowed_but_existing_tests_are_locked() {
        let dir = temp("new-tests");
        fs::write(dir.join("test_old.py"), "old").unwrap();
        let before = workspace_snapshot(&dir);
        fs::write(dir.join("test_new.py"), "new").unwrap();
        let after_new = workspace_snapshot(&dir);
        assert!(
            before.changed_tests(&after_new).is_empty(),
            "creating a new test must not count as tampering"
        );
        fs::write(dir.join("test_old.py"), "changed").unwrap();
        let after_changed = workspace_snapshot(&dir);
        assert_eq!(
            before.changed_tests(&after_changed),
            vec!["test_old.py".to_string()]
        );
        fs::remove_file(dir.join("test_old.py")).unwrap();
        let after_deleted = workspace_snapshot(&dir);
        assert_eq!(
            before.changed_tests(&after_deleted),
            vec!["test_old.py".to_string()]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_outputs_under_tests_are_not_test_sources() {
        assert!(is_test_path("windows/tests/App/AppTests.cs"));
        assert!(is_test_path("tests/test_app.py"));
        assert!(!is_test_path(
            "windows/tests/App/bin/Debug/net8.0/App.dll"
        ));
        assert!(!is_test_path(
            "windows/tests/App/obj/project.assets.json"
        ));
    }

    #[test]
    fn ledger_files_and_summary_track_features() {
        let dir = temp("ledger");
        let mut run = sample("build an app", "web");
        run.status = RunStatus::Running;
        save_at(&dir, &run).unwrap();
        let feature = dir.join("ledgers").join(format!("{}.feature_list.json", run.id));
        let progress = dir.join("ledgers").join(format!("{}.progress.json", run.id));
        assert!(feature.exists(), "{}", feature.display());
        assert!(progress.exists(), "{}", progress.display());
        let body = fs::read_to_string(&feature).unwrap();
        assert!(body.contains("\"features\""), "{body}");
        assert!(run.ledger_summary().contains("0/4"), "{}", run.ledger_summary());
        run.mark_running("research");
        run.finish_task("research", "done", vec![]);
        assert!(run.ledger_summary().contains("1/4"), "{}", run.ledger_summary());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_writers_need_isolated_disjoint_files() {
        let mut run = sample("app", "project");
        run.tasks.clear();
        run.planned = true;
        run.tasks.push(writer_task("wa", &["a.js"]));
        run.tasks.push(writer_task("wb", &["b.js"]));
        run.tasks.push(writer_task("wc", &["b.js"]));
        run.tasks.push(writer_task("wd", &["./a.js"]));

        // Shared workspace writers stay serialized even with free slots.
        assert_eq!(run.next_batch(3), vec!["wa"]);

        // Isolated worktrees let disjoint writers start together. wc overlaps
        // wb and wd overlaps wa (after path normalization), so they wait.
        run.isolate_writers = true;
        assert_eq!(run.next_batch(3), vec!["wa", "wb"]);

        run.mark_running("wa");
        run.finish_task("wa", "a done", vec![]);
        run.mark_running("wb");
        run.finish_task("wb", "b done", vec![]);
        assert_eq!(run.next_batch(3), vec!["wc", "wd"]);
    }

    #[test]
    fn a_writer_without_files_serializes_the_batch() {
        let mut run = sample("app", "project");
        run.tasks.clear();
        run.planned = true;
        run.isolate_writers = true;
        run.tasks.push(writer_task("wa", &["a.js"]));
        run.tasks.push(writer_task("wb", &[]));
        assert_eq!(run.next_batch(3), vec!["wa"]);
    }

    #[test]
    fn web_preset_waits_for_research_then_writers() {
        let mut run = sample("coffee shop", "web");
        assert!(run.validate().is_ok());
        assert_eq!(run.next_batch(4), vec!["research"]);
        run.mark_running("research");
        run.finish_task("research", "plan", vec!["ok".into()]);
        assert_eq!(run.next_batch(4), vec!["implement"]);
        run.mark_running("implement");
        run.finish_task("implement", "core", vec![]);
        assert_eq!(run.next_batch(4), vec!["frontend"]);
        run.mark_running("frontend");
        run.finish_task("frontend", "page", vec![]);
        assert_eq!(run.next_batch(4), vec!["review"]);
    }

    #[test]
    fn project_preset_starts_with_a_planner_task() {
        let run = sample("build an app", "project");
        assert!(!run.planned);
        assert_eq!(run.tasks.len(), 1);
        assert_eq!(run.tasks[0].id, "plan");
        assert_eq!(run.tasks[0].phase, Phase::Research);
        assert_eq!(run.next_batch(4), vec!["plan"]);
    }

    #[test]
    fn parse_plan_reads_a_json_plan_with_prose_around_it() {
        let plan = r#"Here is the plan:
{"tasks":[
 {"id":"t1","title":"inspect","phase":"research","agent":"explore","owner":"architect","prompt":"inspect the repo","acceptance":["exact paths"]},
 {"id":"t2","title":"build","phase":"implement","agent":"general","owner":"builder","prompt":"build the page","depends_on":["t1"],"files":["index.html"]},
 {"id":"t3","title":"review","phase":"review","agent":"review","owner":"reviewer","prompt":"review it","depends_on":["t2"]}
]}"#;
        let tasks = parse_plan(plan, "build an app");
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[1].depends_on, vec!["t1"]);
        assert_eq!(tasks[1].files, vec!["index.html"]);
        assert_eq!(tasks[2].phase, Phase::Review);
        assert!(tasks[2].prompt.contains("review"));
    }

    #[test]
    fn parse_plan_repairs_one_stray_bracket() {
        // Seen in a live planner report: a duplicate `]` before the final `}`.
        let plan = r#"{"tasks":[
          {"id":"t1","title":"a","phase":"implement","files":["a.txt"]},
          {"id":"t2","title":"b","phase":"implement","files":["b.txt"]]}"#;
        // The report is missing the task's closing `}`, and has a stray `]`.
        let tasks = parse_plan(plan, "goal");
        assert_eq!(tasks.len(), 2, "{tasks:?}");
        assert_eq!(tasks[0].files, vec!["a.txt"]);
        assert_eq!(tasks[1].files, vec!["b.txt"]);
    }

    #[test]
    fn parse_plan_repairs_a_missing_array_close() {
        let plan = r#"{"tasks":[{"id":"t1","title":"a","phase":"implement","files":["a.txt"]}}"#;
        let tasks = parse_plan(plan, "goal");
        assert_eq!(tasks.len(), 1, "{tasks:?}");
        assert_eq!(tasks[0].files, vec!["a.txt"]);
    }

    #[test]
    fn a_plan_can_request_a_rea_scout() {
        let plan = r#"{"tasks":[
          {"id":"t1","title":"inspect the binary","phase":"research","agent":"rea","files":[]}
        ]}"#;
        let tasks = parse_plan(plan, "inspect the binary");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].agent, "rea");
        assert_eq!(tasks[0].phase, Phase::Research);
    }

    #[test]
    fn planned_read_only_tasks_cannot_write() {
        let plan = r#"{"tasks":[
          {"id":"t1","title":"verify","phase":"verify","agent":"general"},
          {"id":"t2","title":"research","phase":"research","agent":"general"}
        ]}"#;
        let tasks = parse_plan(plan, "goal");
        assert_eq!(tasks[0].agent, "explore");
        assert_eq!(tasks[1].agent, "explore");
    }

    #[test]
    fn apply_plan_adds_a_review_when_the_planner_omits_one() {
        let plan = r#"{"tasks":[
          {"id":"t1","title":"build","phase":"implement","agent":"general","prompt":"build","files":["index.html"]}
        ]}"#;
        let mut run = sample("build an app", "project");
        run.apply_plan(parse_plan(plan, "build an app")).unwrap();
        assert!(run.planned);
        assert!(run.validate().is_ok());
        assert!(run.tasks.iter().any(|task| task.phase == Phase::Review));
        assert!(run.next_batch(4).iter().any(|id| id == "t1"));
    }

    #[test]
    fn planner_accepts_a_larger_graph_and_says_so() {
        let items: Vec<String> = (1..=40)
            .map(|i| format!(r#"{{"id":"t{i}","title":"task {i}","phase":"research"}}"#))
            .collect();
        let plan = format!(r#"{{"tasks":[{}]}}"#, items.join(","));
        let tasks = parse_plan(&plan, "goal");
        assert_eq!(tasks.len(), MAX_PLAN_TASKS);
        assert_eq!(tasks.last().unwrap().id, "t32");
        assert!(planner_prompt("goal").contains("4 to 24"));
        assert!(replan_prompt("goal", "", &[]).contains("1 to 12"));
    }

    #[test]
    fn replan_ownership_rejects_an_earlier_writer_file() {
        let mut run = sample("build an app", "project");
        run.apply_plan(vec![writer_task("t1", &["app.js"])])
            .unwrap();
        let error = run
            .apply_extension(vec![writer_task("r1", &["./APP.js"])])
            .unwrap_err();
        assert!(error.contains("already owned by t1"), "{error}");
        assert!(run.task("r1").is_none());
    }

    #[test]
    fn replan_ownership_spans_multiple_replan_batches() {
        let mut run = sample("build an app", "project");
        run.apply_plan(vec![writer_task("t1", &["core.js"])])
            .unwrap();
        run.apply_extension(vec![writer_task("r1", &["ext.js"])])
            .unwrap();
        let error = run
            .apply_extension(vec![writer_task("r2", &["ext.js"])])
            .unwrap_err();
        assert!(error.contains("already owned by r1"), "{error}");
    }

    #[test]
    fn replan_ownership_rejects_overlap_inside_one_batch() {
        let mut run = sample("build an app", "project");
        let error = run
            .apply_extension(vec![
                writer_task("r1", &["src/app.js"]),
                writer_task("r2", &["src/app.js"]),
            ])
            .unwrap_err();
        assert!(error.contains("both own src/app.js"), "{error}");
    }

    #[test]
    fn planner_allows_a_later_writer_to_reuse_a_file_after_a_verify_step() {
        let mut run = sample("build the engine", "project");
        let mut verify = writer_task("t2", &[]);
        verify.depends_on = vec!["t1".into()];
        let mut fix = writer_task("t3", &["context_engine.py"]);
        fix.depends_on = vec!["t2".into()];
        run.apply_plan(vec![
            writer_task("t1", &["context_engine.py"]),
            verify,
            fix,
        ])
        .unwrap();
        assert!(run.task("t3").is_some());
    }

    #[test]
    fn host_fix_writers_are_exempt_from_replan_ownership() {
        let mut run = sample("fix it", "project");
        run.add_fix_task("fix", "fix", &[], &["app.js".into()], &[])
            .unwrap();
        run.apply_extension(vec![writer_task("r1", &["app.js"])])
            .unwrap();
        assert!(run.task("r1").is_some());
    }

    #[test]
    fn replan_rejects_more_than_the_extension_limit() {
        let mut run = sample("goal", "project");
        let tasks: Vec<TeamTask> = (1..=MAX_REPLAN_TASKS + 1)
            .map(|i| {
                let file = format!("f{i}.txt");
                writer_task(&format!("r{i}"), &[file.as_str()])
            })
            .collect();
        let error = run.apply_extension(tasks).unwrap_err();
        assert!(
            error.contains(&format!("limit is {MAX_REPLAN_TASKS}")),
            "{error}"
        );
    }

    #[test]
    fn completion_summary_lists_tasks_gate_review_and_changes() {
        let mut run = sample("build an app", "web");
        run.start();
        for id in ["research", "implement", "frontend", "review"] {
            run.mark_running(id);
            run.finish_task(id, "done work", vec!["evidence".into()]);
        }
        run.gate = "GATE PASS (exit 0, 10 ms)\ncommand: test".into();
        run.review = "VERDICT: PASS\nlooks good".into();
        run.status = RunStatus::Done;
        let summary = run.completion_summary("app.js | 2 ++\nstyles.css | 3 ++");
        assert!(summary.starts_with("TEAM DONE"), "{summary}");
        assert!(summary.contains("Goal: build an app"));
        assert!(summary.contains("Tasks: 4/4 done"));
        assert!(summary.contains("Gate: GATE PASS"));
        assert!(summary.contains("Review: VERDICT: PASS"));
        assert!(summary.contains("Changed files:"));
        assert!(summary.contains("app.js"));
        assert!(summary.contains("Task reports:"));
        assert!(summary.contains("- implement"));
    }

    #[test]
    fn task_budgets_default_by_phase_and_allow_overrides() {
        let web = sample("goal", "web");
        let implement = web.tasks.iter().find(|task| task.id == "implement").unwrap();
        assert_eq!(implement.budget(), (1200, 30_000));
        let review = web.tasks.iter().find(|task| task.phase == Phase::Review).unwrap();
        assert_eq!(review.budget(), (600, 15_000));
        let mut custom = implement.clone();
        custom.max_secs = 60;
        custom.max_tokens = 100;
        assert_eq!(custom.budget(), (60, 100));
    }

    #[test]
    fn fallback_plan_replaces_a_missing_planner_result() {
        let mut run = sample("build an app", "project");
        run.apply_fallback_plan().unwrap();
        assert!(run.planned);
        assert!(run.validate().is_ok());
        assert!(run.tasks.iter().any(|task| task.id == "research"));
        assert!(run.tasks.iter().any(|task| task.id == "implement"));
        assert!(!run.tasks.iter().any(|task| task.id == "frontend"));
        assert!(run.tasks.iter().any(|task| task.phase == Phase::Review));
    }

    #[test]
    fn replan_extension_adds_new_work_and_a_fresh_review() {
        let mut run = sample("build an app", "project");
        run.apply_fallback_plan().unwrap();
        run.start();
        let review = run.add_review_task(&[], "build an app").unwrap();
        run.mark_running(&review);
        run.finish_task(&review, "VERDICT: PASS", vec![]);
        run.review = "VERDICT: PASS".into();
        assert!(run.add_replan_task("build an app").is_ok());
        assert_eq!(run.replans, 1);
        assert!(run.tasks.iter().any(|task| task.id.starts_with("replan")));

        let extension = r#"{"tasks":[
          {"id":"r1","title":"more","phase":"implement","agent":"general","prompt":"more work","files":["a.txt"]}
        ]}"#;
        run.apply_extension(parse_plan(extension, "build an app"))
            .unwrap();
        assert!(run.tasks.iter().any(|task| task.id == "r1"));
        assert!(
            run.tasks
                .iter()
                .filter(|task| task.phase == Phase::Review)
                .count()
                >= 2
        );
        assert!(run.validate().is_ok());
    }

    #[test]
    fn a_writer_never_runs_beside_another_task() {
        let mut run = sample("app", "web");
        run.tasks.push(task(
            "audit",
            "audit the plan",
            Phase::Research,
            "explore",
            "researcher",
            "look".into(),
            &["research"],
            &[],
        ));
        assert_eq!(run.next_batch(8), vec!["research"]);
        run.mark_running("research");
        run.finish_task("research", "plan", vec![]);
        // implement is a writer; the ready audit task must wait for it.
        assert_eq!(run.next_batch(8), vec!["implement"]);
    }

    #[test]
    fn failures_retry_then_block() {
        let mut run = sample("app", "review");
        run.mark_running("research");
        run.fail_task("research", "first failure");
        assert_eq!(run.task("research").unwrap().status, TaskStatus::Pending);
        run.mark_running("research");
        run.fail_task("research", "second failure");
        assert_eq!(run.task("research").unwrap().status, TaskStatus::Pending);
        run.mark_running("research");
        run.fail_task("research", "third failure");
        assert_eq!(run.task("research").unwrap().status, TaskStatus::Blocked);
        assert_eq!(run.status, RunStatus::Blocked);
        assert!(run.last_error.contains("blocked"));
    }

    #[test]
    fn a_blocked_run_is_resumable() {
        assert!(RunStatus::Blocked.is_resumable());
        assert!(RunStatus::Paused.is_resumable());
        assert!(!RunStatus::Done.is_resumable());
    }

    #[test]
    fn explicit_resume_retries_a_no_patch_block() {
        let mut run = sample("app", "review");
        run.mark_running("research");
        run.fail_task("research", "the writer made no changes");
        let max = run.max_attempts();
        {
            let task = run.task_mut("research").unwrap();
            task.evidence.push("failure: no_patch".into());
            task.attempts = max;
            task.status = TaskStatus::Blocked;
        }
        run.status = RunStatus::Blocked;
        assert_eq!(run.reset_retryable_blocked(1), 1);
        let task = run.task("research").unwrap();
        assert_eq!(task.status, TaskStatus::Pending);
        assert!(task.attempts < run.max_attempts());
        assert!(task.prompt.contains("previous attempt already wrote"));
        assert_eq!(run.status, RunStatus::Running);
    }

    #[test]
    fn explicit_resume_keeps_a_test_integrity_block() {
        let mut run = sample("app", "review");
        {
            let task = run.task_mut("research").unwrap();
            task.evidence.push("failure: test_integrity".into());
            task.status = TaskStatus::Blocked;
        }
        run.status = RunStatus::Blocked;
        assert_eq!(run.reset_retryable_blocked(1), 0);
        assert_eq!(
            run.task("research").unwrap().status,
            TaskStatus::Blocked
        );
    }

    #[test]
    fn a_dependency_cycle_is_rejected() {
        let mut run = sample("app", "web");
        run.tasks[0].depends_on = vec!["review".into()];
        assert!(run.validate().unwrap_err().contains("cycle"));
    }

    #[test]
    fn state_round_trips_with_a_backup() {
        let base = temp("roundtrip");
        let dir = dir_at(&base, "p-team");
        let mut run = sample("app", "web");
        run.mark_running("research");
        run.finish_task("research", "plan text", vec!["evidence".into()]);
        save_at(&dir, &run).unwrap();
        let loaded = load_at(&dir, "team-test-web").unwrap();
        assert_eq!(loaded.goal, "app");
        assert_eq!(loaded.task("research").unwrap().status, TaskStatus::Done);
        assert_eq!(loaded.board.len(), 1);

        run.goal = "changed".into();
        save_at(&dir, &run).unwrap();
        assert!(dir.join("team-test-web.json.bak").exists());
        assert_eq!(load_at(&dir, "team-test-web").unwrap().goal, "changed");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn interrupted_runs_recover_as_paused() {
        let base = temp("recover");
        let dir = dir_at(&base, "p-team");
        let mut run = sample("app", "web");
        run.start();
        run.mark_running("research");
        save_at(&dir, &run).unwrap();
        let mut loaded = load_at(&dir, "team-test-web").unwrap();
        assert_eq!(loaded.recover(), 1);
        assert_eq!(loaded.status, RunStatus::Paused);
        assert_eq!(loaded.task("research").unwrap().status, TaskStatus::Pending);
        assert_eq!(loaded.task("research").unwrap().attempts, 1);
        assert!(loaded.last_error.contains("interrupted"));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn budget_stops_a_run_that_makes_no_progress() {
        let mut run = sample("app", "web");
        run.last_progress = 100;
        run.budget.max_idle_secs = 60;
        assert!(run.budget_exceeded(170).is_some());
        assert!(run.budget_exceeded(150).is_none());
        run.budget.max_tasks = 2;
        assert!(run.budget_exceeded(100).is_some());
    }

    #[test]
    fn fix_and_review_tasks_extend_the_graph() {
        let mut run = sample("app", "web");
        for id in ["research", "implement", "frontend", "review"] {
            run.mark_running(id);
            run.finish_task(id, "done", vec![]);
        }
        assert!(run.all_done());
        let fix = run
            .add_fix_task("fix review", "fix it", &["review".into()], &[], &[])
            .unwrap();
        let review = run.add_review_task(&[fix.clone()], "app").unwrap();
        assert!(run.validate().is_ok());
        assert_eq!(run.next_batch(4), vec![fix.clone()]);
        run.mark_running(&fix);
        run.finish_task(&fix, "fixed", vec![]);
        assert_eq!(run.next_batch(4), vec![review]);
    }

    #[test]
    fn board_context_carries_files_and_evidence() {
        let mut run = sample("app", "web");
        run.tasks[0].files = vec!["index.html".into()];
        run.mark_running("research");
        run.finish_task("research", "a plan", vec!["evidence".into()]);
        let board = run.board_context_for(None, 2_000);
        assert!(board.contains("research"));
        assert!(board.contains("a plan"));
        assert!(board.contains("index.html"));
        let deps = run.dependency_context(&run.tasks[1]);
        assert!(deps.contains("a plan"));
    }

    #[test]
    fn plan_scope_rejects_a_mega_writer() {
        let tasks = vec![writer_task("t1", &["a.rs", "b.rs", "c.rs", "d.rs"])];
        let error = validate_plan_scope(&tasks).unwrap_err();
        assert!(error.contains("t1"), "{error}");
        assert!(error.contains("4 files"), "{error}");
    }

    #[test]
    fn plan_scope_accepts_three_writer_files() {
        let tasks = vec![writer_task("t1", &["a.rs", "b.rs", "c.rs"])];
        assert!(validate_plan_scope(&tasks).is_ok());
    }

    #[test]
    fn plan_scope_requires_the_review_to_depend_on_every_writer() {
        let writer = writer_task("t1", &["a.rs"]);
        let mut review = writer_task("r1", &[]);
        review.phase = Phase::Review;
        assert!(validate_plan_scope(&[writer.clone(), review.clone()]).is_err());
        review.depends_on = vec!["t1".into()];
        assert!(validate_plan_scope(&[writer, review]).is_ok());
    }

    #[test]
    fn targeted_steering_is_scoped_and_cleared() {
        let mut run = sample("steer", "web");
        let task = run.tasks.first().unwrap().id.clone();
        assert!(run.push_task_steering(&task, "prefer the smaller fix"));
        assert_eq!(run.task_steering_text(&task), "prefer the smaller fix");
        assert!(run.task_steering_text("other-task").is_empty());
        run.clear_task_steering(&task);
        assert!(run.task_steering_text(&task).is_empty());
    }

    #[test]
    fn a_task_evidence_bundle_is_written_and_recorded() {
        let base = temp("evidence");
        let dir = dir_at(&base, "p-team");
        let run = sample("evidence", "project");
        save_at(&dir, &run).unwrap();
        let task = run.tasks.first().unwrap();
        let file = save_task_evidence(&dir, &run, task, Some("coder"), &[]).unwrap();
        assert!(file.path.is_file(), "{}", file.path.display());
        assert_eq!(file.sha256.len(), 64);
        let wb = crate::team_db::workbench(&dir, &run.id).unwrap();
        assert!(
            wb.artifacts.iter().any(|row| row.sha256 == file.sha256),
            "artifacts={:?}",
            wb.artifacts
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_same_process_guard_does_not_release_the_runner_lease() {
        let base = temp("guard");
        let dir = dir_at(&base, "p-team");
        let run = sample("guard", "project");
        save_at(&dir, &run).unwrap();
        let holder = crate::team_db::try_lease(&dir, &run.id, &process_owner(), 60).unwrap();
        {
            let guard = guard_at(&dir, &run).unwrap();
            assert!(!guard.releases_on_drop());
        }
        // The runner lease is still live after the mutation guard drops.
        assert!(crate::team_db::try_lease(&dir, &run.id, "other-process", 60).is_err());
        drop(holder);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn apply_plan_rejects_a_mega_writer() {
        let mut run = sample("split the work", "project");
        let error = run
            .apply_plan(vec![writer_task(
                "t1",
                &["a.rs", "b.rs", "c.rs", "d.rs"],
            )])
            .unwrap_err();
        assert!(error.contains("4 files"), "{error}");
        assert!(run.task("t1").is_none());
    }
}
