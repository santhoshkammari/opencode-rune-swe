//! Subscription usage from the `ai-usage` cache (`~/.cache/ai-usage/cache.json`). Fuel reads that
//! file and nudges the script when it goes stale; the script is optional, so a missing or failed
//! refresh leaves the last cached values showing. Ported from `lumo-rune`'s `fuel.rs`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use crate::server::http::{Request, Response};

const FRESH_FOR: Duration = Duration::from_secs(300);
const REFRESH_COOLDOWN: Duration = Duration::from_secs(60);
static LAST_REFRESH: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub id: String,
    pub provider: String,
    pub configured: bool,
    pub plan: String,
    pub error: String,
    /// (window, used percent, reset at in unix seconds)
    pub windows: Vec<(String, f64, f64)>,
}

fn cache_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".cache/ai-usage/cache.json")
}

fn stale(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return true };
    let Ok(modified) = meta.modified() else { return true };
    SystemTime::now().duration_since(modified).unwrap_or_default() > FRESH_FOR
}

/// Best-effort refresh: the script writes the cache itself. Missing script or a failed call
/// leaves the existing cache in place.
fn refresh() {
    let workspace = crate::dirs::workspace();
    let Some(script) = ["workflows", "skills"].iter().map(|dir| workspace.join(format!("opencode/{dir}/ai-usage/usage.py"))).find(|path| path.is_file()) else {
        return;
    };
    let python = std::env::var("LUMO_PYTHON").unwrap_or_else(|_| "python3".into());
    let mut cmd = Command::new(python);
    cmd.arg(script).arg("--json").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let _ = cmd.status();
}

fn refresh_in_background(path: &Path) {
    if !stale(path) {
        return;
    }
    let last = LAST_REFRESH.get_or_init(|| Mutex::new(None));
    let mut guard = last.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some_and(|at| at.elapsed() < REFRESH_COOLDOWN) {
        return;
    }
    *guard = Some(Instant::now());
    drop(guard);
    if std::thread::Builder::new().name("lumo-usage-refresh".into()).spawn(refresh).is_err() {
        *last.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// A quota window as (label, percent used, reset time in unix seconds). Claude's 5 h window has
/// no `resetAt`; derive it from the sample time plus the window length.
fn windows(provider: &Value) -> Vec<(String, f64, f64)> {
    let Some(object) = provider.get("windows").and_then(Value::as_object) else {
        return Vec::new();
    };
    let fetched = provider["fetchedAt"].as_f64().unwrap_or(0.0) / 1000.0;
    object
        .iter()
        .map(|(name, w)| {
            let reset = match w["resetAt"].as_f64() {
                Some(ms) if ms > 0.0 => ms / 1000.0,
                _ => {
                    let secs = w["windowSeconds"].as_f64().unwrap_or(0.0);
                    if secs > 0.0 && fetched > 0.0 { fetched + secs } else { 0.0 }
                }
            };
            (name.replace('_', " "), w["usedPercent"].as_f64().unwrap_or(0.0), reset)
        })
        .collect()
}

/// Turns the cache JSON into the rows the screens show.
pub fn parse(text: &str) -> Vec<Usage> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    map.iter()
        .map(|(id, p)| Usage {
            id: p["providerId"].as_str().unwrap_or(id).to_string(),
            provider: p["providerName"].as_str().unwrap_or(id).to_string(),
            configured: p["configured"].as_bool().unwrap_or(false),
            plan: p["plan"].as_str().unwrap_or("").to_string(),
            error: p["error"].as_str().unwrap_or("").to_string(),
            windows: windows(p),
        })
        .collect()
}

fn read(path: &Path) -> Result<Vec<Usage>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("fuel: {}: {e}", path.display()))?;
    let list = parse(&text);
    if list.is_empty() {
        return Err("fuel: no providers in the cache".into());
    }
    Ok(list)
}

/// Answer from the cache now, refresh on a thread when stale.
pub fn load_cached() -> Result<Vec<Usage>, String> {
    let path = cache_path();
    refresh_in_background(&path);
    read(&path)
}

/// `GET /api/usage`.
pub fn usage(_req: &Request) -> Response {
    match load_cached() {
        Ok(list) => Response::ok(json!(list
            .iter()
            .map(|u| json!({
                "provider": u.provider,
                "plan": u.plan,
                "error": u.error,
                "windows": u.windows.iter().map(|(name, used, reset)| json!({ "name": name, "used": used, "reset": reset })).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>())),
        Err(e) => Response::error(500, e),
    }
}
