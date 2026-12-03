//! The Code surface's read API. Repos come from `repos.txt` exactly as `lumo-rune` keeps them;
//! the git reads (worktrees, branches, changes, commits, PRs) are the next slice and answer empty
//! lists for now, which the phone shows as "nothing here yet".

use serde_json::{Value, json};

use crate::dirs::state_dir;

use crate::server::http::{Request, Response};

/// `repos.txt` (or `LUMO_CONFIG`): one directory per line, blank lines and missing dirs skipped.
fn repo_paths() -> Vec<String> {
    let path = std::env::var_os("LUMO_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| state_dir().join("repos.txt"));
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| std::path::Path::new(l).is_dir())
        .map(str::to_string)
        .collect()
}

fn repos_json() -> Vec<Value> {
    repo_paths()
        .into_iter()
        .map(|path| {
            let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
            json!({ "path": path, "name": name })
        })
        .collect()
}

/// `GET /api/repos`.
pub fn repos() -> Response {
    Response::ok(json!(repos_json()))
}

/// `POST /api/repos {path}`: append to `repos.txt`.
pub fn add_repo(req: &Request) -> Result<Response, Response> {
    let path = req.required("path")?;
    if !std::path::Path::new(&path).is_dir() {
        return Err(Response::error(400, format!("{path} is not a directory")));
    }
    let file_path = std::env::var_os("LUMO_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| state_dir().join("repos.txt"));
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&file_path).map_err(|e| Response::error(500, e.to_string()))?;
    writeln!(file, "{path}").map_err(|e| Response::error(500, e.to_string()))?;
    Ok(Response::ok(json!({ "ok": true })))
}

/// `POST /api/repos/remove {path}`.
pub fn remove_repo(req: &Request) -> Result<Response, Response> {
    let path = req.required("path")?;
    let file_path = std::env::var_os("LUMO_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| state_dir().join("repos.txt"));
    let text = std::fs::read_to_string(&file_path).unwrap_or_default();
    let kept: Vec<&str> = text.lines().filter(|l| l.trim() != path).collect();
    std::fs::write(&file_path, kept.join("\n") + "\n").map_err(|e| Response::error(500, e.to_string()))?;
    Ok(Response::ok(json!({ "ok": true })))
}

/// Read-only git routes not ported yet: an empty list keeps the phone's contract working while
/// `docs/lumo/PLAN.md` §1.2 (Code) is still pending.
pub fn empty_list() -> Response {
    Response::ok(json!([]))
}

/// `GET /api/github`: local PRs and issues not ported yet.
pub fn github_empty() -> Response {
    Response::ok(json!({ "prs": [], "issues": [] }))
}
