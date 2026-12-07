//! llm-client: lightweight native client for local GGUF models.
//!
//! Milestone 2: GGUF inspection, Hugging Face fetching, and llama-server
//! supervision with a Job Object and a VRAM guard.

mod agents;
mod chat;
mod commands;
mod context;
mod dl;
mod docs;
mod edge0;
mod gguf;
mod hf;
mod headless;
mod hooks;
mod instructions;
mod lsp;
mod mcp;
mod memory;
mod mobile;
mod plugins;
mod profiles;
mod processes;
mod project_config;
mod projects;
mod rea_broker;
mod search;
mod server;
mod settings;
mod shells;
mod store;
mod subagents;
mod team;
mod team_db;
mod team_eval;
mod torrent;
mod util;
mod web;
mod winimg;
mod workspace;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn usage() {
    println!(
        "llm-client — local model tool and llama-server supervisor\n\
         \n\
         INSPECT\n\
         \x20 llm-client info <file.gguf>                 metadata, experts, cache sizing\n\
         \n\
         FETCH\n\
         \x20 llm-client search <query> [limit]           GGUF repos on the HF Hub\n\
         \x20 llm-client files <repo> [rev]               file list with sizes\n\
         \x20 llm-client get <repo> <path> [--rev R] [--dest DIR] [--no-verify]\n\
         \x20 llm-client get-set <repo> <shard> [--dry-run]   whole multi-part set\n\
         \x20 llm-client sha <file>\n\
         \n\
         SERVE\n\
         \x20 llm-client serve <model.gguf> [--ctx N] [--port N] [--parallel N]\n\
         \x20                              [--cache-mib N] [--pack PATH] [--host-mib N]\n\
         \x20                              [--hot-file PATH] [--mmproj PATH] [--extra \"...\"]\n\
         \x20 llm-client status | stop | logs [port]\n\
         \n\
         TEAM\n\
         \x20 llm-client team <project-id> <workspace> <preset> <goal...> [--port N]\n\
         \x20   runs a durable team against an already-running server; presets:\n\
         \x20   web, app, review, project\n\
         \x20 llm-client team-eval [output-dir]              deterministic harness suite\n\
         \x20   seeds fake-done, plan-scope, evidence and workbench cases; no model\n\
         \n\
         CHAT\n\
         \x20 llm-client chat [--port N] [--system TEXT] [--temperature F] [--no-reasoning]\n\
         \x20 llm-client chat --once \"prompt\"          one turn, then exit\n\
         \x20   in-chat: /exit /clear /system TEXT /temp F\n\
         \n\
         HEADLESS\n\
         \x20 llm-client -p \"prompt\" [--output-format text|json|stream-json]\n\
         \x20                              [--max-turns N] [--permission-mode default|acceptEdits|plan|bypassPermissions]\n\
         \x20                              [--allowedTools A,B] [--disallowedTools A,B]\n\
         \x20                              [--continue | --resume SESSION | --session-id ID]\n\
         \x20                              [--json-schema JSON | --json-schema-file PATH]\n\
         \x20                              [--include-partial-messages]\n\
         \x20                              [--port N] [--system TEXT] [--temperature F] [--web|--no-web]\n\
         \n\
         GUI\n\
         \x20 llm-client web [--page N] [--autostart] [--ask TEXT] [--chat ID]   WebView2 shell\n\
         \n\
         Default models dir: %LLM_MODELS_DIR% or %USERPROFILE%\\models\n\
         Server exe: %LLM_SERVER_EXE% or a known build path\n"
    );
}

struct Opts {
    once: Option<String>,
    output_format: String,
    system: Option<String>,
    temperature: f32,
    show_reasoning: bool,
    autostart: bool,
    ask: Option<String>,
    chat: Option<String>,
    page: i32,
    pos: Vec<String>,
    rev: String,
    dest: PathBuf,
    verify: bool,
    dry_run: bool,
    ctx: u32,
    port: u16,
    parallel: u32,
    cache_mib: Option<u32>,
    pack: Option<PathBuf>,
    host_mib: u32,
    hot_file: Option<PathBuf>,
    timeout_s: u64,
    extra: Vec<String>,
    max_turns: Option<u32>,
    allowed_tools: Vec<String>,
    disallowed_tools: Vec<String>,
    permission_mode: String,
    continue_session: bool,
    resume: Option<String>,
    session_id: Option<String>,
    json_schema: Option<String>,
    json_schema_file: Option<PathBuf>,
    include_partial_messages: bool,
    web: Option<bool>,
}

