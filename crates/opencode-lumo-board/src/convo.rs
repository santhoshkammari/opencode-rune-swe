//! Conversations: a pull request's comments, kept as JSON files under the repo's git dir, and
//! the Lumo chat's notes. Ported from `lumo-rune`'s `convo.rs` (the storage half).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub author: String,
    pub body: String,
    pub at: f64,
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Where a repo's PR conversations live: `<git dir>/lumo/talk/`.
pub fn repo_dir(repo: &Path) -> PathBuf {
    crate::git::git_dir(repo).unwrap_or_else(|_| repo.join(".git")).join("lumo").join("talk")
}

fn file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.json"))
}

pub fn load(dir: &Path, key: &str) -> Vec<Note> {
    let text = std::fs::read_to_string(file(dir, key)).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|n| Note { author: n["author"].as_str().unwrap_or("").to_string(), body: n["body"].as_str().unwrap_or("").to_string(), at: n["at"].as_f64().unwrap_or(0.0) })
                .collect()
        })
        .unwrap_or_default()
}

const LOCK_STALE: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(10);
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);

struct FileLock {
    path: PathBuf,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn lock_age(path: &Path) -> Option<Duration> {
    std::fs::metadata(path).ok()?.modified().ok()?.elapsed().ok()
}

/// `create_new` is atomic across processes, so desktop and server cannot write at once.
fn acquire_lock(dir: &Path, key: &str) -> Result<FileLock, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{key}.lock"));
    let started = Instant::now();
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(FileLock { path }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if lock_age(&path).is_some_and(|age| age > LOCK_STALE) {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                if started.elapsed() > LOCK_TIMEOUT {
                    return Err("conversation is busy".into());
                }
                std::thread::sleep(LOCK_POLL);
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Append a note and return the whole conversation.
pub fn add(dir: &Path, key: &str, author: &str, body: &str) -> Result<Vec<Note>, String> {
    let _guard = acquire_lock(dir, key)?;
    let mut notes = load(dir, key);
    notes.push(Note { author: author.to_string(), body: body.to_string(), at: now() });
    let json: Vec<Value> = notes.iter().map(|n| serde_json::json!({ "author": n.author, "body": n.body, "at": n.at })).collect();
    let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
    std::fs::write(file(dir, key), text).map_err(|e| e.to_string())?;
    Ok(notes)
}

pub fn notes_json(notes: &[Note]) -> Value {
    serde_json::json!(notes.iter().map(|n| serde_json::json!({ "author": n.author, "body": n.body, "at": n.at })).collect::<Vec<_>>())
}
