//! Standalone board server, for QA and for running the board without the desktop app:
//! `cargo run -p opencode-lumo-board --bin lumo-board -- [addr]`.

fn main() {
    let addr = std::env::args().nth(1).unwrap_or_else(|| {
        format!("127.0.0.1:{}", std::env::var("LUMO_PORT").unwrap_or_else(|_| "7745".into()))
    });
    let token = opencode_lumo_board::server::load_or_create_token().unwrap_or_else(|e| {
        eprintln!("lumo-board: {e}");
        std::process::exit(1);
    });
    println!("lumo-board: listening on http://{addr}");
    let (tx, _rx) = std::sync::mpsc::channel::<u16>();
    if let Err(e) = opencode_lumo_board::server::http::serve(&addr, token, tx) {
        eprintln!("lumo-board: {e}");
        std::process::exit(1);
    }
}
