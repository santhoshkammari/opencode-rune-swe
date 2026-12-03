//! OpenCode sessions flattened for the phone and the desktop board pages, ported from
//! `lumo-rune`'s `serve/agents.rs`. Read-only plus prompt/stop: the same JSON the iPhone's
//! `API.swift` decodes.

use std::sync::Mutex;

use opencode_kit::client::Server;
use opencode_kit::model::{Message, Part, SessionInfo, ToolStatus, parse_messages, parse_sessions};
use serde_json::{Value, json};

use crate::server::http::{Request, Response};

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn server() -> Server {
    let mut known = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    known.get_or_insert_with(|| opencode_kit::local_service::discover_local_server(&Server::new(&opencode_kit::client::default_server()))).clone()
}

/// Forget the server after a failed call, so the next one discovers it again.
fn forget() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn err(e: impl std::fmt::Debug) -> Response {
    forget();
    Response::error(502, format!("opencode: {e:?}"))
}

fn working(s: &SessionInfo) -> bool {
    s.busy.is_some_and(|b| s.idle.is_none_or(|i| b > i))
}

fn status(s: &SessionInfo, manual: &[String]) -> &'static str {
    if working(s) {
        "working"
    } else if manual.iter().any(|m| m == &s.id) {
        "unread"
    } else {
        "idle"
    }
}

/// Sessions the human marked unread by hand (`seen.manual` in `board.db`), so a status survives
/// a restart even when OpenCode has no unread flag of its own.
fn manual_unread() -> Vec<String> {
    crate::store::setting("seen.manual").unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

fn set_manual_unread(ids: &[String]) -> Result<(), String> {
    crate::store::set_setting("seen.manual", &ids.join(","))
}

/// `GET /api/sessions` (and `?archived=1`).
pub fn sessions(req: &Request) -> Response {
    let server = server();
    let archived = req.param("archived").is_some_and(|a| a == "1" || a == "true");
    let (path, want_archived) = if archived { ("/api/session?archived=true&limit=60", true) } else { ("/api/session?limit=120", false) };
    let v = match server.read(path) {
        Ok(v) => v,
        Err(e) => return err(e),
    };
    let manual = manual_unread();
    let out: Vec<Value> = parse_sessions(&v)
        .into_iter()
        .filter(|s| s.parent.is_none() && if want_archived { s.archived.is_some() } else { s.archived.is_none() })
        .map(|s| {
            let status = if want_archived { "archived" } else { status(&s, &manual) };
            json!({ "id": s.id, "title": s.title, "directory": s.directory, "updated": s.updated, "status": status, "model": s.model.id, "agent": s.agent })
        })
        .collect();
    Response::ok(json!(out))
}

fn tool_status(s: &ToolStatus) -> &'static str {
    match s {
        ToolStatus::Pending => "pending",
        ToolStatus::Running => "running",
        ToolStatus::Completed => "done",
        ToolStatus::Error => "error",
    }
}

fn flatten(m: &Message) -> Option<Value> {
    Some(match m {
        Message::User { id, text } => json!({ "id": id, "role": "user", "text": text, "tools": [] }),
        Message::Assistant(a) => {
            let text: Vec<&str> = a.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect();
            let tools: Vec<Value> = a
                .parts
                .iter()
                .filter_map(|p| if let Part::Tool { name, title, status, .. } = p { Some(json!({ "name": name, "title": title, "status": tool_status(status) })) } else { None })
                .collect();
            let mut text = text.join("\n\n");
            if let Some(e) = &a.error {
                text.push_str(&format!("\n\n⚠️ {e}"));
            }
            json!({ "id": a.id, "role": "assistant", "text": text, "tools": tools, "done": a.completed.is_some() })
        }
        Message::Note { id, text, .. } => json!({ "id": id, "role": "shell", "text": text, "tools": [] }),
        _ => return None,
    })
}

/// `GET /api/sessions/{id}/messages`.
pub fn messages(session: &str) -> Response {
    let v = match server().read(&format!("/api/session/{session}/message?limit=80&order=desc")) {
        Ok(v) => v,
        Err(e) => return err(e),
    };
    let parsed = parse_messages(&v);
    let working = parsed.iter().any(|m| matches!(m, Message::Assistant(a) if a.completed.is_none()));
    let list: Vec<Value> = parsed.iter().filter_map(flatten).collect();
    Response::ok(json!({ "messages": list, "working": working }))
}

/// `POST /api/sessions/{id}/prompt {text}`: mid-turn the follow-up setting decides steer or queue.
pub fn prompt(session: &str, req: &Request) -> Result<Response, Response> {
    let delivery = match follow_up() {
        crate::turn::Delivery::Queue => opencode_kit::model::Delivery::Queue,
        crate::turn::Delivery::Steer => opencode_kit::model::Delivery::Steer,
    };
    let prompt = opencode_kit::prompt::Prompt { text: req.required("text")?, delivery: Some(delivery), ..Default::default() };
    server().send(session, &prompt).map_err(err)?;
    Ok(Response::done())
}

