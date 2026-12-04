//! The Lumo chat (the assistant in the workspace) and a repo's PR conversations. Notes are JSON
//! files; a chat message also starts a kiwi turn in the background that appends its reply.

use std::path::PathBuf;

use serde_json::json;

use crate::convo::{self, Note};
use crate::server::http::{Request, Response};

pub fn chat_dir() -> PathBuf {
    crate::dirs::state_dir().join("chat")
}

const CHAT_KEY: &str = "chat";

/// The chat's notes, for the desktop page.
pub fn notes() -> Vec<Note> {
    convo::load(&chat_dir(), CHAT_KEY)
}

/// Append the human's message and start the reply thread (the phone's POST does the same).
pub fn send(body: &str) -> Result<Vec<Note>, String> {
    let notes = convo::add(&chat_dir(), CHAT_KEY, crate::HUMAN, body)?;
    spawn_reply(notes.clone());
    Ok(notes)
}

/// `GET /api/chat`.
pub fn chat() -> Response {
    Response::ok(convo::notes_json(&convo::load(&chat_dir(), CHAT_KEY)))
}

/// `POST /api/chat {body}`: store the message, answer from a kiwi turn in the background.
pub fn send_chat(req: &Request) -> Result<Response, Response> {
    let body = req.required("body")?.trim().to_string();
    let notes = convo::add(&chat_dir(), CHAT_KEY, crate::HUMAN, &body).map_err(|e| Response::error(500, e))?;
    spawn_reply(notes.clone());
    Ok(Response::ok(convo::notes_json(&notes)))
}

/// `POST /api/chat/new`: start the conversation over.
pub fn new_chat() -> Response {
    let path = chat_dir().join(format!("{CHAT_KEY}.json"));
    let _ = std::fs::remove_file(path);
    Response::ok(json!([]))
}

/// One kiwi turn with the conversation as context, appended when it finishes. Runs on its own
/// thread so the phone's POST returns at once and its next poll picks the reply up.
fn spawn_reply(notes: Vec<Note>) {
    std::thread::spawn(move || {
        let board = crate::load_board(None);
        let Some(agent) = board.members.iter().find(|m| m.kind == "agent" && m.handle == "kiwi") else { return };
        let dir = if agent.directory.is_empty() { std::env::var("HOME").unwrap_or_else(|_| "/".into()) } else { agent.directory.clone() };
        let history: String = notes.iter().map(|n| format!("{}: {}\n", n.author, n.body)).collect();
        let prompt = format!("You are Lumo, the assistant in this workspace. Reply in one short message.\n\nConversation so far:\n{history}\nReply to the last message.");
        let Ok((reply, _)) = crate::turn::opencode_turn(&dir, &agent.model, &agent.agent, None, Some("chat"), &prompt, &crate::turn::opencode_bin()) else {
            return;
        };
        let reply = reply.trim();
        if !reply.is_empty() {
            let _ = convo::add(&chat_dir(), CHAT_KEY, "lumo", reply);
        }
    });
}

/// `GET /api/talk?repo=&key=pr-1`.
pub fn talk(req: &Request) -> Result<Response, Response> {
    let repo = repo(req)?;
    let key = req.required("key")?;
    Ok(Response::ok(convo::notes_json(&convo::load(&convo::repo_dir(&repo), &key))))
}

/// `POST /api/talk {repo, key, body}`: posts the human's comment on the PR.
pub fn send_talk(req: &Request) -> Result<Response, Response> {
    let repo = repo(req)?;
    let key = req.required("key")?;
    let body = req.required("body")?;
    let notes = convo::add(&convo::repo_dir(&repo), &key, crate::HUMAN, &body).map_err(|e| Response::error(500, e))?;
    Ok(Response::ok(convo::notes_json(&notes)))
}

fn repo(req: &Request) -> Result<PathBuf, Response> {
    let wanted = PathBuf::from(req.required("repo")?);
    if crate::code::repo_paths().into_iter().map(PathBuf::from).any(|r| r == wanted) { Ok(wanted) } else { Err(Response::error(404, "not one of Lumo's repos")) }
}
