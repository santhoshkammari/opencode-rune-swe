//! Lumo's Dash (`docs/lumo/PLAN.md` §1.2), bringing the iPhone's `DashView.swift` to the desktop:
//! today / quick / anytime sections, search and filters, quick capture for tasks and ideas,
//! one-click done with an Undo, the archive with restore, and the full task in a side panel.
//!
//! Reads and writes go through `opencode-lumo-board`'s `dash` module (`dash.csv`), the same store
//! the phone and the CLI use. [`dash_changed`] drops the one-second caches after a write so the
//! list and the Home card's count are right on the next frame.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use opencode_lumo_board::dash::{self, TaskRow};
use opencode_ui::palette::{Pal, kit};
use rune::{El, ScrollSpec, TextEdit, TextStyle, Tx, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl, TextArea, TextInput};
use rune_theme_opencode::icons as ic;

use crate::lumo::{DashUndo, LUMO_UI, dash_changed, dash_rows};
use crate::view::{UI_MED, UI_SMALL};
use crate::{App, Route};

const TITLE: TextStyle = TextStyle::new(13.0, 520.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const ROW_H: f32 = 48.0;
const DETAIL_W: f32 = 348.0;
/// The phone keeps its Undo for four seconds; the desktop has no frame timer, so it stays visible
/// for six and then leaves on the next repaint.
const UNDO_TTL: Duration = Duration::from_secs(6);

/// The phone's `DashView.kinds`, in its section order.
const KINDS: [(&str, &str); 3] = [("today", "Today"), ("quick", "Quick"), ("anytime", "Anytime")];
const KIND_LABELS: [&str; 4] = ["All", "Today", "Quick", "Anytime"];
const GROUP_LABELS: [&str; 3] = ["All", "Office", "Personal"];

/// The last failed write, shown under the filters instead of dropping the action silently.
static ACTION_ERROR: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn dash(s: &App, p: &Pal) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let archive = ui.dash_archive;
    let rows = dash_rows(archive);
    let total = rows.len();
    let (group, kind, tag, query) = (ui.dash_group.clone(), ui.dash_kind.clone(), ui.dash_tag.clone(), ui.dash_query.text.clone());
    let selected = ui.dash_selected;
    let tags = all_tags(&rows);
    let undo = ui.dash_undo.clone().filter(|u| u.at.elapsed() < UNDO_TTL);
    let error = ACTION_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();

    let shown: Vec<TaskRow> = rows
        .iter()
        .filter(|t| {
            (group.is_empty() || t.group == group)
                && (kind.is_empty() || t.kind == kind)
                && (tag.is_empty() || t.tag_list().iter().any(|t| t == &tag))
                && dash::matches(&query, &[t.title.as_str(), t.body.as_str(), t.tags.as_str()])
        })
        .cloned()
        .collect();

    let mut list = col().key("lumo-dash-rows").w_full().min_w(0.0).gap(2.0).pb(12.0);
    if kind.is_empty() && !archive {
        for (key, label) in KINDS {
            let part: Vec<&TaskRow> = shown.iter().filter(|t| t.kind == key).collect();
            if part.is_empty() {
                continue;
            }
            list = list.child(section_head(p, label, part.len()));
            for task in part {
                list = list.child(task_row(p, task, archive));
            }
        }
    } else {
        for task in &shown {
            list = list.child(task_row(p, task, archive));
        }
    }
    if shown.is_empty() {
        list = list.child(empty_state(p, archive, rows.is_empty()));
    }
    let list = list.grow(1.0).shrink().min_h(0.0).scroll(ScrollSpec::default());

    let detail = selected.and_then(|id| rows.iter().find(|t| t.id == id)).map(|task| detail_panel(s, p, task, archive));
    let body = match detail {
        Some(panel) => row().key("lumo-dash-body").w_full().grow(1.0).shrink().min_h(0.0).gap(12.0).child(list).child(panel),
        None => list,
    };

    let mut page = col()
        .key("lumo-dash")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(8.0)
        .child(header(k, p, archive, total))
        .child(search_row(s, p));
    if !archive {
        page = page.child(capture_row(s, p));
    }
    page = page.child(filter_row(s, p, &tags)).children(undo_bar(p, undo.as_ref())).children(
        error.map(|e| text(e).font(META).color(p.danger).truncate()),
    );
    page.child(body)
}

