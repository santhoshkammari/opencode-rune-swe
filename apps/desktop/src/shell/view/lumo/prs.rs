//! Lumo's PRs page (`docs/lumo/PLAN.md`): the selected repo's local pull requests on the left,
//! the selected PR's diff and Merge / Close controls on the right, and GitHub's PRs and issues
//! underneath when the repo has a GitHub remote.
//!
//! The local PR store and the git reads come from `opencode-lumo-board`; this file only builds
//! the page and runs an action when a button is pressed. `gh` is probed at most once per minute
//! per repo, so a missing CLI leaves the local half working and shows its error in the GitHub
//! strip instead of blocking the page.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use opencode_ui::palette::{Pal, kit};
use rune::{El, ScrollFade, ScrollSpec, TextStyle, Tx, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, TextInput};

use opencode_lumo_board::prs::{LocalPr, Status};
use opencode_lumo_board::remote::{Remote, Sync};

use crate::App;
use crate::lumo::LUMO_UI;
use crate::view::{UI_MED, UI_SMALL};

const TITLE: TextStyle = TextStyle::new(13.0, 520.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const MONO: TextStyle = TextStyle::new(11.5, 440.0).lh(16.0).mono();

const LIST_W: f32 = 300.0;
const GITHUB_H: f32 = 196.0;
const DIFF_CAP: usize = 400;

const DIFF_TTL: Duration = Duration::from_secs(2);
const SYNC_TTL: Duration = Duration::from_secs(60);
const GITHUB_TTL: Duration = Duration::from_secs(60);

/// The last action failure, so the page can say why Merge or Close did nothing.
static ACTION_ERROR: Mutex<Option<String>> = Mutex::new(None);
/// `range_patch` shells out to git; a frame reads the cached patch instead of running it again.
static DIFF: Mutex<Option<(String, Instant, String)>> = Mutex::new(None);
/// The repo's GitHub slug, cached so a repo without one spawns no `git` per frame.
static GITHUB: Mutex<Option<(String, Instant, Option<String>)>> = Mutex::new(None);
/// `gh` is slow and rate-limited: one sync per minute per repo.
static SYNC: Mutex<Option<(String, Instant, Sync)>> = Mutex::new(None);

pub(crate) fn prs(s: &crate::App, p: &opencode_ui::palette::Pal) -> El {
    let repos = opencode_lumo_board::code::repo_paths();
    let (picked, selected) = {
        let ui = s.kernel.slots.get(&LUMO_UI);
        (ui.prs_repo.clone(), ui.prs_selected)
    };
    let repo = if repos.iter().any(|r| r == &picked) { picked } else { repos.first().cloned().unwrap_or_default() };

    if repo.is_empty() {
        return col()
            .key("lumo-prs")
            .w_full()
            .h_full()
            .center()
            .gap(6.0)
            .child(text("Pull requests").font(UI_MED).color(p.text))
            .child(text("No repositories configured. Add one to repos.txt.").font(UI_SMALL).color(p.faint));
    }

    let list = opencode_lumo_board::prs::load(Path::new(&repo));
    let current = list
        .iter()
        .find(|pr| Some(pr.id) == selected)
        .or_else(|| list.iter().find(|pr| pr.status == Status::Open))
        .or_else(|| list.first())
        .cloned();
    let open = list.iter().filter(|pr| pr.status == Status::Open).count();
    let error = ACTION_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();

    let mut page = col()
        .key("lumo-prs")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(12.0)
        .child(header(p, &repo, list.len(), open))
        .child(repo_picker(p, &repos, &repo))
        .child(main_row(s, p, &repo, &list, current.as_ref(), error.as_deref()));

    // Only a repo with a GitHub remote gets the remote half; `gh` itself may still be missing,
    // which lands in `sync.error` and leaves the local half untouched.
    if let Some(slug) = github_for(&repo) {
        let sync = sync_for(&repo);
        page = page.child(github_section(p, &slug, &sync));
    }
    page
}

fn header(p: &Pal, repo: &str, total: usize, open: usize) -> El {
    let k = kit(p);
    let target = repo.to_string();
    let new = Button::new("New")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help("Create a local pull request")
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let branches = opencode_lumo_board::git::branches(Path::new(&target)).unwrap_or_default();
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            if ui.prs_new_source.is_empty() {
                ui.prs_new_source = branches.first().cloned().unwrap_or_default();
            }
            if ui.prs_new_target.is_empty() {
                ui.prs_new_target = branches
                    .iter()
                    .find(|b| matches!(b.as_str(), "main" | "master" | "dev"))
                    .cloned()
                    .or_else(|| branches.get(1).cloned())
                    .unwrap_or_default();
            }
            ui.prs_new = true;
            clear_error();
            tx.instant();
        })
        .build(k);
    row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text("Pull requests").role("heading").level(1).font(UI_MED).color(p.text))
        .child(text(repo_name(repo)).font(META).color(p.faint).truncate())
        .child(spacer())
        .child(text(format!("{open} open · {total} local")).font(META).color(p.faint))
        .child(new)
}

