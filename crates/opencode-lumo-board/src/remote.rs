//! GitHub through the `gh` CLI: the remote's PRs and issues, a PR's diff and comments.
//! A compact port of `lumo-rune`'s `remote.rs` (no cross-run cache; the phone polls slowly).

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::git;

#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub number: u32,
    pub title: String,
    pub state: String,
    pub author: String,
    pub body: String,
    pub url: String,
    pub head: String,
    pub base: String,
}

#[derive(Clone, Debug, Default)]
pub struct Sync {
    pub github: Option<String>,
    pub prs: Vec<Remote>,
    pub issues: Vec<Remote>,
    pub error: Option<String>,
}

/// `owner/name` from a GitHub remote URL (`git@github.com:o/n.git` or `https://github.com/o/n`).
pub fn github_slug(url: &str) -> Option<String> {
    let rest = url.split_once("github.com")?.1.trim_start_matches([':', '/']);
    let slug = rest.trim_end_matches('/').trim_end_matches(".git");
    (slug.split('/').count() == 2 && !slug.contains(' ')).then(|| slug.to_string())
}

/// The repo's GitHub remote, when it has one.
pub fn github_of(repo: &Path) -> Option<String> {
    let url = git::git(repo, &["remote", "get-url", "origin"]).ok()?;
    github_slug(url.trim())
}

fn gh(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gh")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|e| format!("gh: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn item(v: &Value) -> Remote {
    let field = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Remote {
        number: v["number"].as_u64().unwrap_or(0) as u32,
        title: field("title"),
        state: field("state"),
        author: v["author"]["login"].as_str().unwrap_or_default().to_string(),
        body: field("body"),
        url: field("url"),
        head: v["headRefName"].as_str().unwrap_or_default().to_string(),
        base: v["baseRefName"].as_str().unwrap_or_default().to_string(),
    }
}

fn list(slug: &str, kind: &str, limit: &str) -> Result<Vec<Remote>, String> {
    let fields = if kind == "pr" { "number,title,state,author,body,url,headRefName,baseRefName" } else { "number,title,state,author,body,url" };
    let out = gh(&[kind, "list", "--repo", slug, "--limit", limit, "--state", "all", "--json", fields])?;
    let v: Value = serde_json::from_str(&out).map_err(|e| format!("gh json: {e}"))?;
    Ok(v.as_array().map(|a| a.iter().map(item).collect()).unwrap_or_default())
}

/// The repo's GitHub PRs and issues; an auth or network failure lands in `error`, not a 500.
pub fn sync(repo: &Path) -> Sync {
    let Some(slug) = github_of(repo) else { return Sync::default() };
    let prs = list(&slug, "pr", "30");
    let issues = list(&slug, "issue", "30");
    let error = prs.as_ref().err().or(issues.as_ref().err()).cloned();
    Sync {
        github: Some(slug),
        prs: prs.unwrap_or_default(),
        issues: issues.unwrap_or_default(),
        error,
    }
}

pub fn pr_diff(slug: &str, n: u32) -> Result<String, String> {
    gh(&["pr", "diff", &n.to_string(), "--repo", slug])
}

pub fn comments(slug: &str, kind: &str, n: u32) -> Vec<(String, String)> {
    let path = if kind == "pr" { format!("repos/{slug}/issues/{n}/comments") } else { format!("repos/{slug}/issues/{n}/comments") };
    let Ok(out) = gh(&["api", &path]) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(&out) else { return Vec::new() };
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|c| (c["user"]["login"].as_str().unwrap_or("").to_string(), c["body"].as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn comment(slug: &str, kind: &str, n: u32, body: &str) -> Result<(), String> {
    let sub = if kind == "pr" { "pr" } else { "issue" };
    gh(&[sub, "comment", &n.to_string(), "--repo", slug, "--body", body]).map(|_| ())
}

pub fn create_pr(repo: &Path, slug: &str, head: &str, base: &str, title: &str, body: &str, draft: bool) -> Result<String, String> {
    let _ = repo;
    let mut args = vec!["pr", "create", "--repo", slug, "--head", head, "--base", base, "--title", title, "--body", body];
    if draft {
        args.push("--draft");
    }
    gh(&args)
}

pub fn create_issue(repo: &Path, slug: &str, title: &str, body: &str) -> Result<String, String> {
    let _ = repo;
    gh(&["issue", "create", "--repo", slug, "--title", title, "--body", body])
}
