//! Lumo's Dash (`docs/lumo/PLAN.md` §1.2): today's tasks and the archive, read and written
//! through the board's `dash.csv` store. One click archives or restores; Enter adds a task.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use opencode_i18n::t;
use opencode_ui::palette::{Pal, kit};
use rune::{El, TextStyle, Tx, col, row, spacer, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, TextInput};
use rune_theme_opencode::icons as ic;

use crate::lumo::{LUMO_UI, dash_rows};
use crate::view::{UI_MED, UI_SMALL};
use crate::{App, Route};

const TITLE: TextStyle = TextStyle::new(13.0, 520.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const ROW_H: f32 = 40.0;

pub(crate) fn dash(s: &App, p: &Pal) -> El {
    let archive = s.kernel.slots.get(&LUMO_UI).dash_archive;
    let rows = dash_rows(archive);
    let k = kit(p);

    let toggle = |label: &'static str, on: bool| {
        let mut b = rune_kit::Button::new(label).variant(if on { rune_kit::ButtonVariant::Contrast } else { rune_kit::ButtonVariant::Ghost }).control_size(ControlSize::Small);
        if !on {
            b = b.on_press_tx(move |s: &mut App, tx: &mut Tx| {
                s.kernel.slots.get_mut(&LUMO_UI).dash_archive = label == "Archive";
                tx.instant();
            });
        }
        b.build(k)
    };

    let mut list = col().key("lumo-dash-list").w_full().gap(2.0);
    if rows.is_empty() {
        list = list.child(text(if archive { "Nothing archived." } else { "Nothing open. Enjoy." }).font(UI_SMALL).color(p.faint));
    }
    for task in rows {
        let id = task.id;
        let closing = !archive;
        list = list.child(
            row()
                .key(format!("lumo-task-{id}").leak())
                .role("button")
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
                .on_press_tx(move |_s: &mut App, tx: &mut Tx| {
                    let _ = opencode_lumo_board::dash::set_archived(id, closing);
                    tx.instant();
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(task.title.clone()).font(TITLE).color(p.text))
                        .child(text(format!("{} · {}", task.group, task.kind)).font(META).color(p.faint)),
                )
                .child(text(task.tags.clone()).font(META).color(p.icon_faint)),
        );
    }

    let ui = s.kernel.slots.get(&LUMO_UI);
    let field = TextInput::new(&ui.dash_draft)
        .placeholder(if archive { "Restore from the archive" } else { "Add a task, press Enter" })
        .label("Task")
        .spellcheck(false)
        .width(None)
        .height(34.0)
        .plain()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).dash_draft)
        .on_submit(|s: &mut App, tx: &mut Tx| {
            let body = std::mem::take(&mut s.kernel.slots.get_mut(&LUMO_UI).dash_draft.text);
            if !body.trim().is_empty() {
                let _ = opencode_lumo_board::dash::add_task(&body, "personal", "today", "", "");
                tx.instant();
            }
        })
        .build(k);
    let send = IconButton::new(&ic::PLUS)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Add")
        .on_press_tx(|s: &mut App, tx: &mut Tx| {
            let body = std::mem::take(&mut s.kernel.slots.get_mut(&LUMO_UI).dash_draft.text);
            if !body.trim().is_empty() {
                let _ = opencode_lumo_board::dash::add_task(&body, "personal", "today", "", "");
                tx.instant();
            }
        })
        .build(k);

    col()
        .key("lumo-dash")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text(t!("rune.lumo.card.tasks")).role("heading").level(1).font(UI_MED).color(p.text))
                .child(spacer())
                .child(toggle("Open", !archive))
                .child(toggle("Archive", archive))
                .child(
                    text("Close").font(META).color(p.faint).on_press_tx(|s: &mut App, tx: &mut Tx| {
                        *s.route = Route::LumoHome;
                        tx.instant();
                    }),
                ),
        )
        .child(field)
        .child(list)
        .child(send)
}
