//! Board storage: reads (the whole board the sidebar polls) and writes (channels, messages,
//! members, settings) over the `board.db` schema in [`crate::schema`].

mod write;

pub use write::{channel_slug, clear_channel, create_channel, delete_agent, delete_channel, open_dm, post, post_at, post_meta_at, save_agent};

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, params};

use crate::dirs::board_db;
use crate::schema::open_at;
use crate::HUMAN;

/// An agent or the human, as the board stores it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub handle: String,
    pub kind: String,
    pub display: String,
    pub persona: String,
    pub model: String,
    pub directory: String,
    /// OpenCode agent the turns run as (build, plan, ...); `""` = OpenCode's default.
    pub agent: String,
    /// Reasoning effort (the model variant); `""` = the model's default.
    pub effort: String,
    /// Permission level from Lumo's `access::LEVELS`; `""` = OpenCode's config.
    pub permission: String,
    /// Comma-separated tools turned off for this agent.
    pub tools_off: String,
}

impl Member {
    /// The `-m` value for `opencode run`: provider/model, plus `#effort` when one is set.
    pub fn model_ref(&self) -> String {
        if self.model.is_empty() || self.effort.is_empty() {
            self.model.clone()
        } else {
            format!("{}#{}", self.model, self.effort)
        }
    }
}

pub(crate) const MEMBER_COLUMNS: &str = "handle, kind, display, COALESCE(persona,''), COALESCE(model,''), COALESCE(directory,''), COALESCE(agent,''), COALESCE(effort,''), COALESCE(permission,''), COALESCE(tools_off,'')";

pub(crate) fn member_row(r: &rusqlite::Row) -> rusqlite::Result<Member> {
    Ok(Member {
        handle: r.get(0)?,
        kind: r.get(1)?,
        display: r.get(2)?,
        persona: r.get(3)?,
        model: r.get(4)?,
        directory: r.get(5)?,
        agent: r.get(6)?,
        effort: r.get(7)?,
        permission: r.get(8)?,
        tools_off: r.get(9)?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub id: i64,
    pub name: String,
    pub topic: String,
    pub dm: bool,
    pub unread: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: i64,
    pub author: String,
    pub body: String,
    pub at: f64,
    pub replies: i64,
}

/// The whole board plus the top-level messages of one channel, as the sidebar polls it.
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub members: Vec<Member>,
    pub channels: Vec<Channel>,
    pub messages: Vec<Message>,
    pub error: Option<String>,
}

/// One reused connection for the 1–2 s sidebar polls; writes still take their own connections.
static BOARD_READ: Mutex<Option<(PathBuf, Connection)>> = Mutex::new(None);

fn read_conn() -> rusqlite::Result<MutexGuard<'static, Option<(PathBuf, Connection)>>> {
    let mut guard = BOARD_READ.lock().unwrap_or_else(|e| e.into_inner());
    let path = board_db();
    if guard.as_ref().is_none_or(|(p, _)| *p != path) {
        *guard = Some((path.clone(), open_at(&path)?));
    }
    Ok(guard)
}

fn open() -> rusqlite::Result<Connection> {
    open_at(&board_db())
}

/// Cheap newest-id probe: the periodic refresh is skipped while this has not advanced.
pub fn newest_message_id() -> i64 {
    read_conn()
        .ok()
        .and_then(|g| g.as_ref().and_then(|(_, c)| c.query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| r.get(0)).ok()))
        .unwrap_or(0)
}

/// The whole board as the sidebar needs it, plus the top-level messages of `channel`.
pub fn load_board(channel: Option<i64>) -> Board {
    match read_board(channel) {
        Ok(b) => b,
        Err(e) => Board { error: Some(format!("board: {e}")), ..Board::default() },
    }
}

