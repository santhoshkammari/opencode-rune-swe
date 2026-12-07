//! Lumo's Agents page: the iPhone's `AgentsView.swift` on the desktop. Every OpenCode session the
//! board's server lists, Slack-style: chips that filter by status, a search over title / repo /
//! agent / model, and one row per session with its repo, what runs it, and what it is doing.
//!
//! Picking a row opens the session as a conversation — the agent's replies and its tool steps, your
//! prompts, a composer that goes straight to that session, Stop while it runs, Read / Unread, and
//! Archive. "+ New session" starts an agent on a repo, the same `POST /api/session` the phone makes.
//!
//! Reads come from [`crate::lumo::sessions`] and [`crate::lumo::transcript_of`], the board's own
//! in-process calls, so this page never opens `board.db` or the server itself.

use std::sync::Mutex;

use opencode_ui::palette::{Pal, kit};
use rune::{El, ScrollSpec, TextStyle, Tx, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl, TextArea, TextInput};
use rune_theme_opencode::icons as ic;

use crate::lumo::{LUMO_UI, SessionFilter, SessionRow};
use crate::view::{UI_MED, UI_SMALL};

const LIST_W: f32 = 348.0;
const NAME: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const BODY: TextStyle = TextStyle::new(13.0, 430.0).lh(20.0);

/// The session the page has open; `None` until one is picked, then the first in the list.
static SELECTED: Mutex<Option<String>> = Mutex::new(None);
/// What the right pane shows when the page starts a new session instead of opening one.
static NEW_SESSION: Mutex<bool> = Mutex::new(false);

pub(crate) fn agents(s: &crate::App, p: &Pal) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let filter = ui.session_filter;
    let query = ui.agents_query.text.to_lowercase();
    let (rows, archived, error) = crate::lumo::sessions();
    if let Some(id) = crate::lumo::take_pending_open() {
        *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
        *NEW_SESSION.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }

    let list = if filter == SessionFilter::Archived { &archived } else { &rows };
    let mut shown: Vec<&SessionRow> = list
        .iter()
        .filter(|r| filter.status().is_none_or(|st| r.status == st))
        .filter(|r| query.is_empty() || format!("{} {} {} {}", r.title, r.directory, r.agent, r.model).to_lowercase().contains(&query))
        .collect();
    // Sessions that need you first, then the newest, as the phone sorts them.
    shown.sort_by_key(|r| (std::cmp::Reverse(r.status == "needs input"), std::cmp::Reverse(r.updated)));

    let current = current(&shown, &rows, &archived);
    let creating = *NEW_SESSION.lock().unwrap_or_else(|e| e.into_inner());

    let left = col()
        .key("lumo-agents-list")
        .w(LIST_W)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .pr(12.0)
        .child(header(k, p, &rows))
        .child(search(s, k, p))
        .child(chips(s, k, p, &rows, &archived))
        .children(error.map(|e| text(e).font(META).color(p.danger).truncate()))
        .child(scroller(p, &shown, current.as_deref(), filter));

    let right = if creating {
        new_session(s, k, p)
    } else {
        match current.as_deref().and_then(|id| rows.iter().chain(archived.iter()).find(|r| r.id == id)).cloned() {
            Some(session) => detail(s, k, p, &session),
            None if filter == SessionFilter::Archived => empty(p, "Nothing archived"),
            None => empty(p, "No sessions yet. Start one with + New session."),
        }
    };

    row().key("lumo-agents").w_full().h_full().min_h(0.0).px(24.0).pt(24.0).pb(24.0).gap(12.0).child(left).child(right)
}

