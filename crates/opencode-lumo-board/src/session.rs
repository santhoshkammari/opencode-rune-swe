//! The local OpenCode server a turn steers into and follows, ported from `lumo-rune`'s use of
//! `opencode_kit::client::Server` so this crate keeps no dependency on Rune. Only the four calls
//! the turn engine makes are here: discover the server, read a session, prompt it, read replies.

use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::HUMAN;

pub const DEFAULT_SERVER: &str = "http://127.0.0.1:4096";

/// A local OpenCode server: its base URL and the password it registered, if one.
pub struct Client {
    base: String,
    auth: Option<String>,
}

impl Client {
    /// The server OpenCode's own clients find: `OPENCODE_SERVER_URL`, else the registration in
    /// `service.json`, else [`DEFAULT_SERVER`].
    pub fn local() -> Client {
        #[allow(clippy::disallowed_methods)]
        let url = std::env::var("OPENCODE_SERVER_URL").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        #[allow(clippy::disallowed_methods)]
        let password = std::env::var("OPENCODE_SERVER_PASSWORD").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        if let Some(url) = url {
            return Client::new(&url, password.as_deref());
        }
        match registered() {
            Some((base, password)) => Client::new(&base, password.as_deref()),
            None => Client::new(DEFAULT_SERVER, password.as_deref()),
        }
    }

    pub fn new(base: &str, password: Option<&str>) -> Client {
        let auth = password.map(|p| format!("Basic {}", base64(format!("opencode:{p}").as_bytes())));
        Client { base: base.trim_end_matches('/').to_string(), auth }
    }

    /// Session is mid-execution: busy since it last went idle.
    pub fn busy(&self, session: &str) -> Option<bool> {
        let v = self.get(&format!("/api/session/{session}")).ok()?;
        let p = if v["data"].is_object() { &v["data"] } else { &v };
        let (busy, idle) = (p["time"]["busy"].as_i64(), p["time"]["idle"].as_i64());
        Some(busy.is_some_and(|b| idle.is_none_or(|i| b > i)))
    }

    /// Puts the human's words into a session that is mid-turn: `delivery` steers at the turn's
    /// next step or queues its own turn after this one.
    pub fn prompt(&self, session: &str, body: &str, delivery: &str) -> bool {
        let body = json!({ "text": format!("@{HUMAN}: {body}"), "delivery": delivery });
        self.post(&format!("/api/session/{session}/prompt"), body).is_ok()
    }

    /// The newest finished reply in `session`: where [`Client::replies_after`] starts counting.
    pub fn newest_reply(&self, session: &str) -> Option<String> {
        self.replies_after(session, None).and_then(|(_, newest)| newest)
    }

    /// Text of the assistant messages after `after` (all of them when None), and the newest
    /// finished assistant message id.
    pub fn replies_after(&self, session: &str, after: Option<&str>) -> Option<(String, Option<String>)> {
        let v = self.get(&format!("/api/session/{session}/message?limit=60&order=desc")).ok()?;
        let mut list: Vec<&Value> = v["data"].as_array().into_iter().flatten().collect();
        list.sort_by(|a, b| {
            let at = (a["time"]["created"].as_i64(), a["id"].as_str());
            let bt = (b["time"]["created"].as_i64(), b["id"].as_str());
            at.cmp(&bt)
        });
        let newest = list.iter().rev().find_map(|m| {
            (m["type"] == "assistant" && m["time"]["completed"].is_number()).then(|| m["id"].as_str()).flatten().map(str::to_string)
        });
        // Only text after a reply we know was posted: an unknown or missing marker posts nothing,
        // never the whole history again.
        let start = match after.and_then(|id| list.iter().position(|m| m["type"] == "assistant" && m["id"] == id)) {
            Some(i) => i + 1,
            None => return Some((String::new(), newest)),
        };
        let mut text = vec![];
        for m in &list[start..] {
            if m["type"] != "assistant" {
                continue;
            }
            for part in m["content"].as_array().into_iter().flatten() {
                if part["type"] == "text"
                    && let Some(t) = part["text"].as_str().map(str::trim).filter(|t| !t.is_empty())
                {
                    text.push(t.to_string());
                }
            }
        }
        Some((text.join("\n\n"), newest))
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        let mut resp = self.request("GET", path, None)?;
        read_json(&mut resp)
    }

    fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        let mut resp = self.request("POST", path, Some(body))?;
        read_json(&mut resp)
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<ureq::http::Response<ureq::Body>, String> {
        let url = format!("{}{path}", self.base);
        let resp = match (method, body) {
            ("POST", Some(body)) => {
                let mut req = agent().post(&url);
                if let Some(auth) = &self.auth {
                    req = req.header("Authorization", auth);
                }
                return req
                    .header("Content-Type", "application/json")
                    .send(body.to_string().as_bytes())
                    .map_err(|e| e.to_string());
            }
            _ => {
                let mut req = agent().get(&url);
                if let Some(auth) = &self.auth {
                    req = req.header("Authorization", auth);
                }
                req.call().map_err(|e| e.to_string())?
            }
        };
        Ok(resp)
    }
}

fn agent() -> &'static ureq::Agent {
    AGENT.get_or_init(|| {
        // A local server: no proxy (an HTTP_PROXY set for the web must not take this call), no
        // redirects, and error statuses read rather than thrown so the body explains them.
        ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).proxy(None).build().into()
    })
}

static AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn read_json(resp: &mut ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    let status = resp.status().as_u16();
    let mut text = String::new();
    resp.body_mut().as_reader().read_to_string(&mut text).map_err(|e| e.to_string())?;
    if status >= 300 {
        return Err(format!("opencode: HTTP {status}: {}", text.chars().take(200).collect::<String>()));
    }
    serde_json::from_str(&text).map_err(|e| format!("opencode: {e}"))
}

/// The server OpenCode registered in `service.json`, when one is there.
fn registered() -> Option<(String, Option<String>)> {
    for path in service_paths() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let password = v["password"].as_str().map(str::trim).filter(|p| !p.is_empty()).map(str::to_string);
        let base = match v["url"].as_str() {
            Some(url) => url.trim_end_matches('/').to_string(),
            None => {
                let port = v["port"].as_u64().filter(|p| *p > 0 && *p <= u16::MAX as u64)?;
                let host = match v["hostname"].as_str().unwrap_or("127.0.0.1") {
                    "" | "0.0.0.0" | "localhost" | "127.0.0.1" => "127.0.0.1",
                    h => h,
                };
                format!("http://{host}:{port}")
            }
        };
        return Some((base, password));
    }
    None
}

fn service_paths() -> Vec<PathBuf> {
    #[allow(clippy::disallowed_methods)]
    let set = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = set("HOME").unwrap_or_default();
    let state = set("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state"));
    let config = set("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    #[allow(clippy::disallowed_methods)]
    let local = std::env::var("OPENCODE_DESKTOP_SERVER_CHANNEL").is_ok_and(|c| c == "local");
    let registration = if local { "service-local.json" } else { "service.json" };
    [
        state.join("opencode").join(registration),
        set("OPENCODE_CONFIG_DIR").map(|d| d.join("service.json")).unwrap_or_default(),
        config.join("opencode/service.json"),
    ]
    .into_iter()
    .filter(|p| p.exists())
    .collect()
}

/// Standard base64, for the Basic authorization header.
fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - i * 6)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
