//! Lumo board: the channels, DMs, agents and messages the Lumo desktop and iPhone apps share.
//!
//! This crate is the server side only — storage plus the HTTP API — so it stays independent of
//! Rune and of the desktop binary. The app embeds it; `lumo-rune serve` and the iPhone app talk
//! to it over `:7744`.
//!
//! Data lives in the same `board.db` schema Lumo already uses (`~/.lumo/board.db`, or `BOARD_DB`),
//! so the port is a drop-in: no migration, the phone keeps working.

pub mod agents;
pub mod automations;
pub mod chat;
pub mod code;
pub mod convo;
pub mod dash;
pub mod dirs;
pub mod fuel;
pub mod git;
pub mod locks;
pub mod media;
pub mod mentions;
pub mod notify;
pub mod prs;
pub mod remote;
pub mod rewrite;
pub mod schema;
pub mod server;
pub mod skills;
pub mod session;
pub mod store;
pub mod tools;
pub mod turn;
pub mod usage;

pub use dirs::{board_db, state_dir, workspace};
pub use store::{
    Board, Channel, Member, Message, agent_handles_at, channel_name_at, clear_channel, create_channel,
    delete_agent, delete_channel, load_board, member_at, newest_message_id, open_dm, post, post_at,
    post_meta_at, save_agent, setting, setting_at, set_setting, valid_handle,
};

/// The human every untagged message is posted as, and whose unread badges the board counts.
pub const HUMAN: &str = "santhosh";

/// The model a starter agent gets when nobody has picked one yet.
pub const DEFAULT_MODEL: &str = "opencode-go/deepseek-v4.1-flash";

/// @kiwi's persona: the default helper a message with no `@tag` lands on.
pub const KIWI_PERSONA: &str = "The default helper: a message with no @tag lands here.";
