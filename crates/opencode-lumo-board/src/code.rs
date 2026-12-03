//! The Code surface's read API. Repos come from `repos.txt` exactly as `lumo-rune` keeps them;
//! the git reads (worktrees, branches, changes, commits, PRs) are the next slice and answer empty
//! lists for now, which the phone shows as "nothing here yet".

use serde_json::{Value, json};

use crate::dirs::state_dir;

use crate::server::http::{Request, Response};

/// `repos.txt` (or `LUMO_CONFIG`): one directory per line, blank lines and missing dirs skipped.
pub fn repo_paths() -> Vec<String> {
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

/// Git repos under the home folder (a few levels deep) that are not listed yet, matching `q`.
pub fn discover(req: &Request) -> Response {
    let q = req.param("q").unwrap_or_default().trim().to_lowercase();
    let known = repo_paths();
    let home = std::path::Path::new(&std::env::var("HOME").unwrap_or_default()).to_path_buf();
    let mut found = Vec::new();
    walk_repos(&home, 0, &mut found);
    let list: Vec<Value> = found
        .into_iter()
        .filter(|p| !known.contains(&p.display().to_string()))
        .filter(|p| q.is_empty() || p.to_string_lossy().to_lowercase().contains(&q))
        .take(100)
        .map(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
            json!({ "path": p.display().to_string(), "name": name })
        })
        .collect();
    Response::ok(json!(list))
}

fn walk_repos(dir: &std::path::Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
    if depth > 4 || out.len() >= 2000 {
        return;
    }
    if dir.join(".git").is_dir() {
        out.push(dir.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut dirs: Vec<std::path::PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            !n.starts_with('.') && !matches!(n.as_str(), "node_modules" | "target" | "snap" | "venv" | "site-packages" | "__pycache__" | "build" | "dist")
        })
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for d in dirs {
        walk_repos(&d, depth + 1, out);
    }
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

/// The `repo` parameter, only when it is one of the registered repos.
fn repo(req: &Request) -> Result<std::path::PathBuf, Response> {
    let wanted = std::path::PathBuf::from(req.required("repo")?);
    repo_paths().into_iter().map(std::path::PathBuf::from).find(|r| *r == wanted).ok_or_else(|| Response::error(404, "not one of Lumo's repos"))
}

/// The `tree` parameter, only when it is `repo` or one of its worktrees.
fn tree(req: &Request) -> Result<std::path::PathBuf, Response> {
    let repo = repo(req)?;
    let Some(wanted) = req.param("tree").filter(|t| !t.is_empty()).map(std::path::PathBuf::from) else { return Ok(repo) };
    if wanted == repo {
        return Ok(repo);
    }
    crate::git::worktrees(&repo)
        .map_err(|e| Response::error(500, e))?
        .into_iter()
        .map(|w| w.path)
        .find(|p| *p == wanted)
        .ok_or_else(|| Response::error(404, "not a worktree of that repo"))
}

fn fail(e: String) -> Response {
    Response::error(500, e)
}

pub fn worktrees(req: &Request) -> Result<Response, Response> {
    let trees = crate::git::worktrees(&repo(req)?).map_err(fail)?;
    let list: Vec<Value> = trees
        .iter()
        .filter(|w| !w.bare)
        .map(|w| json!({ "path": w.path.display().to_string(), "branch": w.branch, "head": w.head, "dirty": w.dirty }))
        .collect();
    Ok(Response::ok(json!(list)))
}

pub fn branches(req: &Request) -> Result<Response, Response> {
    Ok(Response::ok(json!(crate::git::branches(&repo(req)?).map_err(fail)?)))
}

pub fn changes(req: &Request) -> Result<Response, Response> {
    let list: Vec<Value> = crate::git::changes(&tree(req)?)
        .map_err(fail)?
        .iter()
        .map(|c| json!({ "path": c.path, "staged": c.staged, "unstaged": c.unstaged, "code": c.code }))
        .collect();
    Ok(Response::ok(json!(list)))
}

pub fn files(req: &Request) -> Result<Response, Response> {
    let tree = tree(req)?;
    let dir = req.param("path").unwrap_or_default().trim_matches('/').to_string();
    let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let mut dirs = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    for f in crate::git::files(&tree) {
        let Some(rest) = f.strip_prefix(&prefix) else { continue };
        match rest.split_once('/') {
            Some((d, _)) => {
                dirs.insert(d.to_string());
            }
            None => files.push(rest.to_string()),
        }
    }
    files.sort_by_key(|f| f.to_lowercase());
    let join = |n: &str| format!("{prefix}{n}");
    let list: Vec<Value> = dirs
        .iter()
        .map(|d| json!({ "name": d, "path": join(d), "dir": true }))
        .chain(files.iter().map(|f| json!({ "name": f, "path": join(f), "dir": false })))
        .collect();
    Ok(Response::ok(json!(list)))
}

pub fn file(req: &Request) -> Result<Response, Response> {
    let tree = tree(req)?;
    let path = req.required("path")?;
    let rel = std::path::Path::new(&path);
    if !crate::git::files(&tree).contains(&path) || rel.is_absolute() || path.split('/').any(|p| p == "..") {
        return Err(Response::error(404, "not a file in this tree"));
    }
    let bytes = std::fs::read(tree.join(&path)).map_err(|e| fail(e.to_string()))?;
    let size = bytes.len();
    let binary = bytes.iter().take(8000).any(|b| *b == 0);
    const MAX: usize = 400_000;
    let text = if binary { String::new() } else { String::from_utf8_lossy(&bytes[..size.min(MAX)]).into_owned() };
    Ok(Response::ok(json!({ "path": path, "abs": tree.join(&path).to_string_lossy(), "text": text, "binary": binary, "truncated": size > MAX, "size": size })))
}

pub fn diff(req: &Request) -> Result<Response, Response> {
    let tree = tree(req)?;
    let path = req.required("path")?;
    let change = crate::git::changes(&tree).map_err(fail)?.into_iter().find(|c| c.path == path).ok_or_else(|| Response::error(404, "no change at that path"))?;
    Ok(Response::ok(json!({ "patch": crate::git::file_patch(&tree, &change) })))
}

pub fn commits(req: &Request) -> Result<Response, Response> {
    let list: Vec<Value> = crate::git::log(&tree(req)?, 200)
        .map_err(fail)?
        .iter()
        .map(|c| json!({ "sha": c.sha, "subject": c.subject, "author": c.author, "when": c.when }))
        .collect();
    Ok(Response::ok(json!(list)))
}

pub fn commit_patch(req: &Request) -> Result<Response, Response> {
    let tree = tree(req)?;
    let sha = req.required("sha")?;
    if !(4..=64).contains(&sha.len()) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Response::error(400, "sha must be a hex commit id"));
    }
    Ok(Response::ok(json!({ "patch": crate::git::show(&tree, &sha) })))
}

