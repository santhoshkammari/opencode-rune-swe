//! OpenCode automations (timers, crons and watches agents create with their automation tool),
//! read and controlled through the local `opencode serve --service` API, so the phone and the
//! desktop show the same list OpenCode runs. Ported from `lumo-rune`'s `serve/automations.rs`.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::server::http::{Request, Response};

/// `~/.local/state/opencode/service.json`: the running service's URL and private password.
fn service() -> Result<(String, String), String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let file = PathBuf::from(home).join(".local/state/opencode/service.json");
    let v: Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or_else(|| "OpenCode service isn't running (opencode serve --service)".to_string())?;
    let url = v["url"].as_str().unwrap_or("http://127.0.0.1:4097").replace("0.0.0.0", "127.0.0.1");
    let auth = format!("Basic {}", crate::media::encode(format!("opencode:{}", v["password"].as_str().unwrap_or("")).as_bytes()));
    Ok((url, auth))
}

fn call(method: &str, path: &str) -> Result<Value, String> {
    let (url, auth) = service()?;
    let full = format!("{url}/api/experimental/automation{path}");
    let agent: ureq::Agent = net_trust::agent_config_for(&url).http_status_as_error(false).max_redirects(0).proxy(None).build().into();
    let mut res = match method {
        "DELETE" => agent.delete(&full).header("Authorization", &auth).call(),
        "POST" => agent.post(&full).header("Authorization", &auth).send_empty(),
        _ => agent.get(&full).header("Authorization", &auth).call(),
    }
    .map_err(|e| format!("OpenCode: {e}"))?;
    let text = res.body_mut().read_to_string().unwrap_or_default();
    Ok(serde_json::from_str::<Value>(&text).map(|v| v["data"].clone()).unwrap_or(Value::Null))
}

/// Every automation, active first, then by next run.
pub fn fetch() -> Result<Vec<Value>, String> {
    let mut rows = match call("GET", "")? {
        Value::Array(a) => a,
        _ => vec![],
    };
    let rank = |v: &Value| match v["status"].as_str() {
        Some("active") => 0,
        Some("paused") => 1,
        _ => 2,
    };
    rows.sort_by_key(|v| (rank(v), v["nextDueAt"].as_i64().unwrap_or(i64::MAX), -v["time"]["updated"].as_i64().unwrap_or(0)));
    Ok(rows)
}

/// Pause, resume or delete one automation.
pub fn run(id: &str, op: &str) -> Result<(), String> {
    if !id.starts_with("aut_") || id.contains('/') {
        return Err("bad automation id".into());
    }
    match op {
        "pause" | "resume" => call("POST", &format!("/{id}/{op}"))?,
        "delete" => call("DELETE", &format!("/{id}"))?,
        _ => return Err("unknown action".into()),
    };
    Ok(())
}

/// Asks an agent (kiwi by default) in its DM to create the automation with OpenCode's own
/// automation tool, the same as typing `/automation …` to it. Returns the DM channel id.
pub fn ask(request: &str, agent: &str) -> Result<i64, String> {
    let handle = if agent.is_empty() { "kiwi" } else { agent };
    let dm = crate::open_dm(handle)?;
    let body = format!("Create an OpenCode automation with your automation tool, then reply with its name, trigger and next run in one line.\n\nWhat I want: {request}");
    crate::post(dm, crate::HUMAN, &body)?;
    let board = crate::load_board(None);
    if let Some(ch) = board.channels.iter().find(|c| c.id == dm) {
        let targets = crate::turn::targets(&board, ch, &body);
        crate::turn::start_turns(&targets, dm, &crate::turn::TurnDeps::production());
    }
    Ok(dm)
}

/// `GET /api/automations`.
pub fn list() -> Result<Response, Response> {
    fetch().map(|rows| Response::ok(Value::Array(rows))).map_err(|e| Response::error(500, e))
}

/// `POST /api/automations/{id}/{pause|resume|delete}`.
pub fn act(id: &str, op: &str) -> Result<Response, Response> {
    run(id, op).map(|_| Response::done()).map_err(|e| Response::error(400, e))
}

/// `POST /api/automations {request, agent?}` → `{channel}`.
pub fn create(req: &Request) -> Result<Response, Response> {
    let request = req.required("request")?;
    let agent = req.param("agent").unwrap_or_default();
    ask(&request, &agent).map(|dm| Response::ok(json!({ "channel": dm }))).map_err(|e| Response::error(500, e))
}
