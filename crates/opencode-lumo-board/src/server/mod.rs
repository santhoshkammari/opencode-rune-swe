//! The board's HTTP API: routing plus the listener. Storage lives in [`crate::store`]; this module
//! only translates requests into store calls and JSON.

pub mod http;
pub mod routes;

use std::sync::mpsc;

pub use http::{Request, Response, load_or_create_token, token_path};

use crate::HUMAN;

/// Start the server on `addr` (e.g. `0.0.0.0:7744`) in a background thread. Returns the bound port.
pub fn start(addr: &str) -> Result<u16, String> {
    let token = load_or_create_token()?;
    let (tx, rx) = mpsc::channel();
    let addr = addr.to_string();
    std::thread::spawn(move || {
        if let Err(e) = http::serve(&addr, token, tx) {
            eprintln!("lumo board: {e}");
        }
    });
    rx.recv_timeout(std::time::Duration::from_secs(10)).map_err(|e| format!("board did not start: {e}"))
}

/// Start on `LUMO_PORT`, else 7744.
pub fn start_default() -> Result<u16, String> {
    let port = std::env::var("LUMO_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(http::DEFAULT_PORT);
    start(&format!("0.0.0.0:{port}"))
}

fn route(req: &Request) -> Result<Response, Response> {
    let segments: Vec<&str> = req.path().trim_matches('/').split('/').collect();
    let id = |s: &str| s.parse::<i64>().map_err(|_| Response::error(400, "bad id"));
    Ok(match (req.method(), segments.as_slice()) {
        ("GET", ["api", "health"]) => routes::health(),
        ("GET", ["api", "channels"]) => routes::channels(),
        ("POST", ["api", "channels"]) => routes::create_channel(req)?,
        ("GET", ["api", "channels", c, "messages"]) => routes::messages(id(c)?),
        ("POST", ["api", "channels", c, "messages"]) => routes::send(id(c)?, req)?,
        ("POST", ["api", "channels", c, "clear"]) => routes::clear(id(c)?),
        ("POST", ["api", "channels", c, "delete"]) => routes::delete_channel(id(c)?),
        ("GET", ["api", "channels", _c, "working"]) => routes::working(id(_c)?),
        ("GET", ["api", "members"]) => routes::members(),
        ("POST", ["api", "members"]) => routes::save_agent(req)?,
        ("POST", ["api", "members", h, "delete"]) => routes::delete_agent(h),
        ("POST", ["api", "dms"]) => routes::open_dm(req)?,
        ("GET", ["api", "home", "counts"]) => routes::counts(),
        ("GET", ["api", "sessions"]) => crate::agents::sessions(req),
        ("GET", ["api", "sessions", s, "messages"]) => crate::agents::messages(s),
        ("POST", ["api", "sessions", s, "prompt"]) => crate::agents::prompt(s, req)?,
        ("POST", ["api", "sessions", s, "stop"]) => crate::agents::stop(s),
        ("POST", ["api", "sessions", s, "read"]) => crate::agents::read(s)?,
        ("POST", ["api", "sessions", s, "unread"]) => crate::agents::unread(s)?,
        ("POST", ["api", "sessions", s, "archive"]) => crate::agents::archive(s, true)?,
        ("POST", ["api", "sessions", s, "unarchive"]) => crate::agents::archive(s, false)?,
        ("GET", ["api", "catalog"]) => crate::agents::catalog(),
        ("GET", ["api", "settings", "follow-up"]) => crate::agents::get_follow_up(),
        ("POST", ["api", "settings", "follow-up"]) => crate::agents::set_follow_up(req)?,
        ("GET", ["api", "tasks"]) => crate::dash::list(req),
        ("POST", ["api", "tasks"]) => crate::dash::add(req)?,
        ("POST", ["api", "tasks", t]) => crate::dash::edit(id(t)? as u32, req)?,
        ("POST", ["api", "tasks", t, "archive"]) => crate::dash::archive(id(t)? as u32),
        ("POST", ["api", "tasks", t, "restore"]) => crate::dash::restore(id(t)? as u32),
        ("GET", ["api", "skills"]) => routes::skills(),
        ("GET", ["api", "fuel"]) => crate::fuel::fuel(req),
        ("GET", ["api", "usage"]) => crate::usage::usage(req),
        ("GET", ["api", "notify"]) => crate::notify::events(req),
        ("GET", ["api", "automations"]) => crate::automations::list()?,
        ("POST", ["api", "automations"]) => crate::automations::create(req)?,
        ("POST", ["api", "automations", a, op]) => crate::automations::act(a, op)?,
        ("GET", ["api", "settings", "rewrite"]) => crate::rewrite::settings(),
        ("POST", ["api", "settings", "rewrite"]) => crate::rewrite::set_settings(req)?,
        ("POST", ["api", "rewrite"]) => crate::rewrite::rewrite(req)?,
        ("GET", ["api", "open"]) => crate::media::open(req)?,
        ("POST", ["api", "uploads"]) => crate::media::upload(req)?,
        ("GET", ["api", "repos"]) => crate::code::repos(),
        ("GET", ["api", "chat"]) => crate::chat::chat(),
        ("POST", ["api", "chat"]) => crate::chat::send_chat(req)?,
        ("POST", ["api", "chat", "new"]) => crate::chat::new_chat(),
        ("GET", ["api", "talk"]) => crate::chat::talk(req)?,
        ("POST", ["api", "talk"]) => crate::chat::send_talk(req)?,
        ("GET", ["api", "repos", "discover"]) => crate::code::discover(req),
        ("POST", ["api", "repos"]) => crate::code::add_repo(req)?,
        ("POST", ["api", "repos", "remove"]) => crate::code::remove_repo(req)?,
        ("GET", ["api", "worktrees"]) => crate::code::worktrees(req)?,
        ("GET", ["api", "branches"]) => crate::code::branches(req)?,
        ("GET", ["api", "changes"]) => crate::code::changes(req)?,
        ("GET", ["api", "files"]) => crate::code::files(req)?,
        ("GET", ["api", "file"]) => crate::code::file(req)?,
        ("GET", ["api", "diff"]) => crate::code::diff(req)?,
        ("GET", ["api", "commits"]) => crate::code::commits(req)?,
        ("GET", ["api", "commit", "patch"]) => crate::code::commit_patch(req)?,
        ("POST", ["api", "stage"]) => crate::code::stage(req, true)?,
        ("POST", ["api", "unstage"]) => crate::code::stage(req, false)?,
        ("POST", ["api", "commit"]) => crate::code::commit(req)?,
        ("POST", ["api", "pull"]) => crate::code::pull(req)?,
        ("POST", ["api", "push"]) => crate::code::push(req)?,
        ("GET", ["api", "prs"]) => crate::code::prs(req)?,
        ("POST", ["api", "prs"]) => crate::code::create_pr(req)?,
        ("GET", ["api", "prs", n, "diff"]) => crate::code::pr_diff(req, id(n)? as u32)?,
        ("POST", ["api", "prs", n, "merge"]) => crate::code::merge_pr(req, id(n)? as u32)?,
        ("POST", ["api", "prs", n, "status"]) => crate::code::pr_status(req, id(n)? as u32)?,
        ("POST", ["api", "branches"]) => crate::code::create_branch(req)?,
        ("GET", ["api", "github", "prs"] | ["api", "github", "issues"]) => Response::ok(serde_json::json!([])),
        ("GET", ["api", "github"]) => crate::code::github(req)?,
        ("GET", ["api", "github", "pr", n, "diff"]) => crate::code::github_diff(req, id(n)? as u32)?,
        ("GET", ["api", "github", kind, n, "comments"]) => crate::code::github_comments(req, kind, id(n)? as u32)?,
        ("POST", ["api", "github", kind, n, "comments"]) => crate::code::github_comment(req, kind, id(n)? as u32)?,
        ("POST", ["api", "github", "prs"]) => crate::code::github_create_pr(req)?,
        ("POST", ["api", "github", "issues"]) => crate::code::github_create_issue(req)?,
        ("GET", ["api", "me"]) => Response::ok(serde_json::json!({ "handle": HUMAN })),
        _ => Response::error(404, "not found"),
    })
}
