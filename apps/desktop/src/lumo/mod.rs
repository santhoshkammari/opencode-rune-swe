//! Lumo's board, embedded in the desktop app: starts the board server once per launch and gives
//! the Lumo Home grid a cheap, cached snapshot of the board.
//!
//! Additive by design (`docs/lumo/PLAN.md` §0): the board lives in
//! `crates/opencode-lumo-board`, no existing OpenCode surface is touched, and the server is a
//! background thread that fails softly when another Lumo is already on the port.

#![cfg(not(target_arch = "wasm32"))]

pub mod extras;

use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use opencode_kernel::{Feature, KernelBuilder, Slot};
pub use opencode_lumo_board::agents::{SessionLine, SessionRow};
use rune::TextEdit;
use rune::Waker;

use crate::App;

/// The task archived just now, so Dash can offer the phone's Undo for a few seconds. `at` is
/// read at draw time; no timer wakes the app, so it clears on the next frame after the window.
#[derive(Clone)]
pub struct DashUndo {
    pub id: u32,
    pub title: String,
    pub at: Instant,
}

/// The board composer's draft, per window.
#[derive(Default)]
pub struct LumoUi {
    pub draft: TextEdit,
    pub dash_draft: TextEdit,
    pub dash_archive: bool,
    // Dash filters: empty means all. The tag is a single stored tag, empty for all tags.
    pub dash_group: String,
    pub dash_kind: String,
    pub dash_tag: String,
    pub dash_query: TextEdit,
    // Dash quick capture: office|personal and today|quick|anytime, empty falls back to the phone's
    // defaults (personal, anytime); `idea` adds the idea tag.
    pub dash_add_group: String,
    pub dash_add_kind: String,
    pub dash_idea: bool,
    // The task opened for editing, and its drafts. Selecting another task refills them.
    pub dash_selected: Option<u32>,
    pub dash_title: TextEdit,
    pub dash_body: TextEdit,
    pub dash_detail_group: String,
    pub dash_detail_kind: String,
    pub dash_detail_tags: TextEdit,
    pub dash_undo: Option<DashUndo>,
    // Code page
    pub code_repo: String,
    pub code_tree: String,
    pub code_path: String,
    pub code_message: TextEdit,
    /// What the right pane shows: "diff" (the default) or "commits".
    pub code_mode: String,
    // PRs page
    pub prs_repo: String,
    pub prs_selected: Option<u32>,
    /// The new-pull-request form: open, its branches, and its title.
    pub prs_new: bool,
    pub prs_new_source: String,
    pub prs_new_target: String,
    pub prs_new_title: TextEdit,
    // Usage page
    pub usage_hours: i64,
    // Skills page
    pub skills_selected: String,
    // Lumo chat page
    pub chat_draft: TextEdit,
    // Agents page: the session chips, the search box, the composer, and the new-session form.
    pub session_filter: SessionFilter,
    pub agents_query: TextEdit,
    pub session_draft: TextEdit,
    pub new_session_dir: String,
    pub new_session_prompt: TextEdit,
}

pub static LUMO_UI: Slot<LumoUi> = Slot::new();

/// The Agents page's session chips, the same five the phone shows above its session list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionFilter {
    #[default]
    All,
    NeedsInput,
    Working,
    Unread,
    Archived,
}

impl SessionFilter {
    pub fn label(self) -> &'static str {
        match self {
            SessionFilter::All => "All",
            SessionFilter::NeedsInput => "Needs you",
            SessionFilter::Working => "Working",
            SessionFilter::Unread => "Unread",
            SessionFilter::Archived => "Archived",
        }
    }

    /// The board status this chip keeps; `None` for All and Archived (Archived reads its own list).
    pub fn status(self) -> Option<&'static str> {
        match self {
            SessionFilter::NeedsInput => Some("needs input"),
            SessionFilter::Working => Some("working"),
            SessionFilter::Unread => Some("unread"),
            _ => None,
        }
    }
}

/// Registers the board server launch and the composer slot.
pub struct LumoBoardFeature;

