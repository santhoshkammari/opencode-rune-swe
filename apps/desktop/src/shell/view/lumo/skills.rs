//! Lumo's Skills page (`docs/lumo/PLAN.md` §1.2): every skill and workflow in the workspace on
//! the left, the selected `SKILL.md` on the right. The list is a five second cache over
//! `opencode_lumo_board::skills::list`; the file itself is read here, capped at 400 KB.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use opencode_lumo_board::skills::Skill;
use opencode_ui::palette::Pal;
use rune::{El, TextStyle, Tx, col, row, spacer, text};

use crate::lumo::LUMO_UI;
use crate::view::{UI_MED, UI_SMALL};

const LIST_W: f32 = 268.0;
const ROW_H: f32 = 46.0;
const TTL: Duration = Duration::from_secs(5);
const MAX_BYTES: usize = 400_000;

const NAME: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const BODY: TextStyle = TextStyle::new(12.0, 440.0).lh(19.0).mono();

static CACHE: Mutex<Option<(Instant, Vec<Skill>)>> = Mutex::new(None);

fn cached() -> Vec<Skill> {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, rows)) = guard.as_ref() {
        if at.elapsed() < TTL {
            return rows.clone();
        }
    }
    let rows = opencode_lumo_board::skills::list();
    *guard = Some((Instant::now(), rows.clone()));
    rows
}

/// The row the page shows: the path last picked while it is still on the list, otherwise the
/// first skill.
fn chosen(rows: &[Skill], want: &str) -> Option<usize> {
    if !want.is_empty() {
        if let Some(i) = rows.iter().position(|r| r.path == want) {
            return Some(i);
        }
    }
    (!rows.is_empty()).then_some(0)
}

pub(crate) fn skills(s: &crate::App, p: &Pal) -> El {
    let rows = cached();
    if rows.is_empty() {
        return col()
            .key("lumo-skills")
            .w_full()
            .h_full()
            .center()
            .child(text("No skills in the workspace.").font(UI_SMALL).color(p.faint));
    }
    let want = s.kernel.slots.get(&LUMO_UI).skills_selected.clone();
    let current = chosen(&rows, &want);

    let mut list = col().w_full().gap(1.0);
    for (i, skill) in rows.iter().enumerate() {
        if !skill.workflow {
            list = list.child(skill_row(p, skill, current == Some(i)));
        }
    }
    if rows.iter().any(|r| r.workflow) {
        list = list
            .child(text("Workflows").font(META).color(p.faint).px(10.0).mt(12.0).mb(2.0));
        for (i, skill) in rows.iter().enumerate() {
            if skill.workflow {
                list = list.child(skill_row(p, skill, current == Some(i)));
            }
        }
    }

    let head = row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(text("Skills").role("heading").level(1).font(UI_MED).color(p.text))
        .child(spacer())
        .child(text(rows.len().to_string()).font(META).color(p.faint));
    let list_vp = col().w_full().grow(1.0).shrink().min_h(0.0);
    let list_scroll = session_view::scroller::scroller("lumo-skills-list")
        .stable_gutter()
        .build::<crate::App>(p, list_vp, list);
    let left = col().w(LIST_W).h_full().min_h(0.0).gap(8.0).pr(12.0).child(head).child(list_scroll);

    let right = current.map(|i| detail(p, &rows[i])).unwrap_or_else(|| {
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .center()
            .child(text("No skills in the workspace.").font(UI_SMALL).color(p.faint))
    });

    row()
        .key("lumo-skills")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(12.0)
        .child(left)
        .child(right)
}

fn skill_row(p: &Pal, skill: &Skill, active: bool) -> El {
    let path = skill.path.clone();
    row()
        .key(format!("lumo-skill-{}", skill.path).leak())
        .role("button")
        .label(skill.name.clone())
        .w_full()
        .min_h(ROW_H)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(if active { p.row_active } else { p.layer1 })
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).skills_selected = path.clone();
            tx.instant();
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(skill.name.clone())
                        .font(NAME)
                        .color(if active { p.text } else { p.muted })
                        .truncate(),
                )
                .child(text(skill.description.clone()).font(META).color(p.faint).truncate()),
        )
}

fn detail(p: &Pal, skill: &Skill) -> El {
    let body = read_body(&skill.path);
    let mut head = col()
        .w_full()
        .gap(3.0)
        .child(text(skill.name.clone()).role("heading").level(2).font(UI_MED).color(p.text))
        .child(text(skill.path.clone()).font(META).color(p.faint).truncate());
    if !skill.description.is_empty() {
        head = head.child(text(skill.description.clone()).font(UI_SMALL).color(p.muted).wrap());
    }

    let body_vp = col().w_full().grow(1.0).shrink().min_h(0.0);
    let body_content = col()
        .w_full()
        .pb(24.0)
        .child(text(body).font(BODY).color(p.muted).w_full().wrap_anywhere());
    let body_scroll = session_view::scroller::scroller("lumo-skill-body")
        .stable_gutter()
        .build::<crate::App>(p, body_vp, body_content);

    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(head)
        .child(body_scroll)
}

fn read_body(path: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(mut body) => {
            if body.len() > MAX_BYTES {
                let mut cut = MAX_BYTES;
                while cut > 0 && !body.is_char_boundary(cut) {
                    cut -= 1;
                }
                body.truncate(cut);
                body.push_str("\n\n(truncated)");
            }
            body
        }
        Err(e) => format!("Could not read this file: {e}"),
    }
}
