//! Lumo's Code page (`docs/lumo/PLAN.md` §1.3): the repos from `repos.txt`, the selected repo's
//! worktrees, the selected tree's changes, and the selected change's diff with the git actions
//! the board's `git` module already implements. Every read is a cheap CLI call and every failure
//! is drawn as an empty state, never a panic.

use std::path::{Path, PathBuf};

use opencode_ui::palette::{Pal, kit};
use rune::{El, TextStyle, Tx, col, row, spacer, text};
use rune_kit::{ButtonVariant, ControlSize, TextInput};

use crate::lumo::LUMO_UI;
use crate::view::{UI_MED, UI_SMALL};

const REPO_W: f32 = 232.0;
const CHANGE_W: f32 = 264.0;
const ROW_H: f32 = 34.0;
const TITLE: TextStyle = TextStyle::new(13.0, 520.0).lh(18.0);
const META: TextStyle = TextStyle::new(11.0, 440.0).lh(15.0);
const CODE: TextStyle = TextStyle::new(11.0, 440.0).mono().lh(15.0);
const DIFF: TextStyle = TextStyle::new(12.0, 430.0).mono().lh(17.0);
/// The diff is drawn line by line; past this it says how much it left out.
const DIFF_LINES: usize = 400;

pub(crate) fn code(s: &crate::App, p: &opencode_ui::palette::Pal) -> El {
    let k = kit(p);
    let ui = s.kernel.slots.get(&LUMO_UI);
    let (sel_repo, sel_tree, sel_path) = (ui.code_repo.clone(), ui.code_tree.clone(), ui.code_path.clone());

    let repos = opencode_lumo_board::code::repo_paths();
    let repo = match repos.iter().find(|r| **r == sel_repo) {
        Some(found) => PathBuf::from(found.as_str()),
        None => repos.first().map(|r| PathBuf::from(r.as_str())).unwrap_or_default(),
    };
    let repo_name = name_of(&repo);

    let trees = opencode_lumo_board::git::worktrees(&repo).unwrap_or_default();
    let tree = trees
        .iter()
        .map(|w| w.path.clone())
        .find(|w| w.as_path() == Path::new(sel_tree.as_str()))
        .unwrap_or_else(|| repo.clone());
    let tree_label = name_of(&tree);

    let changes = opencode_lumo_board::git::changes(&tree).unwrap_or_default();
    let selected = changes.iter().find(|c| c.path == sel_path).cloned();
    let patch = selected
        .as_ref()
        .map(|c| opencode_lumo_board::git::file_patch(&tree, c))
        .unwrap_or_default();

    // ---- left: repos, then the selected repo's worktrees --------------------------------
    let mut left_rows = col().w_full().gap(2.0);
    left_rows = left_rows.child(section(p, "Repos"));
    if repos.is_empty() {
        left_rows = left_rows.child(text("No repos in ~/.lumo/repos.txt").font(META).color(p.faint));
    }
    for path in &repos {
        left_rows = left_rows.child(repo_row(p, path, Path::new(path) == repo.as_path()));
    }
    left_rows = left_rows.child(section(p, "Worktrees"));
    let shown_trees: Vec<_> = trees.iter().filter(|w| !w.bare).collect();
    if shown_trees.is_empty() {
        left_rows = left_rows.child(text("No worktrees.").font(META).color(p.faint));
    }
    for wt in shown_trees {
        left_rows = left_rows.child(tree_row(p, wt, wt.path == tree));
    }
    let left = col()
        .w(REPO_W)
        .h_full()
        .min_h(0.0)
        .gap(2.0)
        .pr(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(text("Code").role("heading").level(1).font(UI_MED).color(p.text))
                .child(spacer())
                .child(text(format!("{} trees", trees.iter().filter(|w| !w.bare).count())).font(META).color(p.faint)),
        )
        .child(scroll(p, "lumo-code-repos", left_rows));

    // ---- middle: the selected tree's changes --------------------------------------------
    let mut change_rows = col().w_full().gap(1.0);
    if changes.is_empty() {
        change_rows = change_rows.child(text("No changes.").font(META).color(p.faint));
    }
    for (i, change) in changes.iter().enumerate() {
        change_rows = change_rows.child(change_row(p, change, selected.as_ref().is_some_and(|c| c.path == change.path), i));
    }
    let mid = col()
        .w(CHANGE_W)
        .h_full()
        .min_h(0.0)
        .gap(2.0)
        .pr(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(text("Changes").font(TITLE).color(p.text))
                .child(spacer())
                .child(text(tree_label.clone()).font(META).color(p.faint).truncate()),
        )
        .child(scroll(p, "lumo-code-changes", change_rows));

    // ---- right: diff or the commit log, stage/unstage, commit, pull/push ----------------
    let path = selected.as_ref().map(|c| c.path.clone()).unwrap_or_default();
    let mode = {
        let m = s.kernel.slots.get(&LUMO_UI).code_mode.clone();
        if m == "commits" { "commits" } else { "diff" }
    };
    let head = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            text(if mode == "commits" { "Commits".to_string() } else if path.is_empty() { "Diff".to_string() } else { path.clone() })
                .font(TITLE)
                .color(p.text)
                .truncate(),
        )
        .child(spacer())
        .child(mode_chip(p, "Diff", mode == "diff"))
        .child(mode_chip(p, "Commits", mode == "commits"))
        .child(text(repo_name).font(META).color(p.faint).truncate());

    let tree_str = tree.to_string_lossy().to_string();
    let ready = !tree.as_os_str().is_empty();

    let stage_path = selected.as_ref().map(|c| c.path.clone());
    let unstage_path = stage_path.clone();
    let mut actions = row().w_full().gap(8.0).center_y();
    actions = actions.child(
        action("Stage", ButtonVariant::Neutral)
            .disabled(stage_path.is_none())
            .on_press_tx({
                let tree = tree_str.clone();
                let path = stage_path.clone();
                move |_s: &mut crate::App, tx: &mut Tx| {
                    if let Some(path) = path.clone() {
                        let _ = opencode_lumo_board::git::stage(Path::new(&tree), &path);
                        tx.instant();
                    }
                }
            })
            .build(k),
    );
    actions = actions.child(
        action("Unstage", ButtonVariant::Ghost)
            .disabled(unstage_path.is_none())
            .on_press_tx({
                let tree = tree_str.clone();
                let path = unstage_path;
                move |_s: &mut crate::App, tx: &mut Tx| {
                    if let Some(path) = path.clone() {
                        let _ = opencode_lumo_board::git::unstage(Path::new(&tree), &path);
                        tx.instant();
                    }
                }
            })
            .build(k),
    );
    actions = actions.child(spacer());
    actions = actions.child(
        action("Pull", ButtonVariant::Ghost)
            .disabled(!ready)
            .on_press_tx({
                let tree = tree_str.clone();
                move |_s: &mut crate::App, tx: &mut Tx| {
                    let _ = opencode_lumo_board::git::pull(Path::new(&tree));
                    tx.instant();
                }
            })
            .build(k),
    );
    actions = actions.child(
        action("Push", ButtonVariant::Ghost)
            .disabled(!ready)
            .on_press_tx({
                let tree = tree_str.clone();
                move |_s: &mut crate::App, tx: &mut Tx| {
                    let _ = opencode_lumo_board::git::push(Path::new(&tree));
                    tx.instant();
                }
            })
            .build(k),
    );

    let mut diff = col().key("lumo-code-body").w_full().gap(0.0);
    if mode == "commits" {
        let commits = opencode_lumo_board::git::log(&tree, 40).unwrap_or_default();
        if commits.is_empty() {
            diff = diff.child(text("No commits yet.").font(UI_SMALL).color(p.faint));
        }
        for commit in &commits {
            diff = diff.child(commit_row(p, commit));
        }
    } else if path.is_empty() {
        diff = diff.child(text("Select a changed file.").font(UI_SMALL).color(p.faint));
    } else if patch.trim().is_empty() {
        diff = diff.child(text("No diff for this file.").font(UI_SMALL).color(p.faint));
    } else {
        for (i, line) in patch.lines().take(DIFF_LINES).enumerate() {
            diff = diff.child(diff_line(p, i, line));
        }
        let total = patch.lines().count();
        if total > DIFF_LINES {
            diff = diff.child(text(format!("… {} more lines", total - DIFF_LINES)).font(META).color(p.faint).py(4.0));
        }
    }

    let ui = s.kernel.slots.get(&LUMO_UI);
    let can_commit = !ui.code_message.text.trim().is_empty();
    let field = TextInput::new(&ui.code_message)
        .placeholder("Commit message")
        .label("Commit message")
        .spellcheck(false)
        .width(None)
        .height(34.0)
        .plain()
        .on_edit(|s: &mut crate::App| &mut s.kernel.slots.get_mut(&LUMO_UI).code_message)
        .build(k);
    let commit = {
        let tree = tree_str.clone();
        action("Commit", ButtonVariant::Contrast)
            .disabled(!can_commit || !ready)
            .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
                let message = s.kernel.slots.get(&LUMO_UI).code_message.text.trim().to_string();
                if message.is_empty() {
                    return;
                }
                if opencode_lumo_board::git::commit(Path::new(&tree), &message).is_ok() {
                    s.kernel.slots.get_mut(&LUMO_UI).code_message = rune::TextEdit::default();
                }
                tx.instant();
            })
            .build(k)
    };
    let commit_row = row().key("lumo-code-commit").w_full().gap(8.0).center_y().child(field).child(commit);

    let right = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(head)
        .child(actions)
        .child(scroller(
            p,
            "lumo-code-diff-scroll",
            diff,
            col().w_full().grow(1.0).shrink().min_h(0.0).scroll_fade(rune::ScrollFade::strength(16.0)),
        ))
        .child(commit_row);

    row()
        .key("lumo-code")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .pt(24.0)
        .pb(24.0)
        .gap(12.0)
        .child(left)
        .child(mid)
        .child(right)
}