impl Feature<App> for LumoBoardFeature {
    fn id(&self) -> &'static str {
        "lumo.board"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&LUMO_UI);
        builder.add_setup("lumo.board.serve", on_setup);
    }
}

/// Start `opencode-lumo-board` on the first window's setup. A second window is a no-op, and a
/// board already listening on the port (the standalone `lumo-rune serve`, for example) wins.
fn on_setup(_app: &mut App, _waker: Waker) {
    static START: Once = Once::new();
    START.call_once(|| {
        std::thread::Builder::new()
            .name("lumo-board".into())
            .spawn(|| match opencode_lumo_board::server::start_default() {
                Ok(port) => eprintln!("lumo-board: listening on :{port}"),
                Err(e) => eprintln!("lumo-board: {e}"),
            })
            .ok();
    });
}

/// One agent as the Agents page lists it: who it is, what runs its turns, and its live state.
/// `unread` is its own DM's count, so the page can badge the agent the messages came from.
#[derive(Clone, Debug, Default)]
pub struct AgentRow {
    pub handle: String,
    pub display: String,
    pub model: String,
    pub working: bool,
    pub unread: i64,
    /// Its DM channel (`dm-<handle>`), so Home can open the conversation.
    pub dm: Option<i64>,
}

/// What the Home grid shows. `error` is the board's own message, so a card can say why it is empty
/// instead of pretending a zero is real.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub unread: i64,
    pub channels: i64,
    pub dms: i64,
    pub agents: i64,
    pub working: i64,
    pub channels_list: Vec<(i64, String, i64, bool)>,
    pub agents_list: Vec<AgentRow>,
    pub tasks_today: i64,
    pub tasks_open: i64,
    pub skills: i64,
    pub repos: i64,
    pub worktrees: i64,
    pub dirty_files: i64,
    pub prs: i64,
    pub error: Option<String>,
}

static CACHE: OnceLock<Mutex<Option<(Instant, Snapshot)>>> = OnceLock::new();
const TTL: Duration = Duration::from_secs(2);

/// The board as the grid needs it, refreshed at most every two seconds. Views run on the UI
/// thread; this keeps a poll from opening SQLite every frame.
pub fn snapshot() -> Snapshot {
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, snap)) = guard.as_ref() {
        if at.elapsed() < TTL {
            return snap.clone();
        }
    }
    let snap = read();
    *guard = Some((Instant::now(), snap.clone()));
    snap
}

fn read() -> Snapshot {
    let board = opencode_lumo_board::load_board(None);
    if let Some(e) = board.error {
        return Snapshot { error: Some(e), ..Snapshot::default() };
    }
    let working = |handle: &str| {
        board.channels.iter().any(|c| opencode_lumo_board::locks::turn_busy(handle, c.id))
    };
    let agents = board.members.iter().filter(|m| m.kind == "agent").collect::<Vec<_>>();
    let (repos, worktrees, dirty_files) = opencode_lumo_board::code::summary();
    let prs = opencode_lumo_board::code::open_prs();
    let agents_list = agents
        .iter()
        .map(|m| AgentRow {
            handle: m.handle.clone(),
            display: if m.display.is_empty() { m.handle.clone() } else { m.display.clone() },
            model: m.model.clone(),
            working: working(&m.handle),
            unread: board
                .channels
                .iter()
                .find(|c| c.dm && c.name == format!("dm-{}", m.handle))
                .map_or(0, |c| c.unread),
            dm: board.channels.iter().find(|c| c.dm && c.name == format!("dm-{}", m.handle)).map(|c| c.id),
        })
        .collect::<Vec<_>>();
    Snapshot {
        unread: board.channels.iter().map(|c| c.unread).sum(),
        channels: board.channels.iter().filter(|c| !c.dm).count() as i64,
        dms: board.channels.iter().filter(|c| c.dm).count() as i64,
        agents: agents_list.len() as i64,
        working: agents_list.iter().filter(|a| a.working).count() as i64,
        channels_list: board.channels.iter().map(|c| (c.id, c.name.clone(), c.unread, c.dm)).collect(),
        agents_list,
        tasks_today: extras::tasks_today(),
        tasks_open: extras::tasks_open(),
        skills: extras::skills(),
        repos,
        worktrees,
        dirty_files,
        prs,
        error: None,
    }
}