fn header(k: &rune_kit::Kit, p: &Pal, archive: bool, total: usize) -> El {
    let count = plural(total, if archive { "done task" } else { "open task" });
    row()
        .key("lumo-dash-head")
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(if archive { "Done" } else { "Dash" }).role("heading").level(1).font(UI_MED).color(p.text))
        .child(text(count).font(META).color(p.faint))
        .child(spacer())
        .child(mode_button(k, "Open", !archive, false))
        .child(mode_button(k, "Archive", archive, true))
        .child(
            text("Close").font(META).color(p.faint).on_press_tx(|s: &mut App, tx: &mut Tx| {
                *s.route = Route::LumoHome;
                tx.instant();
            }),
        )
}

/// The phone's toolbar toggle: Open tasks or Done tasks. Switching clears the filters, as it does
/// there (`group = kind = tag = "all"`).
fn mode_button(k: &rune_kit::Kit, label: &'static str, on: bool, archive: bool) -> El {
    let mut button = Button::new(label)
        .variant(if on { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
        .control_size(ControlSize::Small);
    if !on {
        button = button.on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            ui.dash_archive = archive;
            ui.dash_group.clear();
            ui.dash_kind.clear();
            ui.dash_tag.clear();
            ui.dash_query = TextEdit::default();
            ui.dash_selected = None;
            clear_error();
            tx.instant();
        });
    }
    button.build(k)
}

fn search_row(s: &App, p: &Pal) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let field = TextInput::new(&ui.dash_query)
        .placeholder(if ui.dash_archive { "Search done tasks" } else { "Search tasks" })
        .label("Search tasks")
        .leading_icon(&ic::MAGNIFYING_GLASS)
        .spellcheck(false)
        .width(None)
        .height(32.0)
        .plain()
        .clear_button()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).dash_query)
        .build(k);
    row().key("lumo-dash-search").w_full().center_y().child(field)
}