fn default_dest() -> PathBuf {
    if let Ok(d) = std::env::var("LLM_MODELS_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    Path::new(&home).join("models")
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        once: None,
        output_format: "text".into(),
        system: None,
        temperature: 0.7,
        show_reasoning: true,
        autostart: false,
        ask: None,
        chat: None,
        page: 0,
        pos: Vec::new(),
        rev: "main".into(),
        dest: default_dest(),
        verify: true,
        dry_run: false,
        ctx: 32768,
        port: 8080,
        parallel: 1,
        cache_mib: None,
        pack: None,
        host_mib: 12232,
        hot_file: None,
        timeout_s: 900,
        extra: Vec::new(),
        max_turns: None,
        allowed_tools: Vec::new(),
        disallowed_tools: Vec::new(),
        permission_mode: "default".into(),
        continue_session: false,
        resume: None,
        session_id: None,
        json_schema: None,
        json_schema_file: None,
        include_partial_messages: false,
        web: None,
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let val = |n: usize| -> Result<String, String> {
            args.get(i + n)
                .cloned()
                .ok_or_else(|| format!("{a} needs a value"))
        };
        match a {
            "--rev" => {
                o.rev = val(1)?;
                i += 2;
            }
            "--dest" => {
                o.dest = PathBuf::from(val(1)?);
                i += 2;
            }
            "--ctx" => {
                o.ctx = val(1)?.parse().map_err(|_| "--ctx needs a number")?;
                i += 2;
            }
            "--port" => {
                o.port = val(1)?.parse().map_err(|_| "--port needs a number")?;
                i += 2;
            }
            "--parallel" => {
                o.parallel = val(1)?.parse().map_err(|_| "--parallel needs a number")?;
                i += 2;
            }
            "--cache-mib" => {
                o.cache_mib = Some(val(1)?.parse().map_err(|_| "--cache-mib needs a number")?);
                i += 2;
            }
            "--pack" => {
                o.pack = Some(PathBuf::from(val(1)?));
                i += 2;
            }
            "--host-mib" => {
                o.host_mib = val(1)?.parse().map_err(|_| "--host-mib needs a number")?;
                i += 2;
            }
            "--hot-file" => {
                o.hot_file = Some(PathBuf::from(val(1)?));
                i += 2;
            }
            "--timeout" => {
                o.timeout_s = val(1)?.parse().map_err(|_| "--timeout needs seconds")?;
                i += 2;
            }
            "--extra" => {
                o.extra.push(val(1)?);
                i += 2;
            }
            "--mmproj" => {
                o.extra.push("--mmproj".into());
                o.extra.push(val(1)?.to_string());
                i += 2;
            }
            "--once" => {
                o.once = Some(val(1)?);
                i += 2;
            }
            "--output-format" => {
                let format = val(1)?;
                if !matches!(format.as_str(), "text" | "json" | "stream-json") {
                    return Err("--output-format needs text, json or stream-json".into());
                }
                o.output_format = format;
                i += 2;
            }
            "--max-turns" => {
                o.max_turns = Some(val(1)?.parse().map_err(|_| "--max-turns needs a number")?);
                i += 2;
            }
            "--allowedTools" | "--allowed-tools" => {
                for name in val(1)?.split(',').map(str::trim).filter(|x| !x.is_empty()) {
                    o.allowed_tools.push(name.to_string());
                }
                i += 2;
            }
            "--disallowedTools" | "--disallowed-tools" => {
                for name in val(1)?.split(',').map(str::trim).filter(|x| !x.is_empty()) {
                    o.disallowed_tools.push(name.to_string());
                }
                i += 2;
            }
            "--permission-mode" => {
                let mode = val(1)?;
                if !matches!(
                    mode.as_str(),
                    "default" | "acceptEdits" | "plan" | "bypassPermissions"
                ) {
                    return Err(
                        "--permission-mode needs default, acceptEdits, plan or \
                         bypassPermissions"
                            .into(),
                    );
                }
                o.permission_mode = mode;
                i += 2;
            }
            "--continue" => {
                o.continue_session = true;
                i += 1;
            }
            "--resume" => {
                o.resume = Some(val(1)?);
                i += 2;
            }
            "--session-id" => {
                o.session_id = Some(val(1)?);
                i += 2;
            }
            "--json-schema" => {
                o.json_schema = Some(val(1)?);
                i += 2;
            }
            "--json-schema-file" => {
                o.json_schema_file = Some(PathBuf::from(val(1)?));
                i += 2;
            }
            "--include-partial-messages" => {
                o.include_partial_messages = true;
                i += 1;
            }
            "--web" => {
                o.web = Some(true);
                i += 1;
            }
            "--no-web" => {
                o.web = Some(false);
                i += 1;
            }
            "--system" => {
                o.system = Some(val(1)?);
                i += 2;
            }
            "--temperature" => {
                o.temperature = val(1)?.parse().map_err(|_| "--temperature needs a number")?;
                i += 2;
            }
            "--autostart" => {
                o.autostart = true;
                i += 1;
            }
            "--page" => {
                o.page = val(1)?.parse().map_err(|_| "--page needs a number")?;
                i += 2;
            }
            "--ask" => {
                o.ask = Some(val(1)?);
                i += 2;
            }
            "--chat" => {
                o.chat = Some(val(1)?);
                i += 2;
            }
            "--no-reasoning" => {
                o.show_reasoning = false;
                i += 1;
            }
            "--no-verify" => {
                o.verify = false;
                i += 1;
            }
            "--dry-run" => {
                o.dry_run = true;
                i += 1;
            }
            other => {
                o.pos.push(other.to_string());
                i += 1;
            }
        }
    }
    Ok(o)
}

