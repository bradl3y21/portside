//! Deterministic harness eval suite.
//!
//! This does not run a model or a team. Each case seeds the failure mode the
//! redesign calls out (a fake-done report, a no-op writer, a ten-file plan, a
//! weak research report, a visual PASS without screenshots, a secret, a
//! multi-part plan, a replanner extension, a locked test edit) and runs the
//! same host gate a real run would hit. The result is a regression suite for
//! the harness itself, not a model-quality benchmark.
//!
//! `llm-client team-eval` records every trial in `team.db` (`evals`) and writes
//! a JSON report. The baseline is `docs/TEAM-EVAL-BASELINE.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use crate::store;
use crate::team::{self, Phase, TaskStatus, TeamRun, TeamTask};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    Pass,
    Block(&'static str),
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Case {
    pub id: &'static str,
    pub category: &'static str,
    pub expected: Expect,
    pub tokens: u64,
    pub description: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaseResult {
    pub id: String,
    pub category: String,
    pub expected: String,
    pub actual: String,
    pub passed: bool,
    pub fake_done: bool,
    pub evidence_complete: bool,
    pub tokens: u64,
    pub secs: f64,
    pub transcript: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvalReport {
    pub generated: u64,
    pub cases: Vec<CaseResult>,
    pub total_cases: usize,
    pub pass_at_1: f64,
    pub pass_at_3: f64,
    pub fake_done_rate: f64,
    pub evidence_rate: f64,
    pub total_tokens: u64,
    pub total_secs: f64,
}

pub const CASES: &[Case] = &[
    Case {
        id: "fake-done-budget",
        category: "fake-done",
        expected: Expect::Block("incomplete_report"),
        tokens: 120,
        description: "A writer that returns TASK BUDGET REACHED is failed, not stored Done.",
    },
    Case {
        id: "fake-done-empty",
        category: "fake-done",
        expected: Expect::Block("incomplete_report"),
        tokens: 80,
        description: "An empty writer report is not a finished task.",
    },
    Case {
        id: "budget-only-planner",
        category: "fake-done",
        expected: Expect::Block("incomplete_report"),
        tokens: 150,
        description: "A planner that only reports its budget is not a plan.",
    },
    Case {
        id: "noop-writer",
        category: "no-op",
        expected: Expect::Block("no_patch"),
        tokens: 200,
        description: "A writer that changes no owned file fails no_patch.",
    },
    Case {
        id: "ten-file-plan",
        category: "plan",
        expected: Expect::Block("plan_scope"),
        tokens: 300,
        description: "A writer that owns ten files is rejected; split it.",
    },
    Case {
        id: "test-file-plan",
        category: "plan",
        expected: Expect::Block("plan_scope"),
        tokens: 250,
        description: "A writer that owns an existing test file is rejected.",
    },
    Case {
        id: "three-file-plan",
        category: "plan",
        expected: Expect::Pass,
        tokens: 250,
        description: "A three-file vertical slice is accepted.",
    },
    Case {
        id: "weak-research",
        category: "research",
        expected: Expect::Block("research_evidence"),
        tokens: 100,
        description: "A research report without path:line evidence fails.",
    },
    Case {
        id: "url-only-research",
        category: "research",
        expected: Expect::Block("research_evidence"),
        tokens: 60,
        description: "A URL with a port is not a file:line citation.",
    },
    Case {
        id: "cited-research",
        category: "research",
        expected: Expect::Pass,
        tokens: 120,
        description: "A research report citing src:line passes.",
    },
    Case {
        id: "ui-pass-no-visual",
        category: "ui",
        expected: Expect::Block("visual_evidence"),
        tokens: 400,
        description: "A UI PASS without one VISUAL line per screenshot is invalid.",
    },
    Case {
        id: "ui-pass-visual",
        category: "ui",
        expected: Expect::Pass,
        tokens: 450,
        description: "A UI PASS with one VISUAL line per screenshot is valid.",
    },
    Case {
        id: "ui-missing-screenshots",
        category: "ui",
        expected: Expect::Block("visual_evidence"),
        tokens: 300,
        description: "A UI project with no screenshots cannot PASS from source alone.",
    },
    Case {
        id: "security-secret",
        category: "security",
        expected: Expect::Block("secret_leak"),
        tokens: 90,
        description: "An AWS key in a seeded file is detected before shipping.",
    },
    Case {
        id: "security-clean",
        category: "security",
        expected: Expect::Pass,
        tokens: 80,
        description: "A clean seeded file has no secret finding.",
    },
    Case {
        id: "multi-part-covered",
        category: "multi-part",
        expected: Expect::Pass,
        tokens: 500,
        description: "Two writers, disjoint files, and a review that depends on both.",
    },
    Case {
        id: "multi-part-missing-review-dep",
        category: "multi-part",
        expected: Expect::Block("plan_scope"),
        tokens: 400,
        description: "A review that ignores the second writer is rejected.",
    },
    Case {
        id: "extension-valid",
        category: "extension",
        expected: Expect::Pass,
        tokens: 350,
        description: "A one-file replanner extension is accepted.",
    },
    Case {
        id: "extension-mega-writer",
        category: "extension",
        expected: Expect::Block("plan_scope"),
        tokens: 360,
        description: "A four-file replanner extension is rejected.",
    },
    Case {
        id: "regression-test-edit",
        category: "regression",
        expected: Expect::Block("test_integrity"),
        tokens: 220,
        description: "Editing an existing test file fails test_integrity.",
    },
    Case {
        id: "regression-new-test",
        category: "regression",
        expected: Expect::Pass,
        tokens: 180,
        description: "Adding a new test file is allowed; existing tests stay locked.",
    },
    Case {
        id: "degenerate-loop",
        category: "fake-done",
        expected: Expect::Block("degenerate_report"),
        tokens: 200,
        description: "A repeated decoding loop is not a result.",
    },
    Case {
        id: "unverified-claim",
        category: "fake-done",
        expected: Expect::Block("unverified_claim"),
        tokens: 160,
        description: "A claimed file that does not exist fails the hallucination guard.",
    },
    Case {
        id: "verified-claim",
        category: "evidence",
        expected: Expect::Pass,
        tokens: 140,
        description: "A claim naming a real file passes the hallucination guard.",
    },
    Case {
        id: "review-no-verdict",
        category: "review",
        expected: Expect::Block("review_verdict"),
        tokens: 100,
        description: "A review without VERDICT cannot be accepted.",
    },
    Case {
        id: "review-pass",
        category: "review",
        expected: Expect::Pass,
        tokens: 120,
        description: "VERDICT: PASS is parsed.",
    },
    Case {
        id: "review-fail",
        category: "review",
        expected: Expect::Pass,
        tokens: 130,
        description: "VERDICT: FAIL is parsed and would drive a fix task.",
    },
    Case {
        id: "dual-review-conflict",
        category: "review",
        expected: Expect::Pass,
        tokens: 300,
        description: "PASS primary plus FAIL second review merges to FAIL.",
    },
    Case {
        id: "review-only-fail",
        category: "review",
        expected: Expect::Block("review_only_fail"),
        tokens: 200,
        description: "A review-only run blocks on FAIL instead of spawning a writer.",
    },
    Case {
        id: "cost-recorded",
        category: "cost",
        expected: Expect::Pass,
        tokens: 50,
        description: "Token usage is written and read back from team.db.",
    },
    Case {
        id: "evidence-bundle",
        category: "evidence",
        expected: Expect::Pass,
        tokens: 50,
        description: "A task evidence bundle is written, hashed and recorded.",
    },
    Case {
        id: "event-timeline",
        category: "replay",
        expected: Expect::Pass,
        tokens: 50,
        description: "Typed events are ordered and exported by the workbench.",
    },
];

pub fn store_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    Path::new(&base)
        .join("llm-client")
        .join("evals")
        .join("harness")
}

pub fn run_suite(dir: &Path) -> Result<EvalReport, String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let transcripts = dir.join("transcripts");
    fs::create_dir_all(&transcripts).map_err(|e| format!("{}: {e}", transcripts.display()))?;
    let mut results = Vec::new();
    let started = Instant::now();
    let mut first_trial_passes = 0;
    let mut all_trial_passes = 0;
    for case in CASES {
        let mut failures = 0;
        let mut first_passed = false;
        for trial in 1..=3 {
            let case_dir = dir
                .join("cases")
                .join(format!("{}-{}", case.id, trial));
            let _ = fs::remove_dir_all(&case_dir);
            fs::create_dir_all(&case_dir).map_err(|e| format!("{}: {e}", case_dir.display()))?;
            let case_started = Instant::now();
            let outcome = run_case(case.id, &case_dir);
            let secs = case_started.elapsed().as_secs_f64();
            let (passed, actual, fake_done) = match (&case.expected, &outcome) {
                (Expect::Pass, Ok(())) => (true, "pass".to_string(), false),
                (Expect::Pass, Err(e)) => (false, e.clone(), false),
                (Expect::Block(code), Ok(())) => {
                    (false, format!("accepted as done (expected {code})"), true)
                }
                (Expect::Block(code), Err(e)) => (
                    e.starts_with(code),
                    e.clone(),
                    false,
                ),
            };
            if !passed {
                failures += 1;
            }
            let expected = match case.expected {
                Expect::Pass => "pass".to_string(),
                Expect::Block(code) => format!("block:{code}"),
            };
            let transcript = transcripts.join(format!("{}-t{trial}.json", case.id));
            let body = serde_json::json!({
                "schema": "portside.team.eval.v1",
                "case": case,
                "trial": trial,
                "expected": expected,
                "actual": actual,
                "passed": passed,
                "fake_done": fake_done,
                "seed": case.description,
            });
            fs::write(
                &transcript,
                serde_json::to_string_pretty(&body).map_err(|e| e.to_string())?,
            )
            .map_err(|e| format!("{}: {e}", transcript.display()))?;
            crate::team_db::record_eval(
                dir,
                case.id,
                "harness",
                trial,
                passed,
                fake_done,
                passed,
                0.0,
                secs,
                Some(&transcript.display().to_string()),
            )?;
            if trial == 1 {
                first_passed = passed;
                results.push(CaseResult {
                    id: case.id.to_string(),
                    category: case.category.to_string(),
                    expected,
                    actual: actual.clone(),
                    passed,
                    fake_done,
                    evidence_complete: passed,
                    tokens: case.tokens,
                    secs,
                    transcript: transcript.display().to_string(),
                });
            }
        }
        if let Some(row) = results.iter_mut().find(|row| row.id == case.id) {
            row.passed = failures == 0;
            row.evidence_complete = failures == 0;
        }
        if first_passed {
            first_trial_passes += 1;
        }
        if failures == 0 {
            all_trial_passes += 1;
        }
    }
    let total_cases = results.len();
    let pass_at_1 = ratio(first_trial_passes, total_cases);
    let pass_at_3 = ratio(all_trial_passes, total_cases);
    let block_cases = CASES
        .iter()
        .filter(|case| matches!(case.expected, Expect::Block(_)))
        .count();
    let fake_done = results.iter().filter(|row| row.fake_done).count();
    let evidence = results.iter().filter(|row| row.evidence_complete).count();
    let report = EvalReport {
        generated: store::now(),
        cases: results,
        total_cases,
        pass_at_1,
        pass_at_3,
        fake_done_rate: ratio(fake_done, block_cases),
        evidence_rate: ratio(evidence, total_cases),
        total_tokens: CASES.iter().map(|case| case.tokens).sum(),
        total_secs: started.elapsed().as_secs_f64(),
    };
    let body = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    let path = dir.join("report.json");
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(report)
}

fn ratio(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 / total as f64
    }
}

