//! Local files Lumo's Home cards count: Dash tasks (`dash.csv`) and workspace skills. Read-only,
//! cheap, and cached by [`crate::lumo::snapshot`] so the grid never touches the disk every frame.

use std::path::PathBuf;

/// `DASH_DB`/`SLATE_DB`, else `dash.csv` in the workspace — the same file Lumo and its CLI use.
fn dash_db() -> PathBuf {
    std::env::var_os("DASH_DB")
        .or_else(|| std::env::var_os("SLATE_DB"))
        .map(PathBuf::from)
        .unwrap_or_else(|| opencode_lumo_board::workspace().join("dash.csv"))
}

/// Open tasks due today. Columns are the CLI's: `id,group,title,body,type,tags,state,...`.
pub fn tasks_today() -> i64 {
    let Ok(text) = std::fs::read_to_string(dash_db()) else { return 0 };
    rows(&text)
        .into_iter()
        .skip(1) // header
        .filter(|r| r.len() > 6)
        .filter(|r| r[4].trim() == "today" && r[6].trim() != "closed")
        .count() as i64
}

pub fn tasks_open() -> i64 {
    let Ok(text) = std::fs::read_to_string(dash_db()) else { return 0 };
    rows(&text)
        .into_iter()
        .skip(1)
        .filter(|r| r.len() > 6)
        .filter(|r| r[6].trim() != "closed")
        .count() as i64
}

/// Skills and workflows in the workspace: `opencode/skills/**/SKILL.md` and the workflows tree.
pub fn skills() -> i64 {
    let root = opencode_lumo_board::workspace().join("opencode");
    let mut n = 0;
    for dir in ["skills", "workflows"] {
        n += count_skill_files(&root.join(dir));
    }
    n
}

fn count_skill_files(dir: &std::path::Path) -> i64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            n += count_skill_files(&p);
        } else if p.file_name().is_some_and(|n| n == "SKILL.md") {
            n += 1;
        }
    }
    n
}

/// Split CSV rows, honouring quoted fields and newlines inside quotes. Enough for the Dash
/// store, which is the only CSV Lumo writes.
fn rows(text: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        out.push(row);
    }
    out
}

/// Tokens used in the last 24 hours, cached for a minute: the query scans OpenCode's message
/// table, so the 2 s Home snapshot must not run it every frame.
pub fn fuel_tokens() -> i64 {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    static CACHE: OnceLock<Mutex<Option<(Instant, i64)>>> = OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, n)) = guard.as_ref() {
        if at.elapsed() < Duration::from_secs(60) {
            return *n;
        }
    }
    let n = opencode_lumo_board::fuel::window(24).tokens;
    *guard = Some((Instant::now(), n));
    n
}

/// `88.3M` for a token count, as Lumo prints it.
pub fn compact(n: i64) -> String {
    match n {
        n if n >= 1_000_000_000 => format!("{:.1}B", n as f64 / 1e9),
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1_000 => format!("{:.1}K", n as f64 / 1e3),
        n => n.to_string(),
    }
}

/// Active OpenCode automations, cached for a minute (the service call is a network round trip).
pub fn automations_active() -> i64 {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    static CACHE: OnceLock<Mutex<Option<(Instant, i64)>>> = OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, n)) = guard.as_ref() {
        if at.elapsed() < Duration::from_secs(60) {
            return *n;
        }
    }
    let n = opencode_lumo_board::automations::fetch()
        .map(|rows| rows.iter().filter(|a| a["status"].as_str() == Some("active")).count() as i64)
        .unwrap_or(0);
    *guard = Some((Instant::now(), n));
    n
}

/// Subscription providers in the ai-usage cache, cached for a minute.
pub fn usage_providers() -> i64 {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    static CACHE: OnceLock<Mutex<Option<(Instant, i64)>>> = OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, n)) = guard.as_ref() {
        if at.elapsed() < Duration::from_secs(60) {
            return *n;
        }
    }
    let n = opencode_lumo_board::usage::load_cached().map(|list| list.len() as i64).unwrap_or(0);
    *guard = Some((Instant::now(), n));
    n
}