fn cmd_info(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    let g = gguf::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    println!("file      {}", p.display());
    println!("size      {} ({} bytes)", util::human_bytes(g.file_size), g.file_size);
    println!("gguf      v{}  {} tensors  data at {}", g.version, g.tensors.len(), g.data_start);
    println!("arch      {}", g.arch().unwrap_or("?"));
    if let Some(v) = g.block_count() {
        println!("layers    {v}");
    }
    if let Some(v) = g.embedding() {
        println!("embedding {v}");
    }
    match (g.expert_count(), g.expert_used()) {
        (Some(ne), Some(nu)) => println!("experts   {ne} total, {nu} per token"),
        (Some(ne), None) => println!("experts   {ne} total"),
        _ => println!("experts   none (dense model)"),
    }
    if let Some((n_t, per, total)) = g.expert_summary() {
        println!(
            "expert    {n_t} tensors, {} per expert, {} total ({:.1}% of file)",
            util::human_bytes(per),
            util::human_bytes(total),
            100.0 * total as f64 / g.file_size.max(1) as f64
        );
        for mib in [4096u64, 6144, 7168, 8192, 9216, 10240] {
            let slots = mib * 1024 * 1024 / per.max(1);
            println!("          {mib:5} MiB cache -> {slots} experts");
        }
    }
    let mut parts: Vec<String> = g.quant_mix().iter().map(|(k, v)| format!("{k} x{v}")).collect();
    parts.sort();
    println!("quants    {}", parts.join(", "));
    if let Some(v) = g.ints.get("split.count") {
        println!("shards    {}", v + 1);
    }
    Ok(())
}

fn cmd_search(query: &str, limit: usize) -> Result<(), String> {
    let hits = hf::search(query, limit)?;
    if hits.is_empty() {
        println!("no GGUF repos matched {query:?}");
        return Ok(());
    }
    for h in hits {
        println!(
            "{:<58} {:>10} dl {:>7} likes  {}",
            h.id,
            h.downloads,
            h.likes,
            h.last_modified.unwrap_or_default()
        );
    }
    Ok(())
}

fn cmd_files(repo: &str, rev: &str) -> Result<(), String> {
    let files = hf::files(repo, rev)?;
    let mut total = 0u64;
    for f in files.iter().filter(|f| f.kind == "file") {
        total += f.size;
        let tag = if f.path.to_ascii_lowercase().ends_with(".gguf") {
            "gguf"
        } else {
            "    "
        };
        println!("{tag} {:>10}  {}", util::human_bytes(f.size), f.path);
    }
    println!("\n{} files, {}", files.len(), util::human_bytes(total));
    Ok(())
}

