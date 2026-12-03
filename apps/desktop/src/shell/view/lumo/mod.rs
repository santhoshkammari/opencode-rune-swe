//! Lumo's pages, added beside OpenCode's own (`docs/lumo/PLAN.md` §1.3). Each screen lives in
//! its own file so the Phase 3 Home grid and Phase 4 channel list replace the placeholder body
//! without touching `home.rs`.

mod channels;
mod home;
mod kiwi;

pub(crate) use channels::channels;
pub(crate) use home::home;
pub(crate) use kiwi::kiwi;

use opencode_ui::palette::Pal;
use rune::{El, col, text};

use crate::view::{UI_MED, UI_SMALL};

/// A centred page title and one line of copy, until the slice that fills it lands.
fn placeholder(key: &'static str, title: &'static str, description: &'static str, p: &Pal) -> El {
    col()
        .key(key)
        .w_full()
        .h_full()
        .center()
        .gap(6.0)
        .child(text(title).role("heading").level(1).font(UI_MED).color(p.text))
        .child(text(description).font(UI_SMALL).color(p.faint))
}
