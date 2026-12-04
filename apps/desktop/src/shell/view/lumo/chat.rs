//! Lumo's chat page: the assistant conversation the phone and the desktop share, plus a composer.
//! Posting appends the human's note and starts a kiwi turn in the background, so the transcript is
//! polled through a one-second cache and the reply shows up on a later frame.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use opencode_lumo_board::convo::Note;
use opencode_ui::palette::{Pal, kit};
use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};
use rune_theme_opencode::icons as ic;

use crate::lumo::LUMO_UI;
use crate::view::{UI_MED, UI_SMALL};

const AUTHOR: TextStyle = TextStyle::new(12.0, 520.0).lh(16.0);
const BODY: TextStyle = TextStyle::new(13.0, 430.0).lh(20.0);
const CLOCK: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const GAP: f32 = 12.0;
const TTL: Duration = Duration::from_secs(1);

/// The chat's notes, refreshed at most once a second so a frame never re-reads the JSON file. The
/// reply is appended by a background thread, so a later frame picks it up.
static CACHE: Mutex<Option<(Instant, Vec<Note>)>> = Mutex::new(None);

fn notes() -> Vec<Note> {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, rows)) = guard.as_ref() {
        if at.elapsed() < TTL {
            return rows.clone();
        }
    }
    let rows = opencode_lumo_board::chat::notes();
    *guard = Some((Instant::now(), rows.clone()));
    rows
}

/// Drop the cache so the next frame shows what was just written (a send or a new chat).
fn forget() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn chat(s: &crate::App, p: &Pal) -> El {
    let rows = notes();

    let mut body = col().key("lumo-chat-transcript").w_full().grow(1.0).min_h(0.0).gap(GAP).py(12.0);
    if rows.is_empty() {
        body = body.child(text("Say hello.").font(UI_SMALL).color(p.faint));
    }
    for note in rows {
        body = body.child(
            col()
                .w_full()
                .gap(1.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(text(note.author).font(AUTHOR).color(p.text))
                        .child(rune::spacer())
                        .child(text(clock(note.at)).font(CLOCK).color(p.faint)),
                )
                .child(text(note.body).font(BODY).color(p.muted)),
        );
    }

    let new = Button::new("New")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(|_s: &mut crate::App, tx: &mut Tx| {
            let _ = opencode_lumo_board::chat::new_chat();
            forget();
            tx.instant();
        })
        .build(kit(p));

    col()
        .key("lumo-chat")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(4.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text("Lumo chat").role("heading").level(1).font(UI_MED).color(p.text))
                .child(rune::spacer())
                .child(new),
        )
        .child(text("Talk with Lumo; replies arrive in a moment.").font(UI_SMALL).color(p.faint))
        .child(body)
        .child(composer(s, p))
}

fn clock(at: f64) -> String {
    let secs = at.max(0.0) as i64;
    let rem = secs % 86_400;
    format!("{:02}:{:02}", rem / 3600, (rem % 3600) / 60)
}

/// Send what's in the composer: append the human note, start the reply, and let the next frame
/// show the send.
fn post(s: &mut crate::App, tx: &mut Tx) {
    let body = s.kernel.slots.get_mut(&LUMO_UI).chat_draft.text.clone();
    if body.trim().is_empty() {
        return;
    }
    s.kernel.slots.get_mut(&LUMO_UI).chat_draft = rune::TextEdit::default();
    let _ = opencode_lumo_board::chat::send(&body);
    forget();
    tx.instant();
}

fn composer(s: &crate::App, p: &Pal) -> El {
    let ui = s.kernel.slots.get(&LUMO_UI);
    let field = TextInput::new(&ui.chat_draft)
        .placeholder("Message Lumo")
        .label("Message Lumo")
        .spellcheck(false)
        .width(None)
        .height(34.0)
        .plain()
        .on_edit(|s: &mut crate::App| &mut s.kernel.slots.get_mut(&LUMO_UI).chat_draft)
        .on_submit(|s: &mut crate::App, tx: &mut Tx| post(s, tx))
        .build(kit(p));
    let send = IconButton::new(&ic::ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Send")
        .on_press_tx(|s: &mut crate::App, tx: &mut Tx| post(s, tx))
        .build(kit(p));
    row()
        .key("lumo-chat-composer")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(field)
        .child(send)
}