fn cmd_get(repo: &str, path: &str, rev: &str, dest: &Path, verify: bool) -> Result<(), String> {
    let files = hf::files(repo, rev)?;
    let entry = files.iter().find(|f| f.path == path);
    let sha = entry.and_then(|f| f.sha256());
    let size = entry.map(|f| f.size).unwrap_or(0);
    if entry.is_none() {
        println!("warning: {path} not listed at rev {rev}; downloading blind");
    }
    println!("{repo} {path} ({})", util::human_bytes(size));
    let outcome = dl::fetch(repo, rev, path, dest, sha, verify && sha.is_some())?;
    println!(
        "saved {} ({}){}",
        outcome.path.display(),
        util::human_bytes(outcome.bytes),
        match outcome.verified {
            Some(true) => "  [sha256 ok]",
            _ => "",
        }
    );
    if outcome.resumed_from > 0 {
        println!("resumed after {}", util::human_bytes(outcome.resumed_from));
    }
    Ok(())
}

fn cmd_get_set(repo: &str, shard: &str, rev: &str, dest: &Path, dry_run: bool) -> Result<(), String> {
    let files = hf::files(repo, rev)?;
    let set = dl::split_set(&files, shard);
    if set.is_empty() {
        return Err(format!("no files matched the shard pattern of {shard}"));
    }
    let total: u64 = set.iter().map(|f| f.size).sum();
    println!("{} shards, {}", set.len(), util::human_bytes(total));
    if dry_run {
        for f in &set {
            println!("  {:>10}  {}", util::human_bytes(f.size), f.path);
        }
        if let Some(free) = dl::free_space(dest) {
            println!(
                "free space at destination: {} ({})",
                util::human_bytes(free),
                if free >= total { "enough" } else { "NOT enough" }
            );
        }
        return Ok(());
    }
    if let Some(free) = dl::free_space(dest) {
        println!("free space at destination: {}", util::human_bytes(free));
        if free < total {
            return Err(format!(
                "not enough space: need {}, have {}",
                util::human_bytes(total),
                util::human_bytes(free)
            ));
        }
    }
    for (i, f) in set.iter().enumerate() {
        println!("[{}/{}] {}", i + 1, set.len(), f.path);
        let outcome = dl::fetch(repo, rev, &f.path, dest, f.sha256(), f.sha256().is_some())?;
        if outcome.verified == Some(true) {
            println!("  sha256 ok");
        }
    }
    Ok(())
}

fn cmd_sha(path: &str) -> Result<(), String> {
    println!("{}  {path}", dl::sha256_file(Path::new(path))?);
    Ok(())
}

fn cmd_serve(o: &Opts) -> Result<(), String> {    let model = o
        .pos
        .first()
        .ok_or_else(|| "serve needs a model path".to_string())?;
    let path = PathBuf::from(model);
    if !path.is_file() {
        return Err(format!("no such file: {}", path.display()));
    }
    if server::health(o.port) {
        return Err(format!(
            "a server is already listening on 127.0.0.1:{}; stop it or pick another --port",
            o.port
        ));
    }

    let (profile, mut child, job) = server::launch(
        &path,
        o.port,
        o.ctx,
        o.parallel,
        o.cache_mib,
        o.pack.clone(),
        o.host_mib,
        o.hot_file.clone(),
        o.extra.clone(),
    )?;

    println!("\nwaiting for health on http://127.0.0.1:{}", o.port);
    let ready = server::wait_ready(o.port, Duration::from_secs(o.timeout_s), &mut child);

    match ready {
        Ok(Some(free)) => {
            let headroom = if free == 0 { 0 } else { free };
            println!(
                "ready — log {}",
                server::log_path(o.port).display()
            );
            if headroom > 0 && headroom < 800 {
                println!(
                    "WARNING: headroom fell to {headroom} MiB while loading. Below ~800 MiB the \
                     driver pages and decode can drop 3-10x. Use a smaller --ctx or close other \
                     GPU apps."
                );
            } else if headroom > 0 {
                println!("vram headroom {headroom} MiB");
            }

            let started = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            server::write_state(&server::Running {
                pid: child.id(),
                port: o.port,
                model: profile.model.clone(),
                started,
                free_mib_min: headroom,
            });
            println!("endpoint http://127.0.0.1:{}/v1  (ctrl-c stops it)", o.port);
        }
        Ok(None) => {
            println!("server did not become healthy within {}s; stopping", o.timeout_s);
            job.kill();
            let _ = child.wait();
            return Err("startup failed; see the log".into());
        }
        Err(e) => {
            println!("{e}");
            job.kill();
            let _ = child.wait();
            return Err(e);
        }
    }

    let code = server::tail_log(&server::log_path(o.port), &mut child);
    server::clear_state();
    println!("\nserver exited with code {code}");
    Ok(())
}

