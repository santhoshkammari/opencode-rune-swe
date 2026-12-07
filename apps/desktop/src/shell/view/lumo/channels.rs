//! Lumo's Channels page (`docs/lumo/PLAN.md` §1.3): the board's channels and DMs on the left,
//! the selected channel's transcript on the right. Posting from this page arrives with the
//! channel composer slice; the transcript is live against `board.db` already.

use std::sync::Mutex;

use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::{El, TextStyle, Tx, col, row, text};

use crate::view::{UI_MED, UI_SMALL};

use super::transcript;

const LIST_W: f32 = 248.0;
const ROW_H: f32 = 34.0;
const NAME: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);

static SELECTED: Mutex<Option<i64>> = Mutex::new(None);

pub(crate) fn channels(s: &crate::App, p: &Pal) -> El {
    let snap = crate::lumo::snapshot();
    if let Some(e) = snap.error.as_ref() {
        return col().key("lumo-channels").w_full().h_full().center().child(text(format!("board: {e}")).font(UI_SMALL).color(p.faint));
    }
    let current = selected(&snap.channels_list);
    let (name, unread) = snap
        .channels_list
        .iter()
        .find(|c| c.0 == current)
        .map(|c| (c.1.clone(), c.2))
        .unwrap_or_else(|| (t!("rune.lumo.channels.title").to_string(), 0));

    let mut list = col().key("lumo-channels-list").w(LIST_W).h_full().min_h(0.0).gap(1.0).pr(12.0);
    list = list.child(
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(text(t!("rune.lumo.channels.title")).font(UI_MED).color(p.text))
            .child(rune::spacer())
            .child(agents_link(p)),
    );
    for (id, cname, cunread, dm) in &snap.channels_list {
        list = list.child(channel_row(p, *id, cname, *cunread, *dm, *id == current));
    }

    let mut page = row().key("lumo-channels").w_full().h_full().min_h(0.0).px(24.0).pt(24.0).pb(24.0).gap(12.0);
    page = page.child(list);
    let subtitle = if unread > 0 { format!("{unread} {}", t!("rune.lumo.card.unread")) } else { t!("rune.lumo.channels.description").to_string() };
    let right = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(transcript::transcript(p, current, &name, &subtitle))
        .child(transcript::composer(s, p, current));
    page.child(right)
}

/// Open one channel's transcript, as Home's Agents section does for a DM.
pub(crate) fn open(id: i64) {
    *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
}

fn selected(list: &[(i64, String, i64, bool)]) -> i64 {
    let mut guard = SELECTED.lock().unwrap_or_else(|e| e.into_inner());
    let valid = guard.is_some_and(|id| list.iter().any(|c| c.0 == id));
    if !valid {
        *guard = list.iter().find(|c| c.1 == "general").map(|c| c.0).or_else(|| list.first().map(|c| c.0));
    }
    guard.unwrap_or(0)
}

fn channel_row(p: &Pal, id: i64, name: &str, unread: i64, dm: bool, active: bool) -> El {
    let label = if dm { name.trim_start_matches("dm-").to_string() } else { format!("#{name}") };
    let fill = if active { p.row_active } else { p.layer1 };
    row()
        .key(format!("lumo-channel-{id}").leak())
        .role("button")
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |_s: &mut crate::App, tx: &mut Tx| {
            *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
            tx.instant();
        })
        .child(text(label).font(NAME).color(if active { p.text } else { p.muted }))
        .child(rune::spacer())
        .child(if unread > 0 {
            text(unread.to_string()).font(META).color(p.accent)
        } else {
            text("").font(META).color(p.faint)
        })
}

/// The way into the Agents page from the channel list's header (`docs/lumo/PLAN.md` §1.2):
/// the sidebar has no free slot for another page, so Channels carries the link.
fn agents_link(p: &Pal) -> El {
    row()
        .key("lumo-channels-agents")
        .role("button")
        .label(t!("rune.lumo.agents.title"))
        .h(22.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(|s: &mut crate::App, tx: &mut Tx| {
            s.close_settings();
            *s.route = crate::Route::Agents;
            tx.instant();
        })
        .child(text(t!("rune.lumo.agents.title")).font(META).color(p.faint))
}
