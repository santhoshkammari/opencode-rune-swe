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
    // PRs page
    pub prs_repo: String,
    pub prs_selected: Option<u32>,
    // Usage page
    pub usage_hours: i64,
    // Skills page
    pub skills_selected: String,
    // Lumo chat page
    pub chat_draft: TextEdit,
}

pub static LUMO_UI: Slot<LumoUi> = Slot::new();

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

/// The DM channel that belongs to `handle` (`dm-<handle>`), from the snapshot the pages read, so
/// a view never opens `board.db` itself.
pub fn dm_id(handle: &str) -> Option<i64> {
    let name = format!("dm-{handle}");
    snapshot().channels_list.iter().find(|c| c.3 && c.1 == name).map(|c| c.0)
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