/// `POST /api/sessions/{id}/stop`.
pub fn stop(session: &str) -> Response {
    match server().interrupt(session) {
        Ok(()) => Response::done(),
        Err(e) => err(e),
    }
}

/// `GET /api/catalog`: OpenCode's primary agents and chat models, best-effort. An unreachable
/// server answers empty lists, which the phone treats as "nothing to pick yet".
pub fn catalog() -> Response {
    let server = server();
    let list = |v: &Value| v["data"].as_array().or_else(|| v.as_array()).cloned().unwrap_or_default();
    let agent_list = list(&server.read("/api/agent").unwrap_or(Value::Null));
    let agents: Vec<Value> = agent_list
        .iter()
        .filter(|a| a["mode"].as_str() != Some("subagent") && a["hidden"].as_bool() != Some(true))
        .filter_map(|a| {
            let id = a["id"].as_str().unwrap_or("");
            (!id.is_empty()).then(|| json!({ "id": id, "name": a["name"].as_str().unwrap_or(id) }))
        })
        .collect();
    let model_list = list(&server.read("/api/model").unwrap_or(Value::Null));
    let models: Vec<Value> = model_list
        .iter()
        .filter(|m| m["type"].as_str().is_none_or(|t| t == "chat"))
        .map(|m| {
            let provider = m["providerID"].as_str().unwrap_or("");
            let id = m["modelID"].as_str().or(m["id"].as_str()).unwrap_or("");
            let efforts: Vec<Value> = m["variants"].as_array().map(|a| a.iter().filter_map(|x| x["id"].as_str().map(|s| json!(s))).collect()).unwrap_or_default();
            json!({ "id": format!("{provider}/{id}"), "name": m["name"].as_str().unwrap_or(id), "provider": provider, "efforts": efforts })
        })
        .collect();
    if agents.is_empty() && models.is_empty() {
        forget();
    }
    Response::ok(json!({ "agents": agents, "models": models }))
}

/// Settings › Follow-up behaviour: `steer` (default) or `queue`, kept in `board.db` under the
/// same key the turn engine reads (`turn::FOLLOW_UP_KEY`).
pub fn follow_up() -> crate::turn::Delivery {
    crate::turn::follow_up()
}

pub fn follow_up_of(value: Option<&str>) -> crate::turn::Delivery {
    match value.map(str::trim) {
        Some("queue") => crate::turn::Delivery::Queue,
        _ => crate::turn::Delivery::Steer,
    }
}

pub fn get_follow_up() -> Response {
    Response::ok(json!({ "followUp": follow_up().as_str() }))
}

pub fn set_follow_up(req: &Request) -> Result<Response, Response> {
    let d = follow_up_of(Some(req.required("followUp")?.as_str()));
    crate::turn::set_follow_up(d).map_err(|e| Response::error(500, e))?;
    Ok(get_follow_up())
}

/// One session's info; `GET /api/session/{id}` answers `{"data": {...}}` on newer servers.
fn info(id: &str) -> Result<(Server, SessionInfo), Response> {
    let server = server();
    let v = server.read(&format!("/api/session/{id}")).map_err(err)?;
    let s = opencode_kit::model::parse_session(if v["data"].is_object() { &v["data"] } else { &v });
    if s.id.is_empty() {
        return Err(Response::error(404, "no such session"));
    }
    Ok((server, s))
}

/// `POST /api/sessions/{id}/read`: OpenCode records the view, and the manual flag is cleared.
pub fn read(id: &str) -> Result<Response, Response> {
    let (server, s) = info(id)?;
    server.view(&s.id, s.idle.unwrap_or(0)).map_err(|e| Response::error(502, format!("opencode: {e:?}")))?;
    let mut ids = manual_unread();
    ids.retain(|m| m != id);
    set_manual_unread(&ids).map_err(|e| Response::error(500, e))?;
    Ok(Response::ok(json!({ "ok": true })))
}

/// `POST /api/sessions/{id}/unread`: only a session OpenCode knows can be flagged.
pub fn unread(id: &str) -> Result<Response, Response> {
    info(id)?;
    let mut ids = manual_unread();
    if !ids.iter().any(|m| m == id) {
        ids.push(id.to_string());
    }
    set_manual_unread(&ids).map_err(|e| Response::error(500, e))?;
    Ok(Response::done())
}

/// `POST /api/sessions/{id}/archive` and `/unarchive`.
pub fn archive(id: &str, on: bool) -> Result<Response, Response> {
    let server = server();
    let r = if on { server.archive(id) } else { server.unarchive(id) };
    r.map_err(|e| {
        forget();
        Response::error(502, format!("opencode: {e:?}"))
    })?;
    Ok(Response::done())
}
