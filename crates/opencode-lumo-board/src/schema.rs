//! The board schema, exactly as `lumo-rune` creates it, so an existing `board.db` opens with no
//! migration and the iPhone app sees the same rows.

use std::path::Path;

use rusqlite::{Connection, params};

use crate::dirs::{now, workspace};
use crate::{DEFAULT_MODEL, HUMAN, KIWI_PERSONA};

/// Every statement is a no-op on an existing board.
pub const BOARD_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS members (
  handle TEXT PRIMARY KEY, kind TEXT NOT NULL, display TEXT NOT NULL, persona TEXT DEFAULT '',
  model TEXT DEFAULT '', directory TEXT DEFAULT '', session_id TEXT DEFAULT '',
  created_by TEXT DEFAULT '', hidden INTEGER DEFAULT 0, color TEXT DEFAULT '', created_at REAL,
  role TEXT DEFAULT 'worker', agent TEXT DEFAULT '', effort TEXT DEFAULT '', permission TEXT DEFAULT '', tools_off TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS channels (
  id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL, topic TEXT DEFAULT '',
  kind TEXT NOT NULL DEFAULT 'channel', created_by TEXT DEFAULT '', created_at REAL, archived_at REAL);
CREATE TABLE IF NOT EXISTS channel_members (channel_id INTEGER, handle TEXT, PRIMARY KEY (channel_id, handle));
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY, channel_id INTEGER NOT NULL, thread_id INTEGER, author TEXT NOT NULL,
  body TEXT NOT NULL, mentions TEXT DEFAULT '[]', meta TEXT DEFAULT '{}', request_id TEXT,
  created_at REAL, UNIQUE (author, request_id));
CREATE INDEX IF NOT EXISTS messages_channel ON messages (channel_id, id);
CREATE INDEX IF NOT EXISTS messages_thread ON messages (thread_id, id);
CREATE TABLE IF NOT EXISTS reactions (message_id INTEGER, handle TEXT, emoji TEXT, PRIMARY KEY (message_id, handle, emoji));
CREATE TABLE IF NOT EXISTS reads (handle TEXT, channel_id INTEGER, last_read INTEGER, PRIMARY KEY (handle, channel_id));
CREATE TABLE IF NOT EXISTS agent_sessions (handle TEXT, channel_id INTEGER, session_id TEXT NOT NULL, PRIMARY KEY (handle, channel_id));
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

/// A brand-new board: the schema, the human, a `#general` channel, and `@kiwi`.
fn create_board(db: &Path) -> rusqlite::Result<()> {
    if let Some(dir) = db.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let c = Connection::open(db)?;
    c.execute_batch(BOARD_SCHEMA)?;
    c.execute(
        "INSERT OR IGNORE INTO members (handle, kind, display, created_at) VALUES (?1, 'human', 'You', ?2)",
        params![HUMAN, now()],
    )?;
    c.execute(
        "INSERT OR IGNORE INTO channels (name, topic, created_by, created_at)
         VALUES ('general', 'Talk to your agents here', ?1, ?2)",
        params![HUMAN, now()],
    )?;
    c.execute(
        "INSERT OR IGNORE INTO channel_members (channel_id, handle)
         SELECT id, ?1 FROM channels WHERE name = 'general'",
        params![HUMAN],
    )?;
    seed_kiwi(&c)?;
    Ok(())
}

/// `@kiwi`: the default helper, in the workspace, with its own DM channel.
pub(crate) fn seed_kiwi(c: &Connection) -> rusqlite::Result<()> {
    let dir = workspace().display().to_string();
    c.execute(
        "INSERT OR IGNORE INTO members (handle, kind, display, persona, model, directory, role, created_by, created_at)
         VALUES ('kiwi', 'agent', 'Kiwi', ?1, ?2, ?3, 'worker', ?4, ?5)",
        params![KIWI_PERSONA, DEFAULT_MODEL, dir, HUMAN, now()],
    )?;
    c.execute(
        "INSERT OR IGNORE INTO channel_members (channel_id, handle)
         SELECT id, 'kiwi' FROM channels WHERE name = 'general'",
        [],
    )?;
    c.execute(
        "INSERT OR IGNORE INTO channels (name, kind, created_by, created_at)
         VALUES ('dm-kiwi', 'dm', ?1, ?2)",
        params![HUMAN, now()],
    )?;
    Ok(())
}

/// Open the board at `db`, creating the schema and starter rows only when it does not exist yet.
/// Columns added after the first schema (`agent`, `effort`, `permission`, `tools_off`) are added
/// in place, and a board with no agents gets its `@kiwi` back.
pub fn open_at(db: &Path) -> rusqlite::Result<Connection> {
    if !db.exists() {
        create_board(db)?;
    }
    let c = Connection::open(db)?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    let columns = [
        ("agent", "TEXT DEFAULT ''"),
        ("effort", "TEXT DEFAULT ''"),
        ("permission", "TEXT DEFAULT ''"),
        ("tools_off", "TEXT DEFAULT ''"),
        ("role", "TEXT DEFAULT 'worker'"),
    ];
    for (name, decl) in columns {
        if c.prepare(&format!("SELECT {name} FROM members LIMIT 0")).is_err() {
            let _ = c.execute(&format!("ALTER TABLE members ADD COLUMN {name} {decl}"), []);
        }
    }
    let agents: i64 = c.query_row("SELECT count(*) FROM members WHERE kind = 'agent'", [], |r| r.get(0))?;
    let known: i64 = c.query_row("SELECT count(*) FROM members WHERE handle = 'kiwi'", [], |r| r.get(0))?;
    if agents == 0 && known == 0 {
        seed_kiwi(&c)?;
    }
    Ok(c)
}