fn header(k: &rune_kit::Kit, p: &Pal, rows: &[SessionRow]) -> El {
    let working = rows.iter().filter(|r| r.status == "working").count();
    let count = if working > 0 { format!("{working} working") } else { plural(rows.len(), "session") };
    row()
        .key("lumo-agents-head")
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text("Agents").role("heading").level(1).font(UI_MED).color(p.text))
        .child(text(count).font(META).color(p.faint))
        .child(spacer())
        .child(
            Button::new("New session")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press_tx(|s: &mut crate::App, tx: &mut Tx| {
                    let ui = s.kernel.slots.get_mut(&LUMO_UI);
                    if ui.new_session_dir.is_empty() {
                        ui.new_session_dir = opencode_lumo_board::code::repo_paths().into_iter().next().unwrap_or_default();
                    }
                    *NEW_SESSION.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    tx.instant();
                })
                .build(k),
        )
}

fn search(s: &crate::App, k: &rune_kit::Kit, p: &Pal) -> El {
    let ui = s.kernel.slots.get(&LUMO_UI);
    let _ = p;
    let field = TextInput::new(&ui.agents_query)
        .placeholder("Search sessions")
        .label("Search sessions")
        .leading_icon(&ic::MAGNIFYING_GLASS)
        .spellcheck(false)
        .width(None)
        .height(32.0)
        .plain()
        .clear_button()
        .on_edit(|s: &mut crate::App| &mut s.kernel.slots.get_mut(&LUMO_UI).agents_query)
        .build(k);
    row().key("lumo-agents-search").w_full().center_y().child(field)
}

/// The phone's chips, in its order, with the count on every chip that has one.
fn chips(s: &crate::App, k: &rune_kit::Kit, p: &Pal, rows: &[SessionRow], archived: &[SessionRow]) -> El {
    let _ = p;
    let filter = s.kernel.slots.get(&LUMO_UI).session_filter;
    let kinds = [SessionFilter::All, SessionFilter::NeedsInput, SessionFilter::Working, SessionFilter::Unread, SessionFilter::Archived];
    let labels: Vec<String> = kinds
        .iter()
        .map(|f| {
            let n = count(*f, rows, archived);
            if *f != SessionFilter::All && n > 0 {
                format!("{} {n}", f.label())
            } else {
                f.label().to_string()
            }
        })
        .collect();
    let index = kinds.iter().position(|f| *f == filter).unwrap_or(0);
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let seg = SegmentedControl::new(&refs, Some(index))
        .label("Session filter")
        .fit()
        .on_pick(move |s: &mut crate::App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).session_filter = kinds[i.min(kinds.len() - 1)];
            tx.instant();
        })
        .build(k);
    row().key("lumo-agents-chips").w_full().center_y().child(seg)
}

fn count(f: SessionFilter, rows: &[SessionRow], archived: &[SessionRow]) -> usize {
    match f {
        SessionFilter::All => rows.len(),
        SessionFilter::Archived => archived.len(),
        other => rows.iter().filter(|r| Some(r.status.as_str()) == other.status()).count(),
    }
}

fn scroller(p: &Pal, rows: &[&SessionRow], current: Option<&str>, filter: SessionFilter) -> El {
    let mut list = col().key("lumo-agents-scroll").w_full().min_w(0.0).gap(2.0).pb(12.0);
    if rows.is_empty() {
        list = list.child(empty_row(p, filter));
    }
    for session in rows {
        list = list.child(session_row(p, session, current == Some(session.id.as_str())));
    }
    list.grow(1.0).shrink().min_h(0.0).scroll(ScrollSpec::default())
}

fn empty_row(p: &Pal, filter: SessionFilter) -> El {
    let line = match filter {
        SessionFilter::NeedsInput => "Nothing needs you.",
        SessionFilter::Archived => "Nothing archived.",
        SessionFilter::Working => "Nothing is working right now.",
        SessionFilter::Unread => "Nothing unread.",
        SessionFilter::All => "No sessions yet. Tap + New session to start an agent on a repo.",
    };
    text(line).font(UI_SMALL).color(p.faint).px(10.0).py(14.0)
}

