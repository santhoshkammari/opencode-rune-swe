//! Dash tasks (`dash.csv`), ported from `lumo-rune`'s `dash.rs`: the CLI's columns, quoted
//! bodies, comments as JSON, and an atomic rewrite so a crash cannot truncate the store.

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

#[derive(Clone, Debug, Default)]
struct Issue {
    id: u32,
    group: String,
    title: String,
    body: String,
    kind: String,
    tags: String,
    state: String,
    milestone: String,
    created: String,
    updated: String,
    closed: String,
    comments: Vec<Value>,
}

impl Issue {
    fn json(&self) -> Value {
        json!({
            "id": self.id, "group": self.group, "title": self.title, "body": self.body,
            "kind": self.kind, "tags": self.tags, "state": self.state, "milestone": self.milestone,
            "created": self.created, "updated": self.updated, "closed": self.closed,
            "comments": self.comments,
        })
    }
}

fn load() -> Result<Vec<Issue>, String> {
    let text = match std::fs::read_to_string(dash_db()) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("dash: {e}")),
    };
    let mut rows = rows(&text).into_iter();
    let header = rows.next().unwrap_or_default();
    let col = |name: &str| header.iter().position(|h| h == name);
    let (Some(id), Some(title), Some(state), Some(updated)) = (col("id"), col("title"), col("state"), col("updated")) else {
        return Ok(Vec::new());
    };
    let (group, kind, body, tags, milestone, created, closed, comments) =
        (col("group"), col("type"), col("body"), col("tags"), col("milestone"), col("created"), col("closed"), col("comments"));
    let get = |r: &[String], i: Option<usize>| i.and_then(|i| r.get(i)).cloned().unwrap_or_default();
    Ok(rows
        .into_iter()
        .filter(|r| !r.is_empty())
        .map(|r| Issue {
            id: get(&r, Some(id)).parse().unwrap_or(0),
            group: {
                let v = get(&r, group);
                if v.is_empty() { "office".into() } else { v }
            },
            title: get(&r, Some(title)),
            body: get(&r, body),
            kind: {
                let v = get(&r, kind);
                if v.is_empty() { "anytime".into() } else { v }
            },
            tags: get(&r, tags),
            state: get(&r, Some(state)),
            milestone: get(&r, milestone),
            created: get(&r, created),
            updated: get(&r, Some(updated)),
            closed: get(&r, closed),
            comments: serde_json::from_str::<Value>(&get(&r, comments)).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default(),
        })
        .collect())
}

