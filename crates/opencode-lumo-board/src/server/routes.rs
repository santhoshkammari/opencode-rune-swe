//! Board routes on the board server. The shape of every response matches `lumo-rune`'s
//! `serve/board.rs` because the iPhone app is the same client.

use serde_json::{Value, json};

use crate::store::{self, Member};
use crate::{HUMAN, locks, turn};

use super::http::{Request, Response};

/// `GET /api/channels`: id, name, topic, dm, unread, working.
pub fn channels() -> Response {
    let board = store::load_board(None);
    if let Some(e) = board.error {
        return Response::error(500, e);
    }
    let list: Vec<Value> = board
        .channels
        .iter()
        .map(|c| {
            let working = board.members.iter().any(|m| m.kind == "agent" && locks::turn_busy(&m.handle, c.id));
            json!({ "id": c.id, "name": c.name, "topic": c.topic, "dm": c.dm, "unread": c.unread, "working": working })
        })
        .collect();
    Response::ok(json!(list))
}

pub fn create_channel(req: &Request) -> Result<Response, Response> {
    let name = req.required("name")?;
    Ok(Response::from_result(store::create_channel(&name).map(|id| json!({ "id": id }))))
}

pub fn open_dm(req: &Request) -> Result<Response, Response> {
    let handle = req.required("handle")?;
    Ok(Response::from_result(store::open_dm(&handle).map(|id| json!({ "id": id }))))
}

pub fn messages(channel: i64) -> Response {
    let board = store::load_board(Some(channel));
    if let Some(e) = board.error {
        return Response::error(500, e);
    }
    let list: Vec<Value> = board
        .messages
        .iter()
        .map(|m| json!({ "id": m.id, "author": m.author, "body": m.body, "at": m.at, "replies": m.replies }))
        .collect();
    Response::ok(json!(list))
}

/// Post as the human, then wake the agents the message addresses: the same chain as the desktop
/// composer. Agents mid-turn get the message in that turn (steer or queue); the rest start one.
pub fn send(channel: i64, req: &Request) -> Result<Response, Response> {
    let body = req.required("body")?.trim().to_string();
    if body == "/clear" {
        return Ok(clear(channel));
    }
    let board = store::load_board(None);
    let Some(ch) = board.channels.iter().find(|c| c.id == channel).cloned() else {
        return Err(Response::error(404, "no such channel"));
    };
    let id = store::post(channel, HUMAN, &body).map_err(|e| Response::error(500, e))?;
    let deps = turn::TurnDeps::production();
    let fresh: Vec<String> = turn::targets(&board, &ch, &body)
        .into_iter()
        .filter(|handle| !turn::deliver_live(handle, channel, id, &body, &deps))
        .collect();
    turn::start_turns(&fresh, channel, &deps);
    Ok(Response::ok(json!({ "id": id })))
}

/// `GET /api/channels/:id/working`: the agents answering in that channel right now.
pub fn working(channel: i64) -> Response {
    let board = store::load_board(None);
    let list: Vec<Value> = board
        .members
        .iter()
        .filter(|m| m.kind == "agent" && locks::turn_busy(&m.handle, channel))
        .map(|m| json!({ "handle": m.handle, "display": m.display }))
        .collect();
    Response::ok(json!(list))
}

pub fn clear(channel: i64) -> Response {
    Response::from_result(store::clear_channel(channel).map(|()| json!({ "ok": true })))
}

pub fn delete_channel(channel: i64) -> Response {
    Response::from_result(store::delete_channel(channel).map(|()| json!({ "ok": true })))
}

pub fn members() -> Response {
    let board = store::load_board(None);
    if let Some(e) = board.error {
        return Response::error(500, e);
    }
    let list: Vec<Value> = board
        .members
        .iter()
        .map(|m| {
            json!({
                "handle": m.handle, "kind": m.kind, "display": m.display, "persona": m.persona,
                "model": m.model, "directory": m.directory, "agent": m.agent, "effort": m.effort,
            })
        })
        .collect();
    Response::ok(json!(list))
}

pub fn save_agent(req: &Request) -> Result<Response, Response> {
    let handle = req.required("handle")?.trim().to_lowercase();
    let field = |k: &str| req.param(k).unwrap_or_default().trim().to_string();
    let display = Some(field("display")).filter(|d| !d.is_empty()).unwrap_or_else(|| handle.clone());
    let m = Member {
        handle,
        kind: "agent".into(),
        display,
        persona: field("persona"),
        model: field("model"),
        directory: field("directory"),
        agent: field("agent"),
        effort: field("effort"),
        permission: field("permission"),
        tools_off: field("tools_off"),
    };
    Ok(Response::from_result(store::save_agent(&m).map(|()| json!({}))))
}

pub fn delete_agent(handle: &str) -> Response {
    Response::from_result(store::delete_agent(handle).map(|()| json!({})))
}

/// `GET /api/health`: the liveness probe the desktop and the QA harness use.
pub fn health() -> Response {
    let board = store::load_board(None);
    match board.error {
        Some(e) => Response::error(500, e),
        None => Response::ok(json!({
            "ok": true,
            "channels": board.channels.len(),
            "members": board.members.len(),
        })),
    }
}

/// `GET /api/home/counts`: what the Home grid cards need in one call.
pub fn counts() -> Response {
    let board = store::load_board(None);
    if let Some(e) = board.error {
        return Response::error(500, e);
    }
    let unread: i64 = board.channels.iter().map(|c| c.unread).sum();
    let agents = board.members.iter().filter(|m| m.kind == "agent").count();
    let dms = board.channels.iter().filter(|c| c.dm).count();
    let working = board
        .members
        .iter()
        .filter(|m| m.kind == "agent" && board.channels.iter().any(|c| locks::turn_busy(&m.handle, c.id)))
        .count();
    Response::ok(json!({
        "unread": unread,
        "channels": board.channels.iter().filter(|c| !c.dm).count(),
        "dms": dms,
        "agents": agents,
        "working": working,
        "mentions": 0,
        "tasks": crate::dash::open_count(),
        "skills": skills_count(),
        "automations": 0,
        "prs": 0,
        "changes": 0,
        "fuel": crate::fuel::window(24).tokens,
    }))
}

/// `GET /api/skills`: SKILL.md files in the workspace, by name.
pub fn skills() -> Response {
    use std::path::Path;
    fn walk(dir: &Path, out: &mut Vec<Value>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.file_name().is_some_and(|n| n == "SKILL.md") {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                let field = |key: &str| {
                    text.strip_prefix("---")
                        .and_then(|t| t.split("\n---").next())
                        .and_then(|body| body.lines().find_map(|l| l.strip_prefix(&format!("{key}:"))))
                        .map(|v| v.trim().trim_matches('"').to_string())
                        .unwrap_or_default()
                };
                let dir_name = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let name = Some(field("name")).filter(|n| !n.is_empty()).unwrap_or(dir_name);
                out.push(json!({ "name": name, "description": field("description"), "path": p.display().to_string() }));
            }
        }
    }
    let root = crate::dirs::workspace().join("opencode");
    let mut out = Vec::new();
    walk(&root.join("skills"), &mut out);
    walk(&root.join("workflows"), &mut out);
    Response::ok(json!(out))
}

fn skills_count() -> i64 {
    fn walk(dir: &std::path::Path) -> i64 {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        let mut n = 0;
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                n += walk(&p);
            } else if p.file_name().is_some_and(|n| n == "SKILL.md") {
                n += 1;
            }
        }
        n
    }
    let root = crate::dirs::workspace().join("opencode");
    walk(&root.join("skills")) + walk(&root.join("workflows"))
}