pub fn stage(req: &Request, on: bool) -> Result<Response, Response> {
    let tree = tree(req)?;
    let path = req.required("path")?;
    if on {
        crate::git::stage(&tree, &path).map_err(fail)?;
    } else {
        crate::git::unstage(&tree, &path).map_err(fail)?;
    }
    Ok(Response::done())
}

pub fn commit(req: &Request) -> Result<Response, Response> {
    crate::git::commit(&tree(req)?, &req.required("message")?).map_err(fail)?;
    Ok(Response::done())
}

pub fn pull(req: &Request) -> Result<Response, Response> {
    Ok(Response::ok(json!({ "output": crate::git::pull(&tree(req)?).map_err(fail)? })))
}

pub fn push(req: &Request) -> Result<Response, Response> {
    Ok(Response::ok(json!({ "output": crate::git::push(&tree(req)?).map_err(fail)? })))
}

fn pr_json(p: &crate::prs::LocalPr) -> Value {
    json!({ "id": p.id, "status": p.status.label(), "source": p.source, "target": p.target, "title": p.title })
}

fn find_pr(repo: &std::path::Path, id: u32) -> Result<crate::prs::LocalPr, Response> {
    crate::prs::load(repo).into_iter().find(|p| p.id == id).ok_or_else(|| Response::error(404, "no such PR"))
}

pub fn prs(req: &Request) -> Result<Response, Response> {
    let list: Vec<Value> = crate::prs::load(&repo(req)?).iter().rev().map(pr_json).collect();
    Ok(Response::ok(json!(list)))
}

