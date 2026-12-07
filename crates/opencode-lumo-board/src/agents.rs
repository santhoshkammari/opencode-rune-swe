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

/// The same failure as a plain string, for the desktop pages that call this module in-process
/// instead of going through the board's HTTP routes.
fn failed(e: impl std::fmt::Debug) -> String {
    forget();
    format!("opencode: {e:?}")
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

/// One session as `/api/sessions` lists it: what the phone's `Session` decodes.
#[derive(Clone, Debug, Default)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub directory: String,
    pub updated: i64,
    pub status: String,
    pub model: String,
    pub agent: String,
}

/// The sessions the board lists, newest first as OpenCode returns them: the active ones, or the
/// archived ones. The same read the HTTP route does, without the request.
pub fn session_rows(archived: bool) -> Result<Vec<SessionRow>, String> {
    let (path, want_archived) = if archived { ("/api/session?archived=true&limit=60", true) } else { ("/api/session?limit=120", false) };
    let v = server().read(path).map_err(failed)?;
    let manual = manual_unread();
    Ok(parse_sessions(&v)
        .into_iter()
        .filter(|s| s.parent.is_none() && if want_archived { s.archived.is_some() } else { s.archived.is_none() })
        .map(|s| SessionRow {
            status: if want_archived { "archived".to_string() } else { status(&s, &manual).to_string() },
            id: s.id,
            title: s.title,
            directory: s.directory,
            updated: s.updated,
            model: s.model.id,
            agent: s.agent,
        })
        .collect())
}

/// `GET /api/sessions` (and `?archived=1`).
pub fn sessions(req: &Request) -> Response {
    let archived = req.param("archived").is_some_and(|a| a == "1" || a == "true");
    match session_rows(archived) {
        Ok(rows) => Response::ok(json!(
            rows.iter()
                .map(|s| json!({
                    "id": s.id, "title": s.title, "directory": s.directory, "updated": s.updated,
                    "status": s.status, "model": s.model, "agent": s.agent,
                }))
                .collect::<Vec<_>>()
        )),
        Err(e) => Response::error(502, e),
    }
}

fn tool_status(s: &ToolStatus) -> &'static str {
    match s {
        ToolStatus::Pending => "pending",
        ToolStatus::Running => "running",
        ToolStatus::Completed => "done",
        ToolStatus::Error => "error",
    }
}

/// One tool step of an assistant message.
#[derive(Clone, Debug, Default)]
pub struct ToolLine {
    pub name: String,
    pub title: String,
    pub status: String,
}

/// One message of a session's transcript, flattened the way `/api/sessions/{id}/messages` is.
#[derive(Clone, Debug, Default)]
pub struct SessionLine {
    pub id: String,
    pub role: String,
    pub text: String,
    pub tools: Vec<ToolLine>,
}

fn flatten(m: &Message) -> Option<SessionLine> {
    Some(match m {
        Message::User { id, text } => SessionLine { id: id.clone(), role: "user".into(), text: text.clone(), tools: vec![] },
        Message::Assistant(a) => {
            let text: Vec<&str> = a.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect();
            let tools: Vec<ToolLine> = a
                .parts
                .iter()
                .filter_map(|p| {
                    if let Part::Tool { name, title, status, .. } = p {
                        Some(ToolLine { name: name.clone(), title: title.clone(), status: tool_status(status).to_string() })
                    } else {
                        None
                    }
                })
                .collect();
            let mut text = text.join("\n\n");
            if let Some(e) = &a.error {
                text.push_str(&format!("\n\n⚠️ {e}"));
            }
            SessionLine { id: a.id.clone(), role: "assistant".into(), text, tools }
        }
        Message::Note { id, text, .. } => SessionLine { id: id.clone(), role: "shell".into(), text: text.clone(), tools: vec![] },
        _ => return None,
    })
}

/// The lines of a session's transcript in the order the board serves them, and whether a turn is
/// still running. The same read as `messages`, without the request.
pub fn session_transcript(session: &str) -> Result<(Vec<SessionLine>, bool), String> {
    let v = server().read(&format!("/api/session/{session}/message?limit=80&order=desc")).map_err(failed)?;
    let parsed = parse_messages(&v);
    let working = parsed.iter().any(|m| matches!(m, Message::Assistant(a) if a.completed.is_none()));
    Ok((parsed.iter().filter_map(flatten).collect(), working))
}

