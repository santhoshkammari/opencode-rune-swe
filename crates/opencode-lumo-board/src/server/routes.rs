//! Board routes on the board server. The shape of every response matches `lumo-rune`'s
//! `serve/board.rs` because the iPhone app is the same client.

use serde_json::{Value, json};

use crate::store::{self, Member};
use crate::HUMAN;

use super::http::{Request, Response};

/// `GET /api/channels`: id, name, topic, dm, unread, working.
pub fn channels() -> Response {
    let board = store::load_board(None);
    if let Some(e) = board.error {
        return Response::error(500, e);
    }
    // TODO(lumo-port): fold live turn state in once the turn engine lands. Until then no agent is
    // reported as working, which is what a sleeping board looks like.
    let list: Vec<Value> = board
        .channels
        .iter()
        .map(|c| json!({ "id": c.id, "name": c.name, "topic": c.topic, "dm": c.dm, "unread": c.unread, "working": false }))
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

/// Post as the human. Waking the addressed agents needs the turn engine; until it lands the
/// message is stored and the board lists it (the desktop app still drives its own turns).
pub fn send(channel: i64, req: &Request) -> Result<Response, Response> {
    let body = req.required("body")?.trim().to_string();
    if body == "/clear" {
        return Ok(clear(channel));
    }
    let id = store::post(channel, HUMAN, &body).map_err(|e| Response::error(500, e))?;
    Ok(Response::ok(json!({ "id": id })))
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
    Response::ok(json!({
        "unread": unread,
        "channels": board.channels.iter().filter(|c| !c.dm).count(),
        "dms": dms,
        "agents": agents,
        "working": 0,
        "mentions": 0,
    }))
}
