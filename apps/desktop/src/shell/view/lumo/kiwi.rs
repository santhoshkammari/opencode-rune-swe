//! Kiwi's DM (`docs/lumo/PLAN.md` §1.3): the default helper's channel, in the same transcript
//! the Channels page uses. It becomes the normal session view when the board turns are wired to
//! OpenCode sessions; the messages are real already.

use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::{El, col, text};

use crate::view::UI_SMALL;

use super::transcript;

pub(crate) fn kiwi(s: &crate::App, p: &Pal) -> El {
    let snap = crate::lumo::snapshot();
    let Some((id, _, unread, _)) = snap.channels_list.iter().find(|c| c.1 == "dm-kiwi") else {
        return col()
            .key("lumo-kiwi")
            .w_full()
            .h_full()
            .center()
            .child(text(t!("rune.lumo.kiwi.description")).font(UI_SMALL).color(p.faint));
    };
    let subtitle = if *unread > 0 { format!("{unread} {}", t!("rune.lumo.card.unread")) } else { t!("rune.lumo.kiwi.description").to_string() };
    col()
        .key("lumo-kiwi")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .child(transcript::transcript(p, *id, "Kiwi", &subtitle))
        .child(transcript::composer(s, p, *id))
}
