use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::El;

/// Lumo's channel list (`docs/lumo/PLAN.md` §1.3), filled by the channels slice.
pub(crate) fn channels(p: &Pal) -> El {
    super::placeholder(
        "lumo-channels",
        t!("rune.lumo.channels.title"),
        t!("rune.lumo.channels.description"),
        p,
    )
}
