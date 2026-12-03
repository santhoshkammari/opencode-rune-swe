//! Turn locks, ported from `lumo-rune`'s `work.rs`. A lock is a file in the temp directory named
//! per agent and channel, so the desktop app, the phone API and the board tools agree on which
//! agent is already answering where — across processes, not just threads.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// A turn in flight for one agent in one channel, held across processes (the app and the board
/// tools both run turns) so the same agent never answers the same channel twice at once.
pub struct TurnLock(PathBuf);

/// A lock is only reclaimable once it is old enough that a writer cannot be mid-creation.
const LOCK_STALE_AFTER: Duration = Duration::from_secs(10);

/// Never delete a lock whose PID is momentarily empty, or one whose holder might still be alive.
fn stale_lock(path: &Path) -> bool {
    let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) else { return false };
    let Ok(age) = modified.elapsed() else { return false };
    if age < LOCK_STALE_AFTER {
        return false;
    }
    let pid = std::fs::read_to_string(path).unwrap_or_default();
    let pid = pid.trim();
    !pid.is_empty() && !Path::new("/proc").join(pid).exists()
}

impl TurnLock {
    pub fn path(handle: &str, channel: i64) -> PathBuf {
        std::env::temp_dir().join(format!("lumo-turn-{handle}-{channel}.lock"))
    }

    /// None while another live process holds this agent's turn in this channel.
    pub fn take(handle: &str, channel: i64) -> Option<Self> {
        Self::take_at(Self::path(handle, channel))
    }

    /// The same lock at any path: a conversation's agent turn uses one beside its notes.
    pub fn take_at(path: PathBuf) -> Option<Self> {
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    use std::io::Write;
                    // Publish the PID before the file becomes visible to another process's probe.
                    let _ = write!(f, "{}", std::process::id());
                    let _ = f.flush();
                    return Some(Self(path));
                }
                Err(_) if lock_live(&path) => return None,
                // Only a dead holder's old lock is safe to clear.
                Err(_) if stale_lock(&path) => {
                    let _ = std::fs::remove_file(&path);
                }
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for TurnLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// True while a live process is running `handle`'s turn in `channel`.
pub fn turn_busy(handle: &str, channel: i64) -> bool {
    lock_live(&TurnLock::path(handle, channel))
}

/// True while the process named in the lock file at `path` is alive.
pub fn lock_live(path: &Path) -> bool {
    let pid = std::fs::read_to_string(path).unwrap_or_default();
    let pid = pid.trim();
    !pid.is_empty() && Path::new("/proc").join(pid).exists()
}

/// Per-(store, key, handle) in-flight guard, shared by the chat and talk handlers so two sends
/// cannot run the same agent turn twice (and cost two model calls).
static TALK_LOCKS: OnceLock<Mutex<HashSet<(PathBuf, String, String)>>> = OnceLock::new();

pub struct TalkLock((PathBuf, String, String));

impl TalkLock {
    /// None while a turn for the same conversation and agent is already running.
    pub fn take(store: &Path, key: &str, handle: &str) -> Option<Self> {
        let id = (store.to_path_buf(), key.to_string(), handle.to_string());
        let mut set = TALK_LOCKS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if !set.insert(id.clone()) {
            return None;
        }
        Some(Self(id))
    }
}

impl Drop for TalkLock {
    fn drop(&mut self) {
        let mut set = TALK_LOCKS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        set.remove(&self.0);
    }
}