/// The capture bar: type, pick office/personal and when, mark as an idea, Enter or + adds it.
fn capture_row(s: &App, p: &Pal) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let group = if ui.dash_add_group == "office" { "office" } else { "personal" };
    let kind = match ui.dash_add_kind.as_str() {
        "today" => "today",
        "quick" => "quick",
        _ => "anytime",
    };
    let idea = ui.dash_idea;

    let field = TextInput::new(&ui.dash_draft)
        .placeholder(if idea { "Capture an idea" } else { "New task, press Enter" })
        .label("New task")
        .spellcheck(false)
        .width(None)
        .height(32.0)
        .plain()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).dash_draft)
        .on_submit(|s: &mut App, tx: &mut Tx| add(s, tx))
        .build(k);

    let group_seg = SegmentedControl::new(&["Personal", "Office"], Some(if group == "office" { 1 } else { 0 }))
        .label("Group")
        .fit()
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_add_group = if i == 1 { "office".into() } else { "personal".into() };
            tx.instant();
        })
        .build(k);

    let kind_index = KINDS.iter().position(|(key, _)| *key == kind).unwrap_or(2);
    let kind_labels: Vec<&str> = KINDS.iter().map(|(_, label)| *label).collect();
    let kind_seg = SegmentedControl::new(&kind_labels, Some(kind_index))
        .label("When")
        .fit()
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_add_kind = KINDS[i.min(KINDS.len() - 1)].0.into();
            tx.instant();
        })
        .build(k);

    let idea_button = Button::new("Idea")
        .variant(if idea { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
        .control_size(ControlSize::Small)
        .on_press_tx(|s: &mut App, tx: &mut Tx| {
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            ui.dash_idea = !ui.dash_idea;
            tx.instant();
        })
        .build(k);

    let add = IconButton::new(&ic::PLUS)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Add task")
        .help("Add task")
        .on_press_tx(|s: &mut App, tx: &mut Tx| add(s, tx))
        .build(k);

    row().key("lumo-dash-capture").w_full().center_y().gap(8.0).child(field).child(group_seg).child(kind_seg).child(idea_button).child(add)
}

/// Search and filters, as the phone puts them above the list: when, then group, then the tag menu
/// (a chip row here, so every tag is one click away).
fn filter_row(s: &App, p: &Pal, tags: &[String]) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let kind_index = if ui.dash_kind.is_empty() {
        0
    } else {
        KINDS.iter().position(|(key, _)| *key == ui.dash_kind).map_or(0, |i| i + 1)
    };
    let group_index = match ui.dash_group.as_str() {
        "office" => 1,
        "personal" => 2,
        _ => 0,
    };

    let kind_seg = SegmentedControl::new(&KIND_LABELS, Some(kind_index))
        .label("When")
        .fit()
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_kind = if i == 0 { String::new() } else { KINDS[i - 1].0.into() };
            tx.instant();
        })
        .build(k);
    let group_seg = SegmentedControl::new(&GROUP_LABELS, Some(group_index))
        .label("Group")
        .fit()
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_group = match i {
                1 => "office".into(),
                2 => "personal".into(),
                _ => String::new(),
            };
            tx.instant();
        })
        .build(k);

    let mut bar = row().key("lumo-dash-filters").w_full().center_y().gap(8.0).child(kind_seg).child(group_seg);
    if !tags.is_empty() {
        let mut chips = row().key("lumo-dash-tags").grow(1.0).shrink().min_w(0.0).center_y().gap(4.0).scroll_x();
        chips = chips.child(tag_chip(p, "All tags", ui.dash_tag.is_empty(), String::new()));
        for tag in tags {
            chips = chips.child(tag_chip(p, &format!("#{tag}"), ui.dash_tag == *tag, tag.clone()));
        }
        bar = bar.child(chips);
    }
    bar
}

fn tag_chip(p: &Pal, label: &str, on: bool, value: String) -> El {
    let k = kit(p);
    Button::new(label)
        .variant(if on { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
        .control_size(ControlSize::Small)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_tag = value.clone();
            tx.instant();
        })
        .build(k)
}

fn section_head(p: &Pal, label: &'static str, count: usize) -> El {
    row()
        .key(format!("lumo-dash-section-{label}").leak())
        .w_full()
        .center_y()
        .gap(6.0)
        .px(10.0)
        .pt(12.0)
        .pb(2.0)
        .child(text(label).font(TITLE).color(p.text))
        .child(text(count.to_string()).font(META).color(p.faint))
}

fn task_row(p: &Pal, task: &TaskRow, archive: bool) -> El {
    let k = kit(p);
    let id = task.id;
    let (title, body, group, kind, tags) = (task.title.clone(), task.body.clone(), task.group.clone(), task.kind.clone(), task.tags.clone());
    let undo_title = task.title.clone();

    let action = IconButton::new(if archive { &ic::OUTLINE_UNDO } else { &ic::CHECK })
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label(if archive { "Restore" } else { "Done" })
        .help(if archive { "Move back to open" } else { "Mark as done" })
        .on_press_tx(move |s: &mut App, tx: &mut Tx| finish(s, tx, id, undo_title.clone(), archive))
        .build(k);

    let mut meta = row().w_full().gap(8.0).center_y().child(
        text(format!("{} · {}", group_label(&group), kind_label(&kind)))
            .font(META)
            .color(p.faint),
    );
    for tag in task.tag_list().iter().take(3) {
        meta = meta.child(
            text(if tag == "idea" { "💡 idea".to_string() } else { format!("#{tag}") })
                .font(META)
                .color(if tag == "idea" { p.accent } else { p.info }),
        );
    }

    let line = row()
        .key(format!("lumo-task-{id}"))
        .role("button")
        .label(format!("#{id} {title}"))
        .w_full()
        .min_h(ROW_H)
        .px(10.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .fill(p.layer1)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            select(s, id, &title, &body, &group, &kind, &tags);
            tx.instant();
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(task.title.clone()).font(TITLE).color(if archive { p.muted } else { p.text }).truncate())
                .child(meta),
        )
        .child(action);
    line
}