/// The phone's "New pull request" sheet, as the right pane: a source branch, a target branch, and
/// a title. Creates the local PR the Merge / Close controls then act on.
fn new_pr(s: &App, p: &Pal, repo: &str, _list: &[LocalPr]) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let branches = opencode_lumo_board::git::branches(Path::new(repo)).unwrap_or_default();
    let source = if branches.iter().any(|b| b == &ui.prs_new_source) { ui.prs_new_source.clone() } else { branches.first().cloned().unwrap_or_default() };
    let target = if branches.iter().any(|b| b == &ui.prs_new_target) && ui.prs_new_target != source {
        ui.prs_new_target.clone()
    } else {
        branches
            .iter()
            .find(|b| matches!(b.as_str(), "main" | "master" | "dev") && **b != source)
            .cloned()
            .or_else(|| branches.iter().find(|b| **b != source).cloned())
            .unwrap_or_default()
    };

    let mut sources = row().w_full().gap(4.0).scroll_x();
    for b in &branches {
        sources = sources.child(branch_chip(p, b, b == &source, true));
    }
    let mut targets = row().w_full().gap(4.0).scroll_x();
    for b in branches.iter().filter(|b| **b != source) {
        targets = targets.child(branch_chip(p, b, b == &target, false));
    }

    let title_field = TextInput::new(&ui.prs_new_title)
        .placeholder("Title")
        .label("Pull request title")
        .spellcheck(false)
        .width(None)
        .height(34.0)
        .plain()
        .on_edit(|s: &mut App| &mut s.kernel.slots.get_mut(&LUMO_UI).prs_new_title)
        .build(k);

    let can = !source.is_empty() && !target.is_empty() && source != target && !ui.prs_new_title.text.trim().is_empty();
    let create_repo = repo.to_string();
    let (create_source, create_target) = (source.clone(), target.clone());
    let create = Button::new("Create")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(!can)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let title = s.kernel.slots.get(&LUMO_UI).prs_new_title.text.trim().to_string();
            match opencode_lumo_board::prs::create(Path::new(&create_repo), &create_source, &create_target, &title) {
                Ok(pr) => {
                    let ui = s.kernel.slots.get_mut(&LUMO_UI);
                    ui.prs_new = false;
                    ui.prs_selected = Some(pr.id);
                    ui.prs_new_title = rune::TextEdit::default();
                    clear_error();
                    clear_diff();
                }
                Err(e) => set_error(e),
            }
            tx.instant();
        })
        .build(k);
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(|s: &mut App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).prs_new = false;
            tx.instant();
        })
        .build(k);

    col()
        .key("lumo-prs-new")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(text("New pull request").role("heading").level(1).font(UI_MED).color(p.text))
                .child(spacer())
                .child(cancel)
                .child(create),
        )
        .child(text("From").font(META).color(p.faint))
        .child(sources)
        .child(text("Into").font(META).color(p.faint))
        .child(targets)
        .child(text("Title").font(META).color(p.faint))
        .child(title_field)
        .child(text(format!("{source} → {target}")).font(META).color(if source == target { p.danger } else { p.faint }).truncate())
}

fn branch_chip(p: &Pal, branch: &str, on: bool, source: bool) -> El {
    let b = branch.to_string();
    text(branch.to_string())
        .font(META)
        .color(if on { p.text } else { p.muted })
        .px(8.0)
        .py(3.0)
        .radius(6.0)
        .fill(if on { p.row_active } else { p.layer1 })
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            if source {
                ui.prs_new_source = b.clone();
            } else {
                ui.prs_new_target = b.clone();
            }
            tx.instant();
        })
}