fn cmd_chat(o: &Opts) -> Result<(), String> {
    if !server::health(o.port) {
        return Err(format!(
            "no server answering on :{}; run `llm-client serve <model.gguf>` first",
            o.port
        ));
    }

    let mut temperature = o.temperature;
    let mut msgs: Vec<chat::Msg> = Vec::new();
    if let Some(s) = &o.system {
        msgs.push(chat::Msg::system(s.clone()));
    }

    if let Some(one) = &o.once {
        msgs.push(chat::Msg::user(one.clone()));
        let (_, stats) = chat::stream_to_stdout(o.port, &msgs, temperature, o.show_reasoning)?;
        println!(
            "[{} tok, {:.1} tok/s, first {:.2}s, total {:.2}s]",
            stats.completion_tokens,
            stats.tok_per_s(),
            stats.first_token_ms as f64 / 1000.0,
            stats.total_ms as f64 / 1000.0
        );
        return Ok(());
    }

    println!("connected to :{} — /exit /clear /system TEXT /temp F", o.port);
    let stdin = std::io::stdin();
    loop {
        print!("\x1b[1myou>\x1b[0m ");
        std::io::Write::flush(&mut std::io::stdout()).ok();
        let mut line = String::new();
        if stdin.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break; // EOF
        }
        let input = line.trim();
        if input.is_empty() {
            continue;
        }
        if input == "/exit" || input == "/quit" {
            break;
        }
        if input == "/clear" {
            msgs.retain(|m| m.role == "system");
            println!("history cleared");
            continue;
        }
        if let Some(rest) = input.strip_prefix("/system ") {
            msgs.retain(|m| m.role != "system");
            msgs.insert(0, chat::Msg::system(rest));
            println!("system prompt set");
            continue;
        }
        if let Some(rest) = input.strip_prefix("/temp ") {
            match rest.trim().parse::<f32>() {
                Ok(t) => {
                    temperature = t;
                    println!("temperature {t}");
                }
                Err(_) => println!("not a number"),
            }
            continue;
        }

        msgs.push(chat::Msg::user(input));
        let (answer, stats) =
            chat::stream_to_stdout(o.port, &msgs, temperature, o.show_reasoning)?;
        if answer.trim().is_empty() {
            msgs.pop(); // nothing usable, do not poison the history
        } else {
            msgs.push(chat::Msg::assistant(answer));
        }
        println!(
            "[{} tok, {:.1} tok/s, first {:.2}s]",
            stats.completion_tokens,
            stats.tok_per_s(),
            stats.first_token_ms as f64 / 1000.0
        );
    }
    Ok(())
}

fn cmd_edge(o: &Opts) -> Result<(), String> {
    let pack = o
        .pos
        .first()
        .ok_or_else(|| "edge needs an Edge0 pack directory".to_string())?;
    let path = PathBuf::from(pack);
    if !path.is_dir() || !edge0::is_pack(&path) {
        return Err(format!("not an Edge0 pack: {}", path.display()));
    }
    if server::health(o.port) {
        return Err(format!(
            "a server is already listening on 127.0.0.1:{}; stop it or pick another --port",
            o.port
        ));
    }

    let settings = crate::settings::load().unwrap_or_default();
    let overrides = edge0::Overrides {
        context: Some(o.ctx),
        conv_cache_mib: settings.e_conv_cache_mib.trim().parse().ok(),
        kv_resident: settings.e_kv_resident.trim().parse().ok(),
        expert_cache_mib: settings.e_expert_cache_mib.trim().parse().ok(),
        vram_reserve_mib: settings.e_vram_reserve_mib.trim().parse().ok(),
        verify_timeout_s: settings.e_verify_timeout_s.trim().parse().ok(),
    };
    let (mut child, job) = server::launch_edge0(&path, o.port, o.ctx, &overrides)?;

    println!(
        "\nwaiting for Edge0 health on http://127.0.0.1:{}",
        o.port
    );
    let ready = server::wait_ready(o.port, Duration::from_secs(o.timeout_s), &mut child);
    match ready {
        Ok(Some(free)) => {
            println!("ready — log {}", server::log_path(o.port).display());
            println!("vram headroom {free} MiB");
            let started = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            server::write_state(&server::Running {
                pid: child.id(),
                port: o.port,
                model: path.display().to_string(),
                started,
                free_mib_min: free,
            });
            println!("endpoint http://127.0.0.1:{}/v1  (ctrl-c stops it)", o.port);
        }
        Ok(None) => {
            println!("Edge0 did not become healthy within {}s; stopping", o.timeout_s);
            job.kill();
            let _ = child.wait();
            return Err("startup failed; see the log".into());
        }
        Err(e) => {
            println!("{e}");
            job.kill();
            let _ = child.wait();
            return Err(e);
        }
    }

    let code = server::tail_log(&server::log_path(o.port), &mut child);
    server::clear_state();
    println!("\nEdge0 exited with code {code}");
    Ok(())
}

