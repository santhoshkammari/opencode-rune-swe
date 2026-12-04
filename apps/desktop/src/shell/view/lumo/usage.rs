//! Lumo's Usage & Fuel page: subscription quota windows from the `ai-usage` cache and the token
//! fuel OpenCode's own database records. Both reads touch the filesystem/SQLite, so each is cached
//! for 30 s — a frame must never pay for them again.
//!
//! The header's 24h / 7d / 30d toggle lives in the shared [`LUMO_UI`] slot so it survives a route
//! change; `usage_hours` starts at 24.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use opencode_lumo_board::fuel::Fuel;
use opencode_lumo_board::usage::Usage;
use opencode_ui::palette::{Pal, kit};
use rune::{El, ScrollSpec, TextStyle, Tx, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::lumo::LUMO_UI;
use crate::view::{UI_MED, UI_SMALL};

const TITLE: TextStyle = TextStyle::new(13.0, 520.0).lh(18.0);
const LABEL: TextStyle = TextStyle::new(12.0, 470.0).lh(16.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const BIG: TextStyle = TextStyle::new(34.0, 570.0).lh(38.0).tracking(-0.02);

/// The filesystem/SQLite reads behind this page are cached for this long.
const TTL: Duration = Duration::from_secs(30);

pub(crate) fn usage(s: &crate::App, p: &Pal) -> El {
    let hours = {
        let ui = s.kernel.slots.get(&LUMO_UI);
        if ui.usage_hours <= 0 { 24 } else { ui.usage_hours }
    };
    let fuel = cached_fuel(hours);
    let providers = cached_usage();

    let body = col()
        .key("lumo-usage-body")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(28.0)
        .child(fuel_section(p, &fuel))
        .child(usage_section(p, &providers))
        .scroll(ScrollSpec { stick_bottom: false });

    col()
        .key("lumo-usage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(16.0)
        .child(header(p, hours))
        .child(body)
}

fn header(p: &Pal, hours: i64) -> El {
    let k = kit(p);
    let toggle = |label: &'static str, value: i64, on: bool| {
        let mut b = Button::new(label)
            .variant(if on { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
            .control_size(ControlSize::Small);
        if !on {
            b = b.on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
                s.kernel.slots.get_mut(&LUMO_UI).usage_hours = value;
                tx.instant();
            });
        }
        b.build(k)
    };

    row()
        .key("lumo-usage-head")
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text("Usage & Fuel").role("heading").level(1).font(UI_MED).color(p.text))
        .child(spacer())
        .child(toggle("24h", 24, hours == 24))
        .child(toggle("7d", 24 * 7, hours == 24 * 7))
        .child(toggle("30d", 24 * 30, hours == 24 * 30))
}

fn fuel_section(p: &Pal, f: &Fuel) -> El {
    let mut section = col()
        .key("lumo-usage-fuel")
        .w_full()
        .gap(12.0)
        .child(text("Fuel").role("heading").level(2).font(TITLE).color(p.text));

    if let Some(e) = f.error.as_ref() {
        section = section.child(text(format!("No fuel data. {e}")).font(UI_SMALL).color(p.faint));
    }

    section = section.child(
        row()
            .key("lumo-usage-total")
            .w_full()
            .gap(16.0)
            .center_y()
            .child(
                col()
                    .gap(0.0)
                    .child(text(compact(f.tokens)).font(BIG).color(p.text))
                    .child(text("tokens").font(META).color(p.faint)),
            )
            .child(spacer())
            .child(stat(p, "Calls", f.calls.to_string()))
            .child(stat(p, "Cost", format!("${:.2}", f.cost)))
            .child(stat(p, "Sessions", f.sessions.to_string()))
            .child(stat(p, "Prompts", f.prompts.to_string())),
    );

    if !f.models.is_empty() {
        let mut models = col().key("lumo-usage-models").w_full().gap(4.0).child(text("Models").font(META).color(p.faint));
        for (model, tokens, calls) in &f.models {
            models = models.child(
                row()
                    .key(format!("lumo-usage-model-{model}"))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(text(model.clone()).font(LABEL).color(p.muted).grow(1.0).min_w(0.0).truncate())
                    .child(text(compact(*tokens)).font(META).color(p.text))
                    .child(text(format!("{calls} calls")).font(META).color(p.faint)),
            );
        }
        section = section.child(models);
    }

    section.child(hour_bars(p, &f.hours))
}

fn stat(p: &Pal, label: &'static str, value: String) -> El {
    col()
        .key(format!("lumo-usage-stat-{label}"))
        .gap(0.0)
        .child(text(value).font(TITLE).color(p.text))
        .child(text(label).font(META).color(p.faint))
}

/// The last 24 hourly buckets as bars, scaled by the busiest bucket. A 7d or 30d window has more
/// buckets than fit, so only its most recent day is drawn.
fn hour_bars(p: &Pal, hours: &[i64]) -> El {
    let start = hours.len().saturating_sub(24);
    let vals = &hours[start..];
    if vals.is_empty() {
        return col()
            .key("lumo-usage-per-hour")
            .w_full()
            .gap(4.0)
            .child(text("Last 24 hours").font(META).color(p.faint))
            .child(text("No hourly data.").font(UI_SMALL).color(p.faint));
    }

    let max = vals.iter().copied().max().unwrap_or(0).max(1);
    let mut bars = row().key("lumo-usage-bars").w_full().h(44.0).items_end().gap(2.0);
    for (i, v) in vals.iter().enumerate() {
        let h = ((*v as f32 / max as f32) * 36.0).max(1.0);
        bars = bars.child(el().key(format!("lumo-usage-bar-{i}")).w(6.0).h(h).radius(2.0).fill(p.accent));
    }

    col()
        .key("lumo-usage-per-hour")
        .w_full()
        .gap(4.0)
        .child(text("Last 24 hours").font(META).color(p.faint))
        .child(bars)
}

fn usage_section(p: &Pal, result: &Result<Vec<Usage>, String>) -> El {
    let mut section = col()
        .key("lumo-usage-providers")
        .w_full()
        .gap(12.0)
        .child(text("Usage").role("heading").level(2).font(TITLE).color(p.text));

    match result {
        Err(e) => {
            section = section
                .child(text("No usage cache yet.").font(UI_SMALL).color(p.faint))
                .child(text(e.clone()).font(META).color(p.icon_faint));
        }
        Ok(list) if list.is_empty() => {
            section = section.child(text("No usage cache yet.").font(UI_SMALL).color(p.faint));
        }
        Ok(list) => {
            for u in list {
                section = section.child(provider_card(p, u));
            }
        }
    }
    section
}

fn provider_card(p: &Pal, u: &Usage) -> El {
    let mut card = col()
        .key(format!("lumo-usage-provider-{}", u.id))
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(8.0)
        .radius(10.0)
        .fill(p.layer1)
        .border(1.0, p.border_muted);

    let mut head = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(u.provider.clone()).font(TITLE).color(p.text))
        .child(spacer());
    if !u.plan.trim().is_empty() {
        head = head.child(text(u.plan.clone()).font(META).color(p.muted));
    }
    card = card.child(head);

    if !u.configured {
        card = card.child(text("not configured").font(META).color(p.faint));
    }
    if !u.error.trim().is_empty() {
        card = card.child(text(u.error.clone()).font(META).color(p.danger));
    }

    if u.windows.is_empty() {
        card = card.child(text("No quota windows.").font(META).color(p.faint));
    } else {
        let now = now_secs();
        let mut rows = col().w_full().gap(3.0);
        for (label, used, reset) in &u.windows {
            rows = rows.child(
                row()
                    .key(format!("lumo-usage-window-{}-{label}", u.id))
                    .w_full()
                    .child(text(format!("{label} — {used:.0}% — {}", reset_label(*reset, now))).font(META).color(p.muted)),
            );
        }
        card = card.child(rows);
    }
    card
}