fn empty_state(p: &Pal, archive: bool, bucket_empty: bool) -> El {
    let (title, detail) = if archive {
        ("Nothing done yet", "Tasks you finish land here.")
    } else if bucket_empty {
        ("All clear", "Add a task or an idea above.")
    } else {
        ("Nothing matches", "Try another search or filter.")
    };
    col()
        .key("lumo-dash-empty")
        .w_full()
        .py(40.0)
        .center()
        .gap(4.0)
        .child(text(title).font(UI_MED).color(p.text))
        .child(text(detail).font(UI_SMALL).color(p.faint))
}

/// The phone's Undo toast after a task is done, drawn under the filters instead of over the list.
fn undo_bar(p: &Pal, entry: Option<&DashUndo>) -> Option<El> {
    let entry = entry?;
    let k = kit(p);
    let button = Button::new("Undo")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(|s: &mut App, tx: &mut Tx| undo(s, tx))
        .build(k);
    Some(
        row()
            .key("lumo-dash-undo")
            .w_full()
            .center_y()
            .gap(8.0)
            .px(10.0)
            .py(4.0)
            .radius(8.0)
            .fill(p.layer1)
            .child(rune::icon(&ic::CHECK, 14.0).color(p.success))
            .child(text(format!("Archived “{}”", entry.title)).font(META).color(p.muted).truncate())
            .child(spacer())
            .child(button),
    )
}

fn detail_panel(s: &App, p: &Pal, task: &TaskRow, archive: bool) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let id = task.id;
    let title = ui.dash_title.text.clone();
    let body = ui.dash_body.text.clone();
    let tags = ui.dash_detail_tags.text.clone();
    let group = if ui.dash_detail_group.is_empty() { task.group.clone() } else { ui.dash_detail_group.clone() };
    let kind = if ui.dash_detail_kind.is_empty() { task.kind.clone() } else { ui.dash_detail_kind.clone() };
    let changed = title.trim() != task.title || body != task.body || group != task.group || kind != task.kind || tags.trim() != task.tags;
    let can_save = changed && !title.trim().is_empty();

    let title_field = TextInput::new(&ui.dash_title)
        .placeholder("Task")
        .label("Task title")
        .spellcheck(false)
        .width(None)
        .height(36.0)
        .plain()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).dash_title)
        .build(k);
    let body_field = TextArea::new(&ui.dash_body)
        .placeholder("Add details, links, notes…")
        .label("Description")
        .rows(4)
        .max_height(180.0)
        .plain()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).dash_body)
        .build(k);
    let tags_field = TextInput::new(&ui.dash_detail_tags)
        .placeholder("idea, rbi, home")
        .label("Tags")
        .spellcheck(false)
        .width(None)
        .height(32.0)
        .plain()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).dash_detail_tags)
        .build(k);

    let group_seg = SegmentedControl::new(&["Office", "Personal"], Some(if group == "office" { 0 } else { 1 }))
        .label("Group")
        .fit()
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_detail_group = if i == 0 { "office".into() } else { "personal".into() };
            tx.instant();
        })
        .build(k);
    let kind_seg = SegmentedControl::new(&KINDS.map(|(_, label)| label), Some(KINDS.iter().position(|(key, _)| *key == kind).unwrap_or(2)))
        .label("When")
        .fit()
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_detail_kind = KINDS[i.min(KINDS.len() - 1)].0.into();
            tx.instant();
        })
        .build(k);

    let save = Button::new("Save")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(!can_save)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| save(s, tx, id))
        .build(k);
    let done_title = task.title.clone();
    let done = Button::new(if archive { "Move back to open" } else { "Mark as done" })
        .variant(if archive { ButtonVariant::Neutral } else { ButtonVariant::Submit })
        .control_size(ControlSize::Small)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| finish_detail(s, tx, id, done_title.clone(), archive))
        .build(k);
    let close = IconButton::new(&ic::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Close task")
        .on_press_tx(|s: &mut App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).dash_selected = None;
            tx.instant();
        })
        .build(k);

    let mut panel = col()
        .key("lumo-dash-detail")
        .w(DETAIL_W)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .pr(4.0)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text(format!("#{id}")).font(META).color(p.faint))
                .child(text(group_label(&group)).font(META).color(p.muted))
                .child(text(kind_label(&kind)).font(META).color(p.muted))
                .child(spacer())
                .child(close),
        )
        .child(title_field)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(group_seg)
                .child(kind_seg)
                .child(if archive { rune::spacer() } else { move_kind_button(p, id, &task.kind) }),
        )
        .child(body_field)
        .child(tags_field);
    if !task.updated.is_empty() {
        panel = panel.child(text(format!("Updated {}", task.updated)).font(META).color(p.faint));
    }
    panel.child(row().w_full().center_y().gap(8.0).child(spacer()).child(save).child(done))
}

