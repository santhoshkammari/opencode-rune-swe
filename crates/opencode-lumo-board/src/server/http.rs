//! The smallest HTTP/1.1 server the board needs: keep-alive, a bearer token checked before the
//! body is read, a cap on concurrent sockets and on how long one connection may live. Ported from
//! `lumo-rune`'s `serve/mod.rs` so the iPhone app's client sees the same behaviour.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

use serde_json::{Value, json};

use crate::dirs::state_dir;

pub const DEFAULT_PORT: u16 = 7744;
/// Big enough for a photo attached from the phone (base64).
const MAX_BODY_BYTES: usize = 64 << 20;
const MAX_CONNECTIONS: usize = 64;
/// URLSession reuses a socket; bound the requests on one connection so a client cannot pin a thread.
const MAX_REQUESTS_PER_CONNECTION: usize = 64;

struct Semaphore {
    available: Mutex<usize>,
    changed: Condvar,
}

struct Permit<'a>(&'a Semaphore);

impl Semaphore {
    fn new(n: usize) -> Self {
        Self { available: Mutex::new(n), changed: Condvar::new() }
    }

    fn acquire(&self) -> Permit<'_> {
        let mut guard = self.available.lock().unwrap_or_else(|e| e.into_inner());
        while *guard == 0 {
            guard = self.changed.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        *guard -= 1;
        Permit(self)
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut guard = self.0.available.lock().unwrap_or_else(|e| e.into_inner());
        *guard += 1;
        self.0.changed.notify_one();
    }
}

/// One API call: the board routes only look at the path, the query and the JSON body.
pub struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Value,
}

impl Request {
    /// A query parameter, else the same key in the JSON body.
    pub fn param(&self, key: &str) -> Option<String> {
        self.query.get(key).cloned().or_else(|| match &self.body[key] {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
    }

    pub fn required(&self, key: &str) -> Result<String, Response> {
        self.param(key).filter(|v| !v.trim().is_empty()).ok_or_else(|| Response::error(400, format!("missing {key}")))
    }

    pub fn method(&self) -> &str {
        &self.method
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn body(&self) -> &Value {
        &self.body
    }
}

pub struct Response {
    status: u16,
    body: Value,
}

impl Response {
    pub fn ok(body: Value) -> Self {
        Self { status: 200, body }
    }

    pub fn done() -> Self {
        Self::ok(json!({ "ok": true }))
    }

    pub fn error(status: u16, message: impl Into<String>) -> Self {
        Self { status, body: json!({ "error": message.into() }) }
    }

    pub fn from_result(r: Result<Value, String>) -> Self {
        r.map(Self::ok).unwrap_or_else(|e| Self::error(500, e))
    }
}

/// The token file: `~/.lumo/serve.token`, owner-only, created with 128 random bits on first run.
pub fn token_path() -> PathBuf {
    state_dir().join("serve.token")
}

pub fn load_or_create_token() -> Result<String, String> {
    let path = token_path();
    if let Ok(t) = std::fs::read_to_string(&path) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let token = new_token()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Owner-only: the token is the key to every repo, file and agent on this laptop.
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
    f.write_all(token.as_bytes()).map_err(|e| e.to_string())?;
    Ok(token)
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("no randomness for a token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Compares in time independent of where the strings differ.
fn same_token(given: Option<&str>, token: &str) -> bool {
    let Some(given) = given else { return false };
    given.len() == token.len() && given.bytes().zip(token.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Bind `addr` and serve until the listener dies. `ready` gets the bound port so port `0` works.
pub fn serve(addr: &str, token: String, ready: mpsc::Sender<u16>) -> Result<(), String> {
    let listener = TcpListener::bind(addr).map_err(|e| format!("bind {addr}: {e}"))?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let _ = ready.send(port);
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    for stream in listener.incoming().flatten() {
        let (token, slots) = (token.clone(), Arc::clone(&slots));
        std::thread::spawn(move || {
            let _permit = slots.acquire();
            handle(stream, &token);
        });
    }
    Ok(())
}

fn handle(stream: TcpStream, token: &str) {
    let deadline = Some(Duration::from_secs(5));
    let _ = stream.set_read_timeout(deadline);
    let _ = stream.set_write_timeout(deadline);
    let Ok(peer) = stream.try_clone() else { return };
    let mut reader = BufReader::new(peer);
    let mut writer = stream;
    for _ in 0..MAX_REQUESTS_PER_CONNECTION {
        let head = match read_head(&mut reader) {
            Ok(Some(head)) => head,
            Ok(None) | Err(_) => break,
        };
        let close = head.close;
        // Authenticate after headers but before reading the body: an unauthenticated caller cannot
        // make us allocate or block on up to 64 MB of untrusted data.
        let response = if !same_token(head.token.as_deref(), token) {
            Response::error(401, "bad token")
        } else {
            match read_body(&mut reader, head.length) {
                Ok(body) => {
                    let req = Request { method: head.method, path: head.path, query: head.query, body };
                    super::route(&req).unwrap_or_else(|e| e)
                }
                Err(e) => Response::error(400, e),
            }
        };
        if write_response(&mut writer, &response, close).is_err() || close {
            break;
        }
    }
}

struct Head {
    method: String,
    path: String,
    query: HashMap<String, String>,
    token: Option<String>,
    length: usize,
    close: bool,
}

fn read_head(reader: &mut BufReader<TcpStream>) -> Result<Option<Head>, String> {
    let mut line = String::new();
    if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or("empty request")?.to_string();
    let target = parts.next().ok_or("no path")?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut token = None;
    let mut length = 0usize;
    let mut close = false;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).map_err(|e| e.to_string())?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else { continue };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().map_err(|_| "bad content-length")?,
            "authorization" => token = value.strip_prefix("Bearer ").map(str::to_string),
            "connection" => close = value.eq_ignore_ascii_case("close"),
            _ => {}
        }
    }
    if length > MAX_BODY_BYTES {
        return Err("body too large".into());
    }
    Ok(Some(Head { method, path: percent_decode(path), query: parse_query(query), token, length, close }))
}

fn read_body(reader: &mut BufReader<TcpStream>, length: usize) -> Result<Value, String> {
    let mut raw = vec![0; length];
    reader.read_exact(&mut raw).map_err(|e| e.to_string())?;
    if raw.is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_slice(&raw).map_err(|e| format!("bad json: {e}"))
    }
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('=').or(Some((pair, ""))))
        .filter(|(k, _)| !k.is_empty())
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn write_response(writer: &mut impl Write, response: &Response, close: bool) -> std::io::Result<()> {
    let body = response.body.to_string();
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Internal Server Error",
    };
    write!(
        writer,
        "HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n{body}",
        response.status,
        body.len(),
        if close { "close" } else { "keep-alive" }
    )?;
    writer.flush()
}