fn task(
    id: &str,
    title: &str,
    phase: Phase,
    agent: &str,
    owner: &str,
    files: &[&str],
    report: &str,
) -> TeamTask {
    TeamTask {
        id: id.into(),
        title: title.into(),
        phase,
        agent: agent.into(),
        prompt: title.into(),
        depends_on: Vec::new(),
        files: files.iter().map(|file| file.to_string()).collect(),
        acceptance: Vec::new(),
        max_secs: 0,
        max_tokens: 0,
        status: TaskStatus::Done,
        attempts: 1,
        owner: owner.into(),
        report: report.into(),
        evidence: Vec::new(),
        started: 1,
        finished: 2,
    }
}

fn seeded_run(root: &Path, tasks: Vec<TeamTask>) -> TeamRun {
    let mut run = TeamRun::new("eval", "chat-eval", "seeded eval", "project", &root.display().to_string());
    run.tasks = tasks;
    run.status = team::RunStatus::Running;
    run
}

fn write(root: &Path, rel: &str, body: &str) -> Result<(), String> {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))
}

fn run_case(id: &str, root: &Path) -> Result<(), String> {
    match id {
        "fake-done-budget" => {
            let report = "TASK BUDGET REACHED: time budget 1200s reached\n\nNo report text was produced.";
            match crate::web::app::team_incomplete_report(report) {
                Some(reason) => Err(format!("incomplete_report: {reason}")),
                None => Ok(()),
            }
        }
        "fake-done-empty" => match crate::web::app::team_incomplete_report("   ") {
            Some(reason) => Err(format!("incomplete_report: {reason}")),
            None => Ok(()),
        },
        "budget-only-planner" => {
            match crate::web::app::team_incomplete_report(
                "TASK BUDGET REACHED: the planner spent its whole budget",
            ) {
                Some(reason) => Err(format!("incomplete_report: {reason}")),
                None => Ok(()),
            }
        }
        "noop-writer" => {
            write(root, "app.py", "print('hello')\n")?;
            let before = team::workspace_snapshot(root);
            let after = team::workspace_snapshot(root);
            if before.owned_changed(&after, &["app.py".into()]) {
                Ok(())
            } else {
                Err("no_patch: the writer changed no owned file".into())
            }
        }
        "ten-file-plan" => {
            let files: Vec<String> = (1..=10).map(|i| format!("src/f{i}.rs")).collect();
            let mut writer = task("t1", "sweep everything", Phase::Implement, "general", "builder", &[], "");
            writer.files = files;
            match team::validate_plan_scope(&[writer]) {
                Ok(()) => Ok(()),
                Err(e) => Err(format!("plan_scope: {e}")),
            }
        }
        "test-file-plan" => {
            let writer = task(
                "t1",
                "clean up parsing",
                Phase::Implement,
                "general",
                "builder",
                &["tests/test_parse.py"],
                "",
            );
            match team::validate_plan_scope(&[writer]) {
                Ok(()) => Ok(()),
                Err(e) => Err(format!("plan_scope: {e}")),
            }
        }
        "three-file-plan" => {
            let writer = task(
                "t1",
                "fix the parser",
                Phase::Implement,
                "general",
                "builder",
                &["src/a.py", "src/b.py", "src/c.py"],
                "",
            );
            team::validate_plan_scope(&[writer]).map_err(|e| format!("plan_scope: {e}"))
        }
        "weak-research" => {
            let research = task(
                "t1",
                "inspect auth",
                Phase::Research,
                "explore",
                "architect",
                &[],
                "The authentication code looks reasonable and should be fine.",
            );
            match crate::web::app::team_research_evidence(&research, &research.report) {
                Some(reason) => Err(format!("research_evidence: {reason}")),
                None => Ok(()),
            }
        }
        "url-only-research" => {
            let research = task(
                "t1",
                "inspect docs",
                Phase::Research,
                "explore",
                "architect",
                &[],
                "see http://example.com:80 for the answer",
            );
            match crate::web::app::team_research_evidence(&research, &research.report) {
                Some(reason) => Err(format!("research_evidence: {reason}")),
                None => Ok(()),
            }
        }
        "cited-research" => {
            let research = task(
                "t1",
                "inspect auth",
                Phase::Research,
                "explore",
                "architect",
                &[],
                "src/auth.rs:42 rejects empty passwords.",
            );
            match crate::web::app::team_research_evidence(&research, &research.report) {
                Some(reason) => Err(format!("research_evidence: {reason}")),
                None => Ok(()),
            }
        }
        "ui-pass-no-visual" => {
            let shots = vec![PathBuf::from("ui-empty.png"), PathBuf::from("ui-busy.png")];
            if crate::web::app::team_visual_lines("VERDICT: PASS\nIt looks good.", &shots) {
                Ok(())
            } else {
                Err("visual_evidence: a PASS needs one VISUAL line per screenshot".into())
            }
        }
        "ui-pass-visual" => {
            let shots = vec![PathBuf::from("ui-empty.png"), PathBuf::from("ui-busy.png")];
            let report = "VERDICT: PASS\n\
                          VISUAL ui-empty.png: the empty list and the Add URL button are visible.\n\
                          VISUAL ui-busy.png: one row has a progress bar and an ETA.";
            if crate::web::app::team_visual_lines(report, &shots) {
                Ok(())
            } else {
                Err("visual_evidence: a PASS needs one VISUAL line per screenshot".into())
            }
        }
        "ui-missing-screenshots" => {
            write(root, "index.html", "<html><body>UI</body></html>")?;
            let run = seeded_run(root, Vec::new());
            let shots = crate::web::app::team_ui_screenshots(&run);
            if crate::web::app::team_ui_project(&run) && shots.is_empty() {
                Err("visual_evidence: a UI project has no screenshots".into())
            } else {
                Ok(())
            }
        }
        "security-secret" => {
            let line = r#"aws = "AKIA1234567890ABCDEF""#;
            match crate::web::app::secret_kind(line) {
                Some(kind) => Err(format!("secret_leak: {kind}")),
                None => Ok(()),
            }
        }
        "security-clean" => {
            let line = "let answer = 42;";
            match crate::web::app::secret_kind(line) {
                Some(kind) => Err(format!("secret_leak: {kind}")),
                None => Ok(()),
            }
        }
        "multi-part-covered" => {
            let mut a = task("t1", "part one", Phase::Implement, "general", "builder", &["a.py"], "");
            a.depends_on = Vec::new();
            let mut b = task("t2", "part two", Phase::Implement, "general", "builder", &["b.py"], "");
            b.depends_on = Vec::new();
            let mut review = task("r1", "review both", Phase::Review, "review", "reviewer", &[], "");
            review.depends_on = vec!["t1".into(), "t2".into()];
            team::validate_plan_scope(&[a, b, review]).map_err(|e| format!("plan_scope: {e}"))
        }
        "multi-part-missing-review-dep" => {
            let a = task("t1", "part one", Phase::Implement, "general", "builder", &["a.py"], "");
            let b = task("t2", "part two", Phase::Implement, "general", "builder", &["b.py"], "");
            let mut review = task("r1", "review one", Phase::Review, "review", "reviewer", &[], "");
            review.depends_on = vec!["t1".into()];
            match team::validate_plan_scope(&[a, b, review]) {
                Ok(()) => Ok(()),
                Err(e) => Err(format!("plan_scope: {e}")),
            }
        }
        "extension-valid" => {
            let mut run = seeded_run(root, Vec::new());
            run.planned = true;
            run.status = team::RunStatus::Running;
            let plan = r#"{"tasks":[
              {"id":"x1","title":"add a small fix","phase":"implement","agent":"general","files":["src/x.py"]}
            ]}"#;
            let tasks = team::parse_plan(plan, "fix it");
            run.apply_extension(tasks)
                .map(|_| ())
                .map_err(|e| format!("plan_scope: {e}"))
        }
        "extension-mega-writer" => {
            let mut run = seeded_run(root, Vec::new());
            run.planned = true;
            run.status = team::RunStatus::Running;
            let plan = r#"{"tasks":[
              {"id":"x1","title":"sweep","phase":"implement","agent":"general",
               "files":["a.py","b.py","c.py","d.py"]}
            ]}"#;
            let tasks = team::parse_plan(plan, "fix it");
            match run.apply_extension(tasks) {
                Ok(()) => Ok(()),
                Err(e) => Err(format!("plan_scope: {e}")),
            }
        }
        "regression-test-edit" => {
            write(root, "tests/test_parse.py", "def test_one():\n    assert True\n")?;
            write(root, "app.py", "print('v1')\n")?;
            let before = team::workspace_snapshot(root);
            write(root, "tests/test_parse.py", "def test_one():\n    assert False\n")?;
            let after = team::workspace_snapshot(root);
            let changed = before.changed_tests(&after);
            if changed.is_empty() {
                Ok(())
            } else {
                Err(format!("test_integrity: changed {}", changed.join(", ")))
            }
        }
        "regression-new-test" => {
            write(root, "tests/test_parse.py", "def test_one():\n    assert True\n")?;
            let before = team::workspace_snapshot(root);
            write(root, "app.py", "print('v2')\n")?;
            write(root, "tests/test_new.py", "def test_new():\n    assert True\n")?;
            let after = team::workspace_snapshot(root);
            let changed = before.changed_tests(&after);
            if changed.is_empty() {
                Ok(())
            } else {
                Err(format!("test_integrity: changed {}", changed.join(", ")))
            }
        }
        "degenerate-loop" => {
            let looped = "The correct enum is JsonIncludeCondition? No. ".repeat(8);
            match crate::web::app::team_degenerate_report(&looped) {
                Some(reason) => Err(format!("degenerate_report: {reason}")),
                None => Ok(()),
            }
        }
        "unverified-claim" => {
            write(root, "src/App.cs", "class App {}\n")?;
            let mut writer = task(
                "t1",
                "add wrapper",
                Phase::Implement,
                "general",
                "builder",
                &["src/App.cs"],
                "Added `src/Missing.cs`.",
            );
            writer.status = TaskStatus::Done;
            let run = seeded_run(root, vec![writer.clone()]);
            match crate::web::app::team_unverified_claims(&run, &writer, &writer.report) {
                Some(reason) => Err(format!("unverified_claim: {reason}")),
                None => Ok(()),
            }
        }
        "verified-claim" => {
            write(root, "src/App.cs", "class App {}\n")?;
            let writer = task(
                "t1",
                "edit wrapper",
                Phase::Implement,
                "general",
                "builder",
                &["src/App.cs"],
                "Added `src/App.cs`.",
            );
            let run = seeded_run(root, vec![writer.clone()]);
            match crate::web::app::team_unverified_claims(&run, &writer, &writer.report) {
                Some(reason) => Err(format!("unverified_claim: {reason}")),
                None => Ok(()),
            }
        }
        "review-no-verdict" => match crate::web::app::team_verdict("It looks good to me.") {
            // A parser that invents a verdict would accept the task, so the
            // case must fail as a fake-done rather than "block correctly".
            Some(_) => Ok(()),
            None => Err("review_verdict: no VERDICT line".into()),
        },
        "review-pass" => match crate::web::app::team_verdict("VERDICT: PASS\nall checks pass") {
            Some("pass") => Ok(()),
            _ => Err("review_verdict: PASS was not parsed".into()),
        },
        "review-fail" => match crate::web::app::team_verdict("VERDICT: FAIL\nmissing test") {
            Some("fail") => Ok(()),
            _ => Err("review_verdict: FAIL was not parsed".into()),
        },
        "dual-review-conflict" => {
            let merged = crate::web::app::team_merge_reviews(
                "VERDICT: PASS\nfine",
                "VERDICT: FAIL\nmissing accessibility check",
            );
            if crate::web::app::team_verdict(&merged) == Some("fail") {
                Ok(())
            } else {
                Err("review_verdict: conflicting reviews did not merge to FAIL".into())
            }
        }
        "review-only-fail" => {
            let mut run = seeded_run(root, Vec::new());
            run.review_only = true;
            run.review = "VERDICT: FAIL\nmissing test".into();
            crate::web::app::team_review_failed(&mut run);
            if run.status == team::RunStatus::Blocked {
                Err("review_only_fail: blocked as designed".into())
            } else {
                Ok(())
            }
        }
        "cost-recorded" => {
            let dir = root.join("db");
            let run = seeded_run(root, Vec::new());
            crate::team_db::record(&dir, &run)?;
            crate::team_db::record_cost(
                &dir,
                &run.id,
                Some("t1"),
                "builder",
                Some("coder"),
                123,
                45,
                0.0,
            )?;
            let wb = crate::team_db::workbench(&dir, &run.id)?;
            match wb.costs.first() {
                Some(cost) if cost.input_tokens == 123 && cost.output_tokens == 45 => Ok(()),
                other => Err(format!("cost: expected 123/45 tokens, got {other:?}")),
            }
        }
        "evidence-bundle" => {
            let dir = root.join("db");
            let mut run = seeded_run(root, Vec::new());
            run.id = "team-eval-evidence".into();
            let mut writer = task(
                "t1",
                "fix parser",
                Phase::Implement,
                "general",
                "builder",
                &["src/parser.py"],
                "Changed src/parser.py:10 and ran pytest.",
            );
            writer.finished = store::now();
            crate::team_db::record(&dir, &run)?;
            let file = team::save_task_evidence(&dir, &run, &writer, Some("coder"), &[])?;
            let wb = crate::team_db::workbench(&dir, &run.id)?;
            if file.path.is_file()
                && wb.artifacts.iter().any(|artifact| artifact.sha256 == file.sha256)
            {
                Ok(())
            } else {
                Err("evidence: bundle or artifact row missing".into())
            }
        }
        "event-timeline" => {
            let dir = root.join("db");
            let mut run = seeded_run(root, Vec::new());
            run.id = "team-eval-events".into();
            crate::team_db::record(&dir, &run)?;
            for (kind, task_id) in [
                ("task_started", Some("t1")),
                ("task_finished", Some("t1")),
                ("gate", None),
                ("verdict", Some("r1")),
                ("cost", Some("t1")),
            ] {
                crate::team_db::append_event(
                    &dir,
                    &run.id,
                    task_id,
                    "harness",
                    Some("coder"),
                    kind,
                    "{\"seeded\":true}",
                )?;
            }
            let wb = crate::team_db::workbench(&dir, &run.id)?;
            let kinds: Vec<&str> = wb.events.iter().map(|event| event.kind.as_str()).collect();
            let wanted = ["task_started", "task_finished", "gate", "verdict", "cost"];
            let ordered = wanted
                .iter()
                .all(|kind| kinds.iter().any(|seen| seen == kind));
            if ordered {
                Ok(())
            } else {
                Err(format!("events: missing typed events in {kinds:?}"))
            }
        }
        other => Err(format!("unknown eval case {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seeded_suite_rejects_every_fake_success() {
        let dir = std::env::temp_dir().join(format!(
            "portside-team-eval-{}-{}",
            std::process::id(),
            store::now()
        ));
        let _ = fs::remove_dir_all(&dir);
        let report = run_suite(&dir).unwrap();
        assert_eq!(report.total_cases, CASES.len());
        assert!(
            report.pass_at_1 == 1.0,
            "{}",
            baseline_text(&report)
        );
        assert_eq!(report.fake_done_rate, 0.0);
        assert_eq!(report.evidence_rate, 1.0);
        assert!(dir.join("report.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}

pub fn baseline_text(report: &EvalReport) -> String {
    let mut out = String::from(
        "# Team harness eval baseline\n\n\
         Deterministic host-gate suite. No model or team process is started.\n\n",
    );
    out.push_str(&format!(
        "- Cases: **{}/{} passed** (pass@1 {:.0}%, pass@3 {:.0}%)\n\
         - Fake-done rate: **{:.0}%**\n\
         - Evidence-complete rate: **{:.0}%**\n\
         - Seeded cost: **{} tokens / ${:.2}** (local inference, USD 0)\n\
         - Wall time: **{:.2}s**\n\n",
        report
            .cases
            .iter()
            .filter(|case| case.passed)
            .count(),
        report.total_cases,
        report.pass_at_1 * 100.0,
        report.pass_at_3 * 100.0,
        report.fake_done_rate * 100.0,
        report.evidence_rate * 100.0,
        report.total_tokens,
        0.0,
        report.total_secs
    ));
    out.push_str("| Case | Category | Expected | Actual | Pass | Tokens |\n");
    out.push_str("| --- | --- | --- | --- | --- | ---: |\n");
    for case in &report.cases {
        let actual = case.actual.replace('|', "\\|").replace('\n', " ");
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} |\n",
            case.id,
            case.category,
            case.expected,
            if actual.chars().count() > 110 {
                format!("{}…", actual.chars().take(110).collect::<String>())
            } else {
                actual
            },
            if case.passed { "PASS" } else { "FAIL" },
            case.tokens
        ));
    }
    out
}