/// `88.3M` for a token count, as Lumo prints it.
fn compact(n: i64) -> String {
    match n {
        n if n >= 1_000_000_000 => format!("{:.1}B", n as f64 / 1e9),
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1_000 => format!("{:.1}K", n as f64 / 1e3),
        n => n.to_string(),
    }
}

/// How long until a quota window resets. A zero reset means the cache had none.
fn reset_label(reset: f64, now: f64) -> String {
    if reset <= 0.0 {
        return "no reset".into();
    }
    let secs = (reset - now).max(0.0) as i64;
    if secs <= 0 {
        return "resetting now".into();
    }
    let mins = secs / 60;
    if mins < 60 {
        format!("resets in {mins}m")
    } else if mins < 24 * 60 {
        format!("resets in {}h {}m", mins / 60, mins % 60)
    } else {
        format!("resets in {}d {}h", mins / (24 * 60), (mins % (24 * 60)) / 60)
    }
}

fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn cached_fuel(hours: i64) -> Fuel {
    static CACHE: Mutex<Option<(i64, Instant, Fuel)>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((h, at, f)) = guard.as_ref() {
        if *h == hours && at.elapsed() < TTL {
            return f.clone();
        }
    }
    let f = opencode_lumo_board::fuel::window(hours);
    *guard = Some((hours, Instant::now(), f.clone()));
    f
}

fn cached_usage() -> Result<Vec<Usage>, String> {
    static CACHE: Mutex<Option<(Instant, Result<Vec<Usage>, String>)>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, r)) = guard.as_ref() {
        if at.elapsed() < TTL {
            return r.clone();
        }
    }
    let r = opencode_lumo_board::usage::load_cached();
    *guard = Some((Instant::now(), r.clone()));
    r
}