/// Drop the cached board and session snapshots so the next frame reads the write just made.
pub fn refresh() {
    if let Some(cell) = CACHE.get() {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if let Some(cell) = SESSIONS.get() {
        let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
        guard.at = None;
    }
    forget_transcript();
}

/// The session lists the Agents page draws: active, archived, and the server's own error.
#[derive(Default)]
struct Sessions {
    rows: Vec<SessionRow>,
    archived: Vec<SessionRow>,
    error: Option<String>,
    at: Option<Instant>,
    loading: bool,
}

static SESSIONS: OnceLock<Mutex<Sessions>> = OnceLock::new();
const SESSIONS_TTL: Duration = Duration::from_secs(3);

/// Every OpenCode session, active and archived, refreshed on a background thread so a frame never
/// waits on the server.
pub fn sessions() -> (Vec<SessionRow>, Vec<SessionRow>, Option<String>) {
    let cell = SESSIONS.get_or_init(|| Mutex::new(Sessions::default()));
    let (rows, archived, error, stale) = {
        let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
        let stale = guard.at.is_none_or(|t| t.elapsed() >= SESSIONS_TTL);
        // One read in flight at a time: a slow or unreachable server must not spawn a thread per frame.
        let tick = stale && !guard.loading;
        if tick {
            guard.loading = true;
        }
        (guard.rows.clone(), guard.archived.clone(), guard.error.clone(), tick)
    };
    if stale {
        std::thread::spawn(move || {
            let rows = opencode_lumo_board::agents::session_rows(false);
            let archived = opencode_lumo_board::agents::session_rows(true);
            let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
            guard.loading = false;
            guard.at = Some(Instant::now());
            match (rows, archived) {
                (Ok(rows), Ok(archived)) => {
                    guard.rows = rows;
                    guard.archived = archived;
                    guard.error = None;
                }
                (active, old) => guard.error = Some(active.err().or_else(|| old.err()).unwrap_or_default()),
            }
        });
    }
    (rows, archived, error)
}

/// One session's transcript, cached for two seconds; the same background read as `sessions`.
#[derive(Default)]
struct Transcript {
    id: String,
    lines: Vec<SessionLine>,
    working: bool,
    error: Option<String>,
    at: Option<Instant>,
    loading: bool,
}

static TRANSCRIPT: OnceLock<Mutex<Transcript>> = OnceLock::new();
const TRANSCRIPT_TTL: Duration = Duration::from_secs(2);

pub fn transcript_of(id: &str) -> (Vec<SessionLine>, bool, Option<String>) {
    let cell = TRANSCRIPT.get_or_init(|| Mutex::new(Transcript::default()));
    let (lines, working, error, stale) = {
        let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
        if guard.id != id {
            *guard = Transcript { id: id.to_string(), ..Transcript::default() };
        }
        let stale = guard.at.is_none_or(|t| t.elapsed() >= TRANSCRIPT_TTL);
        let tick = stale && !guard.loading;
        if tick {
            guard.loading = true;
        }
        (guard.lines.clone(), guard.working, guard.error.clone(), tick)
    };
    if stale {
        let id = id.to_string();
        std::thread::spawn(move || {
            let fresh = opencode_lumo_board::agents::session_transcript(&id);
            let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
            guard.loading = false;
            guard.at = Some(Instant::now());
            match fresh {
                Ok((lines, working)) => {
                    guard.lines = lines;
                    guard.working = working;
                    guard.error = None;
                }
                Err(e) => guard.error = Some(e),
            }
        });
    }
    (lines, working, error)
}

pub fn forget_transcript() {
    if let Some(cell) = TRANSCRIPT.get() {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = Transcript::default();
    }
}

/// Send a prompt to a session off the UI thread, then let the next frame read the reply.
pub fn session_prompt(id: String, text: String) {
    if text.trim().is_empty() {
        return;
    }
    forget_transcript();
    std::thread::spawn(move || {
        if let Err(e) = opencode_lumo_board::agents::session_prompt(&id, &text) {
            eprintln!("lumo-board: prompt: {e}");
        }
        forget_transcript();
    });
}

pub fn session_stop(id: String) {
    std::thread::spawn(move || {
        if let Err(e) = opencode_lumo_board::agents::session_stop(&id) {
            eprintln!("lumo-board: stop: {e}");
        }
        forget_transcript();
    });
}

pub fn session_read(id: String) {
    std::thread::spawn(move || {
        if let Err(e) = opencode_lumo_board::agents::session_read(&id) {
            eprintln!("lumo-board: read: {e}");
        }
        refresh();
    });
}

pub fn session_unread(id: String) {
    std::thread::spawn(move || {
        if let Err(e) = opencode_lumo_board::agents::session_unread(&id) {
            eprintln!("lumo-board: unread: {e}");
        }
        refresh();
    });
}

pub fn session_archive(id: String, on: bool) {
    std::thread::spawn(move || {
        if let Err(e) = opencode_lumo_board::agents::session_archive(&id, on) {
            eprintln!("lumo-board: archive: {e}");
        }
        refresh();
    });
}

/// The session a start just created; the page opens it on its next frame.
static PENDING_OPEN: Mutex<Option<String>> = Mutex::new(None);

pub fn take_pending_open() -> Option<String> {
    PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Start a session in `directory` and its first prompt, the phone's New Session sheet.
pub fn start_session(directory: String, prompt: String) {
    std::thread::spawn(move || match opencode_lumo_board::agents::start_session(&directory) {
        Ok(row) => {
            if !prompt.trim().is_empty() {
                if let Err(e) = opencode_lumo_board::agents::session_prompt(&row.id, &prompt) {
                    eprintln!("lumo-board: first prompt: {e}");
                }
            }
            refresh();
            *PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(row.id);
        }
        Err(e) => eprintln!("lumo-board: start session: {e}"),
    });
}

/// Mark the open session read once its turn is done, as the phone does while its screen is up.
pub fn mark_seen(id: &str, working: bool) {
    static SEEN: Mutex<Option<String>> = Mutex::new(None);
    let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if working {
        *guard = None;
        return;
    }
    if guard.as_deref() != Some(id) {
        *guard = Some(id.to_string());
        drop(guard);
        session_read(id.to_string());
    }
}

/// Tasks for the Dash page, cached for a second so a frame never re-reads the CSV.
pub fn dash_rows(archive: bool) -> Vec<opencode_lumo_board::dash::TaskRow> {
    let cell = DASH_CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((a, at, rows)) = guard.as_ref() {
        if *a == archive && at.elapsed() < Duration::from_millis(1000) {
            return rows.clone();
        }
    }
    let rows = opencode_lumo_board::dash::list_rows(archive);
    *guard = Some((archive, Instant::now(), rows.clone()));
    rows
}

static DASH_CACHE: OnceLock<Mutex<Option<(bool, Instant, Vec<opencode_lumo_board::dash::TaskRow>)>>> = OnceLock::new();

/// Forget both caches after Dash writes, so the next frame shows the new task, the archive move,
/// and the Home card's new count instead of last second's file.
pub fn dash_changed() {
    if let Some(cell) = DASH_CACHE.get() {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if let Some(cell) = CACHE.get() {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Post as the human, then wake whoever the message addresses — the desktop's own composer does
/// the same through the board API. Runs off the UI thread.
pub fn send(channel: i64, body: String) {
    if body.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = opencode_lumo_board::post(channel, opencode_lumo_board::HUMAN, &body) {
            eprintln!("lumo-board: post: {e}");
            return;
        }
        let board = opencode_lumo_board::load_board(None);
        let Some(ch) = board.channels.iter().find(|c| c.id == channel).cloned() else { return };
        let targets = opencode_lumo_board::turn::targets(&board, &ch, &body);
        if targets.is_empty() {
            return;
        }
        let deps = opencode_lumo_board::turn::TurnDeps::production();
        opencode_lumo_board::turn::start_turns(&targets, channel, &deps);
    });
}
