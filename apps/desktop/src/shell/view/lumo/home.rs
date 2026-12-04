//! Lumo's Home: the 4×4 grid from `lumo-rune`'s `home_view.rs`, rebuilt with Rune and OpenCode's
//! palette (`docs/lumo/PLAN.md` §1.4). OpenCode's own Home keeps its route and content; only its
//! sidebar label became Other.
//!
//! Every card is a real control: the board-backed ones show live counts from
//! [`crate::lumo::snapshot`], and every card routes somewhere.

use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::{El, TextStyle, Tx, col, row, text};

use crate::lumo::Snapshot;
use crate::view::{UI, UI_MED, UI_SMALL};
use crate::{App, Route};

const CARD_PAD: f32 = 14.0;
const CARD_GAP: f32 = 12.0;
const GRID_MAX_W: f32 = 1056.0;
const LABEL: TextStyle = TextStyle::new(11.0, 470.0).lh(15.0).tracking(0.02);
const NUMBER: TextStyle = TextStyle::new(26.0, 560.0).lh(30.0).tracking(-0.02);

/// One card in the grid.
struct Card {
    key: &'static str,
    label: &'static str,
    value: String,
    hint: String,
    go: Route,
}

pub(crate) fn home(s: &App, p: &Pal) -> El {
    let snap = crate::lumo::snapshot();
    if let Some(e) = snap.error.as_ref() {
        return col()
            .key("lumo-home")
            .w_full()
            .h_full()
            .center()
            .gap(6.0)
            .child(text(t!("rune.lumo.home.title")).font(UI_MED).color(p.text))
            .child(text(format!("board: {e}")).font(UI_SMALL).color(p.faint));
    }

    let cards = cards(&snap, s);
    let mut grid = col().key("lumo-home").w_full().h_full().min_h(0.0).px(24.0).pt(28.0).pb(28.0).gap(16.0);

    grid = grid.child(header(&snap, s, p));

    let mut rows = col().key("lumo-home-grid").w_full().max_w(GRID_MAX_W).gap(CARD_GAP);
    for chunk in cards.chunks(4) {
        let mut line = row().w_full().gap(CARD_GAP).min_h(0.0);
        for card in chunk {
            line = line.child(card_el(card, p));
        }
        rows = rows.child(line);
    }
    grid.child(rows)
}

fn header(snap: &Snapshot, _s: &App, p: &Pal) -> El {
    let summary = if snap.unread == 0 {
        t!("rune.lumo.home.allRead").to_string()
    } else {
        format!("{} · {}", snap.unread, t!("rune.lumo.card.unread"))
    };
    col()
        .key("lumo-home-head")
        .w_full()
        .gap(4.0)
        .child(text(t!("rune.lumo.home.title")).role("heading").level(1).font(UI).color(p.text))
        .child(
            row()
                .gap(8.0)
                .child(text(summary).font(UI_SMALL).color(p.muted))
                .child(text(format!("{} {} · {} {}", snap.agents, t!("rune.lumo.card.agents"), snap.working, t!("rune.lumo.card.working"))).font(UI_SMALL).color(p.faint)),
        )
}

fn cards(snap: &Snapshot, s: &App) -> Vec<Card> {
    let n = |v: i64| v.to_string();
    vec![
        Card { key: "unread", label: t!("rune.lumo.card.unread"), value: n(snap.unread), hint: "Channels".into(), go: Route::Channels },
        Card { key: "channels", label: t!("rune.lumo.card.channels"), value: n(snap.channels), hint: "Channels".into(), go: Route::Channels },
        Card { key: "dms", label: t!("rune.lumo.card.dms"), value: n(snap.dms), hint: "Kiwi".into(), go: Route::Kiwi },
        Card { key: "agents", label: t!("rune.lumo.card.agents"), value: n(snap.agents), hint: "Agents".into(), go: Route::Agents },
        Card { key: "working", label: t!("rune.lumo.card.working"), value: n(snap.working), hint: "Channels".into(), go: Route::Channels },
        Card { key: "idle", label: t!("rune.lumo.card.idle"), value: n((snap.agents - snap.working).max(0)), hint: "Kiwi".into(), go: Route::Kiwi },
        Card { key: "sessions", label: t!("rune.lumo.card.sessions"), value: n(s.tabs.len() as i64), hint: "Other".into(), go: Route::Home },
        Card { key: "worktrees", label: t!("rune.lumo.card.worktrees"), value: n(snap.worktrees), hint: format!("{} repos · {} changed", snap.repos, snap.dirty_files), go: Route::Code },
        Card { key: "prs", label: t!("rune.lumo.card.prs"), value: n(snap.prs), hint: "Local".into(), go: Route::Prs },
        Card { key: "tasks", label: t!("rune.lumo.card.tasks"), value: format!("{} / {}", snap.tasks_today, snap.tasks_open), hint: "Dash".into(), go: Route::Dash },
        Card { key: "automations", label: t!("rune.lumo.card.automations"), value: n(crate::lumo::extras::automations_active()), hint: "active".into(), go: Route::Automations },
        Card { key: "usage", label: t!("rune.lumo.card.usage"), value: n(crate::lumo::extras::usage_providers()), hint: "providers".into(), go: Route::Usage },
        Card { key: "fuel", label: t!("rune.lumo.card.fuel"), value: crate::lumo::extras::compact(crate::lumo::extras::fuel_tokens()), hint: "tokens 24h".into(), go: Route::Usage },
        Card { key: "skills", label: t!("rune.lumo.card.skills"), value: n(snap.skills), hint: "workspace".into(), go: Route::Skills },
        Card { key: "chat", label: t!("rune.lumo.card.chat"), value: "Lumo".into(), hint: "chat".into(), go: Route::Chat },
        Card { key: "system", label: t!("rune.lumo.card.system"), value: "Open".into(), hint: "Settings".into(), go: Route::Home },
    ]
}

fn card_el(card: &Card, p: &Pal) -> El {
    let go = card.go.clone();
    col()
        .key(format!("lumo-card-{}", card.key).leak())
        .role("button")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(104.0)
        .px(CARD_PAD).py(CARD_PAD)
        .gap(2.0)
        .radius(12.0)
        .fill(p.layer1)
        .border(1.0, p.border_muted)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.close_settings();
            *s.route = go.clone();
            tx.instant();
        })
        .child(text(card.label).font(LABEL).color(p.faint))
        .child(text(card.value.clone()).font(NUMBER).color(p.text))
        .child(text(card.hint.clone()).font(UI_SMALL).color(p.icon_faint))
}
