//! SWE Home: the iPhone app's home (`ios/LumoPhone/Sources/LumoPhone/SlackHome.swift`) rebuilt
//! with Rune — a 4 × 2 tile grid over the board's channels. OpenCode's own Home keeps its route
//! and content; this page is reached from the sidebar's Home row and the titlebar's SWE button.
//!
//! Every tile is a real control: the board-backed ones show live counts from
//! [`crate::lumo::snapshot`], and every tile routes somewhere.

use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::{El, Icon, ScrollSpec, TextStyle, Tx, col, el, row, spacer, text};
use rune_theme_opencode::icons as ic;

use crate::lumo::Snapshot;
use crate::view::{UI, UI_MED, UI_SMALL};
use crate::{App, Route};

const CARD_PAD: f32 = 14.0;
const CARD_GAP: f32 = 10.0;
const GRID_MAX_W: f32 = 1056.0;
const CARD_H: f32 = 106.0;
const LABEL: TextStyle = TextStyle::new(15.0, 520.0).lh(20.0);
const SECTION: TextStyle = TextStyle::new(13.0, 620.0).lh(18.0).tracking(0.02);

/// One tile in the grid, the shape the iPhone app draws: icon, label, then its measure.
struct Card {
    key: &'static str,
    label: &'static str,
    value: String,
    icon: &'static Icon,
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

    let cards = cards(&snap);
    let mut page = col().key("lumo-home").w_full().h_full().min_h(0.0).px(24.0).pt(28.0).pb(28.0).gap(22.0);
    page = page.child(header(&snap, p));

    let mut line = row().key("lumo-home-grid").w_full().max_w(GRID_MAX_W).gap(CARD_GAP).min_h(0.0);
    for card in &cards {
        line = line.child(card_el(card, s, p));
    }
    page = page.child(line);

    // The phone's sections under the tiles: Channels, then Agents (the board's people, each with
    // the DM that opens it). One scroller, so a long board still scrolls as one page.
    let sections = col()
        .key("lumo-home-sections")
        .w_full()
        .max_w(GRID_MAX_W)
        .min_h(0.0)
        .gap(14.0)
        .child(channels(&snap, s, p))
        .child(agents(&snap, s, p))
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default());
    page.child(sections)
}

/// The phone's Home "Agents" section: every agent on the board, its live state, and the DM it
/// answers in.
fn agents(snap: &Snapshot, s: &App, p: &Pal) -> El {
    let _ = s;
    let mut list = col().key("lumo-home-agents").w_full().gap(1.0);
    list = list.child(
        row()
            .key("lumo-home-agents-head")
            .w_full()
            .h(34.0)
            .gap(8.0)
            .center_y()
            .child(rune::icon(&ic::BRAIN, 14.0).color(p.faint))
            .child(text("Agents").font(SECTION).color(p.text))
            .child(text(snap.agents.to_string()).font(UI_SMALL).color(p.faint))
            .child(spacer())
            .child(
                text(format!("{} {}", snap.working, t!("rune.lumo.card.working")))
                    .font(UI_SMALL)
                    .color(if snap.working > 0 { p.accent } else { p.faint }),
            ),
    );
    if snap.agents_list.is_empty() {
        return list.child(
            row()
                .key("lumo-home-agents-empty")
                .w_full()
                .h(34.0)
                .px(8.0)
                .center_y()
                .child(text(t!("rune.lumo.agents.empty")).font(UI_SMALL).color(p.faint)),
        );
    }
    for agent in &snap.agents_list {
        let dm = agent.dm;
        let mut line = row()
            .key(format!("lumo-home-agent-{}", agent.handle).leak())
            .role("button")
            .label(agent.display.clone())
            .w_full()
            .h(32.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(8.0)
            .hover(p.hover)
            .press(p.pressed)
            .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                s.close_settings();
                *s.opening = None;
                if let Some(id) = dm {
                    super::channels::open(id);
                    *s.route = Route::Channels;
                } else {
                    *s.route = Route::Agents;
                }
                tx.instant();
            })
            .child(el().size(7.0, 7.0).radius(4.0).fill(if agent.working { p.accent } else { p.faint }))
            .child(text(agent.display.clone()).font(UI).color(p.muted).truncate())
            .child(
                text(format!("@{}", agent.handle))
                    .font(UI_SMALL)
                    .color(p.faint)
                    .truncate(),
            );
        if agent.unread > 0 {
            line = line.child(spacer()).child(text(agent.unread.to_string()).font(UI_SMALL).color(p.accent));
        }
        list = list.child(line);
    }
    list
}