fn repo_picker(p: &Pal, repos: &[String], active: &str) -> El {
    let k = kit(p);
    let mut bar = row().key("lumo-prs-repos").w_full().center_y().gap(4.0).scroll_x();
    bar = bar.child(text("Repos").font(META).color(p.faint).mr(4.0));
    for path in repos {
        let on = path.as_str() == active;
        let target = path.clone();
        let mut button = Button::new(repo_name(path))
            .variant(if on { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
            .control_size(ControlSize::Small)
            .help(path.clone());
        if !on {
            button = button.on_press_tx(move |s: &mut App, tx: &mut Tx| {
                let ui = s.kernel.slots.get_mut(&LUMO_UI);
                ui.prs_repo = target.clone();
                ui.prs_selected = None;
                clear_error();
                clear_diff();
                tx.instant();
            });
        }
        bar = bar.child(button.build(k).key(format!("lumo-prs-repo-{path}")));
    }
    bar
}

fn main_row(s: &App, p: &Pal, repo: &str, list: &[LocalPr], current: Option<&LocalPr>, error: Option<&str>) -> El {
    let mut side = col()
        .key("lumo-prs-list")
        .w(LIST_W)
        .h_full()
        .min_h(0.0)
        .gap(2.0)
        .pr(12.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(12.0));
    side = side.child(text(format!("Local · {}", list.len())).font(META).color(p.faint).mb(4.0));
    if list.is_empty() {
        side = side.child(text("No local pull requests yet.").font(UI_SMALL).color(p.faint));
    }
    for pr in list {
        side = side.child(pr_row(p, pr, current.is_some_and(|cur| cur.id == pr.id)));
    }

    let creating = s.kernel.slots.get(&LUMO_UI).prs_new;
    let detail = if creating {
        new_pr(s, p, repo, list)
    } else {
        match current {
            Some(pr) => detail_pane(p, repo, pr, error),
            None => col()
                .key("lumo-prs-detail")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .center()
                .child(text("Select a pull request to see its diff.").font(UI_SMALL).color(p.faint)),
        }
    };

    row().w_full().grow(1.0).shrink().min_h(0.0).gap(12.0).child(side).child(detail)
}

fn pr_row(p: &Pal, pr: &LocalPr, active: bool) -> El {
    let id = pr.id;
    let status = pr.status;
    row()
        .key(format!("lumo-prs-row-{id}"))
        .role("button")
        .label(format!("#{id} {}", pr.title))
        .w_full()
        .min_h(44.0)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(if active { p.row_active } else { p.layer1 })
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).prs_selected = Some(id);
            clear_error();
            tx.instant();
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text(format!("#{id}")).font(META).color(p.faint))
                        .child(text(status.label()).font(META).color(status_color(p, status)))
                        .child(
                            text(pr.title.clone())
                                .font(TITLE)
                                .color(if active { p.text } else { p.muted })
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .truncate(),
                        ),
                )
                .child(text(format!("{} → {}", pr.source, pr.target)).font(META).color(p.faint).truncate()),
        )
}

fn detail_pane(p: &Pal, repo: &str, pr: &LocalPr, error: Option<&str>) -> El {
    let k = kit(p);
    let open = pr.status == Status::Open;
    let id = pr.id;

    let patch = diff_for(repo, pr);
    let diff = if patch.trim().is_empty() {
        col()
            .key("lumo-prs-diff")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .center()
            .child(text("No diff between the source and target branches.").font(UI_SMALL).color(p.faint))
    } else {
        diff_view(p, &patch)
    };

    let merge_repo = repo.to_string();
    let merge = Button::new("Merge")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(!open)
        .on_press_tx(move |_s: &mut App, tx: &mut Tx| {
            match opencode_lumo_board::prs::merge(Path::new(&merge_repo), id) {
                Ok(()) => {
                    clear_error();
                    clear_diff();
                }
                Err(e) => set_error(format!("Merge failed: {e}")),
            }
            tx.instant();
        })
        .build(k);

    let close_repo = repo.to_string();
    let close = Button::new("Close")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(!open)
        .on_press_tx(move |_s: &mut App, tx: &mut Tx| {
            match opencode_lumo_board::prs::set_status(Path::new(&close_repo), id, Status::Closed) {
                Ok(()) => {
                    clear_error();
                    clear_diff();
                }
                Err(e) => set_error(format!("Close failed: {e}")),
            }
            tx.instant();
        })
        .build(k);

    col()
        .key("lumo-prs-detail")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(text(format!("#{id}")).font(META).color(p.faint))
                        .child(text(pr.status.label()).font(META).color(status_color(p, pr.status)))
                        .child(spacer())
                        .child(text(format!("{} → {}", pr.source, pr.target)).font(META).color(p.faint).truncate()),
                )
                .child(text(pr.title.clone()).font(UI_MED).color(p.text).truncate()),
        )
        .child(diff)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(spacer())
                .child(merge)
                .child(close),
        )
        .children(error.map(|e| text(e).font(META).color(p.danger).truncate()))
}

fn diff_view(p: &Pal, patch: &str) -> El {
    let lines: Vec<String> = patch
        .lines()
        .take(DIFF_CAP)
        .map(|line| if line.is_empty() { " ".to_string() } else { line.to_string() })
        .collect();
    let cut = patch.lines().nth(DIFF_CAP).is_some();

    let mut body = col().key("lumo-prs-diff-lines").gap(0.0);
    for line in lines {
        let color = diff_color(p, &line);
        body = body.child(text(line).font(MONO).color(color));
    }
    if cut {
        body = body.child(text(format!("… diff truncated at {DIFF_CAP} lines")).font(META).color(p.faint));
    }

    col()
        .key("lumo-prs-diff")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll_xy()
        .scroll_fade(ScrollFade::strength(12.0))
        .fill(p.layer1)
        .radius(8.0)
        .border(1.0, p.border_muted)
        .px(12.0)
        .py(10.0)
        .child(body)
}

