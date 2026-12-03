use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::El;

/// Kiwi's DM (`docs/lumo/PLAN.md` §1.3): the board opens `dm-kiwi` in the normal session view;
/// until then this page names it.
pub(crate) fn kiwi(p: &Pal) -> El {
    super::placeholder("lumo-kiwi", t!("rune.lumo.kiwi.title"), t!("rune.lumo.kiwi.description"), p)
}