fn cmd_print(o: &Opts, prompt: &str) -> Result<(), String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("-p needs a prompt".into());
    }
    if !server::health(o.port) {
        return Err(format!(
            "no server answering on :{}; run `llm-client serve <model.gguf>` first",
            o.port
        ));
    }
    headless::run(&headless::PrintOptions {
        prompt: prompt.to_string(),
        output_format: o.output_format.clone(),
        system: o.system.clone(),
        temperature: o.temperature,
        show_reasoning: o.show_reasoning,
        port: o.port,
        max_turns: o.max_turns,
        allowed_tools: o.allowed_tools.clone(),
        disallowed_tools: o.disallowed_tools.clone(),
        permission_mode: o.permission_mode.clone(),
        continue_session: o.continue_session,
        resume: o.resume.clone(),
        session_id: o.session_id.clone(),
        json_schema: o.json_schema.clone(),
        json_schema_file: o.json_schema_file.clone(),
        include_partial_messages: o.include_partial_messages,
        web: o.web,
    })
}

fn cmd_status() -> Result<(), String> {
    match server::read_state() {
        None => {
            println!("no server recorded");
            Ok(())
        }
        Some(r) => {
            let alive = server::pid_alive(r.pid);
            let up = server::health(r.port);
            let mins = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs().saturating_sub(r.started) / 60)
                .unwrap_or(0);
            println!("pid       {}", r.pid);
            println!("model     {}", r.model);
            println!("port      {}", r.port);
            println!("uptime    {mins} min");
            println!("process   {}", if alive { "running" } else { "gone" });
            println!("health    {}", if up { "ok" } else { "down" });
            println!("headroom  {} MiB at load", r.free_mib_min);
            if let Some(f) = server::free_vram_mib() {
                println!("vram now  {f} MiB free");
            }
            Ok(())
        }
    }
}

fn cmd_stop(o: &Opts) -> Result<(), String> {
    let want: Option<u16> = match o.pos.first() {
        Some(s) => Some(
            s.parse()
                .map_err(|_| format!("stop takes a port number, got '{s}'"))?,
        ),
        None => None,
    };
    match server::read_state() {
        None => {
            println!("no server recorded");
            Ok(())
        }
        Some(r) => {
            if let Some(p) = want {
                if p != r.port {
                    return Err(format!(
                        "no server recorded on :{p} (the recorded one is :{} pid {})",
                        r.port, r.pid
                    ));
                }
            }
            if server::stop_pid(r.pid) {
                println!("stopped pid {} on :{}", r.pid, r.port);
            } else {
                println!("pid {} was not running", r.pid);
            }
            server::clear_state();
            Ok(())
        }
    }
}

fn cmd_logs(port: u16, lines: usize) -> Result<(), String> {
    let p = server::log_path(port);
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let all: Vec<&str> = text.lines().collect();
    let from = all.len().saturating_sub(lines);
    for l in &all[from..] {
        println!("{l}");
    }
    Ok(())
}

fn install_crash_log() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        let dir = std::path::Path::new(&base).join("llm-client");
        let _ = std::fs::create_dir_all(&dir);
        let line = format!("[{}] {info}\n", store::now());
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let _ = f.write_all(line.as_bytes());
        }
    }));
}

