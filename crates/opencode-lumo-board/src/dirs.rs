//! Where Lumo keeps its data, copied from `lumo-rune`'s `work.rs` so an existing install is a
//! drop-in: `~/.lumo` (or `LUMO_HOME`), the board in `board.db` (or `BOARD_DB`), agents defaulting
//! to the workspace (or `LUMO_WORKSPACE`).

use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Everything Lumo keeps for itself: `LUMO_HOME`, else `$HOME/.lumo`.
pub fn state_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("LUMO_HOME") {
        return PathBuf::from(p);
    }
    let dir = home().join(".lumo");
    if !dir.is_dir() {
        let _ = std::fs::create_dir_all(&dir);
        migrate(&home(), &dir);
    }
    dir
}

/// One-time move out of the old split layout: config and token from `~/.config/lumo`, the board
/// from the `~/lumo` workspace. Files already in `~/.lumo` always win.
fn migrate(home: &std::path::Path, dir: &std::path::Path) {
    let old = home.join(".config/lumo");
    for name in ["repos.txt", "serve.token"] {
        let (from, to) = (old.join(name), dir.join(name));
        if from.is_file() && !to.exists() {
            let _ = std::fs::copy(&from, &to);
        }
    }
    let old_board = home.join("lumo").join("board.db");
    if old_board.is_file() && !dir.join("board.db").exists() {
        for suffix in ["", "-wal", "-shm"] {
            let from = PathBuf::from(format!("{}{suffix}", old_board.display()));
            if from.is_file() {
                let _ = std::fs::copy(&from, dir.join(format!("board.db{suffix}")));
            }
        }
    }
}

/// The workspace root (default agent folder): `LUMO_WORKSPACE`, else the legacy
/// `$HOME/Master/Projects/workspace` when it exists, else Lumo's own folder.
pub fn workspace() -> PathBuf {
    if let Some(p) = std::env::var_os("LUMO_WORKSPACE") {
        return PathBuf::from(p);
    }
    let legacy = home().join("Master/Projects/workspace");
    if legacy.is_dir() { legacy } else { state_dir() }
}

/// The channels/DMs database: `BOARD_DB`, else the ws-vision board when that service set one up,
/// else `board.db` in Lumo's own folder (created with its schema on first open).
pub fn board_db() -> PathBuf {
    if let Some(p) = std::env::var_os("BOARD_DB") {
        return PathBuf::from(p);
    }
    let vision = workspace().join("ws-vision/.run");
    if vision.is_dir() { vision.join("board.db") } else { state_dir().join("board.db") }
}

/// Seconds since the epoch, the precision every board timestamp uses.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}
