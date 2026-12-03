use opencode_i18n::t;
use opencode_ui::palette::Pal;
use rune::El;

/// Lumo's Home grid (`docs/lumo/PLAN.md` §1.3), filled by the Home slice. OpenCode's Home keeps
/// its route and content; only its sidebar label becomes Other.
pub(crate) fn home(p: &Pal) -> El {
    super::placeholder("lumo-home", t!("rune.lumo.home.title"), t!("rune.lumo.home.description"), p)
}