pub fn create_pr(req: &Request) -> Result<Response, Response> {
    let repo = repo(req)?;
    let source = req.required("source")?;
    let title = req.param("title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| source.clone());
    let pr = crate::prs::create(&repo, &source, &req.required("target")?, &title).map_err(fail)?;
    Ok(Response::ok(pr_json(&pr)))
}

pub fn pr_diff(req: &Request, id: u32) -> Result<Response, Response> {
    let repo = repo(req)?;
    let pr = find_pr(&repo, id)?;
    Ok(Response::ok(json!({
        "patch": crate::git::range_patch(&repo, &pr.target, &pr.source),
        "stat": crate::git::diff_stat(&repo, &pr.target, &pr.source),
    })))
}

pub fn merge_pr(req: &Request, id: u32) -> Result<Response, Response> {
    crate::prs::merge(&repo(req)?, id).map_err(fail)?;
    Ok(Response::done())
}

pub fn pr_status(req: &Request, id: u32) -> Result<Response, Response> {
    let status = match req.required("status")?.as_str() {
        "open" => crate::prs::Status::Open,
        "closed" => crate::prs::Status::Closed,
        _ => return Err(Response::error(400, "status is open or closed; merge with /merge")),
    };
    crate::prs::set_status(&repo(req)?, id, status).map_err(fail)?;
    Ok(Response::done())
}

pub fn create_branch(req: &Request) -> Result<Response, Response> {
    let repo = repo(req)?;
    let name = req.required("name")?;
    crate::git::create_branch(&repo, &name, &req.param("from").unwrap_or_default()).map_err(fail)?;
    Ok(Response::done())
}

fn items_json(items: &[crate::remote::Remote]) -> Value {
    json!(items.iter().map(|r| json!({ "number": r.number, "title": r.title, "state": r.state, "author": r.author, "body": r.body, "url": r.url, "head": r.head, "base": r.base })).collect::<Vec<_>>())
}

/// `GET /api/github`: the repo's GitHub PRs and issues.
pub fn github(req: &Request) -> Result<Response, Response> {
    let sync = crate::remote::sync(&repo(req)?);
    Ok(Response::ok(json!({ "github": sync.github, "prs": items_json(&sync.prs), "issues": items_json(&sync.issues), "error": sync.error })))
}

fn slug(req: &Request) -> Result<String, Response> {
    crate::remote::github_of(&repo(req)?).ok_or_else(|| Response::error(404, "repo has no GitHub remote"))
}

fn gh_kind(kind: &str) -> Result<&'static str, Response> {
    match kind {
        "pr" => Ok("pr"),
        "issue" => Ok("issue"),
        _ => Err(Response::error(400, "kind is pr or issue")),
    }
}

pub fn github_diff(req: &Request, n: u32) -> Result<Response, Response> {
    Ok(Response::ok(json!({ "patch": crate::remote::pr_diff(&slug(req)?, n).map_err(fail)? })))
}

pub fn github_comments(req: &Request, kind: &str, n: u32) -> Result<Response, Response> {
    let list: Vec<Value> = crate::remote::comments(&slug(req)?, gh_kind(kind)?, n).into_iter().map(|(author, body)| json!({ "author": author, "body": body })).collect();
    Ok(Response::ok(json!(list)))
}

pub fn github_comment(req: &Request, kind: &str, n: u32) -> Result<Response, Response> {
    crate::remote::comment(&slug(req)?, gh_kind(kind)?, n, &req.required("body")?).map_err(fail)?;
    Ok(Response::done())
}

pub fn github_create_pr(req: &Request) -> Result<Response, Response> {
    let repo = repo(req)?;
    let head = req.required("head")?;
    let title = req.param("title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| head.clone());
    let out = crate::remote::create_pr(&repo, &slug(req)?, &head, &req.required("base")?, &title, &req.param("body").unwrap_or_default(), req.param("draft").as_deref() == Some("true")).map_err(fail)?;
    Ok(Response::ok(json!({ "output": out })))
}

pub fn github_create_issue(req: &Request) -> Result<Response, Response> {
    let out = crate::remote::create_issue(&repo(req)?, &slug(req)?, &req.required("title")?, &req.param("body").unwrap_or_default()).map_err(fail)?;
    Ok(Response::ok(json!({ "output": out })))
}

/// Repos, worktrees and changed files across every registered repo — what the Home grid shows.
/// A repo whose git call fails contributes its worktree but no dirty count.
pub fn summary() -> (i64, i64, i64) {
    let repos = repo_paths();
    let mut trees = 0;
    let mut dirty = 0;
    for repo in &repos {
        let path = std::path::Path::new(repo);
        if let Ok(list) = crate::git::worktrees(path) {
            for wt in list.iter().filter(|w| !w.bare) {
                trees += 1;
                dirty += wt.dirty as i64;
            }
        }
    }
    (repos.len() as i64, trees, dirty)
}

/// Open local PRs across every registered repo, for the Home grid (cheap: a TSV per repo).
pub fn open_prs() -> i64 {
    repo_paths()
        .iter()
        .map(std::path::Path::new)
        .map(|repo| crate::prs::load(repo).iter().filter(|p| p.status == crate::prs::Status::Open).count() as i64)
        .sum()
}