/// The phone's swipe-left Today / Later move, as one button in the open task's panel.
fn move_kind_button(p: &Pal, id: u32, current: &str) -> El {
    let k = kit(p);
    let (label, target) = if current == "today" { ("Later", "anytime") } else { ("Today", "today") };
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            match dash::set_kind(id, target) {
                Ok(()) => {
                    s.kernel.slots.get_mut(&LUMO_UI).dash_detail_kind = target.into();
                    clear_error();
                    dash_changed();
                }
                Err(e) => set_error(e),
            }
            tx.instant();
        })
        .build(k)
}

fn select(s: &mut App, id: u32, title: &str, body: &str, group: &str, kind: &str, tags: &str) {
    let ui = s.kernel.slots.get_mut(&LUMO_UI);
    ui.dash_selected = Some(id);
    ui.dash_title = TextEdit::new(title);
    ui.dash_body = TextEdit::new(body);
    ui.dash_detail_group = group.to_string();
    ui.dash_detail_kind = kind.to_string();
    ui.dash_detail_tags = TextEdit::new(tags);
}

/// Add what is in the capture bar with its group, when and idea flag, then keep the caret there so
/// tasks can go in one after another, as the phone's QuickCapture does.
fn add(s: &mut App, tx: &mut Tx) {
    let (title, group, kind, idea) = {
        let ui = s.kernel.slots.get(&LUMO_UI);
        let group = if ui.dash_add_group == "office" { "office".to_string() } else { "personal".to_string() };
        let kind = match ui.dash_add_kind.as_str() {
            "today" => "today".to_string(),
            "quick" => "quick".to_string(),
            _ => "anytime".to_string(),
        };
        (ui.dash_draft.text.trim().to_string(), group, kind, ui.dash_idea)
    };
    if title.is_empty() {
        return;
    }
    let tags = if idea { "idea" } else { "" };
    match dash::add_task(&title, &group, &kind, tags, "") {
        Ok(_) => {
            s.kernel.slots.get_mut(&LUMO_UI).dash_draft = TextEdit::default();
            clear_error();
            dash_changed();
        }
        Err(e) => set_error(format!("Add failed: {e}")),
    }
    tx.instant();
}

/// Done in the open list, back to open in the archive. Done leaves the phone's Undo behind.
fn finish(s: &mut App, tx: &mut Tx, id: u32, title: String, archive: bool) {
    match dash::set_archived(id, !archive) {
        Ok(()) => {
            {
                let ui = s.kernel.slots.get_mut(&LUMO_UI);
                ui.dash_selected = None;
                ui.dash_undo = (!archive).then(|| DashUndo { id, title, at: Instant::now() });
            }
            clear_error();
            dash_changed();
        }
        Err(e) => set_error(format!("{} failed: {e}", if archive { "Restore" } else { "Done" })),
    }
    tx.instant();
}

