//! Phase 0 team memory substrate.
//!
//! The JSON run files remain the compatibility export, but every save also
//! records the run, its tasks, and an append-only state event in `team.db`.
//! The normalized rows are what the UI, evals, and a future `search_memory`
//! tool can query; the full `TeamRun` JSON stays in `runs.payload` so a load
//! round-trips without a lossy mapping.
//!
//! SQLite is embedded (rusqlite `bundled`): no server, no install, one file
//! beside the run JSON. A database failure must never lose the JSON run, so
//! `team::save_at` treats the record as best-effort until the readers move
//! over. `load_at`/`list_at` already prefer the database and fall back to the
//! JSON and its `.bak`.

#![allow(dead_code)] // Phase 0 store API is ahead of its UI/eval callers.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::team::{self, TeamRun};

pub const DB_FILE: &str = "team.db";

pub fn path(dir: &Path) -> PathBuf {
    dir.join(DB_FILE)
}

fn open(dir: &Path) -> Result<Connection, String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = path(dir);
    let conn = Connection::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
        .map_err(|e| format!("{}: {e}", path.display()))?;
    init_schema(&conn)?;
    Ok(conn)
}

fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        r#"
        create table if not exists meta (
          key text primary key,
          value text not null
        );

        create table if not exists runs (
          id text primary key,
          project text not null,
          chat text not null default '',
          goal text not null,
          preset text not null default '',
          status text not null,
          workspace text not null default '',
          created integer not null,
          updated integer not null,
          payload text not null
        );

        create table if not exists tasks (
          run_id text not null,
          id text not null,
          title text not null,
          phase text not null,
          agent text not null,
          owner text not null,
          status text not null,
          files text not null,
          acceptance text not null,
          payload text not null,
          primary key (run_id, id)
        );

        create table if not exists events (
          id integer primary key autoincrement,
          run_id text not null,
          task_id text,
          ts integer not null,
          actor text not null,
          model text,
          kind text not null,
          payload text not null,
          payload_sha256 text not null
        );

        create table if not exists artifacts (
          run_id text not null,
          task_id text,
          path text not null,
          sha256 text not null,
          kind text not null,
          bytes integer not null,
          created integer not null,
          primary key (run_id, path, sha256)
        );

        create table if not exists verdicts (
          id integer primary key autoincrement,
          run_id text not null,
          task_id text,
          reviewer text not null,
          model text,
          verdict text not null,
          findings text not null,
          evidence_sha256 text,
          ts integer not null
        );

        create table if not exists costs (
          id integer primary key autoincrement,
          run_id text not null,
          task_id text,
          role text not null,
          model text,
          input_tokens integer not null default 0,
          output_tokens integer not null default 0,
          usd real not null default 0.0,
          ts integer not null
        );

        create table if not exists evals (
          task text not null,
          run_id text not null,
          trial integer not null,
          pass integer not null,
          fake_done integer not null,
          evidence_complete integer not null,
          cost_usd real not null default 0.0,
          secs real not null default 0.0,
          transcript_path text,
          ts integer not null,
          primary key (task, run_id, trial)
        );

        create table if not exists leases (
          run_id text primary key,
          owner text not null,
          acquired integer not null,
          expires integer not null
        );
        "#,
    )
    .map_err(|e| format!("team.db schema: {e}"))?;

    // FTS5 is optional: an older bundled SQLite without it must not break the
    // state store. search_memory returns empty if the table is unavailable.
    let _ = conn.execute_batch(
        "create virtual table if not exists memory_fts using fts5(run_id, path, text);",
    );
    Ok(())
}

/// Record one run and append a state event. Also imports any pre-existing JSON
/// runs once, so a project that predates team.db keeps its history.
pub fn record(dir: &Path, run: &TeamRun) -> Result<(), String> {
    let conn = open(dir)?;
    import_existing(&conn, dir)?;
    record_one(&conn, run, true)
}