fn save(rows: &[Issue]) -> Result<(), String> {
    let path = dash_db();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut text = String::from(HEADER);
    text.push('\n');
    for r in rows {
        text.push_str(&line(&[
            r.id.to_string(),
            r.group.clone(),
            r.title.clone(),
            r.body.clone(),
            r.kind.clone(),
            r.tags.clone(),
            r.state.clone(),
            r.milestone.clone(),
            r.created.clone(),
            r.updated.clone(),
            r.closed.clone(),
            serde_json::to_string(&r.comments).unwrap_or_else(|_| "[]".into()),
        ]));
        text.push('\n');
    }
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn line(fields: &[String]) -> String {
    fields
        .iter()
        .map(|f| {
            if f.chars().any(|c| matches!(c, ',' | '"' | '\n' | '\r')) {
                format!("\"{}\"", f.replace('"', "\"\""))
            } else {
                f.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn now() -> (String, String) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    (format!("{y:04}-{m:02}-{d:02}"), format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, (rem % 3600) / 60))
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// One task as a desktop view needs it.
#[derive(Clone, Debug)]
pub struct TaskRow {
    pub id: u32,
    pub group: String,
    pub title: String,
    pub body: String,
    pub kind: String,
    pub tags: String,
    pub state: String,
    pub updated: String,
    pub comments: Vec<(String, String)>,
}

impl TaskRow {
    /// The comma-separated tags split and trimmed, still in their stored order.
    pub fn tag_list(&self) -> Vec<String> {
        self.tags.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
    }
}

fn task_row(t: Issue) -> TaskRow {
    TaskRow {
        id: t.id,
        group: t.group,
        title: t.title,
        body: t.body,
        kind: t.kind,
        tags: t.tags,
        state: t.state,
        updated: t.updated,
        comments: t.comments.iter().map(|c| (c["author"].as_str().unwrap_or("").to_string(), c["body"].as_str().unwrap_or("").to_string())).collect(),
    }
}

/// Open or archived tasks, oldest id first.
pub fn list_rows(archive: bool) -> Vec<TaskRow> {
    load().unwrap_or_default().into_iter().filter(|t| (t.state == "closed") == archive).map(task_row).collect()
}

/// One task by id, open or archived.
pub fn find_row(id: u32) -> Option<TaskRow> {
    load().ok()?.into_iter().find(|t| t.id == id).map(task_row)
}

/// Validate the three columns the phone and the CLI constrain, so the desktop cannot write a
/// row they would reject.
fn check(group: &str, kind: &str) -> Result<(), String> {
    if !matches!(group, "office" | "personal") {
        return Err("group is office|personal".into());
    }
    if !matches!(kind, "quick" | "today" | "anytime") {
        return Err("kind is quick|today|anytime".into());
    }
    Ok(())
}

/// Save a task's edit from the desktop: the same columns `POST /api/tasks/{id}` writes.
pub fn edit_task(id: u32, title: &str, body: &str, group: &str, kind: &str, tags: &str) -> Result<(), String> {
    if title.trim().is_empty() {
        return Err("title is required".into());
    }
    check(group, kind)?;
    let mut rows = load()?;
    let i = rows.iter().position(|t| t.id == id).ok_or("no such task")?;
    let (_, updated) = now();
    {
        let t = &mut rows[i];
        t.title = title.trim().to_string();
        t.body = body.to_string();
        t.group = group.to_string();
        t.kind = kind.to_string();
        t.tags = tags.trim().to_string();
        t.updated = updated;
    }
    save(&rows)
}

/// Move one open task between today / quick / anytime, the phone's swipe-left action.
pub fn set_kind(id: u32, kind: &str) -> Result<(), String> {
    if !matches!(kind, "quick" | "today" | "anytime") {
        return Err("kind is quick|today|anytime".into());
    }
    let mut rows = load()?;
    let i = rows.iter().position(|t| t.id == id).ok_or("no such task")?;
    let (_, updated) = now();
    rows[i].kind = kind.to_string();
    rows[i].updated = updated;
    save(&rows)
}

/// Case- and accent-insensitive match on every word of the query, as the phone's
/// `Slackish.matches` does for its Dash search.
pub fn matches(query: &str, fields: &[&str]) -> bool {
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    if words.is_empty() {
        return true;
    }
    let hay = fold(&fields.join(" "));
    words.iter().all(|w| hay.contains(w.as_str()))
}

/// Lowercase and strip the common Latin accents so `cafe` finds `café`.
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let base = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            other => other,
        };
        out.extend(base.to_lowercase());
    }
    out
}

/// Add a task from the desktop: the same validation as `POST /api/tasks`.
pub fn add_task(title: &str, group: &str, kind: &str, tags: &str, body: &str) -> Result<u32, String> {
    if title.trim().is_empty() {
        return Err("title is required".into());
    }
    if !matches!(group, "office" | "personal") {
        return Err("group is office|personal".into());
    }
    if !matches!(kind, "quick" | "today" | "anytime") {
        return Err("kind is quick|today|anytime".into());
    }
    let mut rows = load()?;
    let (created, updated) = now();
    let id = rows.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    rows.push(Issue {
        id,
        group: group.into(),
        title: title.trim().to_string(),
        body: body.into(),
        kind: kind.into(),
        tags: tags.into(),
        state: "open".into(),
        milestone: String::new(),
        created,
        updated,
        closed: String::new(),
        comments: Vec::new(),
    });
    save(&rows)?;
    Ok(id)
}

/// Archive or restore a task from the desktop.
pub fn set_archived(id: u32, archived: bool) -> Result<(), String> {
    let mut rows = load()?;
    let i = rows.iter().position(|t| t.id == id).ok_or("no such task")?;
    let (_, updated) = now();
    rows[i].state = if archived { "closed" } else { "open" }.into();
    rows[i].updated = updated.clone();
    rows[i].closed = if archived { updated } else { String::new() };
    save(&rows)
}

/// `GET /api/tasks` and `?archive=1`.
pub fn list(req: &Request) -> Response {
    let archive = req.param("archive").is_some_and(|a| a == "1" || a == "true");
    match load() {
        Ok(rows) => {
            let out: Vec<Value> = rows.iter().filter(|t| (t.state == "closed") == archive).map(Issue::json).collect();
            Response::ok(json!(out))
        }
        Err(e) => Response::error(500, e),
    }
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
    let id = add_task(&title, &group, &kind, &req.param("tags").unwrap_or_default(), &req.param("body").unwrap_or_default()).map_err(|e| Response::error(500, e))?;
    Ok(Response::ok(json!({ "id": id })))
}

fn find(rows: &[Issue], id: u32) -> Result<usize, Response> {
    rows.iter().position(|t| t.id == id).ok_or_else(|| Response::error(404, "no such task"))
}

/// `POST /api/tasks/{id}`: title, body, group, kind, tags, milestone, comment.
pub fn edit(id: u32, req: &Request) -> Result<Response, Response> {
    let mut rows = load().map_err(fail)?;
    let i = find(&rows, id)?;
    let (_, updated) = now();
    {
        let t = &mut rows[i];
        if let Some(v) = req.param("title") {
            if !v.trim().is_empty() {
                t.title = v.trim().to_string();
            }
        }
        if let Some(v) = req.param("body") {
            t.body = v;
        }
        if let Some(v) = req.param("group") {
            if !matches!(v.as_str(), "office" | "personal") {
                return Err(Response::error(400, "group is office|personal"));
            }
            t.group = v;
        }
        if let Some(v) = req.param("kind") {
            if !matches!(v.as_str(), "quick" | "today" | "anytime") {
                return Err(Response::error(400, "kind is quick|today|anytime"));
            }
            t.kind = v;
        }
        if let Some(v) = req.param("tags") {
            t.tags = v;
        }
        if let Some(v) = req.param("milestone") {
            t.milestone = v;
        }
        if let Some(v) = req.param("comment").filter(|c| !c.trim().is_empty()) {
            let author = req.param("from").unwrap_or_else(|| crate::HUMAN.to_string());
            let at = now().1;
            t.comments.push(json!({ "author": author, "body": v, "at": at }));
        }
        t.updated = updated;
    }
    save(&rows).map_err(fail)?;
    Ok(Response::ok(rows[i].json()))
}

/// `POST /api/tasks/{id}/archive`.
pub fn archive(id: u32) -> Response {
    set_state(id, "closed")
}

/// `POST /api/tasks/{id}/restore`.
pub fn restore(id: u32) -> Response {
    set_state(id, "open")
}

fn set_state(id: u32, state: &str) -> Response {
    let mut rows = match load() {
        Ok(rows) => rows,
        Err(e) => return Response::error(500, e),
    };
    let i = match find(&rows, id) {
        Ok(i) => i,
        Err(e) => return e,
    };
    let (_, updated) = now();
    rows[i].state = state.into();
    rows[i].updated = updated.clone();
    rows[i].closed = if state == "closed" { updated } else { String::new() };
    match save(&rows) {
        Ok(()) => Response::done(),
        Err(e) => Response::error(500, e),
    }
}

/// Open tasks, for the Home counts.
pub fn open_count() -> i64 {
    load().map(|rows| rows.iter().filter(|t| t.state != "closed").count() as i64).unwrap_or(0)
}

fn fail(e: String) -> Response {
    Response::error(500, e)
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