fn read_board(channel: Option<i64>) -> rusqlite::Result<Board> {
    let guard = read_conn()?;
    let c = &guard.as_ref().expect("read_conn populated").1;
    let mut st = c.prepare(&format!("SELECT {MEMBER_COLUMNS} FROM members WHERE hidden = 0 ORDER BY kind DESC, handle"))?;
    let members = st.query_map([], member_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    // All unread badges in one GROUP BY, instead of a correlated COUNT per channel.
    let mut st = c.prepare(
        "SELECT c.id, c.name, COALESCE(c.topic,''), c.kind = 'dm',
           COUNT(CASE WHEN m.id > COALESCE(r.last_read, 0) THEN 1 END)
         FROM channels c
         LEFT JOIN reads r ON r.handle = ?1 AND r.channel_id = c.id
         LEFT JOIN messages m ON m.channel_id = c.id AND m.thread_id IS NULL AND m.author != ?1
         WHERE c.archived_at IS NULL GROUP BY c.id ORDER BY c.kind, c.name")?;
    let channels = st
        .query_map([HUMAN], |r| Ok(Channel { id: r.get(0)?, name: r.get(1)?, topic: r.get(2)?, dm: r.get(3)?, unread: r.get(4)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|ch| {
            if !ch.dm {
                return true;
            }
            let handle = ch.name.strip_prefix("dm-").unwrap_or("");
            members.iter().any(|m| m.kind == "agent" && m.handle == handle)
        })
        .collect();
    let mut messages = vec![];
    if let Some(ch) = channel {
        let mut st = c.prepare(
            "SELECT id, author, body, COALESCE(created_at, 0), (SELECT COUNT(*) FROM messages t WHERE t.thread_id = m.id)
             FROM messages m WHERE channel_id = ?1 AND thread_id IS NULL ORDER BY id DESC LIMIT 200")?;
        messages = st
            .query_map([ch], |r| Ok(Message { id: r.get(0)?, author: r.get(1)?, body: r.get(2)?, at: r.get(3)?, replies: r.get(4)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        messages.reverse();
        if let Some(last) = messages.last() {
            let read: i64 = c
                .query_row(
                    "SELECT COALESCE((SELECT last_read FROM reads WHERE handle = ?1 AND channel_id = ?2), 0)",
                    params![HUMAN, ch],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            // The receipt only moves forward: skip the write lock when it did not change.
            if last.id > read {
                c.execute(
                    "INSERT INTO reads (handle, channel_id, last_read) VALUES (?1, ?2, ?3)
                     ON CONFLICT (handle, channel_id) DO UPDATE SET last_read = MAX(last_read, excluded.last_read)",
                    params![HUMAN, ch, last.id],
                )?;
            }
        }
    }
    Ok(Board { members, channels, messages, error: None })
}

/// A value from `board.db`'s `settings` table.
pub fn setting(key: &str) -> Option<String> {
    setting_at(&board_db(), key)
}

/// [`setting`] against an explicit board, for callers handed its path.
pub fn setting_at(db: &Path, key: &str) -> Option<String> {
    let c = open_at(db).ok()?;
    c.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).ok()
}

/// One member by handle, hidden or not (a turn runs for the agent it was given).
pub fn member_at(db: &Path, handle: &str) -> Option<Member> {
    let c = open_at(db).ok()?;
    c.query_row(&format!("SELECT {MEMBER_COLUMNS} FROM members WHERE handle = ?1"), [handle], member_row).ok()
}

/// The visible agents a message can address.
pub fn agent_handles_at(db: &Path) -> Vec<String> {
    let Ok(c) = open_at(db) else { return vec![] };
    c.prepare("SELECT handle FROM members WHERE kind = 'agent' AND hidden = 0")
        .and_then(|mut st| st.query_map([], |r| r.get(0)).map(|rows| rows.filter_map(Result::ok).collect()))
        .unwrap_or_default()
}

/// A channel's name (`dm-<handle>` for a DM); None when the id names no channel.
pub fn channel_name_at(db: &Path, id: i64) -> Option<String> {
    open_at(db).ok()?.query_row("SELECT name FROM channels WHERE id = ?1", [id], |r| r.get(0)).ok()
}

pub fn set_setting(key: &str, value: &str) -> Result<(), String> {
    let c = open().map_err(|e| e.to_string())?;
    c.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// A handle the board accepts: 2–32 chars, `a-z 0-9 - _`, starting with a letter.
pub fn valid_handle(h: &str) -> bool {
    let b = h.as_bytes();
    (2..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-' || *c == b'_')
}

/// Open another connection to `db` (writers that own their transaction).
pub(crate) fn connect(db: &Path) -> Result<Connection, String> {
    open_at(db).map_err(|e| e.to_string())
}
