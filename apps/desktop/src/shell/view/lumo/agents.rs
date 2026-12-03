//! Lumo's Agents page (`docs/lumo/PLAN.md` §1.2, `src/agents_view.rs`): every agent on the board
//! on the left, its DM transcript and composer on the right. The list is live from the same
//! cached snapshot the Home grid and Channels page read; the DM id comes from
//! [`crate::lumo::dm_id`], so this view never opens `board.db` itself.

use std::sync::Mutex;

use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::{El, TextStyle, Tx, col, row, spacer, text};

use crate::lumo::AgentRow;
use crate::view::{UI_MED, UI_SMALL};

use super::transcript;

const LIST_W: f32 = 268.0;
const ROW_H: f32 = 52.0;
const NAME: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);

static SELECTED: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn agents(s: &crate::App, p: &Pal) -> El {
    let snap = crate::lumo::snapshot();
    if let Some(e) = snap.error.as_ref() {
        return col()
            .key("lumo-agents")
            .w_full()
            .h_full()
            .center()
            .child(text(format!("board: {e}")).font(UI_SMALL).color(p.faint));
    }
    let Some(current) = selected(&snap.agents_list) else {
        return col()
            .key("lumo-agents")
            .w_full()
            .h_full()
            .center()
            .gap(6.0)
            .child(text(t!("rune.lumo.agents.title")).font(UI_MED).color(p.text))
            .child(text(t!("rune.lumo.agents.empty")).font(UI_SMALL).color(p.faint));
    };

    let head = col()
        .w_full()
        .gap(3.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(text(t!("rune.lumo.agents.title")).font(UI_MED).color(p.text))
                .child(spacer())
                .child(text(format!("{} · {}", snap.working, t!("rune.lumo.agents.working"))).font(META).color(p.faint)),
        )
        .child(text(t!("rune.lumo.agents.description")).font(META).color(p.faint));
    let mut list = col().key("lumo-agents-list").w(LIST_W).h_full().min_h(0.0).gap(1.0).pr(12.0);
    list = list.child(head);
    for agent in &snap.agents_list {
        list = list.child(agent_row(p, agent, agent.handle == current));
    }

    let (title, subtitle) = snap
        .agents_list
        .iter()
        .find(|a| a.handle == current)
        .map(|a| (a.display.clone(), subtitle(a)))
        .unwrap_or_else(|| (current.clone(), String::new()));
    let right = match crate::lumo::dm_id(&current) {
        Some(id) => col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .gap(8.0)
            .child(transcript::transcript(p, id, &title, &subtitle))
            .child(transcript::composer(s, p, id)),
        None => col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .center()
            .child(text(t!("rune.lumo.agents.noDm")).font(UI_SMALL).color(p.faint)),
    };

    row()
        .key("lumo-agents")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(12.0)
        .child(list)
        .child(right)
}

/// The row the page shows: the last one picked while it is still on the board, otherwise the
/// first agent.
fn selected(list: &[AgentRow]) -> Option<String> {
    let mut guard = SELECTED.lock().unwrap_or_else(|e| e.into_inner());
    let valid = guard.as_ref().is_some_and(|h| list.iter().any(|a| &a.handle == h));
    if !valid {
        *guard = list.first().map(|a| a.handle.clone());
    }
    guard.clone()
}

fn subtitle(agent: &AgentRow) -> String {
    let mut out = format!("@{}", agent.handle);
    if !agent.model.is_empty() {
        out.push_str(" · ");
        out.push_str(&agent.model);
    }
    if agent.working {
        out.push_str(" · ");
        out.push_str(t!("rune.lumo.agents.working"));
    }
    if agent.unread > 0 {
        out.push_str(&format!(" · {} {}", agent.unread, t!("rune.lumo.card.unread")));
    }
    out
}

fn agent_row(p: &Pal, agent: &AgentRow, active: bool) -> El {
    let handle = agent.handle.clone();
    let fill = if active { p.row_active } else { p.layer1 };
    let state = if agent.working { p.accent } else { p.faint };
    row()
        .key(format!("lumo-agent-{}", agent.handle).leak())
        .role("button")
        .label(agent.display.clone())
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
            *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle.clone());
            tx.instant();
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text(agent.display.clone()).font(NAME).color(if active { p.text } else { p.muted }).truncate())
                        .child(spacer())
                        .child(
                            text(if agent.working { t!("rune.lumo.agents.working") } else { t!("rune.lumo.agents.idle") })
                                .font(META)
                                .color(state),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text(format!("@{}", agent.handle)).font(META).color(p.faint).truncate())
                        .child(spacer())
                        .child(text(agent.model.clone()).font(META).color(p.faint).truncate())
                        .children((agent.unread > 0).then(|| text(agent.unread.to_string()).font(META).color(p.accent))),
                ),
        )
}
