//! Board tools for agents: `ls`, `dispatch`, `read_channel`, `update_agent`, `export_channel` and
//! `create_channel`, ported from `lumo-rune`'s `src/tools.rs`. The board-tools OpenCode plugin
//! calls them as `lumo-board tool <name>` with the input as JSON on stdin. `board.db` is the only
//! source of truth, and dispatch runs turns through [`crate::turn`] in this process.

mod export;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Value, json};

use crate::dirs::now;
use crate::mentions::{GROUP_MENTIONS, mentions};
use crate::store::{self, Member};
use crate::turn::{self, TurnDeps};
use crate::HUMAN;

pub use export::export_channel;

/// Fields `update_agent` may change, mapped to their `members` column.
const EDITABLE: [&str; 8] = ["display", "persona", "model", "effort", "agent", "directory", "role", "hidden"];

/// Open channels the board may hold at once. Past it, the agent is told to archive one:
/// channels are for the human to read, and an agent that opens one per task buries the sidebar.
const MAX_OPEN_CHANNELS: i64 = 20;

/// Runs one tool by name for `lumo-board tool <name>`; the JSON result or error text goes to stdout.
pub fn run_cli(name: &str, input: &str) -> Result<String, String> {
    let input: Value = if input.trim().is_empty() { json!({}) } else { serde_json::from_str(input).map_err(|e| format!("input is not JSON: {e}"))? };
    let deps = TurnDeps::production();
    match name {
        "ls" => ls(&deps.board_db, str_field(&input, "channel").as_deref(), str_field(&input, "agent").as_deref()),
        "dispatch" => dispatch(&deps, &Dispatch::from_json(&input)),
        "read_channel" => read_channel(
            &deps.board_db,
            &str_field(&input, "channel").ok_or("channel is required")?,
            int_field(&input, "skip").unwrap_or(0),
            int_field(&input, "limit").unwrap_or(10),
        ),
        "update_agent" => update_agent(&deps.board_db, &str_field(&input, "agent").ok_or("agent is required")?, &input["fields"]),
        "export_channel" => {
            let channel = str_field(&input, "channel").ok_or("channel is required")?;
            let format = str_field(&input, "format").unwrap_or_else(|| "md".into());
            let path = str_field(&input, "path").map(PathBuf::from);
            export_channel(&deps.board_db, &channel, &format, path.as_deref()).map(|p| p.display().to_string())
        }
        "create_channel" => create_channel(&deps.board_db, &NewChannel::from_json(&input)),
        "dash" => Err("dash not ported yet: the Lumo Dash task list has no opencode-rune equivalent".into()),
        other => Err(format!("unknown tool {other}; tools: ls, dispatch, read_channel, update_agent, export_channel, create_channel")),
    }
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    match &v[key] {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn int_field(v: &Value, key: &str) -> Option<i64> {
    v[key].as_i64().or_else(|| v[key].as_str().and_then(|s| s.trim().parse().ok()))
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

// ---------- lookups ----------

#[derive(Debug)]
struct ChannelRow {
    id: i64,
    name: String,
    topic: String,
    kind: String,
}

/// A channel by id, `name` or `#name`; archived channels are not found.
fn find_channel(c: &Connection, key: &str) -> Result<ChannelRow, String> {
    let key = key.trim().trim_start_matches('#');
    let row = |r: &rusqlite::Row| Ok(ChannelRow { id: r.get(0)?, name: r.get(1)?, topic: r.get(2)?, kind: r.get(3)? });
    let sql = "SELECT id, name, COALESCE(topic,''), kind FROM channels WHERE archived_at IS NULL AND ";
    let found = match key.parse::<i64>() {
        Ok(id) => c.query_row(&format!("{sql} id = ?1"), [id], row).optional(),
        Err(_) => c.query_row(&format!("{sql} name = ?1"), [key], row).optional(),
    };
    found.map_err(|e| e.to_string())?.ok_or_else(|| format!("no channel {key}"))
}

fn find_agent(c: &Connection, handle: &str) -> Result<Member, String> {
    let handle = handle.trim().trim_start_matches(['@', '/']).to_lowercase();
    c.query_row(&format!("SELECT {} FROM members WHERE handle = ?1 AND kind = 'agent'", store::MEMBER_COLUMNS), [&handle], store::member_row)
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no agent @{handle}"))
}

/// The agent's DM channel, created when it does not exist yet.
fn dm_channel(c: &Connection, handle: &str) -> Result<ChannelRow, String> {
    let name = format!("dm-{handle}");
    c.execute("INSERT OR IGNORE INTO channels (name, kind, created_by, created_at) VALUES (?1, 'dm', ?2, ?3)", params![name, HUMAN, now()])
        .map_err(|e| e.to_string())?;
    find_channel(c, &name)
}

/// The full agent card: everything the board knows about one agent.
fn agent_card(c: &Connection, handle: &str) -> Result<Value, String> {
    let m = find_agent(c, handle)?;
    let (role, created_by, hidden): (String, String, i64) = c
        .query_row(
            "SELECT COALESCE(role,''), COALESCE(created_by,''), COALESCE(hidden,0) FROM members WHERE handle = ?1",
            [&m.handle],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    let mut st = c
        .prepare("SELECT c.name FROM channel_members cm JOIN channels c ON c.id = cm.channel_id WHERE cm.handle = ?1 AND c.archived_at IS NULL ORDER BY c.name")
        .map_err(|e| e.to_string())?;
    let channels: Vec<String> = st.query_map([&m.handle], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let mut st = c
        .prepare("SELECT c.name, s.session_id FROM agent_sessions s JOIN channels c ON c.id = s.channel_id WHERE s.handle = ?1 ORDER BY c.name")
        .map_err(|e| e.to_string())?;
    let sessions: Vec<Value> = st
        .query_map([&m.handle], |r| Ok(json!({"channel": r.get::<_, String>(0)?, "session_id": r.get::<_, String>(1)?})))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "handle": m.handle, "display": m.display, "persona": m.persona,
        "model": m.model, "effort": m.effort, "agent": m.agent, "directory": m.directory,
        "role": role, "created_by": created_by, "hidden": hidden != 0,
        "channels": channels, "sessions": sessions,
    }))
}

/// Full cards for several agents in three queries instead of four per agent.
fn agent_cards(c: &Connection, handles: &[String]) -> Result<Vec<Value>, String> {
    if handles.is_empty() {
        return Ok(Vec::new());
    }
    let ph = vec!["?"; handles.len()].join(",");
    let sql = format!(
        "SELECT handle, display, COALESCE(persona,''), COALESCE(model,''), COALESCE(effort,''), \
         COALESCE(agent,''), COALESCE(directory,''), COALESCE(role,''), COALESCE(created_by,''), COALESCE(hidden,0) \
         FROM members WHERE handle IN ({ph})"
    );
    let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = st
        .query_map(params_from_iter(handles.iter().map(String::as_str)), |r| {
            let handle: String = r.get(0)?;
            Ok((
                handle.clone(),
                json!({
                    "handle": handle, "display": r.get::<_, String>(1)?, "persona": r.get::<_, String>(2)?,
                    "model": r.get::<_, String>(3)?, "effort": r.get::<_, String>(4)?, "agent": r.get::<_, String>(5)?,
                    "directory": r.get::<_, String>(6)?, "role": r.get::<_, String>(7)?, "created_by": r.get::<_, String>(8)?,
                    "hidden": r.get::<_, i64>(9)? != 0, "channels": [], "sessions": [],
                }),
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut cards: HashMap<String, Value> = rows.into_iter().collect();

    let sql = format!(
        "SELECT cm.handle, c.name FROM channel_members cm JOIN channels c ON c.id = cm.channel_id \
         WHERE c.archived_at IS NULL AND cm.handle IN ({ph}) ORDER BY cm.handle, c.name"
    );
    let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
    for row in st
        .query_map(params_from_iter(handles.iter().map(String::as_str)), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
    {
        let (handle, name) = row.map_err(|e| e.to_string())?;
        if let Some(card) = cards.get_mut(&handle) {
            if let Some(a) = card["channels"].as_array_mut() {
                a.push(json!(name));
            }
        }
    }

    let sql = format!(
        "SELECT s.handle, c.name, s.session_id FROM agent_sessions s JOIN channels c ON c.id = s.channel_id \
         WHERE s.handle IN ({ph}) ORDER BY s.handle, c.name"
    );
    let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
    for row in st
        .query_map(params_from_iter(handles.iter().map(String::as_str)), |r| {
            Ok((r.get::<_, String>(0)?, json!({"channel": r.get::<_, String>(1)?, "session_id": r.get::<_, String>(2)?})))
        })
        .map_err(|e| e.to_string())?
    {
        let (handle, session) = row.map_err(|e| e.to_string())?;
        if let Some(card) = cards.get_mut(&handle) {
            if let Some(a) = card["sessions"].as_array_mut() {
                a.push(session);
            }
        }
    }

    Ok(handles.iter().filter_map(|h| cards.get(h).cloned()).collect())
}

// ---------- ls ----------

/// `ls`: no target lists channels and agents; a channel shows its members as agent cards;
/// an agent shows its full card.
pub fn ls(db: &Path, channel: Option<&str>, agent: Option<&str>) -> Result<String, String> {
    let c = store::connect(db)?;
    if let Some(a) = agent {
        return agent_card(&c, a).map(|v| pretty(&v));
    }
    if let Some(ch) = channel {
        let ch = find_channel(&c, ch)?;
        let mut st = c
            .prepare("SELECT cm.handle, COALESCE(m.kind,'') FROM channel_members cm LEFT JOIN members m ON m.handle = cm.handle WHERE cm.channel_id = ?1 ORDER BY cm.handle")
            .map_err(|e| e.to_string())?;
        let rows: Vec<(String, String)> =
            st.query_map([ch.id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        let handles: Vec<String> = rows.iter().filter(|(_, k)| k == "agent").map(|(h, _)| h.clone()).collect();
        let agents = agent_cards(&c, &handles)?;
        let humans: Vec<&str> = rows.iter().filter(|(_, k)| k != "agent").map(|(h, _)| h.as_str()).collect();
        let messages: i64 = c.query_row("SELECT COUNT(*) FROM messages WHERE channel_id = ?1", [ch.id], |r| r.get(0)).unwrap_or(0);
        return Ok(pretty(&json!({
            "id": ch.id, "name": ch.name, "kind": ch.kind, "topic": ch.topic,
            "messages": messages, "humans": humans, "agents": agents,
        })));
    }
    let mut st = c.prepare("SELECT c.id, c.name, c.kind, COALESCE(c.topic,''), (SELECT COUNT(*) FROM channel_members cm WHERE cm.channel_id = c.id) FROM channels c WHERE c.archived_at IS NULL ORDER BY c.kind, c.name")
        .map_err(|e| e.to_string())?;
    let channels: Vec<Value> = st
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "kind": r.get::<_, String>(2)?,
                "topic": r.get::<_, String>(3)?, "members": r.get::<_, i64>(4)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut st = c
        .prepare("SELECT handle, display, COALESCE(persona,''), COALESCE(model,'') FROM members WHERE kind = 'agent' AND hidden = 0 ORDER BY handle")
        .map_err(|e| e.to_string())?;
    let agents: Vec<Value> = st
        .query_map([], |r| {
            Ok(json!({
                "handle": r.get::<_, String>(0)?, "display": r.get::<_, String>(1)?,
                "persona": r.get::<_, String>(2)?, "model": r.get::<_, String>(3)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(pretty(&json!({"channels": channels, "agents": agents})))
}

// ---------- dispatch ----------

/// Who sends what where. At least one of `channel`, `agent` or `session_id` must be set.
#[derive(Debug, Default)]
pub struct Dispatch {
    pub from: String,
    pub message: String,
    pub channel: Option<String>,
    pub agent: Option<String>,
    pub session_id: Option<String>,
    pub background: bool,
}

impl Dispatch {
    fn from_json(v: &Value) -> Self {
        Dispatch {
            from: str_field(v, "from").unwrap_or_else(|| "opencode".into()),
            message: v["message"].as_str().unwrap_or("").trim().to_string(),
            channel: str_field(v, "channel"),
            agent: str_field(v, "agent"),
            session_id: str_field(v, "session_id"),
            background: v["background"].as_bool().unwrap_or(true),
        }
    }
}

/// Where a dispatch goes, once its message is posted: the turns to run.
#[derive(Debug, PartialEq)]
enum Plan {
    Turns { channel: i64, handles: Vec<String> },
    Session(String),
}

/// `dispatch`: channel + agent posts in the channel and wakes that agent there; agent only goes
/// to the agent's DM; channel only posts and wakes whoever the message tags; session_id sends
/// straight to that OpenCode session. `background` returns once the message is posted.
pub fn dispatch(deps: &TurnDeps, d: &Dispatch) -> Result<String, String> {
    let (plan, posted) = plan_dispatch(&deps.board_db, d)?;
    let woken = match &plan {
        Plan::Turns { handles, .. } => handles.iter().map(|h| format!("@{h}")).collect::<Vec<_>>().join(", "),
        Plan::Session(sid) => sid.clone(),
    };
    let head = posted.map(|id| format!("posted message {id}; ")).unwrap_or_default();
    if d.background {
        match &plan {
            Plan::Turns { channel, handles } => {
                turn::start_turns(handles, *channel, deps);
            }
            Plan::Session(sid) => {
                let (deps, sid, message) = (deps.clone(), sid.clone(), d.message.clone());
                std::thread::spawn(move || {
                    let _ = session_turn(&deps, &sid, &message);
                });
            }
        }
        return Ok(if woken.is_empty() { format!("{head}nobody tagged, no turn started") } else { format!("{head}dispatched to {woken} in the background") });
    }
    let mut replies = vec![];
    match &plan {
        Plan::Turns { channel, handles } => {
            for h in handles {
                let r = agent_turn(deps, h, *channel)?;
                replies.push(format!("@{h}: {r}"));
            }
        }
        Plan::Session(sid) => replies.push(session_turn(deps, sid, &d.message)?),
    }
    Ok(format!("{head}{}", if replies.is_empty() { "nobody tagged, no turn ran".into() } else { replies.join("\n\n") }))
}

/// Validates the dispatch, posts its message on the board and says which turns to run.
fn plan_dispatch(db: &Path, d: &Dispatch) -> Result<(Plan, Option<i64>), String> {
    if d.message.is_empty() {
        return Err("message is required".into());
    }
    if d.channel.is_none() && d.agent.is_none() && d.session_id.is_none() {
        return Err("give a channel, an agent or a session_id: with none of them nobody would read the message".into());
    }
    let c = store::connect(db)?;
    if let Some(sid) = &d.session_id {
        if let Some(ch) = &d.channel {
            let ch = find_channel(&c, ch)?;
            drop(c);
            let id = store::post_at(db, ch.id, &d.from, &d.message)?;
            return Ok((Plan::Session(sid.clone()), Some(id)));
        }
        return Ok((Plan::Session(sid.clone()), None));
    }
    let agent = d.agent.as_deref().map(|a| find_agent(&c, a)).transpose()?;
    let ch = match (&d.channel, &agent) {
        (Some(ch), _) => find_channel(&c, ch)?,
        (None, Some(a)) => dm_channel(&c, &a.handle)?,
        (None, None) => unreachable!("checked above"),
    };
    let body = match &agent {
        Some(a) if ch.kind != "dm" && !mentions(&d.message).contains(&a.handle) => format!("@{} {}", a.handle, d.message),
        _ => d.message.clone(),
    };
    let handles = match &agent {
        Some(a) => {
            if ch.kind != "dm" {
                let _ = c.execute("INSERT OR IGNORE INTO channel_members (channel_id, handle) VALUES (?1, ?2)", params![ch.id, a.handle]);
            }
            vec![a.handle.clone()]
        }
        None => tagged_agents(&c, ch.id, &d.from, &body)?,
    };
    drop(c);
    let id = store::post_meta_at(db, ch.id, &d.from, &body, &json!({ "woken": handles }).to_string())?;
    Ok((Plan::Turns { channel: ch.id, handles }, Some(id)))
}

/// Agents a message wakes: the ones it tags, or every agent in the channel for @all/@agents/@here.
/// The author never wakes itself.
fn tagged_agents(c: &Connection, channel: i64, author: &str, body: &str) -> Result<Vec<String>, String> {
    // Parse tags first: no tags means no query, and a group mention only needs channel members.
    let tags = mentions(body);
    let mut out: Vec<String> = if tags.iter().any(|t| GROUP_MENTIONS.contains(&t.as_str())) {
        let mut st = c
            .prepare("SELECT cm.handle FROM channel_members cm JOIN members m ON m.handle = cm.handle WHERE cm.channel_id = ?1 AND m.kind = 'agent' ORDER BY cm.handle")
            .map_err(|e| e.to_string())?;
        st.query_map([channel], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    } else if tags.is_empty() {
        Vec::new()
    } else {
        // Ask only for the tagged handles, not every agent on the board.
        let ph = vec!["?"; tags.len()].join(",");
        let sql = format!("SELECT handle FROM members WHERE kind = 'agent' AND handle IN ({ph})");
        let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
        let found: HashSet<String> =
            st.query_map(params_from_iter(tags.iter().map(String::as_str)), |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        tags.into_iter().filter(|t| found.contains(t)).collect()
    };
    out.retain(|h| h != author);
    Ok(out)
}

/// One board turn; a failure is posted in the channel so the asker sees it.
fn agent_turn(deps: &TurnDeps, handle: &str, channel: i64) -> Result<String, String> {
    turn::run_agent(handle, channel, deps).inspect_err(|e| {
        if e == turn::BUSY {
            return;
        }
        let _ = store::post_at(&deps.board_db, channel, handle, &format!("⚠️ my turn failed: {e}"));
    })
}

/// One turn straight into an OpenCode session, run in the workspace.
fn session_turn(deps: &TurnDeps, sid: &str, message: &str) -> Result<String, String> {
    let dir = deps.workspace.to_string_lossy().to_string();
    turn::opencode_turn(&dir, "", "", Some(sid), None, message, &deps.opencode).map(|(reply, _)| reply)
}

// ---------- read_channel ----------

/// `read_channel`: the channel's top-level messages, newest last. `skip` newest messages are left
/// out and the `limit` before them come back, so reading 3 and then `skip=3, limit=3` gives the
/// three before those.
pub fn read_channel(db: &Path, channel: &str, skip: i64, limit: i64) -> Result<String, String> {
    let c = store::connect(db)?;
    let ch = find_channel(&c, channel)?;
    let (skip, limit) = (skip.max(0), limit.clamp(1, 200));
    let total: i64 = c
        .query_row("SELECT COUNT(*) FROM messages WHERE channel_id = ?1 AND thread_id IS NULL", [ch.id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut messages = top_level(&c, ch.id, Some((skip, limit)))?;
    messages.reverse();
    Ok(pretty(&json!({
        "channel": ch.name, "total": total, "skip": skip, "limit": limit,
        "more": skip + (messages.len() as i64) < total, "messages": messages,
    })))
}

/// Top-level messages newest first, each with its thread replies oldest first.
fn top_level(c: &Connection, channel: i64, page: Option<(i64, i64)>) -> Result<Vec<Value>, String> {
    let (skip, limit) = page.unwrap_or((0, -1));
    let mut st = c
        .prepare(
            "SELECT id, author, body, COALESCE(mentions,'[]'), COALESCE(created_at,0) FROM messages
             WHERE channel_id = ?1 AND thread_id IS NULL ORDER BY id DESC LIMIT ?2 OFFSET ?3",
        )
        .map_err(|e| e.to_string())?;
    let mut messages: Vec<Value> = st.query_map(params![channel, limit, skip], message_json).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    if messages.is_empty() {
        return Ok(messages);
    }

    // One ordered query for all replies on this page (or the whole channel when exporting)
    // instead of one query per message.
    let (sql, keys): (String, Vec<i64>) = if page.is_some() {
        let ids: Vec<i64> = messages.iter().map(|m| m["id"].as_i64().unwrap_or(0)).collect();
        let ph = vec!["?"; ids.len()].join(",");
        (format!("SELECT thread_id, id, author, body, COALESCE(mentions,'[]'), COALESCE(created_at,0) FROM messages WHERE thread_id IN ({ph}) ORDER BY thread_id, id"), ids)
    } else {
        (
            "SELECT thread_id, id, author, body, COALESCE(mentions,'[]'), COALESCE(created_at,0) FROM messages WHERE channel_id = ?1 AND thread_id IS NOT NULL ORDER BY thread_id, id".to_string(),
            vec![channel],
        )
    };
    let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
    let mut by_thread: HashMap<i64, Vec<Value>> = HashMap::new();
    for row in st.query_map(params_from_iter(keys.iter().copied()), |r| Ok((r.get::<_, i64>(0)?, message_json_at(r, 1)?))).map_err(|e| e.to_string())? {
        let (tid, m) = row.map_err(|e| e.to_string())?;
        by_thread.entry(tid).or_default().push(m);
    }
    for m in &mut messages {
        if let Some(replies) = by_thread.remove(&m["id"].as_i64().unwrap_or(0)) {
            m["replies"] = Value::Array(replies);
        }
    }
    Ok(messages)
}

fn message_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    message_json_at(r, 0)
}

fn message_json_at(r: &rusqlite::Row, off: usize) -> rusqlite::Result<Value> {
    let tags: String = r.get(off + 3)?;
    Ok(json!({
        "id": r.get::<_, i64>(off)?, "author": r.get::<_, String>(off + 1)?, "body": r.get::<_, String>(off + 2)?,
        "mentions": serde_json::from_str::<Value>(&tags).unwrap_or(json!([])),
        "at": r.get::<_, f64>(off + 4)?.round() as i64,
    }))
}

// ---------- update_agent ----------

/// `update_agent`: changes the given card fields of one agent, plus `channels_add` and
/// `channels_remove` (channel names or ids) for membership. Returns the updated card.
pub fn update_agent(db: &Path, handle: &str, fields: &Value) -> Result<String, String> {
    let Some(fields) = fields.as_object() else { return Err("fields must be an object, e.g. {\"persona\": \"...\"}".into()) };
    let c = store::connect(db)?;
    let m = find_agent(&c, handle)?;
    for (key, value) in fields {
        match key.as_str() {
            "channels_add" | "channels_remove" => {
                for ch in value.as_array().ok_or(format!("{key} must be a list of channels"))? {
                    let ch = find_channel(&c, &ch.as_str().map(String::from).unwrap_or_else(|| ch.to_string()))?;
                    let sql = if key == "channels_add" {
                        "INSERT OR IGNORE INTO channel_members (channel_id, handle) VALUES (?1, ?2)"
                    } else {
                        "DELETE FROM channel_members WHERE channel_id = ?1 AND handle = ?2"
                    };
                    c.execute(sql, params![ch.id, m.handle]).map_err(|e| e.to_string())?;
                }
            }
            "hidden" => {
                let hidden = value.as_bool().ok_or("hidden must be true or false")?;
                c.execute("UPDATE members SET hidden = ?1 WHERE handle = ?2", params![i64::from(hidden), m.handle]).map_err(|e| e.to_string())?;
                let dm = format!("dm-{}", m.handle);
                if hidden {
                    c.execute("UPDATE channels SET archived_at = ?2 WHERE name = ?1", params![dm, now()]).map_err(|e| e.to_string())?;
                } else {
                    c.execute("UPDATE channels SET archived_at = NULL WHERE name = ?1", [&dm]).map_err(|e| e.to_string())?;
                }
            }
            k if EDITABLE.contains(&k) => {
                let v = value.as_str().ok_or(format!("{k} must be a string"))?;
                if k == "display" && v.trim().is_empty() {
                    return Err("display cannot be empty".into());
                }
                c.execute(&format!("UPDATE members SET {k} = ?1 WHERE handle = ?2"), params![v.trim(), m.handle]).map_err(|e| e.to_string())?;
            }
            other => return Err(format!("unknown field {other}; editable: {}, channels_add, channels_remove", EDITABLE.join(", "))),
        }
    }
    agent_card(&c, &m.handle).map(|v| pretty(&v))
}

// ---------- create_channel ----------

/// `create_channel` input: the name, why a new channel (posted as its first message) and who joins.
pub struct NewChannel {
    pub name: String,
    pub reason: String,
    pub topic: String,
    pub agents: Vec<String>,
    pub from: String,
}

impl NewChannel {
    fn from_json(v: &Value) -> Self {
        let agents = match &v["agents"] {
            Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
            Value::String(s) => s.split([',', ' ']).filter(|x| !x.is_empty()).map(str::to_string).collect(),
            _ => vec![],
        };
        Self {
            name: str_field(v, "name").unwrap_or_default(),
            reason: str_field(v, "reason").unwrap_or_default(),
            topic: str_field(v, "topic").unwrap_or_default(),
            agents,
            from: str_field(v, "from").unwrap_or_default(),
        }
    }
}

/// Opens a channel for agents, with guard rails: a channel of that name is reused rather than
/// duplicated, the reason is required and posted first, only the creator, the named agents and
/// the human join, and the board-wide limit above holds.
pub fn create_channel(db: &Path, n: &NewChannel) -> Result<String, String> {
    let name = store::channel_slug(&n.name);
    if name.is_empty() || name.starts_with("dm-") {
        return Err("give the channel a name (not dm-…)".into());
    }
    let reason = n.reason.trim();
    if reason.len() < 10 {
        return Err("reason is required: say why this needs its own channel rather than an existing one".into());
    }
    let from = n.from.trim();
    if from.is_empty() || from == "opencode" {
        return Err("only board agents can create channels".into());
    }
    let c = store::connect(db)?;
    if let Ok(ch) = find_channel(&c, &name) {
        return Ok(format!("#{} already exists (id {}); post there with lumo_post_channel instead of a new one.", ch.name, ch.id));
    }
    let archived: Option<i64> = c.query_row("SELECT id FROM channels WHERE name = ?1", [&name], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    if archived.is_some() {
        return Err(format!("#{name} was archived; ask @{HUMAN} to restore it, or pick another name"));
    }
    let open: i64 = c
        .query_row("SELECT count(*) FROM channels WHERE kind = 'channel' AND archived_at IS NULL", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if open >= MAX_OPEN_CHANNELS {
        return Err(format!("the board already holds {open} open channels (max {MAX_OPEN_CHANNELS}); archive one, or ask @{HUMAN}"));
    }
    let mut members = vec![from.to_string(), HUMAN.to_string()];
    for a in &n.agents {
        members.push(find_agent(&c, a)?.handle);
    }
    c.execute(
        "INSERT INTO channels (name, topic, kind, created_by, created_at) VALUES (?1, ?2, 'channel', ?3, ?4)",
        params![name, n.topic.trim(), from, now()],
    )
    .map_err(|e| e.to_string())?;
    let id = c.last_insert_rowid();
    for m in &members {
        c.execute("INSERT OR IGNORE INTO channel_members (channel_id, handle) VALUES (?1, ?2)", params![id, m]).map_err(|e| e.to_string())?;
    }
    drop(c);
    store::post_at(db, id, from, &format!("📌 Opened by @{from}: {reason}"))?;
    members.sort();
    members.dedup();
    Ok(format!(
        "✓ created #{name} (id {id}) with {}. Post there with lumo_post_channel.",
        members.iter().map(|m| format!("@{m}")).collect::<Vec<_>>().join(", ")
    ))
}
