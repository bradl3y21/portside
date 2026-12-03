//! Small formatting helpers and the single-line progress display.

use std::io::Write;

pub fn human_bytes(n: u64) -> String {
    const U: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i + 1 < U.len() {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} {}", U[i])
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub fn human_eta(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "--".into();
    }
    let s = secs as u64;
    if s >= 3600 {
        format!("{}h{:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

pub fn progress(done: u64, total: Option<u64>, speed: f64, eta: f64) {
    let (pct, tot) = match total {
        Some(t) if t > 0 => (format!("{:5.1}%", 100.0 * done as f64 / t as f64), human_bytes(t)),
        _ => ("  ?  ".into(), "?".into()),
    };
    let mut out = std::io::stdout();
    let _ = write!(
        out,
        "\r  {pct}  {}/{}  {}/s  ETA {}   ",
        human_bytes(done),
        tot,
        human_bytes(speed as u64),
        human_eta(eta)
    );
    let _ = out.flush();
}

pub fn progress_done(done: u64, total: Option<u64>, elapsed: f64) {
    let speed = if elapsed > 0.0 { done as f64 / elapsed } else { 0.0 };
    println!(
        "\r  done  {}{}  in {:.1}s  ({}/s)          ",
        human_bytes(done),
        match total {
            Some(t) if t > done => format!(" of {}", human_bytes(t)),
            _ => String::new(),
        },
        elapsed,
        human_bytes(speed as u64)
    );
}