/// The page's title and the one line under it, as the phone draws above its tiles.
fn header(snap: &Snapshot, p: &Pal) -> El {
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
                .child(
                    text(format!("{} {} · {} {}", snap.agents, t!("rune.lumo.card.agents"), snap.working, t!("rune.lumo.card.working")))
                        .font(UI_SMALL)
                        .color(p.faint),
                ),
        )
}

/// The phone's eight tiles, in its order: Agents, To-dos, PRs, Code, Usage, Fuel, Skills, Auto.
fn cards(snap: &Snapshot) -> Vec<Card> {
    let plural = |n: i64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    vec![
        Card { key: "agents", label: "Agents", value: plural(snap.working, "working", "working"), icon: &ic::BRAIN, go: Route::Agents },
        Card { key: "tasks", label: "To-dos", value: plural(snap.tasks_open, "item", "items"), icon: &ic::CIRCLE_CHECK, go: Route::Dash },
        Card { key: "prs", label: "PRs", value: format!("{} open", snap.prs), icon: &ic::BRANCH, go: Route::Prs },
        Card { key: "code", label: "Code", value: plural(snap.dirty_files, "change", "changes"), icon: &ic::CODE_LINES, go: Route::Code },
        Card { key: "usage", label: "Usage", value: "Limits".into(), icon: &ic::WINDOW_ANALYTICS, go: Route::Usage },
        Card { key: "fuel", label: "Fuel", value: crate::lumo::extras::compact(crate::lumo::extras::fuel_tokens()), icon: &ic::WAVEFORM, go: Route::Usage },
        Card { key: "skills", label: "Skills", value: plural(snap.skills, "skill", "skills"), icon: &ic::POST_SKILL, go: Route::Skills },
        Card { key: "auto", label: "Auto", value: format!("{} running", crate::lumo::extras::automations_active()), icon: &ic::OUTLINE_ROTATE_CLOCKWISE, go: Route::Automations },
    ]
}

fn card_el(card: &Card, s: &App, p: &Pal) -> El {
    let open = *s.route == card.go && !s.settings_open();
    let go = card.go.clone();
    col()
        .key(format!("lumo-card-{}", card.key).leak())
        .role("button")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(CARD_H)
        .px(CARD_PAD)
        .py(CARD_PAD)
        .gap(2.0)
        .radius(16.0)
        .fill(if open { p.layer2 } else { p.layer1 })
        .border(1.0, if open { p.q.border_strong } else { p.border_muted })
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.close_settings();
            *s.opening = None;
            *s.route = go.clone();
            tx.instant();
        })
        .child(rune::icon(card.icon, 20.0).color(if open { p.text } else { p.icon_muted }))
        .child(spacer())
        .child(text(card.label).font(LABEL).color(p.text))
        .child(text(card.value.clone()).font(UI_SMALL).color(p.faint))
}

/// Channels under the grid, the phone's "Channels" section: a header and one row per channel.
fn channels(snap: &Snapshot, s: &App, p: &Pal) -> El {
    let mut list = col().key("lumo-home-channels").w_full().max_w(GRID_MAX_W).gap(1.0);
    list = list.child(
        row()
            .key("lumo-home-channels-head")
            .w_full()
            .h(34.0)
            .gap(8.0)
            .center_y()
            .child(text("#").font(UI_MED).color(p.faint))
            .child(text("Channels").font(SECTION).color(p.text))
            .child(text(snap.channels.to_string()).font(UI_SMALL).color(p.faint))
            .child(spacer())
            .child(rune::icon(&ic::CHEVRON_DOWN, 14.0).color(p.faint)),
    );
    if snap.channels_list.is_empty() {
        return list.child(
            row().key("lumo-home-channels-empty").w_full().h(34.0).px(8.0).center_y().child(
                text(t!("rune.lumo.channels.description")).font(UI_SMALL).color(p.faint),
            ),
        );
    }
    for (id, name, unread, _) in &snap.channels_list {
        let go = Route::Channels;
        let open = *s.route == Route::Channels && !s.settings_open();
        let mut line = row()
            .key(format!("lumo-home-channel-{id}").leak())
            .role("button")
            .w_full()
            .h(32.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(8.0)
            .hover(p.hover)
            .press(p.pressed)
            .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                s.close_settings();
                *s.opening = None;
                *s.route = go.clone();
                tx.instant();
            })
            .child(text("#").font(UI_SMALL).color(p.faint))
            .child(text(name.clone()).font(UI).color(if open { p.text } else { p.muted }));
        if *unread > 0 {
            line = line.child(spacer()).child(text(unread.to_string()).font(UI_SMALL).color(p.accent));
        }
        list = list.child(line);
    }
    list
}
