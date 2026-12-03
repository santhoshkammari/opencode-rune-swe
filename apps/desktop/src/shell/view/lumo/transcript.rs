//! A channel transcript, shared by Channels and Kiwi. Read-only for now: posting from the board
//! composer lands in the next slice, and until then the desktop's own composer is unchanged.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use opencode_ui::palette::Pal;
use rune::{El, TextStyle, col, text};

use crate::view::{UI_MED, UI_SMALL};

const AUTHOR: TextStyle = TextStyle::new(12.0, 520.0).lh(16.0);
const BODY: TextStyle = TextStyle::new(13.0, 430.0).lh(20.0);
const GAP: f32 = 6.0;

#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub author: String,
    pub body: String,
    pub at: f64,
}

static CACHE: OnceLock<Mutex<Option<(i64, Instant, Vec<Line>)>>> = OnceLock::new();
const TTL: Duration = Duration::from_secs(1);

fn lines(channel: i64) -> Vec<Line> {
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((id, at, rows)) = guard.as_ref() {
        if *id == channel && at.elapsed() < TTL {
            return rows.clone();
        }
    }
    let board = opencode_lumo_board::load_board(Some(channel));
    let rows: Vec<Line> = board
        .messages
        .iter()
        .map(|m| Line { author: m.author.clone(), body: m.body.clone(), at: m.at })
        .collect();
    *guard = Some((channel, Instant::now(), rows.clone()));
    rows
}

/// The channel's messages, oldest at the top, with a header that says which channel it is.
pub(crate) fn transcript(p: &Pal, channel: i64, title: &str, subtitle: &str) -> El {
    let rows = lines(channel);
    let mut body = col().key("lumo-transcript").w_full().grow(1.0).min_h(0.0).gap(GAP).py(12.0);
    if rows.is_empty() {
        body = body.child(text("No messages yet.").font(UI_SMALL).color(p.faint));
    }
    for line in rows {
        body = body.child(
            col()
                .w_full()
                .gap(1.0)
                .child(
                    rune::row()
                        .gap(8.0)
                        .child(text(line.author).font(AUTHOR).color(p.text))
                        .child(text(clock(line.at)).font(SMALL).color(p.faint)),
                )
                .child(text(line.body).font(BODY).color(p.muted)),
        );
    }
    col()
        .key("lumo-transcript-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(4.0)
        .child(text(title.to_string()).role("heading").level(1).font(UI_MED).color(p.text))
        .child(text(subtitle.to_string()).font(UI_SMALL).color(p.faint))
        .child(body)
}

const SMALL: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);

fn clock(at: f64) -> String {
    let secs = at.max(0.0) as i64;
    let rem = secs % 86_400;
    format!("{:02}:{:02}", rem / 3600, (rem % 3600) / 60)
}

/// The board composer: type, Enter (or Send) posts to `channel` and wakes whoever it tags.
pub(crate) fn composer(s: &crate::App, p: &Pal, channel: i64) -> El {
    use opencode_ui::palette::kit;
    use rune_kit::{ControlSize, IconButton, IconButtonVariant, TextInput};
    use rune_theme_opencode::icons as ic;

    let ui = s.kernel.slots.get(&crate::lumo::LUMO_UI);
    let field = TextInput::new(&ui.draft)
        .placeholder("Message the board")
        .label("Message the board")
        .spellcheck(false)
        .width(None)
        .height(34.0)
        .plain()
        .on_edit(|s: &mut crate::App| &mut s.kernel.slots.get_mut(&crate::lumo::LUMO_UI).draft)
        .on_submit(move |s: &mut crate::App, _tx: &mut rune::Tx| {
            let body = s.kernel.slots.get_mut(&crate::lumo::LUMO_UI).draft.text.clone();
            if body.trim().is_empty() {
                return;
            }
            s.kernel.slots.get_mut(&crate::lumo::LUMO_UI).draft = rune::TextEdit::default();
            crate::lumo::send(channel, body);
        })
        .build(kit(p));
    let send = IconButton::new(&ic::ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Send")
        .on_press_tx(move |s: &mut crate::App, _tx: &mut rune::Tx| {
            let body = s.kernel.slots.get_mut(&crate::lumo::LUMO_UI).draft.text.clone();
            if body.trim().is_empty() {
                return;
            }
            s.kernel.slots.get_mut(&crate::lumo::LUMO_UI).draft = rune::TextEdit::default();
            crate::lumo::send(channel, body);
        })
        .build(kit(p));
    rune::row()
        .key("lumo-composer")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(field)
        .child(send)
}