fn diff_color(p: &Pal, line: &str) -> rune::Color {
    if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") || line.starts_with("index ") {
        p.faint
    } else if line.starts_with('+') {
        p.diff_add
    } else if line.starts_with('-') {
        p.diff_del
    } else if line.starts_with("@@") {
        p.info
    } else {
        p.muted
    }
}

fn github_section(p: &Pal, slug: &str, sync: &Sync) -> El {
    let summary = if sync.error.is_some() {
        "unavailable".to_string()
    } else {
        format!("{} PRs · {} issues", sync.prs.len(), sync.issues.len())
    };
    let mut section = col().key("lumo-prs-github").w_full().max_h(GITHUB_H).shrink().min_h(0.0).gap(4.0).child(
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(text("GitHub").font(TITLE).color(p.text))
            .child(text(slug.to_string()).font(META).color(p.faint).truncate())
            .child(spacer())
            .child(text(summary).font(META).color(p.faint)),
    );
    if let Some(err) = sync.error.as_ref() {
        section = section.child(text(err.clone()).font(META).color(p.danger).truncate());
    } else {
        section = section.child(
            row()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .gap(24.0)
                .child(remote_list(p, "Pull requests", "lumo-prs-gh-prs", &sync.prs))
                .child(remote_list(p, "Issues", "lumo-prs-gh-issues", &sync.issues)),
        );
    }
    section
}

fn remote_list(p: &Pal, heading: &str, key: &str, items: &[Remote]) -> El {
    let mut list = col().key(key).grow(1.0).shrink().min_w(0.0).min_h(0.0).gap(1.0);
    list = list.child(text(format!("{heading} · {}", items.len())).font(META).color(p.faint).mb(2.0));
    if items.is_empty() {
        list = list.child(text("Nothing here.").font(META).color(p.faint));
    }
    for item in items.iter().take(10) {
        list = list.child(
            row()
                .key(format!("{key}-{}", item.number))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(format!("#{}", item.number)).font(META).color(p.faint))
                .child(text(item.state.clone()).font(META).color(remote_state_color(p, &item.state)))
                .child(text(item.title.clone()).font(META).color(p.muted).grow(1.0).shrink().min_w(0.0).truncate())
                .child(text(format!("@{}", item.author)).font(META).color(p.icon_faint).truncate()),
        );
    }
    list
}

fn remote_state_color(p: &Pal, state: &str) -> rune::Color {
    match state.to_ascii_uppercase().as_str() {
        "OPEN" => p.success,
        "MERGED" => p.accent,
        "CLOSED" => p.danger,
        _ => p.faint,
    }
}

fn status_color(p: &Pal, status: Status) -> rune::Color {
    match status {
        Status::Open => p.accent,
        Status::Merged => p.success,
        Status::Closed => p.faint,
    }
}

/// `owner/name` for the repo, cached for a minute so a repo without a GitHub remote does not
/// spawn `git` once a frame.
fn github_for(repo: &str) -> Option<String> {
    let mut guard = GITHUB.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at_repo, at, slug)) = guard.as_ref() {
        if at_repo.as_str() == repo && at.elapsed() < GITHUB_TTL {
            return slug.clone();
        }
    }
    let slug = opencode_lumo_board::remote::github_of(Path::new(repo));
    *guard = Some((repo.to_string(), Instant::now(), slug.clone()));
    slug
}

/// The repo's GitHub PRs and issues, refreshed at most once a minute. Called only after
/// [`github_for`] found a remote, so a repo without one never shells out to `gh`.
fn sync_for(repo: &str) -> Sync {
    let mut guard = SYNC.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at_repo, at, sync)) = guard.as_ref() {
        if at_repo.as_str() == repo && at.elapsed() < SYNC_TTL {
            return sync.clone();
        }
    }
    let sync = opencode_lumo_board::remote::sync(Path::new(repo));
    *guard = Some((repo.to_string(), Instant::now(), sync.clone()));
    sync
}

/// The selected PR's patch, cached for two seconds and keyed by repo and id.
fn diff_for(repo: &str, pr: &LocalPr) -> String {
    let key = format!("{repo}#{}", pr.id);
    let mut guard = DIFF.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at_key, at, patch)) = guard.as_ref() {
        if at_key == &key && at.elapsed() < DIFF_TTL {
            return patch.clone();
        }
    }
    let patch = opencode_lumo_board::git::range_patch(Path::new(repo), &pr.target, &pr.source);
    *guard = Some((key, Instant::now(), patch.clone()));
    patch
}

fn clear_diff() {
    *DIFF.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn set_error(message: String) {
    *ACTION_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
}

fn clear_error() {
    *ACTION_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn repo_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}
