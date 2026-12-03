//! Agent turns: who a message wakes, one agent's turn against an OpenCode session, and the
//! chain of turns that follows it. Ported from `lumo-rune`'s `work.rs` so the phone API, the
//! desktop composer and the board tools behave the same. Locks live in [`crate::locks`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

use crate::dirs::{board_db, now, workspace};
use crate::locks::{TurnLock, turn_busy};
use crate::mentions::{addressed, mentions};
use crate::session::Client;
use crate::store::{self, Member};
use crate::HUMAN;

/// How one agent turn reads and writes the board: which board.db to use, which opencode to run,
/// and the directory agents default to when they carry no directory of their own.
#[derive(Clone, Debug)]
pub struct TurnDeps {
    pub board_db: PathBuf,
    pub opencode: PathBuf,
    pub workspace: PathBuf,
    /// Follow the agent's OpenCode session after `opencode run` returns, so replies to messages
    /// steered or queued into it reach the channel.
    pub follow: bool,
}

impl TurnDeps {
    pub fn production() -> Self {
        Self { board_db: board_db(), opencode: opencode_bin(), workspace: workspace(), follow: true }
    }
}

/// The opencode binary turns run with: `LUMO_OPENCODE`, else `$HOME/.opencode/bin/opencode`.
pub fn opencode_bin() -> PathBuf {
    #[allow(clippy::disallowed_methods)]
    let overridden = std::env::var_os("LUMO_OPENCODE").map(PathBuf::from);
    overridden.unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".opencode/bin/opencode")
    })
}

/// Who a new human message wakes: its tagged agents, else the DM's agent, else Kiwi.
pub fn targets(board: &store::Board, channel: &store::Channel, body: &str) -> Vec<String> {
    let agents: Vec<&str> = board.members.iter().filter(|m| m.kind == "agent").map(|m| m.handle.as_str()).collect();
    addressed(&agents, channel.dm.then(|| channel.name.trim_start_matches("dm-")), body)
}

/// True when the human addressed `handle` in `channel` after message `since` (the newest id
/// when its turn began). Such a message arrived mid-turn, when a new turn would have been refused
/// as busy, so the agent needs another turn to answer it.
pub fn addressed_since(db: &Path, handle: &str, channel: i64, since: i64) -> bool {
    let Some(name) = store::channel_name_at(db, channel) else { return false };
    let dm = name.starts_with("dm-").then_some(name.trim_start_matches("dm-"));
    let agents = store::agent_handles_at(db);
    let agents: Vec<&str> = agents.iter().map(String::as_str).collect();
    let Ok(c) = store::connect(db) else { return false };
    let bodies: Vec<(String, String)> = c
        .prepare("SELECT body, COALESCE(meta, '{}') FROM messages WHERE channel_id = ?1 AND author = ?2 AND thread_id IS NULL AND id > ?3")
        .and_then(|mut st| st.query_map(rusqlite::params![channel, HUMAN, since], |r| Ok((r.get(0)?, r.get(1)?))).map(|rows| rows.filter_map(Result::ok).collect()))
        .unwrap_or_default();
    // A message steered or queued into the running turn is already with the agent.
    bodies.iter().any(|(b, meta)| b.trim() != "/clear" && !woken_in(meta).iter().any(|w| w == handle) && addressed(&agents, dm, b).iter().any(|a| a == handle))
}

/// [`run_agent`]'s error when the agent is already answering in that channel.
pub const BUSY: &str = "already answering in this channel";

/// The newest message id in a channel (0 when empty).
pub fn last_message_id_at(db: &Path, channel: i64) -> i64 {
    store::connect(db)
        .ok()
        .and_then(|c| c.query_row("SELECT COALESCE(MAX(id), 0) FROM messages WHERE channel_id = ?1", [channel], |r| r.get(0)).ok())
        .unwrap_or(0)
}

/// True when `handle` already posted in `channel` after message `since`: its turn spoke through a
/// board tool (`lumo_post_channel`), so the final answer must not repeat it.
pub fn posted_during_turn(db: &Path, channel: i64, handle: &str, since: i64) -> bool {
    store::connect(db)
        .ok()
        .and_then(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM messages WHERE channel_id = ?1 AND author = ?2 AND thread_id IS NULL AND id > ?3",
                rusqlite::params![channel, handle, since],
                |r| r.get::<_, i64>(0),
            )
            .ok()
        })
        .unwrap_or(0)
        > 0
}