/// `GET /api/sessions/{id}/messages`.
pub fn messages(session: &str) -> Response {
    match session_transcript(session) {
        Ok((lines, working)) => {
            let list: Vec<Value> = lines
                .iter()
                .map(|m| {
                    let tools: Vec<Value> = m.tools.iter().map(|t| json!({ "name": t.name, "title": t.title, "status": t.status })).collect();
                    json!({ "id": m.id, "role": m.role, "text": m.text, "tools": tools })
                })
                .collect();
            Response::ok(json!({ "messages": list, "working": working }))
        }
        Err(e) => Response::error(502, e),
    }
}

/// Send a prompt to a session: mid-turn the follow-up setting decides steer or queue.
pub fn session_prompt(session: &str, text: &str) -> Result<(), String> {
    let delivery = match follow_up() {
        crate::turn::Delivery::Queue => opencode_kit::model::Delivery::Queue,
        crate::turn::Delivery::Steer => opencode_kit::model::Delivery::Steer,
    };
    let prompt = opencode_kit::prompt::Prompt { text: text.to_string(), delivery: Some(delivery), ..Default::default() };
    server().send(session, &prompt).map_err(failed)?;
    Ok(())
}

/// `POST /api/sessions/{id}/prompt {text}`.
pub fn prompt(session: &str, req: &Request) -> Result<Response, Response> {
    session_prompt(session, &req.required("text")?).map_err(|e| Response::error(502, e))?;
    Ok(Response::done())
}

/// Interrupt the session's running turn.
pub fn session_stop(session: &str) -> Result<(), String> {
    server().interrupt(session).map_err(failed)
}

/// `POST /api/sessions/{id}/stop`.
pub fn stop(session: &str) -> Response {
    match session_stop(session) {
        Ok(()) => Response::done(),
        Err(e) => Response::error(502, e),
    }
}

/// Start a session in `directory`: the phone's `POST /api/sessions {directory}`. Answers the new
/// session's id and title, so the page can open it.
pub fn start_session(directory: &str) -> Result<SessionRow, String> {
    let v = server().write("POST", "/api/session", Some(json!({ "directory": directory }))).map_err(failed)?;
    let s = if v["data"].is_object() { &v["data"] } else { &v };
    let info = opencode_kit::model::parse_session(s);
    if info.id.is_empty() {
        return Err("the server started no session".into());
    }
    Ok(SessionRow {
        id: info.id,
        title: info.title,
        directory: if info.directory.is_empty() { directory.to_string() } else { info.directory },
        updated: info.updated,
        status: "idle".into(),
        model: info.model.id,
        agent: info.agent,
    })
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
fn info(id: &str) -> Result<(Server, SessionInfo), String> {
    let server = server();
    let v = server.read(&format!("/api/session/{id}")).map_err(failed)?;
    let s = opencode_kit::model::parse_session(if v["data"].is_object() { &v["data"] } else { &v });
    if s.id.is_empty() {
        return Err("no such session".to_string());
    }
    Ok((server, s))
}

/// OpenCode records the view, and the manual unread flag is cleared.
pub fn session_read(id: &str) -> Result<(), String> {
    let (server, s) = info(id)?;
    server.view(&s.id, s.idle.unwrap_or(0)).map_err(failed)?;
    let mut ids = manual_unread();
    ids.retain(|m| m != id);
    set_manual_unread(&ids)
}

/// `POST /api/sessions/{id}/read`.
pub fn read(id: &str) -> Result<Response, Response> {
    session_read(id).map_err(|e| Response::error(502, e))?;
    Ok(Response::ok(json!({ "ok": true })))
}

/// Flag a session unread by hand. Only a session OpenCode knows can be flagged.
pub fn session_unread(id: &str) -> Result<(), String> {
    info(id)?;
    let mut ids = manual_unread();
    if !ids.iter().any(|m| m == id) {
        ids.push(id.to_string());
    }
    set_manual_unread(&ids)
}

/// `POST /api/sessions/{id}/unread`.
pub fn unread(id: &str) -> Result<Response, Response> {
    session_unread(id).map_err(|e| Response::error(500, e))?;
    Ok(Response::done())
}

/// Archive (or unarchive) a session.
pub fn session_archive(id: &str, on: bool) -> Result<(), String> {
    let server = server();
    let r = if on { server.archive(id) } else { server.unarchive(id) };
    r.map_err(failed)
}

/// `POST /api/sessions/{id}/archive` and `/unarchive`.
pub fn archive(id: &str, on: bool) -> Result<Response, Response> {
    session_archive(id, on).map_err(|e| Response::error(502, e))?;
    Ok(Response::done())
}
