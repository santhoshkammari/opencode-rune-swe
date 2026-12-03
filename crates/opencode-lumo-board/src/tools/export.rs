//! `export_channel`: a channel's whole history, threads included, streamed as JSON or Markdown.
//! Ported from `lumo-rune`'s `src/tools.rs`; rows go straight to the writer so a large channel
//! never materializes a full JSON DOM in memory.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::dirs::{now, state_dir};
use crate::store;

use super::find_channel;

/// Writes the channel's whole history, threads included, as `json` or `md` (Markdown).
/// Without a path it goes to `~/.lumo/exports/<channel>-<unix time>.<ext>`.
pub fn export_channel(db: &Path, channel: &str, format: &str, path: Option<&Path>) -> Result<PathBuf, String> {
    let as_json = match format {
        "json" => true,
        "md" | "markdown" => false,
        other => return Err(format!("format must be json or md, not {other}")),
    };
    let c = store::connect(db)?;
    let ch = find_channel(&c, channel)?;
    let ext = if as_json { "json" } else { "md" };
    let out = match path {
        Some(p) => p.to_path_buf(),
        None => state_dir().join("exports").join(format!("{}-{}.{ext}", ch.name, now() as i64)),
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(&out).map_err(|e| e.to_string())?;
    let mut w = BufWriter::new(file);
    if let Err(e) = stream_export(&c, &ch, &mut w, as_json) {
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Streams rows straight to the writer. Only one thread's replies are buffered at a time.
fn stream_export(c: &Connection, ch: &super::ChannelRow, w: &mut impl Write, as_json: bool) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let js = |e: serde_json::Error| e.to_string();
    if as_json {
        write!(w, "{{\"channel\":").map_err(io)?;
        serde_json::to_writer(&mut *w, &ch.name).map_err(js)?;
        write!(w, ",\"topic\":").map_err(io)?;
        serde_json::to_writer(&mut *w, &ch.topic).map_err(js)?;
        write!(w, ",\"kind\":").map_err(io)?;
        serde_json::to_writer(&mut *w, &ch.kind).map_err(js)?;
        write!(w, ",\"messages\":[").map_err(io)?;
    } else {
        write!(w, "# #{}\n\n", ch.name).map_err(io)?;
        if !ch.topic.is_empty() {
            write!(w, "{}\n\n", ch.topic).map_err(io)?;
        }
    }

    // Roots and replies in thread order; a reply block is flushed when the next root arrives.
    let mut st = c
        .prepare(
            "SELECT id, thread_id, author, body, COALESCE(mentions,'[]'), COALESCE(created_at,0) FROM messages
             WHERE channel_id = ?1 ORDER BY COALESCE(thread_id, id), (thread_id IS NOT NULL), id",
        )
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([ch.id], |r| {
            let thread: Option<i64> = r.get(1)?;
            let tags: String = r.get(4)?;
            let m = json!({
                "id": r.get::<_, i64>(0)?, "author": r.get::<_, String>(2)?, "body": r.get::<_, String>(3)?,
                "mentions": serde_json::from_str::<Value>(&tags).unwrap_or(json!([])),
                "at": r.get::<_, f64>(5)?.round() as i64,
            });
            Ok((thread, m))
        })
        .map_err(|e| e.to_string())?;

    let mut parent: Option<Value> = None;
    let mut replies: Vec<Value> = Vec::new();
    let mut first = true;
    for row in rows {
        let (thread, m) = row.map_err(|e| e.to_string())?;
        if thread.is_none() {
            if let Some(p) = parent.take() {
                emit_message(w, &p, &replies, as_json, &mut first)?;
                replies.clear();
            }
            parent = Some(m);
        } else {
            replies.push(m);
        }
    }
    if let Some(p) = parent.take() {
        emit_message(w, &p, &replies, as_json, &mut first)?;
    }
    if as_json {
        write!(w, "]}}\n").map_err(io)?;
    }
    Ok(())
}

fn emit_message(w: &mut impl Write, m: &Value, replies: &[Value], as_json: bool, first: &mut bool) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let js = |e: serde_json::Error| e.to_string();
    if as_json {
        if !*first {
            write!(w, ",").map_err(io)?;
        }
        *first = false;
        let mut full = m.clone();
        if !replies.is_empty() {
            full["replies"] = Value::Array(replies.to_vec());
        }
        serde_json::to_writer(&mut *w, &full).map_err(js)?;
    } else {
        let when = |m: &Value| m["at"].as_i64().map(local_clock).unwrap_or_default();
        let line = |m: &Value, depth: &str| {
            format!(
                "{depth}**@{}** · {}\n\n{depth}{}\n\n",
                m["author"].as_str().unwrap_or(""),
                when(m),
                m["body"].as_str().unwrap_or("").replace('\n', &format!("\n{depth}"))
            )
        };
        write!(w, "{}", line(m, "")).map_err(io)?;
        for r in replies {
            write!(w, "{}", line(r, "> ")).map_err(io)?;
        }
    }
    Ok(())
}

/// `(time, date)` for an epoch second. UTC: this crate carries no local-time dependency, and the
/// JSON export keeps the exact epoch beside it.
fn local_clock(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (_, m, d) = civil_from_days(days);
    let (h24, min, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let h12 = if h24 % 12 == 0 { 12 } else { h24 % 12 };
    let meridiem = if h24 < 12 { "AM" } else { "PM" };
    let wd = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize];
    let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(m - 1) as usize];
    format!("{h12}:{min:02}:{s:02} {meridiem} · {wd}, {d} {mon}")
}

/// Days since 1970-01-01 to a civil `(year, month, day)` (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d)
}