fn session_row(p: &Pal, session: &SessionRow, active: bool) -> El {
    let id = session.id.clone();
    let status = session.status.clone();
    let kind = kind_of(&status);
    let repo = repo_of(&session.directory);
    let title = if session.title.is_empty() { "New session".to_string() } else { session.title.clone() };
    let mut meta = vec![repo.clone()];
    if !session.agent.is_empty() {
        meta.push(session.agent.clone());
    }
    if !session.model.is_empty() {
        meta.push(short_model(&session.model));
    }

    let mut body = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text(title.clone()).font(NAME).color(if active { p.text } else { p.muted }).truncate())
                .child(spacer())
                .child(text(stamp(session.updated)).font(META).color(p.faint)),
        )
        .child(text(meta.join(" · ")).font(META).color(p.faint).truncate());
    if let Some((label, color)) = kind {
        body = body.child(text(label).font(META).color(color(p)));
    }

    row()
        .key(format!("lumo-session-{}", session.id).leak())
        .role("button")
        .label(title)
        .w_full()
        .min_h(62.0)
        .px(10.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .fill(if active { p.row_active } else { p.layer1 })
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |_s: &mut crate::App, tx: &mut Tx| {
            *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.clone());
            *NEW_SESSION.lock().unwrap_or_else(|e| e.into_inner()) = false;
            tx.instant();
        })
        .child(
            col()
                .size(34.0, 34.0)
                .center()
                .radius(8.0)
                .fill(p.layer2)
                .child(text(initials(&repo)).font(META).color(p.muted)),
        )
        .child(body)
}

/// The status line the phone draws, and its colour.
fn kind_of(status: &str) -> Option<(String, fn(&Pal) -> rune::Color)> {
    match status {
        "needs input" => Some(("Waiting for your answer".into(), |p: &Pal| p.warning)),
        "working" => Some(("Working…".into(), |p: &Pal| p.accent)),
        "unread" => Some(("New reply".into(), |p: &Pal| p.info)),
        _ => None,
    }
}

fn detail(s: &crate::App, k: &rune_kit::Kit, p: &Pal, session: &SessionRow) -> El {
    let id = session.id.clone();
    let (lines, working, error) = crate::lumo::transcript_of(&id);
    crate::lumo::mark_seen(&id, working);
    let agent = if session.agent.is_empty() { "build".to_string() } else { session.agent.clone() };
    let repo = repo_of(&session.directory);

    let head = col()
        .key("lumo-session-head")
        .w_full()
        .gap(3.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text(if session.title.is_empty() { "New session".to_string() } else { session.title.clone() }).role("heading").level(1).font(UI_MED).color(p.text).truncate())
                .child(spacer())
                .child(stop_button(k, p, working, id.clone()))
                .child(read_button(k, p, session.status.clone(), id.clone()))
                .child(archive_button(k, p, session.status.clone(), id.clone())),
        )
        .child(
            text(format!("{repo} · {agent} · {}", if session.model.is_empty() { "default model".to_string() } else { short_model(&session.model) }))
                .font(UI_SMALL)
                .color(p.faint)
                .truncate(),
        )
        .children(error.map(|e| text(e).font(META).color(p.danger).truncate()));

    let mut body = col().key("lumo-session-transcript").w_full().min_w(0.0).gap(10.0).py(12.0);
    if lines.is_empty() {
        body = body.child(text("No messages yet. Say what it should do.").font(UI_SMALL).color(p.faint));
    }
    for line in &lines {
        body = body.child(line_el(p, line, &agent));
    }
    if working {
        body = body.child(text(format!("{agent} is working…")).font(META).color(p.accent));
    }
    let body = body.scroll(ScrollSpec::default()).grow(1.0).shrink().min_h(0.0);

    col()
        .key("lumo-session")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(head)
        .child(body)
        .child(composer(s, k, p, &agent))
}

