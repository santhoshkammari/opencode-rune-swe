//! Dash tasks (`dash.csv`), read and appended with the CLI's columns so both writers share the
//! same store. Ported from `lumo-rune`'s `dash.rs` (the parts the board API needs).

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::server::http::{Request, Response};

const HEADER: &str = "id,group,title,body,type,tags,state,milestone,created,updated,closed,comments";

fn dash_db() -> PathBuf {
    std::env::var_os("DASH_DB")
        .or_else(|| std::env::var_os("SLATE_DB"))
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::dirs::workspace().join("dash.csv"))
}

#[derive(Clone, Debug)]
struct Issue {
    id: u32,
    group: String,
    title: String,
    body: String,
    kind: String,
    tags: String,
    state: String,
    updated: String,
}

fn load() -> Vec<Issue> {
    let Ok(text) = std::fs::read_to_string(dash_db()) else { return Vec::new() };
    rows(&text)
        .into_iter()
        .skip(1)
        .filter(|r| r.len() >= 7 && !r[0].trim().is_empty())
        .map(|r| Issue {
            id: r[0].trim().parse().unwrap_or(0),
            group: r[1].clone(),
            title: r[2].clone(),
            body: r[3].clone(),
            kind: r[4].clone(),
            tags: r[5].clone(),
            state: r[6].clone(),
            updated: r.get(9).cloned().unwrap_or_default(),
        })
        .collect()
}

fn to_json(t: &Issue) -> Value {
    json!({ "id": t.id, "group": t.group, "title": t.title, "body": t.body, "kind": t.kind, "tags": t.tags, "updated": t.updated })
}

/// `GET /api/tasks` and `?archive=1`.
pub fn list(req: &Request) -> Response {
    let archive = req.param("archive").is_some_and(|a| a == "1" || a == "true");
    let out: Vec<Value> = load().iter().filter(|t| (t.state == "closed") == archive).map(to_json).collect();
    Response::ok(json!(out))
}

/// `POST /api/tasks {title, group?, kind?, tags?, body?}`.
pub fn add(req: &Request) -> Result<Response, Response> {
    let title = req.required("title")?;
    let group = req.param("group").unwrap_or_else(|| "personal".into());
    let kind = req.param("kind").unwrap_or_else(|| "anytime".into());
    if !matches!(group.as_str(), "office" | "personal") {
        return Err(Response::error(400, "group is office|personal"));
    }
    if !matches!(kind.as_str(), "quick" | "today" | "anytime") {
        return Err(Response::error(400, "kind is quick|today|anytime"));
    }
    let tags = req.param("tags").unwrap_or_default();
    let body = req.param("body").unwrap_or_default();
    let all = load();
    let id = all.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let now = chrono_like();
    let line = format!("{id},{group},{} ,{},{kind},{tags},open,,{now},{now},,\n", csv(&title), csv(&body));
    let path = dash_db();
    if !path.exists() {
        let _ = std::fs::write(&path, format!("{HEADER}\n"));
    }
    use std::io::Write;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| Response::error(500, e.to_string()))?;
    let mut file = std::io::BufWriter::new(file);
    file.write_all(line.as_bytes()).map_err(|e| Response::error(500, e.to_string()))?;
    file.flush().map_err(|e| Response::error(500, e.to_string()))?;
    Ok(Response::ok(json!({ "id": id })))
}

/// `YYYY-MM-DD` in UTC; the Dash CLI sorts on it.
fn chrono_like() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Split CSV rows, honouring quoted fields and newlines inside quotes.
pub fn rows(text: &str) -> Vec<Vec<String>> {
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

/// Open tasks, for the Home counts.
pub fn open_count() -> i64 {
    load().iter().filter(|t| t.state != "closed").count() as i64
}