fn record_one(conn: &Connection, run: &TeamRun, append_state: bool) -> Result<(), String> {
    let payload = serde_json::to_string(run).map_err(|e| e.to_string())?;
    let status = team::run_status_name(run.status);
    conn.execute(
        "insert into runs
           (id, project, chat, goal, preset, status, workspace, created, updated, payload)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         on conflict(id) do update set
           project=excluded.project,
           chat=excluded.chat,
           goal=excluded.goal,
           preset=excluded.preset,
           status=excluded.status,
           workspace=excluded.workspace,
           created=excluded.created,
           updated=excluded.updated,
           payload=excluded.payload",
        params![
            run.id,
            run.project,
            run.chat,
            run.goal,
            run.preset,
            status,
            run.workspace,
            run.created,
            run.updated,
            payload
        ],
    )
    .map_err(|e| format!("team.db runs: {e}"))?;

    // Tasks are a small set per run; replacing them keeps the normalized rows
    // in lock-step with the JSON payload without a diff algorithm.
    conn.execute("delete from tasks where run_id=?1", params![run.id])
        .map_err(|e| format!("team.db tasks: {e}"))?;
    for task in &run.tasks {
        let task_payload = serde_json::to_string(task).map_err(|e| e.to_string())?;
        let files = serde_json::to_string(&task.files).map_err(|e| e.to_string())?;
        let acceptance = serde_json::to_string(&task.acceptance).map_err(|e| e.to_string())?;
        conn.execute(
            "insert into tasks
               (run_id, id, title, phase, agent, owner, status, files, acceptance, payload)
             values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                run.id,
                task.id,
                task.title,
                team::phase_name(task.phase),
                task.agent,
                task.owner,
                team::task_status_name(task.status),
                files,
                acceptance,
                task_payload
            ],
        )
        .map_err(|e| format!("team.db task {}: {e}", task.id))?;
    }

    if append_state {
        append_event_conn(conn, &run.id, None, "harness", None, "state", &payload)?;
    }

    // Natural-language recall is for decisions and reports, not code search.
    // Rebuild this run's slice each save; FTS is derived and disposable.
    let _ = conn.execute("delete from memory_fts where run_id=?1", params![run.id]);
    let mut rows: Vec<(String, String)> = vec![(
        format!("run:{}/goal", run.id),
        run.goal.clone(),
    )];
    for task in &run.tasks {
        if !task.report.trim().is_empty() {
            rows.push((
                format!("run:{}/task:{}", run.id, task.id),
                format!("{} {}\n{}", task.title, team::phase_name(task.phase), task.report),
            ));
        }
    }
    for entry in &run.board {
        rows.push((
            format!("run:{}/board:{}", run.id, entry.task),
            entry.summary.clone(),
        ));
    }
    for (path, text) in rows {
        let _ = conn.execute(
            "insert into memory_fts (run_id, path, text) values (?1, ?2, ?3)",
            params![run.id, path, text],
        );
    }
    Ok(())
}

fn import_existing(conn: &Connection, dir: &Path) -> Result<(), String> {
    let done: Option<String> = conn
        .query_row(
            "select value from meta where key='json_imported'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("team.db meta: {e}"))?;
    if done.as_deref() == Some("1") {
        return Ok(());
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") || name.ends_with(".tmp") || name.ends_with(".bak") {
                continue;
            }
            let Ok(body) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(run) = serde_json::from_str::<TeamRun>(body.trim_start_matches('\u{feff}'))
            else {
                continue;
            };
            let _ = record_one(conn, &run, false);
        }
    }
    conn.execute(
        "insert into meta (key, value) values ('json_imported', '1')
         on conflict(key) do update set value=excluded.value",
        [],
    )
    .map_err(|e| format!("team.db meta: {e}"))?;
    Ok(())
}

/// Import pre-existing JSON runs without waiting for the first save. `list_at`
/// calls this once when a project has no team.db yet.
pub fn import_dir(dir: &Path) -> Result<(), String> {
    let conn = open(dir)?;
    import_existing(&conn, dir)
}

