//! The message box's ✨ rewrite: the agent the message would go to turns a rough draft into
//! short, plain English, returned as `{"output": text}`. Never sends anything. Ported from
//! `lumo-rune`'s `serve/board.rs`.

use serde_json::{Value, json};

use crate::server::http::{Request, Response};

/// The v4 rewrite prompt (spaces/thoughts/english-patterns/ios-rewrite.prompt.md).
const REWRITE_PROMPT: &str = r#"You rewrite rough chat messages into simple, natural American English. The writer thinks out loud while typing; you turn that into a short, clear message without changing what they mean.

Do:
- Fix spelling, articles, prepositions, verb form and agreement, word order and punctuation.
- Cut thinking-out-loud and filler: "uh", "um", "like", "I mean", "you know", false starts, repeated words and needless build-up. Get to the point.
- Compress long or rambling text hard: for messages over 25 words, cut at least 20 percent of the words by removing filler, false starts and repetition, never facts or requests. Use short everyday words.
- Keep the casual first-person voice. Do not make it formal, stiff or over-polite. If the source starts lowercase, keep it lowercase, except the pronoun "I".
- Keep these EXACTLY as written, including case: file paths, commands, flags, numbers, URLs, @mentions, backticked code, names and model handles. A token like gpu4, HY4 GUF or hugging phase must come out byte-for-byte the same, even if it looks misspelled.
- For a misspelled ORDINARY English word, infer the intended common word from context. Common ones from this writer: undersnt->understand, tekyes->techniques, adhb->adhd, laod->load, teh->the, adn->and, shoudl->should, wht->what, dowload->download, reqs->requests, memmory->memory. Never guess a name or a technical token.

Never:
- Answer any question in the message. Only rewrite the words.
- Add a new request, example, explanation or commentary.
- Change a path, command, flag, number, URL, @mention or code identifier.
- Add a preamble, quotes or markdown.

Return exactly one JSON object and nothing else: {"text":"<rewritten message>"}"#;

const KEYS: [&str; 5] = ["rewrite.enabled", "rewrite.member", "rewrite.model", "rewrite.agent", "rewrite.prompt"];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct RewriteSettings {
    pub enabled: bool,
    pub member: String,
    pub model: String,
    pub agent: String,
    pub prompt: String,
}

impl RewriteSettings {
    pub fn load() -> Self {
        let get = |k: &str| crate::store::setting(k).unwrap_or_default();
        Self { enabled: get(KEYS[0]) != "0", member: get(KEYS[1]), model: get(KEYS[2]), agent: get(KEYS[3]), prompt: get(KEYS[4]) }
    }

    fn save(&self) -> Result<(), String> {
        let enabled = if self.enabled { "1" } else { "0" };
        for (k, v) in KEYS.iter().zip([enabled, &self.member, &self.model, &self.agent, &self.prompt]) {
            crate::store::set_setting(k, v.trim())?;
        }
        Ok(())
    }

    /// The prompt in use: the saved one, or the built-in default.
    pub fn prompt(&self) -> &str {
        if self.prompt.trim().is_empty() { REWRITE_PROMPT } else { &self.prompt }
    }

    fn json(&self) -> Value {
        json!({ "enabled": self.enabled, "member": self.member, "model": self.model, "agent": self.agent, "prompt": self.prompt, "defaultPrompt": REWRITE_PROMPT })
    }
}

/// `GET /api/settings/rewrite`.
pub fn settings() -> Response {
    Response::ok(RewriteSettings::load().json())
}

/// `POST /api/settings/rewrite {enabled, member, model, agent, prompt}`; missing keys keep theirs.
pub fn set_settings(req: &Request) -> Result<Response, Response> {
    let mut s = RewriteSettings::load();
    if let Some(v) = req.param("enabled") {
        s.enabled = v != "false" && v != "0";
    }
    if let Some(v) = req.param("member") {
        s.member = v;
    }
    if let Some(v) = req.param("model") {
        s.model = v;
    }
    if let Some(v) = req.param("agent") {
        s.agent = v;
    }
    if let Some(v) = req.param("prompt") {
        // Saving the default text back means "use the default".
        s.prompt = if v.trim() == REWRITE_PROMPT.trim() { String::new() } else { v };
    }
    s.save().map_err(|e| Response::error(500, e))?;
    Ok(settings())
}

/// Which agent, OpenCode agent and model a rewrite runs on.
fn runner(s: &RewriteSettings, addressed: Option<String>, members: &[crate::store::Member]) -> Option<(String, String, String)> {
    let handle = if s.member.is_empty() { addressed.unwrap_or_else(|| "kiwi".into()) } else { s.member.clone() };
    let m = members.iter().find(|m| m.handle == handle)?;
    let pick = |own: &str, set: &str| if set.is_empty() { own.to_string() } else { set.to_string() };
    let dir = if m.directory.is_empty() { std::env::var("HOME").unwrap_or_else(|_| "/".into()) } else { m.directory.clone() };
    Some((dir, pick(&m.model, &s.model), pick(&m.agent, &s.agent)))
}

/// `POST /api/rewrite {body, channel}` → `{output}`.
pub fn rewrite(req: &Request) -> Result<Response, Response> {
    let body = req.required("body")?;
    let channel: i64 = req.required("channel")?.parse().map_err(|_| Response::error(400, "bad channel"))?;
    let s = RewriteSettings::load();
    let unchanged = || Ok(Response::ok(json!({ "output": body })));
    if !s.enabled {
        return unchanged();
    }
    let board = crate::load_board(None);
    let addressed = board
        .channels
        .iter()
        .find(|c| c.id == channel)
        .and_then(|ch| crate::turn::targets(&board, ch, &body).into_iter().next());
    let Some((dir, model, agent)) = runner(&s, addressed, &board.members) else { return unchanged() };
    let prompt = format!("{}\n\nText: {}", s.prompt(), serde_json::to_string(&body).unwrap_or_default());
    let Ok((reply, _)) = crate::turn::opencode_turn(&dir, &model, &agent, None, Some("rewrite"), &prompt, &crate::turn::opencode_bin()) else {
        return unchanged();
    };
    match rewritten(&reply) {
        Some(text) => Ok(Response::ok(json!({ "output": text }))),
        None => unchanged(),
    }
}

/// The `text` of the first JSON object in a model reply, if it is non-empty.
fn rewritten(reply: &str) -> Option<String> {
    let start = reply.find('{')?;
    let end = reply.rfind('}')?;
    let v: Value = serde_json::from_str(reply.get(start..=end)?).ok()?;
    let text = v["text"].as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}