/// The detail panel's Done: persist the edits first, as the phone's `TaskDetail.done()` does, then
/// move the task. A save failure stops the move so nothing is lost.
fn finish_detail(s: &mut App, tx: &mut Tx, id: u32, title: String, archive: bool) {
    if dirty(s, id) && !save_quiet(s, id) {
        tx.instant();
        return;
    }
    finish(s, tx, id, title, archive);
}

/// Whether the panel's drafts differ from the stored row, so Done on an untouched task writes
/// nothing (and keeps its `updated` time).
fn dirty(s: &App, id: u32) -> bool {
    let Some(task) = dash::find_row(id) else { return false };
    let (title, body, group, kind, tags) = {
        let ui = s.kernel.slots.get(&LUMO_UI);
        (
            ui.dash_title.text.trim().to_string(),
            ui.dash_body.text.clone(),
            if ui.dash_detail_group.is_empty() { "personal".into() } else { ui.dash_detail_group.clone() },
            if ui.dash_detail_kind.is_empty() { "anytime".into() } else { ui.dash_detail_kind.clone() },
            ui.dash_detail_tags.text.trim().to_string(),
        )
    };
    title != task.title || body != task.body || group != task.group || kind != task.kind || tags != task.tags
}

fn undo(s: &mut App, tx: &mut Tx) {
    let entry = s.kernel.slots.get(&LUMO_UI).dash_undo.clone();
    if let Some(entry) = entry {
        match dash::set_archived(entry.id, false) {
            Ok(()) => {
                clear_error();
                dash_changed();
            }
            Err(e) => set_error(format!("Undo failed: {e}")),
        }
        s.kernel.slots.get_mut(&LUMO_UI).dash_undo = None;
    }
    tx.instant();
}

fn save(s: &mut App, tx: &mut Tx, id: u32) {
    save_quiet(s, id);
    tx.instant();
}

/// Write the panel's drafts to the store. Returns false when nothing valid could be saved, with
/// the reason in the error line.
fn save_quiet(s: &mut App, id: u32) -> bool {
    let (title, body, group, kind, tags) = {
        let ui = s.kernel.slots.get(&LUMO_UI);
        (
            ui.dash_title.text.trim().to_string(),
            ui.dash_body.text.clone(),
            if ui.dash_detail_group.is_empty() { "personal".into() } else { ui.dash_detail_group.clone() },
            if ui.dash_detail_kind.is_empty() { "anytime".into() } else { ui.dash_detail_kind.clone() },
            ui.dash_detail_tags.text.trim().to_string(),
        )
    };
    if title.is_empty() {
        set_error("Save failed: title is required".into());
        return false;
    }
    match dash::edit_task(id, &title, &body, &group, &kind, &tags) {
        Ok(()) => {
            {
                let ui = s.kernel.slots.get_mut(&LUMO_UI);
                ui.dash_title = TextEdit::new(title);
                ui.dash_detail_tags = TextEdit::new(tags);
            }
            clear_error();
            dash_changed();
            true
        }
        Err(e) => {
            set_error(format!("Save failed: {e}"));
            false
        }
    }
}

fn all_tags(rows: &[TaskRow]) -> Vec<String> {
    let mut tags: Vec<String> = rows.iter().flat_map(TaskRow::tag_list).collect();
    tags.sort();
    tags.dedup();
    tags
}

fn group_label(group: &str) -> &'static str {
    if group == "office" { "Office" } else { "Personal" }
}

fn kind_label(kind: &str) -> &'static str {
    KINDS.iter().find(|(key, _)| *key == kind).map_or("Anytime", |(_, label)| label)
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn set_error(message: String) {
    *ACTION_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
}

fn clear_error() {
    *ACTION_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
