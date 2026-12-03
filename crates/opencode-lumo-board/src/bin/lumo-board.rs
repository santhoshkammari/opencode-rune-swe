//! Standalone board server, for QA and for running the board without the desktop app:
//! `cargo run -p opencode-lumo-board --bin lumo-board -- [addr]`.
//! `lumo-board tool <name>` runs one board tool with JSON on stdin, which the Psychoscript
//! `lumo-board` plugin shells out to.

use std::io::Read;

#[allow(clippy::disallowed_methods)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("tool") {
        tool(args.get(2).map(String::as_str).unwrap_or_default());
        return;
    }
    let addr = args.get(1).cloned().unwrap_or_else(|| {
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

/// One tool: the input is JSON on stdin, the result goes to stdout and an error to stderr with a
/// non-zero exit, so the plugin can tell a failure from an empty answer.
fn tool(name: &str) {
    let mut input = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("lumo-board tool {name}: {e}");
        std::process::exit(1);
    }
    match opencode_lumo_board::tools::run_cli(name, &input) {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
