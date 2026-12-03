//! Board writes: messages, members, channels. Every function opens its own connection so a write
//! never holds the sidebars' read connection.

use rusqlite::params;

use super::{connect, valid_handle, Member};
use crate::dirs::{board_db, now};
use crate::mentions::mentions;
use crate::HUMAN;

/// Post as `author` and return the new message id. IDs are allocated under an `IMMEDIATE`
/// transaction so two processes posting at once cannot pick the same id.
pub fn post(channel: i64, author: &str, body: &str) -> Result<i64, String> {
    post_meta(channel, author, body, "{}")
}

/// [`post`] with the message's `meta` JSON, like `{"woken":["fix"]}` for a dispatch.
pub fn post_meta(channel: i64, author: &str, body: &str, meta: &str) -> Result<i64, String> {
    post_meta_at(&board_db(), channel, author, body, meta)
}

/// [`post_meta`] against an explicit board, for a turn engine that was handed its database.
pub fn post_at(db: &std::path::Path, channel: i64, author: &str, body: &str) -> Result<i64, String> {
    post_meta_at(db, channel, author, body, "{}")
}

/// [`post_meta`] against an explicit board, for a turn engine that was handed its database.
pub fn post_meta_at(db: &std::path::Path, channel: i64, author: &str, body: &str, meta: &str) -> Result<i64, String> {
    let mut c = connect(db)?;
    let c = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
    let next: i64 = c
        .query_row(
            "SELECT MAX(COALESCE((SELECT MAX(id) FROM messages), 0), \
             COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'messages.highest_id'), 0)) + 1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let tags = serde_json::to_string(&mentions(body)).unwrap_or_else(|_| "[]".into());
    c.execute(
        "INSERT INTO messages (id, channel_id, author, body, mentions, meta, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![next, channel, author, body, tags, meta, now()],
    )
    .map_err(|e| e.to_string())?;
    c.execute(
        "INSERT INTO settings (key, value) VALUES ('messages.highest_id', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [next.to_string()],
    )
    .map_err(|e| e.to_string())?;
    c.commit().map_err(|e| e.to_string())?;
    Ok(next)
}

/// Create or update an agent, give it `#general` membership and an unarchived DM channel.
// TODO(lumo-port): sync the per-agent permission config (`access::sync`) once the store is wired
// into the app; the board itself does not depend on OpenCode's config files.
pub fn save_agent(m: &Member) -> Result<(), String> {
    let handle = m.handle.trim().to_lowercase();
    if !valid_handle(&handle) {
        return Err("handle: 2-32 chars, a-z 0-9 - _, starting with a letter".into());
    }
    let c = connect(&board_db())?;
    c.execute(
        "INSERT INTO members (handle, kind, display, persona, model, directory, agent, effort, permission, tools_off, created_by, created_at)
         VALUES (?1, 'agent', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (handle) DO UPDATE SET display = excluded.display, persona = excluded.persona, model = excluded.model,
           directory = excluded.directory, agent = excluded.agent, effort = excluded.effort,
           permission = excluded.permission, tools_off = excluded.tools_off, hidden = 0",
        params![
            handle,
            m.display,
            m.persona,
            m.model,
            m.directory,
            m.agent,
            m.effort,
            m.permission,
            m.tools_off,
            HUMAN,
            now()
        ],
    )
    .map_err(|e| e.to_string())?;
    let general: Option<i64> = c.query_row("SELECT id FROM channels WHERE name = 'general'", [], |r| r.get(0)).ok();
    if let Some(g) = general {
        let _ = c.execute("INSERT OR IGNORE INTO channel_members (channel_id, handle) VALUES (?1, ?2)", params![g, handle]);
    }
    let dm = format!("dm-{handle}");
    let _ = c.execute("INSERT OR IGNORE INTO channels (name, kind, created_by, created_at) VALUES (?1, 'dm', ?2, ?3)", params![dm, HUMAN, now()]);
    let _ = c.execute("UPDATE channels SET archived_at = NULL WHERE name = ?1", [&dm]);
    Ok(())
}

/// Hides an agent and archives its DM channel; messages stay, and [`save_agent`] restores both.
pub fn delete_agent(handle: &str) -> Result<(), String> {
    let c = connect(&board_db())?;
    let n = c
        .execute("UPDATE members SET hidden = 1 WHERE handle = ?1 AND kind = 'agent'", [handle])
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("no agent @{handle}"));
    }
    let dm = format!("dm-{handle}");
    if let Ok(dm_id) = c.query_row("SELECT id FROM channels WHERE name = ?1", [&dm], |r| r.get::<_, i64>(0)) {
        let _ = c.execute("DELETE FROM channel_members WHERE channel_id = ?1", [dm_id]);
    }
    c.execute("UPDATE channels SET archived_at = ?2 WHERE name = ?1", params![dm, now()]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Open (or find) the 1:1 DM with an agent.
pub fn open_dm(handle: &str) -> Result<i64, String> {
    let c = connect(&board_db())?;
    let agent: i64 = c
        .query_row("SELECT COUNT(*) FROM members WHERE handle = ?1 AND kind = 'agent'", [handle], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if agent == 0 {
        return Err(format!("@{handle} is not an agent"));
    }
    let name = format!("dm-{handle}");
    c.execute(
        "INSERT OR IGNORE INTO channels (name, kind, created_by, created_at) VALUES (?1, 'dm', ?2, ?3)",
        params![name, HUMAN, now()],
    )
    .map_err(|e| e.to_string())?;
    c.query_row("SELECT id FROM channels WHERE name = ?1", [name], |r| r.get(0)).map_err(|e| e.to_string())
}

/// Create a channel and put every visible member in it; returns its id.
pub fn create_channel(name: &str) -> Result<i64, String> {
    let name = channel_slug(name);
    if name.is_empty() {
        return Err("Give the channel a name".into());
    }
    let c = connect(&board_db())?;
    c.execute(
        "INSERT INTO channels (name, topic, kind, created_by, created_at) VALUES (?1, '', 'channel', ?2, ?3)",
        params![name, HUMAN, now()],
    )
    .map_err(|e| e.to_string())?;
    let id = c.last_insert_rowid();
    c.execute(
        "INSERT OR IGNORE INTO channel_members (channel_id, handle) SELECT ?1, handle FROM members WHERE COALESCE(hidden, 0) = 0",
        [id],
    )
    .map_err(|e| e.to_string())?;
    Ok(id)
}

/// `"My Channel #2"` → `"my-channel-2"`.
pub fn channel_slug(name: &str) -> String {
    let raw: String = name.trim().to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '-' }).collect();
    raw.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(64).collect()
}

/// Empties a channel: its messages go, and its agents start fresh sessions.
pub fn clear_channel(id: i64) -> Result<(), String> {
    let c = connect(&board_db())?;
    for sql in ["DELETE FROM messages WHERE channel_id = ?1", "DELETE FROM agent_sessions WHERE channel_id = ?1"] {
        c.execute(sql, [id]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn delete_channel(id: i64) -> Result<(), String> {
    let c = connect(&board_db())?;
    for sql in [
        "DELETE FROM messages WHERE channel_id = ?1",
        "DELETE FROM channel_members WHERE channel_id = ?1",
        "DELETE FROM agent_sessions WHERE channel_id = ?1",
        "DELETE FROM channels WHERE id = ?1",
    ] {
        c.execute(sql, [id]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