fn name_of(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        return "No repo".to_string();
    }
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// A right-pane tab: the diff, or the commit log.
fn mode_chip(p: &Pal, label: &'static str, on: bool) -> El {
    let key = if label == "Commits" { "commits" } else { "diff" };
    text(label)
        .font(META)
        .color(if on { p.text } else { p.faint })
        .px(6.0)
        .py(2.0)
        .radius(6.0)
        .fill(if on { p.row_active } else { p.layer1 })
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).code_mode = key.to_string();
            tx.instant();
        })
}

/// One commit: its subject, then the short sha, author and how long ago.
fn commit_row(p: &Pal, commit: &opencode_lumo_board::git::Commit) -> El {
    let sha: String = commit.sha.chars().take(8).collect();
    col()
        .key(format!("lumo-commit-{sha}").leak())
        .w_full()
        .gap(2.0)
        .py(6.0)
        .child(text(commit.subject.clone()).font(TITLE).color(p.text).truncate())
        .child(
            row()
                .gap(8.0)
                .child(text(sha).font(CODE).color(p.faint))
                .child(text(commit.author.clone()).font(META).color(p.faint).truncate())
                .child(spacer())
                .child(text(commit.when.clone()).font(META).color(p.faint)),
        )
}

fn section(p: &Pal, label: &'static str) -> El {
    text(label).font(META).color(p.faint)
}