pub fn load_run(dir: &Path, id: &str) -> Result<Option<TeamRun>, String> {
    let conn = open(dir)?;
    let payload: Option<String> = conn
        .query_row("select payload from runs where id=?1", params![id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| format!("team.db load {id}: {e}"))?;
    let Some(payload) = payload else {
        return Ok(None);
    };
    serde_json::from_str(&payload)
        .map(Some)
        .map_err(|e| format!("team.db payload {id}: {e}"))
}

pub fn list_runs(dir: &Path) -> Result<Vec<TeamRun>, String> {
    if !path(dir).is_file() {
        return Ok(Vec::new());
    }
    let conn = open(dir)?;
    let mut stmt = conn
        .prepare("select payload from runs order by created asc, id asc")
        .map_err(|e| format!("team.db list: {e}"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("team.db list: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        let payload = row.map_err(|e| format!("team.db list: {e}"))?;
        if let Ok(run) = serde_json::from_str::<TeamRun>(&payload) {
            out.push(run);
        }
    }
    Ok(out)
}

pub fn delete_run(dir: &Path, id: &str) -> Result<(), String> {
    if !path(dir).is_file() {
        return Ok(());
    }
    let conn = open(dir)?;
    conn.execute("delete from tasks where run_id=?1", params![id])
        .map_err(|e| format!("team.db delete tasks: {e}"))?;
    conn.execute("delete from runs where id=?1", params![id])
        .map_err(|e| format!("team.db delete run: {e}"))?;
    let _ = conn.execute("delete from memory_fts where run_id=?1", params![id]);
    Ok(())
}

fn append_event_conn(
    conn: &Connection,
    run_id: &str,
    task_id: Option<&str>,
    actor: &str,
    model: Option<&str>,
    kind: &str,
    payload: &str,
) -> Result<(), String> {
    let hash = sha256_hex(payload);
    conn.execute(
        "insert into events
           (run_id, task_id, ts, actor, model, kind, payload, payload_sha256)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            run_id,
            task_id,
            crate::store::now(),
            actor,
            model,
            kind,
            payload,
            hash
        ],
    )
    .map_err(|e| format!("team.db event: {e}"))?;
    Ok(())
}

pub fn append_event(
    dir: &Path,
    run_id: &str,
    task_id: Option<&str>,
    actor: &str,
    model: Option<&str>,
    kind: &str,
    payload: &str,
) -> Result<(), String> {
    let conn = open(dir)?;
    append_event_conn(&conn, run_id, task_id, actor, model, kind, payload)
}

pub fn record_artifact(
    dir: &Path,
    run_id: &str,
    task_id: Option<&str>,
    path: &Path,
    kind: &str,
) -> Result<(String, u64), String> {
    let body = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hash = sha256_hex_bytes(&body);
    let conn = open(dir)?;
    conn.execute(
        "insert or replace into artifacts
           (run_id, task_id, path, sha256, kind, bytes, created)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            run_id,
            task_id,
            path.to_string_lossy().to_string(),
            hash,
            kind,
            body.len() as i64,
            crate::store::now()
        ],
    )
    .map_err(|e| format!("team.db artifact: {e}"))?;
    Ok((hash, body.len() as u64))
}

/// Append-only session events can be queried by the UI/eval harness later.
pub fn search_memory(dir: &Path, query: &str, limit: usize) -> Result<Vec<(String, String)>, String> {
    if !path(dir).is_file() {
        return Ok(Vec::new());
    }
    let conn = open(dir)?;
    let mut stmt = match conn.prepare(
        "select path, text from memory_fts where memory_fts match ?1 order by rank limit ?2",
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Ok(Vec::new()),
    };
    let rows = stmt
        .query_map(params![query, limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| format!("team.db search: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("team.db search: {e}"))?);
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize)]
pub struct EventRow {
    pub id: i64,
    pub task_id: Option<String>,
    pub ts: u64,
    pub actor: String,
    pub model: Option<String>,
    pub kind: String,
    pub payload: String,
    pub payload_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ArtifactRow {
    pub task_id: Option<String>,
    pub path: String,
    pub sha256: String,
    pub kind: String,
    pub bytes: u64,
    pub created: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct VerdictRow {
    pub id: i64,
    pub task_id: Option<String>,
    pub reviewer: String,
    pub model: Option<String>,
    pub verdict: String,
    pub findings: String,
    pub evidence_sha256: Option<String>,
    pub ts: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CostRow {
    pub id: i64,
    pub task_id: Option<String>,
    pub role: String,
    pub model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub usd: f64,
    pub ts: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvalRow {
    pub task: String,
    pub run_id: String,
    pub trial: u32,
    pub pass: bool,
    pub fake_done: bool,
    pub evidence_complete: bool,
    pub cost_usd: f64,
    pub secs: f64,
    pub transcript_path: Option<String>,
    pub ts: u64,
}

/// Everything the Team workbench needs, read from the durable rows rather
/// than the conversation. The run payload supplies the current task graph; the
/// event/artifact/verdict/cost rows supply the audit trail.
#[derive(Clone, Debug, Serialize)]
pub struct Workbench {
    pub run: TeamRun,
    pub events: Vec<EventRow>,
    pub artifacts: Vec<ArtifactRow>,
    pub verdicts: Vec<VerdictRow>,
    pub costs: Vec<CostRow>,
    pub evals: Vec<EvalRow>,
}

/// Recent typed activity for the live Mission Control stage. State saves are
/// excluded: they are large payloads and the stage already has the task graph.
pub fn recent_activity(dir: &Path, run_id: &str, limit: usize) -> Result<Vec<EventRow>, String> {
    if !path(dir).is_file() {
        return Ok(Vec::new());
    }
    let conn = open(dir)?;
    let mut stmt = conn
        .prepare(
            "select id, task_id, ts, actor, model, kind, payload, payload_sha256
             from events
             where run_id=?1 and kind <> 'state'
             order by id desc limit ?2",
        )
        .map_err(|e| format!("team.db activity: {e}"))?;
    let rows = stmt
        .query_map(params![run_id, limit as i64], |row| {
            Ok(EventRow {
                id: row.get(0)?,
                task_id: row.get(1)?,
                ts: row.get(2)?,
                actor: row.get(3)?,
                model: row.get(4)?,
                kind: row.get(5)?,
                payload: row.get(6)?,
                payload_sha256: row.get(7)?,
            })
        })
        .map_err(|e| format!("team.db activity: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("team.db activity: {e}"))?);
    }
    out.reverse();
    Ok(out)
}

/// Chronological typed events for one task. The task drawer uses this instead
/// of loading the whole run's event log.
pub fn task_events(
    dir: &Path,
    run_id: &str,
    task_id: &str,
    limit: usize,
) -> Result<Vec<EventRow>, String> {
    if !path(dir).is_file() {
        return Ok(Vec::new());
    }
    let conn = open(dir)?;
    let mut stmt = conn
        .prepare(
            "select id, task_id, ts, actor, model, kind, payload, payload_sha256
             from events
             where run_id=?1 and task_id=?2 and kind <> 'state'
             order by id desc limit ?3",
        )
        .map_err(|e| format!("team.db task events: {e}"))?;
    let rows = stmt
        .query_map(params![run_id, task_id, limit as i64], |row| {
            Ok(EventRow {
                id: row.get(0)?,
                task_id: row.get(1)?,
                ts: row.get(2)?,
                actor: row.get(3)?,
                model: row.get(4)?,
                kind: row.get(5)?,
                payload: row.get(6)?,
                payload_sha256: row.get(7)?,
            })
        })
        .map_err(|e| format!("team.db task events: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("team.db task events: {e}"))?);
    }
    out.reverse();
    Ok(out)
}

pub fn workbench(dir: &Path, run_id: &str) -> Result<Workbench, String> {
    let run = load_run(dir, run_id)?
        .ok_or_else(|| format!("team run {run_id} is not in team.db"))?;
    let conn = open(dir)?;

    let mut stmt = conn
        .prepare(
            "select id, task_id, ts, actor, model, kind, payload, payload_sha256
             from events where run_id=?1 order by id asc",
        )
        .map_err(|e| format!("team.db workbench events: {e}"))?;
    let events = stmt
        .query_map(params![run_id], |row| {
            Ok(EventRow {
                id: row.get(0)?,
                task_id: row.get(1)?,
                ts: row.get(2)?,
                actor: row.get(3)?,
                model: row.get(4)?,
                kind: row.get(5)?,
                payload: row.get(6)?,
                payload_sha256: row.get(7)?,
            })
        })
        .map_err(|e| format!("team.db workbench events: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("team.db workbench events: {e}"))?;

    let mut stmt = conn
        .prepare(
            "select task_id, path, sha256, kind, bytes, created
             from artifacts where run_id=?1 order by created asc, path asc",
        )
        .map_err(|e| format!("team.db workbench artifacts: {e}"))?;
    let artifacts = stmt
        .query_map(params![run_id], |row| {
            Ok(ArtifactRow {
                task_id: row.get(0)?,
                path: row.get(1)?,
                sha256: row.get(2)?,
                kind: row.get(3)?,
                bytes: row.get::<_, i64>(4)? as u64,
                created: row.get(5)?,
            })
        })
        .map_err(|e| format!("team.db workbench artifacts: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("team.db workbench artifacts: {e}"))?;

    let mut stmt = conn
        .prepare(
            "select id, task_id, reviewer, model, verdict, findings, evidence_sha256, ts
             from verdicts where run_id=?1 order by id asc",
        )
        .map_err(|e| format!("team.db workbench verdicts: {e}"))?;
    let verdicts = stmt
        .query_map(params![run_id], |row| {
            Ok(VerdictRow {
                id: row.get(0)?,
                task_id: row.get(1)?,
                reviewer: row.get(2)?,
                model: row.get(3)?,
                verdict: row.get(4)?,
                findings: row.get(5)?,
                evidence_sha256: row.get(6)?,
                ts: row.get(7)?,
            })
        })
        .map_err(|e| format!("team.db workbench verdicts: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("team.db workbench verdicts: {e}"))?;

    let mut stmt = conn
        .prepare(
            "select id, task_id, role, model, input_tokens, output_tokens, usd, ts
             from costs where run_id=?1 order by id asc",
        )
        .map_err(|e| format!("team.db workbench costs: {e}"))?;
    let costs = stmt
        .query_map(params![run_id], |row| {
            Ok(CostRow {
                id: row.get(0)?,
                task_id: row.get(1)?,
                role: row.get(2)?,
                model: row.get(3)?,
                input_tokens: row.get::<_, i64>(4)? as u64,
                output_tokens: row.get::<_, i64>(5)? as u64,
                usd: row.get(6)?,
                ts: row.get(7)?,
            })
        })
        .map_err(|e| format!("team.db workbench costs: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("team.db workbench costs: {e}"))?;

    let mut stmt = conn
        .prepare(
            "select task, run_id, trial, pass, fake_done, evidence_complete, cost_usd,
                    secs, transcript_path, ts
             from evals where run_id=?1 order by task asc, trial asc",
        )
        .map_err(|e| format!("team.db workbench evals: {e}"))?;
    let evals = stmt
        .query_map(params![run_id], |row| {
            Ok(EvalRow {
                task: row.get(0)?,
                run_id: row.get(1)?,
                trial: row.get::<_, i64>(2)? as u32,
                pass: row.get::<_, i64>(3)? != 0,
                fake_done: row.get::<_, i64>(4)? != 0,
                evidence_complete: row.get::<_, i64>(5)? != 0,
                cost_usd: row.get(6)?,
                secs: row.get(7)?,
                transcript_path: row.get(8)?,
                ts: row.get(9)?,
            })
        })
        .map_err(|e| format!("team.db workbench evals: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("team.db workbench evals: {e}"))?;

    Ok(Workbench {
        run,
        events,
        artifacts,
        verdicts,
        costs,
        evals,
    })
}

/// A portable JSON bundle for the workbench: run, audit trail, verdicts, costs
/// and eval rows. Screenshot/evidence files stay where they are and are named
/// by their content-addressed artifact rows.
pub fn export_bundle(dir: &Path, run_id: &str) -> Result<PathBuf, String> {
    if run_id.is_empty()
        || run_id.len() > 80
        || !run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid team id".into());
    }
    let bundle = workbench(dir, run_id)?;
    let body = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
    let exports = dir.join("exports");
    fs::create_dir_all(&exports).map_err(|e| format!("{}: {e}", exports.display()))?;
    let path = exports.join(format!("{run_id}-workbench.json"));
    let tmp = exports.join(format!("{run_id}-workbench.json.tmp"));
    fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// One writer lease per run. The GUI and the headless CLI are separate
/// processes; without this the second one can overwrite the first's JSON
/// state. A stale lease expires after `ttl_secs`; the owner renews it while
/// the runner is alive.
pub struct Lease {
    dir: PathBuf,
    run_id: String,
    owner: String,
}

impl Lease {
    pub fn renew(&self, ttl_secs: u64) -> bool {
        renew_lease(&self.dir, &self.run_id, &self.owner, ttl_secs).unwrap_or(false)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let _ = release_lease(&self.dir, &self.run_id, &self.owner);
    }
}

fn lease_error(conn: &Connection, run_id: &str) -> String {
    let existing: Option<(String, u64)> = conn
        .query_row(
            "select owner, expires from leases where run_id=?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    match existing {
        Some((owner, expires)) => {
            format!("run {run_id} is already leased by {owner} until {expires}")
        }
        None => format!("run {run_id} could not acquire the write lease"),
    }
}

pub fn try_lease(
    dir: &Path,
    run_id: &str,
    owner: &str,
    ttl_secs: u64,
) -> Result<Lease, String> {
    let conn = open(dir)?;
    let now = crate::store::now();
    // One statement, so two processes cannot both pass a check and then both
    // insert. A live foreign lease makes the update's WHERE false and changes
    // zero rows.
    let changed = conn
        .execute(
            "insert into leases (run_id, owner, acquired, expires)
             values (?1, ?2, ?3, ?4)
             on conflict(run_id) do update set
               owner=excluded.owner,
               acquired=excluded.acquired,
               expires=excluded.expires
             where leases.owner = ?2 or leases.expires <= ?3",
            params![run_id, owner, now, now.saturating_add(ttl_secs)],
        )
        .map_err(|e| format!("team.db lease: {e}"))?;
    if changed == 0 {
        return Err(lease_error(&conn, run_id));
    }
    Ok(Lease {
        dir: dir.to_path_buf(),
        run_id: run_id.to_string(),
        owner: owner.to_string(),
    })
}

/// A write guard for a short GUI mutation. If this process already owns the
/// run's lease (the normal case while the runner is live), the guard does not
/// release it on drop. If the run is idle, the guard takes and releases the
/// lease around the mutation.
pub struct WriteGuard {
    dir: PathBuf,
    run_id: String,
    owner: String,
    release: bool,
}

impl WriteGuard {
    pub fn releases_on_drop(&self) -> bool {
        self.release
    }
}

impl Drop for WriteGuard {
    fn drop(&mut self) {
        if self.release {
            let _ = release_lease(&self.dir, &self.run_id, &self.owner);
        }
    }
}

pub fn guard_write(
    dir: &Path,
    run_id: &str,
    owner: &str,
    ttl_secs: u64,
) -> Result<WriteGuard, String> {
    let conn = open(dir)?;
    let now = crate::store::now();
    let existing: Option<(String, u64)> = conn
        .query_row(
            "select owner, expires from leases where run_id=?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| format!("team.db lease: {e}"))?;
    let release = match &existing {
        Some((holder, expires)) if holder == owner && *expires > now => false,
        _ => true,
    };
    let changed = conn
        .execute(
            "insert into leases (run_id, owner, acquired, expires)
             values (?1, ?2, ?3, ?4)
             on conflict(run_id) do update set
               owner=excluded.owner,
               acquired=excluded.acquired,
               expires=excluded.expires
             where leases.owner = ?2 or leases.expires <= ?3",
            params![run_id, owner, now, now.saturating_add(ttl_secs)],
        )
        .map_err(|e| format!("team.db lease: {e}"))?;
    if changed == 0 {
        return Err(lease_error(&conn, run_id));
    }
    Ok(WriteGuard {
        dir: dir.to_path_buf(),
        run_id: run_id.to_string(),
        owner: owner.to_string(),
        release,
    })
}

pub fn renew_lease(dir: &Path, run_id: &str, owner: &str, ttl_secs: u64) -> Result<bool, String> {
    let conn = open(dir)?;
    let now = crate::store::now();
    let changed = conn
        .execute(
            "update leases set expires=?1 where run_id=?2 and owner=?3",
            params![now.saturating_add(ttl_secs), run_id, owner],
        )
        .map_err(|e| format!("team.db lease renew: {e}"))?;
    Ok(changed > 0)
}

pub fn release_lease(dir: &Path, run_id: &str, owner: &str) -> Result<(), String> {
    if !path(dir).is_file() {
        return Ok(());
    }
    let conn = open(dir)?;
    conn.execute(
        "delete from leases where run_id=?1 and owner=?2",
        params![run_id, owner],
    )
    .map_err(|e| format!("team.db lease release: {e}"))?;
    Ok(())
}

pub fn lease_holder(dir: &Path, run_id: &str) -> Option<(String, u64)> {
    if !path(dir).is_file() {
        return None;
    }
    let conn = open(dir).ok()?;
    conn.query_row(
        "select owner, expires from leases where run_id=?1",
        params![run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .ok()
    .flatten()
}

/// A deliberate recovery after a crash may take over a stale lease.
pub fn clear_lease(dir: &Path, run_id: &str) -> Result<(), String> {
    if !path(dir).is_file() {
        return Ok(());
    }
    let conn = open(dir)?;
    conn.execute("delete from leases where run_id=?1", params![run_id])
        .map_err(|e| format!("team.db lease clear: {e}"))?;
    Ok(())
}

pub fn record_verdict(
    dir: &Path,
    run_id: &str,
    task_id: Option<&str>,
    reviewer: &str,
    model: Option<&str>,
    verdict: &str,
    findings: &str,
    evidence_sha256: Option<&str>,
) -> Result<(), String> {
    let conn = open(dir)?;
    conn.execute(
        "insert into verdicts
           (run_id, task_id, reviewer, model, verdict, findings, evidence_sha256, ts)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            run_id,
            task_id,
            reviewer,
            model,
            verdict,
            findings,
            evidence_sha256,
            crate::store::now()
        ],
    )
    .map_err(|e| format!("team.db verdict: {e}"))?;
    Ok(())
}

pub fn record_cost(
    dir: &Path,
    run_id: &str,
    task_id: Option<&str>,
    role: &str,
    model: Option<&str>,
    input_tokens: u64,
    output_tokens: u64,
    usd: f64,
) -> Result<(), String> {
    let conn = open(dir)?;
    conn.execute(
        "insert into costs
           (run_id, task_id, role, model, input_tokens, output_tokens, usd, ts)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            run_id,
            task_id,
            role,
            model,
            input_tokens as i64,
            output_tokens as i64,
            usd,
            crate::store::now()
        ],
    )
    .map_err(|e| format!("team.db cost: {e}"))?;
    Ok(())
}

pub fn record_eval(
    dir: &Path,
    task: &str,
    run_id: &str,
    trial: u32,
    pass: bool,
    fake_done: bool,
    evidence_complete: bool,
    cost_usd: f64,
    secs: f64,
    transcript_path: Option<&str>,
) -> Result<(), String> {
    let conn = open(dir)?;
    conn.execute(
        "insert into evals
           (task, run_id, trial, pass, fake_done, evidence_complete, cost_usd, secs,
            transcript_path, ts)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         on conflict(task, run_id, trial) do update set
           pass=excluded.pass,
           fake_done=excluded.fake_done,
           evidence_complete=excluded.evidence_complete,
           cost_usd=excluded.cost_usd,
           secs=excluded.secs,
           transcript_path=excluded.transcript_path,
           ts=excluded.ts",
        params![
            task,
            run_id,
            trial as i64,
            pass as i64,
            fake_done as i64,
            evidence_complete as i64,
            cost_usd,
            secs,
            transcript_path,
            crate::store::now()
        ],
    )
    .map_err(|e| format!("team.db eval: {e}"))?;
    Ok(())
}

fn sha256_hex(text: &str) -> String {
    sha256_hex_bytes(text.as_bytes())
}

fn sha256_hex_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{Phase, TaskStatus, TeamTask};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portside-teamdb-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample(goal: &str) -> TeamRun {
        let mut run = TeamRun::new("p-db", "c-db", goal, "project", "C:\\work");
        run.id = "team-db-test".into();
        run.tasks.push(TeamTask {
            id: "t1".into(),
            title: "inspect auth".into(),
            phase: Phase::Research,
            agent: "explore".into(),
            prompt: "inspect".into(),
            depends_on: Vec::new(),
            files: Vec::new(),
            acceptance: vec!["cite file:line".into()],
            max_secs: 0,
            max_tokens: 0,
            status: TaskStatus::Done,
            attempts: 1,
            owner: "architect".into(),
            report: "src/auth.rs:42 rejects empty passwords".into(),
            evidence: Vec::new(),
            started: 1,
            finished: 2,
        });
        run
    }

    #[test]
    fn record_and_load_round_trip() {
        let dir = temp("roundtrip");
        let run = sample("auth");
        record(&dir, &run).unwrap();
        let loaded = load_run(&dir, &run.id).unwrap().unwrap();
        assert_eq!(loaded.id, run.id);
        assert_eq!(loaded.goal, "auth");
        assert_eq!(loaded.tasks.len(), run.tasks.len());
        assert_eq!(
            loaded.tasks.last().unwrap().report,
            run.tasks.last().unwrap().report
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_appends_state_events() {
        let dir = temp("events");
        let mut run = sample("auth");
        record(&dir, &run).unwrap();
        run.updated += 1;
        record(&dir, &run).unwrap();
        let conn = open(&dir).unwrap();
        let count: i64 = conn
            .query_row(
                "select count(*) from events where run_id=?1",
                params![run.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(count >= 2, "events={count}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_json_is_imported_once() {
        let dir = temp("import");
        let run = sample("import me");
        let json = serde_json::to_string_pretty(&run).unwrap();
        fs::write(dir.join(format!("{}.json", run.id)), json).unwrap();
        let other = sample("trigger");
        let mut other = other;
        other.id = "team-db-trigger".into();
        record(&dir, &other).unwrap();
        let loaded = load_run(&dir, &run.id).unwrap().unwrap();
        assert_eq!(loaded.goal, "import me");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_dir_imports_without_a_save() {
        let dir = temp("import-dir");
        let run = sample("import dir");
        fs::write(
            dir.join(format!("{}.json", run.id)),
            serde_json::to_string_pretty(&run).unwrap(),
        )
        .unwrap();
        import_dir(&dir).unwrap();
        let loaded = load_run(&dir, &run.id).unwrap().unwrap();
        assert_eq!(loaded.goal, "import dir");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn artifact_is_content_addressed() {
        let dir = temp("artifact");
        let file = dir.join("diff.patch");
        fs::write(&file, "diff --git a/x b/x\n").unwrap();
        let run = sample("artifact");
        record(&dir, &run).unwrap();
        record_artifact(&dir, &run.id, Some("t1"), &file, "diff").unwrap();
        let conn = open(&dir).unwrap();
        let (hash, bytes): (String, i64) = conn
            .query_row(
                "select sha256, bytes from artifacts where run_id=?1",
                params![run.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let expected = fs::metadata(&file).unwrap().len() as i64;
        assert_eq!(bytes, expected);
        assert_eq!(hash.len(), 64);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_memory_finds_a_task_report() {
        let dir = temp("search");
        let run = sample("archive path traversal");
        record(&dir, &run).unwrap();
        let hits = search_memory(&dir, "passwords", 5).unwrap();
        assert!(
            hits.iter().any(|(path, _)| path.contains("task:t1")),
            "hits={hits:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_writer_lease_blocks_a_second_owner() {
        let dir = temp("lease");
        let first = try_lease(&dir, "run-1", "gui", 60).unwrap();
        let blocked = try_lease(&dir, "run-1", "cli", 60);
        assert!(blocked.is_err(), "the second owner must be blocked");
        drop(first);
        let second = try_lease(&dir, "run-1", "cli", 60).unwrap();
        drop(second);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mutation_guard_does_not_release_the_live_runner_lease() {
        let dir = temp("guard");
        let holder = try_lease(&dir, "run-g", "gui", 60).unwrap();
        {
            let guard = guard_write(&dir, "run-g", "gui", 60).unwrap();
            assert!(guard.release == false);
        }
        // The runner still owns the lease after a same-process mutation.
        assert!(try_lease(&dir, "run-g", "cli", 60).is_err());
        let foreign = guard_write(&dir, "run-g", "cli", 60);
        assert!(foreign.is_err(), "a foreign GUI must not write");
        drop(holder);
        // With no holder, a mutation takes and releases the lease.
        let guard = guard_write(&dir, "run-g", "cli", 60).unwrap();
        assert!(guard.release);
        drop(guard);
        let again = try_lease(&dir, "run-g", "gui", 60).unwrap();
        drop(again);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "spawned by a_second_process_cannot_take_a_live_lease"]
    fn lease_probe_child() {
        let Ok(dir) = std::env::var("PORTSIDE_LEASE_PROBE_DIR") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let _lease = try_lease(&dir, "run-proc", "child-process", 30).unwrap();
        fs::write(dir.join("ready"), "1").unwrap();
        std::thread::sleep(Duration::from_secs(4));
    }

    #[test]
    fn a_second_process_cannot_take_a_live_lease() {
        let dir = temp("lease-process");
        fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .args([
                "--ignored",
                "--exact",
                "team_db::tests::lease_probe_child",
                "--nocapture",
            ])
            .env("PORTSIDE_LEASE_PROBE_DIR", &dir)
            .spawn()
            .unwrap();
        let ready = dir.join("ready");
        for _ in 0..100 {
            if ready.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(ready.is_file(), "the child process did not take the lease");
        let blocked = try_lease(&dir, "run-proc", "parent-process", 60);
        assert!(blocked.is_err(), "a second process must be refused");
        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn simultaneous_lease_attempts_have_one_winner() {
        let dir = temp("lease-race");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let mut handles = Vec::new();
        for i in 0..8 {
            let dir = dir.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                // Keep the successful Lease alive until every thread has
                // tried; dropping it inside the closure would free the row
                // for the next racer.
                try_lease(&dir, "run-race", &format!("proc-{i}"), 60)
            }));
        }
        let winners: Vec<Lease> = handles
            .into_iter()
            .filter_map(|h| h.join().ok().and_then(|r| r.ok()))
            .collect();
        let names: Vec<&str> = winners.iter().map(|lease| lease.owner.as_str()).collect();
        assert_eq!(winners.len(), 1, "winners={names:?}");
        drop(winners);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_activity_hides_state_saves_and_keeps_order() {
        let dir = temp("activity");
        let run = sample("stage");
        record(&dir, &run).unwrap();
        for (kind, task_id) in [
            ("task_started", Some("t1")),
            ("gate", None),
            ("task_finished", Some("t1")),
        ] {
            append_event(
                &dir,
                &run.id,
                task_id,
                "harness",
                None,
                kind,
                "{\"seeded\":true}",
            )
            .unwrap();
        }
        let activity = recent_activity(&dir, &run.id, 10).unwrap();
        let kinds: Vec<&str> = activity.iter().map(|event| event.kind.as_str()).collect();
        assert_eq!(kinds, vec!["task_started", "gate", "task_finished"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn task_events_are_scoped_and_chronological() {
        let dir = temp("task-events");
        let run = sample("drawer");
        record(&dir, &run).unwrap();
        for (task, kind) in [
            (Some("t1"), "agent_round"),
            (Some("t1"), "tool_call"),
            (Some("t2"), "tool_call"),
            (Some("t1"), "file_write"),
        ] {
            append_event(
                &dir,
                &run.id,
                task,
                "agent",
                Some("coder"),
                kind,
                "{}",
            )
            .unwrap();
        }
        let events = task_events(&dir, &run.id, "t1", 10).unwrap();
        let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
        assert_eq!(kinds, vec!["agent_round", "tool_call", "file_write"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn workbench_reads_the_typed_audit_rows() {
        let dir = temp("workbench");
        let run = sample("audit me");
        record(&dir, &run).unwrap();
        append_event(
            &dir,
            &run.id,
            Some("t1"),
            "builder",
            Some("coder"),
            "task_started",
            "{\"task\":\"t1\"}",
        )
        .unwrap();
        let file = dir.join("report.json");
        fs::write(&file, "{\"report\":\"done\"}").unwrap();
        record_artifact(&dir, &run.id, Some("t1"), &file, "evidence").unwrap();
        record_verdict(
            &dir,
            &run.id,
            Some("t1"),
            "reviewer",
            Some("Edge0"),
            "pass",
            "looks correct",
            None,
        )
        .unwrap();
        record_cost(&dir, &run.id, Some("t1"), "builder", Some("coder"), 100, 20, 0.0)
            .unwrap();
        let wb = workbench(&dir, &run.id).unwrap();
        assert_eq!(wb.run.id, run.id);
        assert!(wb.events.iter().any(|event| event.kind == "task_started"));
        assert_eq!(wb.artifacts.len(), 1);
        assert_eq!(wb.verdicts.len(), 1);
        assert_eq!(wb.costs.len(), 1);
        let export = export_bundle(&dir, &run.id).unwrap();
        let body = fs::read_to_string(&export).unwrap();
        assert!(body.contains("\"task_started\""), "{body}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_run_removes_the_row_but_keeps_events() {
        let dir = temp("delete");
        let run = sample("delete me");
        record(&dir, &run).unwrap();
        delete_run(&dir, &run.id).unwrap();
        assert!(load_run(&dir, &run.id).unwrap().is_none());
        let conn = open(&dir).unwrap();
        let count: i64 = conn
            .query_row(
                "select count(*) from events where run_id=?1",
                params![run.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(count >= 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