/// Records when a turn began, so a human message wakes each agent exactly once.
pub fn mark_turn_start(started: &mut HashMap<(String, i64), i64>, db: &Path, handle: &str, channel: i64) {
    started.insert((handle.to_string(), channel), last_message_id_at(db, channel));
}

/// The agents a finished turn wakes.
pub fn wake_after_turn(db: &Path, started: &HashMap<(String, i64), i64>, running: &[(String, i64)]) -> Vec<(String, i64)> {
    pending_wakes(db, started, running)
}

/// Agents a human message still owes a turn: (handle, channel).
///
/// An agent has answered when a turn started at or after that message (`started`: the newest
/// message id when the turn began), or, with no turn on record, when it spoke after it.
///
/// Only a human message wakes anyone. A name in an agent's prose is text, not a handoff: agents
/// reach each other with `lumo_ask`, which runs the turn itself and records `meta.woken`.
///
/// The message that matters for each agent is the latest human one that names it, not simply the
/// channel's latest human message: a later untagged message must not cancel a pending turn.
pub fn pending_wakes(db: &Path, started: &HashMap<(String, i64), i64>, running: &[(String, i64)]) -> Vec<(String, i64)> {
    let Ok(c) = store::connect(db) else { return vec![] };
    let agents = store::agent_handles_at(db);
    let channels: Vec<i64> = c
        .prepare("SELECT DISTINCT channel_id FROM messages WHERE created_at > ?1")
        .and_then(|mut st| st.query_map([now() - 1800.0], |r| r.get(0)).map(|rows| rows.filter_map(Result::ok).collect()))
        .unwrap_or_default();
    let mut out: Vec<(String, i64)> = vec![];
    for ch in channels {
        let humans: Vec<(i64, String, String)> = match c.prepare(
            "SELECT id, body, COALESCE(meta, '{}') FROM messages WHERE channel_id = ?1 AND author = ?2 AND thread_id IS NULL ORDER BY id DESC LIMIT 100",
        ) {
            Ok(mut st) => st
                .query_map(rusqlite::params![ch, HUMAN], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map(|rows| rows.filter_map(Result::ok).collect())
                .unwrap_or_default(),
            Err(_) => vec![],
        };
        // Newest first: the first human message naming an agent is the one that owes it a turn.
        let mut owed: Vec<(String, i64, String)> = vec![];
        for (id, body, meta) in &humans {
            for t in mentions(body) {
                if agents.contains(&t) && !owed.iter().any(|(h, _, _)| h == &t) {
                    owed.push((t, *id, meta.clone()));
                }
            }
        }
        for (t, id, meta) in owed {
            // An ask already ran the agents it names; waking them again would double the turn.
            if woken_in(&meta).contains(&t) || running.contains(&(t.clone(), ch)) || turn_busy(&t, ch) || out.contains(&(t.clone(), ch)) {
                continue;
            }
            let seen = match started.get(&(t.clone(), ch)) {
                Some(at) => *at >= id,
                None => {
                    c.query_row(
                        "SELECT COUNT(*) FROM messages WHERE channel_id = ?1 AND author = ?2 AND thread_id IS NULL AND id > ?3",
                        rusqlite::params![ch, t, id],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap_or(0)
                        > 0
                }
            };
            if !seen {
                out.push((t, ch));
            }
        }
    }
    out
}

/// The handles a message's `meta.woken` lists: agents that already have it.
fn woken_in(meta: &str) -> Vec<String> {
    serde_json::from_str::<Value>(meta)
        .ok()
        .and_then(|m| m["woken"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()))
        .unwrap_or_default()
}

/// Adds `handle` to a message's `meta.woken`, keeping whatever else the meta holds.
fn mark_woken(db: &Path, message: i64, handle: &str) -> Result<(), String> {
    let c = store::connect(db)?;
    let meta: String = c.query_row("SELECT COALESCE(meta, '{}') FROM messages WHERE id = ?1", [message], |r| r.get(0)).map_err(|e| e.to_string())?;
    let mut v: Value = serde_json::from_str(&meta).unwrap_or_else(|_| serde_json::json!({}));
    if !v.is_object() {
        v = serde_json::json!({});
    }
    let mut list = woken_in(&meta);
    if !list.iter().any(|h| h == handle) {
        list.push(handle.to_string());
    }
    v["woken"] = serde_json::json!(list);
    c.execute("UPDATE messages SET meta = ?1 WHERE id = ?2", rusqlite::params![v.to_string(), message]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Settings > Follow-up behavior: what a message to an agent that is mid-turn does.
pub const FOLLOW_UP_KEY: &str = "follow_up";

/// Steer (the default, as in OpenCode) hands it to the running turn at its next step; Queue runs
/// it as the next turn once this one ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    #[default]
    Steer,
    Queue,
}

impl Delivery {
    pub fn as_str(self) -> &'static str {
        match self {
            Delivery::Steer => "steer",
            Delivery::Queue => "queue",
        }
    }
}

pub fn follow_up_at(db: &Path) -> Delivery {
    match store::setting_at(db, FOLLOW_UP_KEY).as_deref() {
        Some("queue") => Delivery::Queue,
        _ => Delivery::Steer,
    }
}

pub fn follow_up() -> Delivery {
    follow_up_at(&board_db())
}

pub fn set_follow_up(d: Delivery) -> Result<(), String> {
    store::set_setting(FOLLOW_UP_KEY, d.as_str())
}

/// The human's message `message` tags `handle`, who is mid-turn in `channel`: send it into that
/// turn's OpenCode session instead of making it wait for a second turn. Returns false when the
/// agent is not mid-turn or the session refused it; the caller then starts a turn as usual.
pub fn deliver_live(handle: &str, channel: i64, message: i64, body: &str, deps: &TurnDeps) -> bool {
    if !deps.follow || !turn_busy(handle, channel) {
        return false;
    }
    let Ok(c) = store::connect(&deps.board_db) else { return false };
    let Some(session) =
        c.query_row("SELECT session_id FROM agent_sessions WHERE handle = ?1 AND channel_id = ?2", rusqlite::params![handle, channel], |r| r.get::<_, String>(0)).ok()
    else {
        return false;
    };
    drop(c);
    if !steer_into(&session, body, follow_up_at(&deps.board_db)) {
        return false;
    }
    let _ = mark_woken(&deps.board_db, message, handle);
    // The turn may have ended between the check and the send: then nobody is following the
    // session, so follow it here until it is quiet.
    if !turn_busy(handle, channel) {
        let (h, d) = (handle.to_string(), deps.clone());
        std::thread::spawn(move || {
            if let Some(_lock) = TurnLock::take(&h, channel) {
                follow_session(&session, None, |text| {
                    let _ = store::post_at(&d.board_db, channel, &h, text);
                });
            }
        });
    }
    true
}

/// Sends the human's words into a session that is mid-turn, as OpenCode Desktop's composer does.
pub fn steer_into(session: &str, body: &str, delivery: Delivery) -> bool {
    Client::local().prompt(session, body, delivery.as_str())
}

/// One agent turn followed by the agents it tagged, chained exactly like the desktop composer.
pub fn run_turn_chain(handle: String, channel: i64, deps: TurnDeps, mut started: HashMap<(String, i64), i64>, mut running: Vec<(String, i64)>) {
    if running.contains(&(handle.clone(), channel)) {
        return;
    }
    running.push((handle.clone(), channel));
    started.entry((handle.clone(), channel)).or_insert_with(|| last_message_id_at(&deps.board_db, channel));
    let since = started.get(&(handle.clone(), channel)).copied().unwrap_or(0);
    let result = run_agent(&handle, channel, &deps);
    running.retain(|x| *x != (handle.clone(), channel));
    match result {
        Ok(_) => {
            if addressed_since(&deps.board_db, &handle, channel, since) {
                // The reply above is newer than `since`; restart the count from it.
                let mut again = started.clone();
                mark_turn_start(&mut again, &deps.board_db, &handle, channel);
                let (h, d, r) = (handle.clone(), deps.clone(), running.clone());
                std::thread::spawn(move || run_turn_chain(h, channel, d, again, r));
                // The scan below would find the same message; that turn is already starting.
                running.push((handle.clone(), channel));
            }
            for (next, ch) in wake_after_turn(&deps.board_db, &started, &running) {
                let (deps, started, running) = (deps.clone(), started.clone(), running.clone());
                std::thread::spawn(move || run_turn_chain(next, ch, deps, started, running));
            }
        }
        Err(e) if e != BUSY => {
            let _ = store::post_at(&deps.board_db, channel, &handle, &format!("⚠️ my turn failed: {e}"));
        }
        Err(_) => {}
    }
}

/// Starts one turn chain per target on background threads, as the phone API does after a human
/// message. Each chain treats the other targets as running (so they do not wake each other twice)
/// but never itself: a chain whose own handle is already in `running` does nothing.
pub fn start_turns(targets: &[String], channel: i64, deps: &TurnDeps) -> Vec<std::thread::JoinHandle<()>> {
    let mut started = HashMap::new();
    for handle in targets {
        mark_turn_start(&mut started, &deps.board_db, handle, channel);
    }
    targets
        .iter()
        .map(|handle| {
            let running: Vec<(String, i64)> = targets.iter().filter(|t| *t != handle).map(|t| (t.clone(), channel)).collect();
            let (handle, deps, started) = (handle.clone(), deps.clone(), started.clone());
            std::thread::spawn(move || run_turn_chain(handle, channel, deps, started, running))
        })
        .collect()
}

/// One agent turn: the channel's messages since the agent last spoke go to its OpenCode session
/// for this channel (created on first use), and the reply is posted back in the channel.
pub fn run_agent(handle: &str, channel: i64, deps: &TurnDeps) -> Result<String, String> {
    let Some(_lock) = TurnLock::take(handle, channel) else {
        return Err(BUSY.into());
    };
    let db = &deps.board_db;
    let m: Member = store::member_at(db, handle).ok_or_else(|| format!("no agent @{handle}"))?;
    let name = store::channel_name_at(db, channel).ok_or_else(|| format!("no channel {channel}"))?;
    let c = store::connect(db)?;
    let session: Option<String> =
        c.query_row("SELECT session_id FROM agent_sessions WHERE handle = ?1 AND channel_id = ?2", rusqlite::params![handle, channel], |r| r.get(0)).ok();
    // On the first turn, bind the session before the turn runs: the board-tools plugin looks
    // sessions up by id while the turn is in flight, so the row must already exist.
    let pre_session = session.is_none().then(fresh_session_id);
    if let Some(sid) = &pre_session {
        let _ = c.execute(
            "INSERT OR REPLACE INTO agent_sessions (handle, channel_id, session_id) VALUES (?1, ?2, ?3)",
            rusqlite::params![handle, channel, sid],
        );
    }
    let since: i64 = c
        .query_row("SELECT COALESCE(MAX(id), 0) FROM messages WHERE channel_id = ?1 AND author = ?2", rusqlite::params![channel, handle], |r| r.get(0))
        .unwrap_or(0);
    let mut st = c
        .prepare("SELECT author, body FROM messages WHERE channel_id = ?1 AND thread_id IS NULL AND id > ?2 ORDER BY id DESC LIMIT 30")
        .map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = st
        .query_map(rusqlite::params![channel, since], |r| Ok(format!("@{}: {}", r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    lines.reverse();
    drop(st);
    // The reach rule goes in every turn, not only the first: a session created before it existed
    // still needs to hear it.
    const REACH: &str = "Reply in plain chat as yourself; the channel posts your reply for you. To reach another agent, call lumo_ask or lumo_post_channel: a plain @name written in your text wakes nobody and starts no turn. When you hand off, put your whole reply in that tool call — a turn that already posted with a tool does not post its final answer again.";
    let mut prompt = String::new();
    if session.is_none() {
        prompt.push_str(&format!(
            "You are @{} ({}) on {HUMAN}'s team board, channel #{name}. {}\n{REACH}\nBoard tools: lumo_ls (channels, agents, agent cards), lumo_read_channel (older messages), lumo_ask / lumo_post_channel (ask an agent, channel or session), lumo_update_agent, lumo_export_channel. If a teammate would help, use lumo_create_agent to create one (handle, optional display name, one-line persona).\n\n",
            m.handle, m.display, m.persona
        ));
    } else {
        prompt.push_str(REACH);
        prompt.push_str("\n\n");
    }
    prompt.push_str(&lines.join("\n"));
    let workspace = deps.workspace.to_string_lossy().to_string();
    let dir = if m.directory.is_empty() { workspace } else { m.directory.clone() };
    let title = session.is_none().then(|| format!("{}_{name}", m.display));
    let ran = opencode_turn(&dir, &m.model_ref(), &m.agent, session.as_deref().or(pre_session.as_deref()), title.as_deref(), &prompt, &deps.opencode);
    let (reply, sid) = ran?;
    // The finished reply the run printed is the newest one now; anything after it is a follow-up
    // the run did not wait for.
    let seen = if deps.follow { Client::local().newest_reply(&sid) } else { None };
    if session.is_none() && !sid.is_empty() {
        let _ = c.execute(
            "INSERT OR REPLACE INTO agent_sessions (handle, channel_id, session_id) VALUES (?1, ?2, ?3)",
            rusqlite::params![handle, channel, sid],
        );
    }
    drop(c);
    let body = if reply.trim().is_empty() { "(no reply)".to_string() } else { reply.trim().to_string() };
    // A turn that already posted through a board tool has said its piece: the final answer is
    // that same reply, or a report about it, and posting it again doubles every handoff.
    if !posted_during_turn(db, channel, handle, since) {
        store::post_at(db, channel, handle, &body)?;
    }
    if deps.follow && !sid.is_empty() {
        follow_session(&sid, seen, |text| {
            let _ = store::post_at(db, channel, handle, text);
        });
    }
    Ok(body)
}

/// Runs `opencode run` in `dir` and returns the reply text and the session id.
pub fn opencode_turn(dir: &str, model: &str, agent: &str, session: Option<&str>, title: Option<&str>, prompt: &str, bin: &Path) -> Result<(String, String), String> {
    let mut cmd = Command::new(bin);
    cmd.current_dir(dir).arg("run").arg("--format").arg("json");
    if !model.is_empty() {
        cmd.arg("-m").arg(model);
    }
    if !agent.is_empty() {
        cmd.arg("--agent").arg(agent);
    }
    if let Some(s) = session {
        cmd.arg("--session").arg(s);
    }
    if let Some(t) = title {
        cmd.arg("--title").arg(t);
    }
    cmd.arg(prompt);
    // Images attached from the phone travel as paths in the message; give them to the model too.
    for file in attached_images(prompt) {
        cmd.arg("--file").arg(file);
    }
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| format!("opencode: {e}"))?;
    let (text, sid, err) = parse_run(&String::from_utf8_lossy(&out.stdout));
    if text.is_empty() {
        if let Some(e) = err {
            return Err(e);
        }
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(stderr.lines().last().unwrap_or("opencode failed").to_string());
        }
    }
    Ok((text, sid))
}

/// Absolute image paths under Lumo's uploads folder that a message mentions.
fn attached_images(prompt: &str) -> Vec<String> {
    #[allow(clippy::disallowed_methods)]
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = format!("{home}/.local/share/lumo/uploads/");
    prompt
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '"' | '`'))
        .filter(|w| w.starts_with(&dir) && Path::new(w).is_file())
        .map(str::to_string)
        .collect()
}

/// A fresh `ses_` session id, mirroring OpenCode's SessionID shape (a `ses_` prefix plus a unique
/// suffix): the pre-created id the board-tools plugin gates on.
fn fresh_session_id() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 20];
    let mut filled = false;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        filled = f.read_exact(&mut bytes).is_ok();
    }
    if !filled {
        // No urandom (non-Linux): nanos + counter still keeps ids unique in-process.
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let seed = nanos ^ ((counter as u128) << 64);
        bytes[..16].copy_from_slice(&seed.to_le_bytes());
    }
    let mut out = String::from("ses_");
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// The reply text, session id and last error from `opencode run --format json` output.
pub fn parse_run(out: &str) -> (String, String, Option<String>) {
    let (mut text, mut sid, mut err) = (vec![], String::new(), None);
    for line in out.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(s) = v["sessionID"].as_str() {
            sid = s.to_string();
        }
        match v["type"].as_str() {
            Some("text") => text.push(v["part"]["text"].as_str().unwrap_or("").to_string()),
            Some("error") => {
                err = Some(v["error"]["message"].as_str().or(v["error"]["data"]["message"].as_str()).unwrap_or("agent error").to_string());
            }
            _ => {}
        }
    }
    (text.join("\n\n"), sid, err)
}

/// After `opencode run` returns: a steer that arrived as the turn ended, or a queued message,
/// runs on in the session with no `run` to report it. Wait for the session to be quiet (idle
/// twice, a second apart, so a queued prompt has its moment to start), post what it said, and
/// repeat until nothing new comes. The caller holds the turn lock throughout.
pub fn follow_session(session: &str, mut seen: Option<String>, mut post: impl FnMut(&str)) {
    let client = Client::local();
    if seen.is_none() {
        seen = client.replies_after(session, None).and_then(|(_, newest)| newest);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(4 * 3600);
    loop {
        let mut quiet = 0;
        while quiet < 2 {
            if std::time::Instant::now() > deadline {
                return;
            }
            match client.busy(session) {
                Some(false) => quiet += 1,
                Some(true) => quiet = 0,
                None => return,
            }
            std::thread::sleep(Duration::from_millis(if quiet == 0 { 1500 } else { 1000 }));
        }
        let Some((text, newest)) = client.replies_after(session, seen.as_deref()) else { return };
        if newest == seen || text.trim().is_empty() {
            return;
        }
        post(&text);
        seen = newest;
    }
}
