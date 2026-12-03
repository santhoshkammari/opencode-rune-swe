//! Lumo's pages, added beside OpenCode's own (`docs/lumo/PLAN.md` §1.3). Each screen lives in
//! its own file so the Phase 3 Home grid and Phase 4 channel list replace the placeholder body
//! without touching `home.rs`.

mod agents;
mod channels;
mod dash;
mod home;
mod kiwi;
mod transcript;

pub(crate) use agents::agents;
pub(crate) use channels::channels;
pub(crate) use dash::dash;
pub(crate) use home::home;
pub(crate) use kiwi::kiwi;
