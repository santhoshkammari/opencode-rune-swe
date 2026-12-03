//! Token fuel: tokens, calls, cost and the busiest models in a window, read straight from
//! OpenCode's own database (`~/.local/share/opencode/opencode.db`). Ported from `lumo-rune`'s
//! `work::fuel`, read-only so the app can never disturb the server's store.

use std::path::PathBuf;

use rusqlite::{Connection, OpenFlags};
use serde_json::json;

use crate::server::http::{Request, Response};

#[derive(Clone, Debug, Default)]
pub struct Fuel {
    pub tokens: i64,
    pub output: i64,
    pub calls: i64,
    pub cost: f64,
    pub sessions: i64,
    pub prompts: i64,
    pub models: Vec<(String, i64, i64)>,
    pub hours: Vec<i64>,
    pub error: Option<String>,
}

fn opencode_db() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".local/share/opencode/opencode.db")
}

/// Tokens in a window of `hours`, plus the per-model and per-hour breakdown.
pub fn window(hours: i64) -> Fuel {
    let run = || -> rusqlite::Result<Fuel> {
        let c = Connection::open_with_flags(opencode_db(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        let since = (now() as i64 - hours * 3600) * 1000;
        let tok = "coalesce(json_extract(data,'$.tokens.input'),0)+coalesce(json_extract(data,'$.tokens.output'),0)+coalesce(json_extract(data,'$.tokens.reasoning'),0)+coalesce(json_extract(data,'$.tokens.cache.read'),0)+coalesce(json_extract(data,'$.tokens.cache.write'),0)";
        let mut f = Fuel::default();
        c.query_row(
            &format!("SELECT coalesce(sum({tok}),0), coalesce(sum(json_extract(data,'$.tokens.output')),0), count(*), coalesce(sum(json_extract(data,'$.cost')),0), count(distinct session_id) FROM session_message WHERE type='assistant' AND time_created >= ?1"),
            [since],
            |r| {
                f.tokens = r.get(0)?;
                f.output = r.get(1)?;
                f.calls = r.get(2)?;
                f.cost = r.get(3)?;
                f.sessions = r.get(4)?;
                Ok(())
            },
        )?;
        f.prompts = c.query_row("SELECT count(*) FROM session_message WHERE type='user' AND time_created >= ?1", [since], |r| r.get(0))?;
        let mut st = c.prepare(&format!(
            "SELECT coalesce(json_extract(data,'$.model.id'),'?'), sum({tok}) t, count(*) FROM session_message WHERE type='assistant' AND time_created >= ?1 GROUP BY 1 ORDER BY t DESC LIMIT 10"
        ))?;
        f.models = st.query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut st = c.prepare(&format!(
            "SELECT (time_created - ?1) / 3600000, sum({tok}) FROM session_message WHERE type='assistant' AND time_created >= ?1 GROUP BY 1"
        ))?;
        f.hours = vec![0; hours.max(1) as usize];
        for row in st.query_map([since], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (h, t) = row?;
            if let Some(slot) = f.hours.get_mut(h as usize) {
                *slot += t;
            }
        }
        Ok(f)
    };
    run().unwrap_or_else(|e| Fuel { error: Some(format!("fuel: {e}")), ..Fuel::default() })
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// `GET /api/fuel?hours=24`.
pub fn fuel(req: &Request) -> Response {
    let hours = req.param("hours").and_then(|h| h.parse().ok()).filter(|h: &i64| (1..=24 * 30).contains(h)).unwrap_or(24);
    let f = window(hours);
    if let Some(e) = f.error {
        return Response::error(500, e);
    }
    Response::ok(json!({
        "hours": hours,
        "tokens": f.tokens,
        "output": f.output,
        "calls": f.calls,
        "cost": f.cost,
        "sessions": f.sessions,
        "prompts": f.prompts,
        "models": f.models.iter().map(|(m, t, c)| json!({ "model": m, "tokens": t, "calls": c })).collect::<Vec<_>>(),
        "perHour": f.hours,
    }))
}