fn line_el(p: &Pal, line: &crate::lumo::SessionLine, agent: &str) -> El {
    let author = match line.role.as_str() {
        "user" => "you".to_string(),
        "shell" => "shell".to_string(),
        _ => agent.to_string(),
    };
    let mut out = String::new();
    if !line.text.trim().is_empty() {
        out.push_str(line.text.trim_end());
    }
    for tool in &line.tools {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("› {} {}", tool.name, tool.title));
    }
    if out.is_empty() {
        out.push('…');
    }
    col()
        .w_full()
        .gap(2.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text(author).font(NAME).color(if line.role == "user" { p.text } else { p.muted }))
                .children((!line.tools.is_empty()).then(|| text(format!("{} step{}", line.tools.len(), if line.tools.len() == 1 { "" } else { "s" })).font(META).color(p.faint))),
        )
        .child(text(out).font(BODY).color(p.muted))
}

fn stop_button(k: &rune_kit::Kit, p: &Pal, working: bool, id: String) -> El {
    if !working {
        return text("").font(META);
    }
    let _ = p;
    Button::new("Stop")
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Small)
        .on_press_tx(move |_s: &mut crate::App, tx: &mut Tx| {
            crate::lumo::session_stop(id.clone());
            tx.instant();
        })
        .build(k)
}

fn read_button(k: &rune_kit::Kit, p: &Pal, status: String, id: String) -> El {
    let unread = status == "unread";
    let _ = p;
    Button::new(if unread { "Read" } else { "Unread" })
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(move |_s: &mut crate::App, tx: &mut Tx| {
            if unread {
                crate::lumo::session_read(id.clone());
            } else {
                crate::lumo::session_unread(id.clone());
            }
            tx.instant();
        })
        .build(k)
}

fn archive_button(k: &rune_kit::Kit, p: &Pal, status: String, id: String) -> El {
    let archived = status == "archived";
    let _ = p;
    Button::new(if archived { "Unarchive" } else { "Archive" })
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(move |_s: &mut crate::App, tx: &mut Tx| {
            crate::lumo::session_archive(id.clone(), !archived);
            tx.instant();
        })
        .build(k)
}