fn scroll(p: &Pal, key: &str, content: El) -> El {
    scroller(p, key, content, col().w_full().grow(1.0).shrink().min_h(0.0))
}

fn scroller(p: &Pal, key: &str, content: El, viewport: El) -> El {
    session_view::scroller::scroller(key).build::<crate::App>(p, viewport, content)
}

fn repo_row(p: &Pal, path: &str, active: bool) -> El {
    let target = path.to_string();
    let fill = if active { p.row_active } else { p.layer1 };
    row()
        .key(format!("lumo-code-repo-{path}"))
        .role("button")
        .w_full()
        .min_h(ROW_H)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            ui.code_repo = target.clone();
            ui.code_tree.clear();
            ui.code_path.clear();
            tx.instant();
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(text(name_of(Path::new(path))).font(TITLE).color(if active { p.text } else { p.muted }).truncate())
                .child(text(path.to_string()).font(META).color(p.faint).truncate()),
        )
}

fn tree_row(p: &Pal, wt: &opencode_lumo_board::git::Worktree, active: bool) -> El {
    let target = wt.path.to_string_lossy().to_string();
    let branch = wt.branch.clone().unwrap_or_else(|| "(detached)".to_string());
    let head = wt.head.clone();
    let dirty = wt.dirty;
    let fill = if active { p.row_active } else { p.layer1 };
    row()
        .key(format!("lumo-code-tree-{target}"))
        .role("button")
        .w_full()
        .min_h(ROW_H)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
            let ui = s.kernel.slots.get_mut(&LUMO_UI);
            ui.code_tree = target.clone();
            ui.code_path.clear();
            tx.instant();
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(text(branch).font(TITLE).color(if active { p.text } else { p.muted }).truncate())
                .child(text(head).font(CODE).color(p.faint)),
        )
        .child(if dirty > 0 { text(format!("{dirty} changed")).font(META).color(p.accent) } else { text("clean").font(META).color(p.faint) })
}