fn main() -> ExitCode {
    install_crash_log();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() || argv[0] == "help" || argv[0] == "-h" || argv[0] == "--help" {
        usage();
        return ExitCode::SUCCESS;
    }
    if argv[0] == "-p" || argv[0] == "--print" {
        let Some(prompt) = argv.get(1) else {
            eprintln!("error: -p needs a prompt");
            return ExitCode::FAILURE;
        };
        let opts = match parse_opts(&argv[2..]) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        };
        return match cmd_print(&opts, prompt) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let cmd = argv[0].clone();
    let opts = match parse_opts(&argv[1..]) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let res: Result<(), String> = (|| -> Result<(), String> {
        match cmd.as_str() {
        "info" => opts
            .pos
            .first()
            .ok_or_else(|| "info needs a file".to_string())
            .and_then(|p| cmd_info(p)),
        "search" => {
            let q = opts
                .pos
                .first()
                .ok_or_else(|| "search needs a query".to_string())?;
            let limit = opts.pos.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
            cmd_search(q, limit)
        }
        "files" => {
            let repo = opts.pos.first().ok_or("files needs a repo")?;
            let r = opts.pos.get(1).cloned().unwrap_or_else(|| opts.rev.clone());
            cmd_files(repo, &r)
        }
        "get" => match (opts.pos.first(), opts.pos.get(1)) {
            (Some(repo), Some(path)) => {
                cmd_get(repo, path, &opts.rev, &opts.dest, opts.verify)
            }
            _ => Err("get needs <repo> <path>".into()),
        },
        "get-set" => match (opts.pos.first(), opts.pos.get(1)) {
            (Some(repo), Some(path)) => cmd_get_set(repo, path, &opts.rev, &opts.dest, opts.dry_run),
            _ => Err("get-set needs <repo> <one shard>".into()),
        },
        "sha" => opts
            .pos
            .first()
            .ok_or_else(|| "sha needs a file".to_string())
            .and_then(|p| cmd_sha(p)),
        "websearch" | "ws" => {
            let q = opts.pos.first().ok_or("websearch needs a query")?;
            let hits = search::search(q, 5)?;
            for (i, h) in hits.iter().enumerate() {
                println!("{}. {}\n   {}\n   {}", i + 1, h.title, h.url, h.snippet);
            }
            Ok(())
        }
        "webfetch" | "wf" => {
            let u = opts.pos.first().ok_or("webfetch needs a url")?;
            println!("{}", search::fetch_page(u, 4000)?);
            Ok(())
        }
        "torrent" | "t" => {
            let q = opts.pos.first().ok_or("torrent needs a query")?;
            let cat = opts.pos.get(1).map(|s| s.as_str()).unwrap_or("any");
            for (i, t) in torrent::search(q, cat, 8)?.iter().enumerate() {
                print!("{}", t.as_ui_line(i + 1));
            }
            Ok(())
        }
        "chat" => cmd_chat(&opts),
        "web" => web::run(
            opts.pos.first().map(PathBuf::from),
            opts.autostart,
            opts.ask.clone(),
            opts.chat.clone(),
            opts.page,
            opts.pack.clone(),
            opts.hot_file.clone(),
        )
        .map_err(|e| e.to_string()),
        "team-eval" => {
            let dir = opts
                .pos
                .first()
                .map(PathBuf::from)
                .unwrap_or_else(team_eval::store_dir);
            let report = team_eval::run_suite(&dir)?;
            println!("{}", team_eval::baseline_text(&report));
            println!("report: {}", dir.join("report.json").display());
            Ok(())
        }
        "team" => {
            let project = opts
                .pos
                .first()
                .ok_or_else(|| "team needs <project-id>".to_string())?;
            let workspace = opts
                .pos
                .get(1)
                .ok_or_else(|| "team needs <workspace>".to_string())?;
            let preset = opts
                .pos
                .get(2)
                .map(String::as_str)
                .unwrap_or("project");
            let goal = opts
                .pos
                .iter()
                .skip(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            if goal.trim().is_empty() {
                return Err("team needs a goal".into());
            }
            web::team_cli(project, workspace, preset, &goal, opts.port)
        }
        "serve" => cmd_serve(&opts),
        "edge" => cmd_edge(&opts),
        "status" => cmd_status(),
        "stop" => cmd_stop(&opts),
        "logs" => cmd_logs(opts.port, 60),
        other => Err(format!("unknown command {other:?}; try `llm-client help`")),
        }
    })();

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