fn composer(s: &crate::App, k: &rune_kit::Kit, p: &Pal, agent: &str) -> El {
    let _ = p;
    let ui = s.kernel.slots.get(&LUMO_UI);
    let field = TextInput::new(&ui.session_draft)
        .placeholder(&format!("Message {agent}"))
        .label("Message the session")
        .spellcheck(false)
        .width(None)
        .height(34.0)
        .plain()
        .on_edit(|s: &mut crate::App| &mut s.kernel.slots.get_mut(&LUMO_UI).session_draft)
        .on_submit(|s: &mut crate::App, _tx: &mut Tx| send(s))
        .build(k);
    let send = IconButton::new(&ic::ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Send")
        .on_press_tx(|s: &mut crate::App, _tx: &mut Tx| send(s))
        .build(k);
    row().key("lumo-session-composer").w_full().gap(8.0).center_y().child(field).child(send)
}

fn send(s: &mut crate::App) {
    let text = s.kernel.slots.get_mut(&LUMO_UI).session_draft.text.clone();
    if text.trim().is_empty() {
        return;
    }
    let Some(id) = current_id() else { return };
    s.kernel.slots.get_mut(&LUMO_UI).session_draft = rune::TextEdit::default();
    crate::lumo::session_prompt(id, text);
}

fn current_id() -> Option<String> {
    SELECTED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Start an agent on a repo: the phone's New Session sheet, as the right pane.
fn new_session(s: &crate::App, k: &rune_kit::Kit, p: &Pal) -> El {
    let ui = s.kernel.slots.get(&LUMO_UI);
    let repos = opencode_lumo_board::code::repo_paths();
    let chosen = if ui.new_session_dir.is_empty() { repos.first().cloned() } else { Some(ui.new_session_dir.clone()) };
    let prompt_field = TextArea::new(&ui.new_session_prompt)
        .placeholder("What should the agent do?")
        .label("First message")
        .max_height(120.0)
        .on_edit(|s: &mut crate::App| &mut s.kernel.slots.get_mut(&LUMO_UI).new_session_prompt)
        .build(k);

    let mut repo_list = col().key("lumo-new-session-repos").w_full().min_w(0.0).gap(2.0).scroll(ScrollSpec::default()).max_h(220.0);
    if repos.is_empty() {
        repo_list = repo_list.child(text("No repos yet. Add one on the Code page.").font(UI_SMALL).color(p.faint).py(8.0));
    }
    for repo in &repos {
        let path = repo.clone();
        let active = chosen.as_deref() == Some(repo.as_str());
        repo_list = repo_list.child(
            row()
                .key(format!("lumo-new-session-repo-{repo}").leak())
                .role("button")
                .label(repo_of(repo))
                .w_full()
                .h(34.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(6.0)
                .fill(if active { p.row_active } else { p.layer1 })
                .hover(p.hover)
                .press(p.pressed)
                .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
                    s.kernel.slots.get_mut(&LUMO_UI).new_session_dir = path.clone();
                    tx.instant();
                })
                .child(text(repo_of(repo)).font(NAME).color(if active { p.text } else { p.muted }).truncate())
                .child(spacer())
                .child(text(repo.clone()).font(META).color(p.faint).truncate()),
        );
    }

    let dir = chosen.clone().unwrap_or_default();
    let start = Button::new("Start")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            let directory = if ui.new_session_dir.is_empty() { None } else { Some(ui.new_session_dir.clone()) };
            let Some(directory) = directory else { return };
            let prompt = std::mem::take(&mut ui.new_session_prompt);
            let text = prompt.text.clone();
            ui.new_session_prompt = rune::TextEdit::default();
            crate::lumo::start_session(directory, text);
            tx.instant();
        })
        .build(k);
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(|_s: &mut crate::App, tx: &mut Tx| {
            *NEW_SESSION.lock().unwrap_or_else(|e| e.into_inner()) = false;
            tx.instant();
        })
        .build(k);

    col()
        .key("lumo-new-session")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text("New session").role("heading").level(1).font(UI_MED).color(p.text))
                .child(spacer())
                .child(cancel)
                .child(start),
        )
        .child(text("Repo").font(META).color(p.faint))
        .child(repo_list)
        .child(text("First message (optional)").font(META).color(p.faint))
        .child(prompt_field)
        .child(text(format!("Starts an OpenCode session in {dir}")).font(META).color(p.faint).truncate())
}

fn empty(p: &Pal, line: &str) -> El {
    col()
        .key("lumo-agents-empty")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .center()
        .gap(6.0)
        .child(text("Agents").font(UI_MED).color(p.text))
        .child(text(line.to_string()).font(UI_SMALL).color(p.faint))
}

/// The open session while it is still in the list, otherwise the first one shown.
fn current(shown: &[&SessionRow], rows: &[SessionRow], archived: &[SessionRow]) -> Option<String> {
    let mut guard = SELECTED.lock().unwrap_or_else(|e| e.into_inner());
    let valid = guard.as_ref().is_some_and(|id| rows.iter().chain(archived.iter()).any(|r| &r.id == id));
    if !valid || guard.as_ref().is_some_and(|id| !shown.iter().any(|r| &r.id == id)) {
        *guard = shown.first().map(|r| r.id.clone());
    }
    guard.clone()
}

fn repo_of(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(path).to_string()
}

fn short_model(model: &str) -> String {
    model.rsplit('/').next().unwrap_or(model).to_string()
}

fn initials(repo: &str) -> String {
    let mut out: String = repo.chars().filter(|c| c.is_alphanumeric()).take(2).collect();
    out.make_ascii_uppercase();
    if out.is_empty() {
        "#".into()
    } else {
        out
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "now", "12m", "3h", "2d": the phone's short stamp over a session's last update.
fn stamp(at: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let ago = (now - at).max(0);
    if ago < 60 {
        "now".into()
    } else if ago < 3600 {
        format!("{}m", ago / 60)
    } else if ago < 86_400 {
        format!("{}h", ago / 3600)
    } else {
        format!("{}d", ago / 86_400)
    }
}