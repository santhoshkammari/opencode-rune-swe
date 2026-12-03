//! `@handle` parsing and who a message wakes — copied from Lumo's `work.rs` so the board behaves
//! exactly as the desktop and phone expect.

use crate::store::{Board, Channel};

/// `@handle` names in `body`, in order, without repeats. A name inside backticks or a fenced block
/// is text: discussing an agent never wakes it. `/handle` stays accepted for older messages.
pub fn mentions(body: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let b = body.as_bytes();
    let mut i = 0;
    let mut code = false;
    while i < b.len() {
        let c = b[i];
        if c == b'`' {
            let mut end = i;
            while end < b.len() && b[end] == b'`' {
                end += 1;
            }
            code = !code;
            i = end;
            continue;
        }
        if code {
            i += 1;
            continue;
        }
        let prev = if i == 0 { None } else { Some(b[i - 1]) };
        let starts = match c {
            b'@' => prev.is_none_or(|p| !(p.is_ascii_alphanumeric() || p == b'_' || p == b'@')),
            b'/' => prev.is_none_or(|p| !(p.is_ascii_alphanumeric() || p == b'_' || p == b'@' || p == b'/' || p == b':')),
            _ => false,
        };
        if starts && i + 1 < b.len() && b[i + 1].is_ascii_lowercase() {
            let end = (i + 1..b.len())
                .find(|&j| !(b[j].is_ascii_lowercase() || b[j].is_ascii_digit() || b[j] == b'_' || b[j] == b'-'))
                .unwrap_or(b.len());
            // `/word/…` is a path (`/home/ntlpt24`), not a mention.
            if c == b'/' && b.get(end) == Some(&b'/') {
                i = end;
                continue;
            }
            let h = body[i + 1..end].to_string();
            if !out.contains(&h) {
                out.push(h);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// The agents a message wakes: the ones it addresses, or — untagged in a channel — `@kiwi`, or —
/// in a 1:1 DM — that agent. Humans never wake anybody.
pub fn addressed(agents: &[&str], dm: Option<&str>, body: &str) -> Vec<String> {
    let names = mentions(body);
    let mut out: Vec<String> = names.iter().filter(|n| agents.contains(&n.as_str())).cloned().collect();
    if out.is_empty() {
        if let Some(agent) = dm {
            if agents.contains(&agent) {
                out.push(agent.to_string());
            }
        } else if agents.contains(&"kiwi") {
            out.push("kiwi".to_string());
        }
    }
    out.dedup();
    out
}

/// [`addressed`] for a board and channel: the live agents plus that channel's DM target.
pub fn targets(board: &Board, channel: &Channel, body: &str) -> Vec<String> {
    let agents: Vec<&str> = board.members.iter().filter(|m| m.kind == "agent").map(|m| m.handle.as_str()).collect();
    let dm = channel.name.strip_prefix("dm-").filter(|_| channel.dm);
    addressed(&agents, dm, body)
}