fn change_row(p: &Pal, change: &opencode_lumo_board::git::Change, active: bool, i: usize) -> El {
    let target = change.path.clone();
    let fill = if active { p.row_active } else { p.layer1 };
    let ink = if change.code == "??" { p.faint } else { p.muted };
    row()
        .key(format!("lumo-code-change-{i}"))
        .role("button")
        .w_full()
        .min_h(30.0)
        .px(10.0)
        .py(5.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(p.hover)
        .press(p.pressed)
        .on_press_tx(move |s: &mut crate::App, tx: &mut Tx| {
            s.kernel.slots.get_mut(&LUMO_UI).code_path = target.clone();
            tx.instant();
        })
        .child(text(change.code.clone()).font(CODE).color(ink))
        .child(text(change.path.clone()).font(TITLE).color(if active { p.text } else { p.muted }).truncate())
}

fn diff_line(p: &Pal, i: usize, line: &str) -> El {
    let (ink, fill) = if line.starts_with("+++") || line.starts_with("---") {
        (p.faint, None)
    } else if line.starts_with('+') {
        (p.diff_add, Some(p.diff.add_line))
    } else if line.starts_with('-') {
        (p.diff_del, Some(p.diff.del_line))
    } else if line.starts_with("@@") {
        (p.accent, None)
    } else if line.starts_with("diff ") || line.starts_with("index ") || line.starts_with("new file") || line.starts_with("deleted file") {
        (p.faint, None)
    } else {
        (p.muted, None)
    };
    let shown = if line.is_empty() { " " } else { line };
    let row = row()
        .key(format!("lumo-code-line-{i}"))
        .w_full()
        .min_h(17.0)
        .items_start()
        .child(text(shown.to_string()).font(DIFF).color(ink).wrap_anywhere().grow(1.0).min_w(0.0));
    match fill {
        Some(f) => row.fill(f),
        None => row,
    }
}

fn action(label: &str, variant: ButtonVariant) -> rune_kit::Button {
    opencode_ui::widgets::button(label, variant).control_size(ControlSize::Small)
}
