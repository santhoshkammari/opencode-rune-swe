//! Local pull requests: a source branch proposed into a target branch, kept in
//! `<git dir>/lumo/prs.tsv` so they never touch a remote. Ported from `lumo-rune`'s `prs.rs`.

use std::path::{Path, PathBuf};

use crate::git;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    Merged,
    Closed,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Merged => "merged",
            Status::Closed => "closed",
        }
    }

    fn parse(s: &str) -> Status {
        match s {
            "merged" => Status::Merged,
            "closed" => Status::Closed,
            _ => Status::Open,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPr {
    pub id: u32,
    pub status: Status,
    pub source: String,
    pub target: String,
    pub title: String,
}

pub fn encode(prs: &[LocalPr]) -> String {
    prs.iter()
        .map(|p| format!("{}\t{}\t{}\t{}\t{}\n", p.id, p.status.label(), p.source, p.target, p.title.replace(['\t', '\n'], " ")))
        .collect()
}

pub fn decode(text: &str) -> Vec<LocalPr> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(5, '\t');
            Some(LocalPr { id: f.next()?.parse().ok()?, status: Status::parse(f.next()?), source: f.next()?.to_string(), target: f.next()?.to_string(), title: f.next()?.to_string() })
        })
        .collect()
}

fn store_path(repo: &Path) -> Result<PathBuf, String> {
    Ok(crate::git::git_dir(repo)?.join("lumo").join("prs.tsv"))
}

pub fn try_load(repo: &Path) -> Result<Vec<LocalPr>, String> {
    let path = store_path(repo)?;
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(decode(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn load(repo: &Path) -> Vec<LocalPr> {
    try_load(repo).unwrap_or_default()
}

fn save(repo: &Path, prs: &[LocalPr]) -> Result<(), String> {
    let path = store_path(repo)?;
    std::fs::create_dir_all(path.parent().ok_or("bad store path")?).map_err(|e| e.to_string())?;
    std::fs::write(path, encode(prs)).map_err(|e| e.to_string())
}

pub fn create(repo: &Path, source: &str, target: &str, title: &str) -> Result<LocalPr, String> {
    if source == target {
        return Err("source and target must differ".into());
    }
    let mut prs = try_load(repo)?;
    let pr = LocalPr { id: prs.iter().map(|p| p.id).max().unwrap_or(0) + 1, status: Status::Open, source: source.into(), target: target.into(), title: title.into() };
    prs.push(pr.clone());
    save(repo, &prs)?;
    Ok(pr)
}

fn set_status_in(prs: &mut [LocalPr], id: u32, status: Status) -> Result<(), String> {
    prs.iter_mut().find(|p| p.id == id).ok_or("no such PR")?.status = status;
    Ok(())
}

pub fn set_status(repo: &Path, id: u32, status: Status) -> Result<(), String> {
    let mut prs = try_load(repo)?;
    set_status_in(&mut prs, id, status)?;
    save(repo, &prs)
}

/// Merges an open PR in the worktree that has its target branch checked out.
pub fn merge(repo: &Path, id: u32) -> Result<(), String> {
    let mut prs = try_load(repo)?;
    let pr = prs.iter().find(|p| p.id == id && p.status == Status::Open).ok_or("no open PR with that id")?.clone();
    let tree = crate::git::worktree_for_branch(repo, &pr.target)?;
    crate::git::merge_branch(&tree, &pr.source, &format!("Merge PR #{}: {}", pr.id, pr.title))?;
    set_status_in(&mut prs, id, Status::Merged)?;
    save(repo, &prs)
}
