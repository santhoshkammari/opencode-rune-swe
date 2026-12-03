//! Thin wrappers over the `git` CLI, ported from `lumo-rune`'s `git.rs`: worktrees, branches,
//! status, diffs, commits, and the four write operations the Code screen needs.

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").arg("-C").arg(repo).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// git stdout even on exit 1, which `--no-index` uses to mean the files differ.
fn git_ok_1(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").arg("-C").arg(repo).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() || out.status.code() == Some(1) {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: String,
    pub branch: Option<String>,
    pub bare: bool,
    pub dirty: usize,
}

fn parse_worktrees(porcelain: &str) -> Vec<Worktree> {
    let mut list = Vec::new();
    for block in porcelain.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let mut wt = Worktree { path: PathBuf::new(), head: String::new(), branch: None, bare: false, dirty: 0 };
        for line in block.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                wt.path = PathBuf::from(p);
            } else if let Some(h) = line.strip_prefix("HEAD ") {
                wt.head = h.chars().take(8).collect();
            } else if let Some(b) = line.strip_prefix("branch ") {
                wt.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
            } else if line == "bare" {
                wt.bare = true;
            }
        }
        list.push(wt);
    }
    list
}

fn status_count(path: &Path) -> Result<usize, String> {
    let out = Command::new("git").arg("-C").arg(path).args(["status", "--porcelain"]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(out.stdout.split(|&b| b == b'\n').filter(|line| !line.is_empty()).count())
}

/// Every worktree with its changed-file count (a missing worktree is left uncounted).
pub fn worktrees(repo: &Path) -> Result<Vec<Worktree>, String> {
    let mut list = parse_worktrees(&git(repo, &["worktree", "list", "--porcelain"])?);
    for wt in list.iter_mut().filter(|w| !w.bare) {
        if let Ok(n) = status_count(&wt.path) {
            wt.dirty = n;
        }
    }
    Ok(list)
}

pub fn branches(repo: &Path) -> Result<Vec<String>, String> {
    Ok(git(repo, &["branch", "--format=%(refname:short)"])?.lines().map(str::to_string).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub staged: bool,
    pub unstaged: bool,
    pub code: String,
}

fn parse_status(porcelain: &str) -> Vec<Change> {
    porcelain
        .lines()
        .filter(|l| l.len() > 3)
        .map(|l| {
            let (x, y) = (l.as_bytes()[0] as char, l.as_bytes()[1] as char);
            let path = l[3..].rsplit(" -> ").next().unwrap_or("").trim_matches('"').to_string();
            Change { path, staged: x != ' ' && x != '?', unstaged: y != ' ', code: format!("{x}{y}") }
        })
        .collect()
}

pub fn changes(tree: &Path) -> Result<Vec<Change>, String> {
    Ok(parse_status(&git(tree, &["status", "--porcelain", "-uall"])?))
}

pub fn stage(tree: &Path, path: &str) -> Result<(), String> {
    git(tree, &["add", "--", path]).map(|_| ())
}

pub fn unstage(tree: &Path, path: &str) -> Result<(), String> {
    git(tree, &["reset", "-q", "--", path]).map(|_| ())
}

pub fn commit(tree: &Path, message: &str) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("write a commit message first".into());
    }
    git(tree, &["commit", "-q", "-m", message]).map(|_| ())
}

/// The patch for one file: staged changes when only staged, else against `HEAD`.
pub fn file_patch(tree: &Path, change: &Change) -> String {
    if change.code == "??" {
        return git_ok_1(tree, &["diff", "--no-index", "--", "/dev/null", &change.path]).unwrap_or_default();
    }
    let args: &[&str] = if change.staged && !change.unstaged {
        &["diff", "--cached", "--", &change.path]
    } else {
        &["diff", "HEAD", "--", &change.path]
    };
    git(tree, args).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub when: String,
}

pub fn log(tree: &Path, n: usize) -> Result<Vec<Commit>, String> {
    let out = git(tree, &["log", &format!("-n{n}"), "--format=%H%x1f%s%x1f%an%x1f%ar"])?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let mut p = l.split('\x1f');
            Some(Commit { sha: p.next()?.into(), subject: p.next()?.into(), author: p.next()?.into(), when: p.next()?.into() })
        })
        .collect())
}

/// Largest commit patch the diff view gets; cut at a file boundary.
const MAX_SHOW_BYTES: usize = 1_500_000;

pub fn show(tree: &Path, sha: &str) -> String {
    let patch = git(tree, &["show", "--format=", "--patch", "--no-color", sha]).unwrap_or_default();
    cap_patch(patch, MAX_SHOW_BYTES)
}

fn cap_patch(mut patch: String, max: usize) -> String {
    if patch.len() <= max {
        return patch;
    }
    let mut cut = max;
    while !patch.is_char_boundary(cut) {
        cut -= 1;
    }
    let end = patch[..cut].rfind("\ndiff --git ").map(|i| i + 1).unwrap_or(cut);
    patch.truncate(end);
    patch
}

/// Every file git would show in the tree: tracked plus untracked, ignored left out.
pub fn files(tree: &Path) -> Vec<String> {
    let mut v: Vec<String> = git(tree, &["ls-files", "--cached", "--others", "--exclude-standard"])
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn pull(tree: &Path) -> Result<String, String> {
    git(tree, &["pull", "--ff-only"])
}

pub fn push(tree: &Path) -> Result<String, String> {
    git(tree, &["push"])
}

/// Worktree that has `branch` checked out.
pub fn worktree_for_branch(repo: &Path, branch: &str) -> Result<PathBuf, String> {
    let porcelain = git(repo, &["worktree", "list", "--porcelain"])?;
    parse_worktrees(&porcelain)
        .into_iter()
        .find(|wt| wt.branch.as_deref() == Some(branch))
        .map(|wt| wt.path)
        .ok_or_else(|| format!("{branch} is not checked out in any worktree"))
}

pub fn git_dir(repo: &Path) -> Result<PathBuf, String> {
    Ok(PathBuf::from(git(repo, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?.trim()))
}

pub fn merge_branch(tree: &Path, source: &str, message: &str) -> Result<(), String> {
    git(tree, &["merge", "--no-ff", "-m", message, source]).map(|_| ())
}

/// `target...source` patch and stat, for a local PR.
pub fn range_patch(repo: &Path, target: &str, source: &str) -> String {
    git(repo, &["diff", &format!("{target}...{source}")]).unwrap_or_default()
}

pub fn diff_stat(repo: &Path, target: &str, source: &str) -> String {
    git(repo, &["diff", "--stat", &format!("{target}...{source}")]).unwrap_or_default()
}

/// Creates `name` from `from` (or HEAD).
pub fn create_branch(repo: &Path, name: &str, from: &str) -> Result<(), String> {
    let mut args = vec!["branch", name];
    if !from.is_empty() {
        args.push(from);
    }
    git(repo, &args).map(|_| ())
}
