# DEV.md

Read this before touching code. It is the short version of what we are building and the one
rule that matters. Long form: `AGENTS.md`, `ARCHITECTURE.md`, `docs/lumo/PLAN.md`.

## What this repo is

Our fork of `anomalyco/opencode-rune` — OpenCode Desktop, written in Rust on Rune. Upstream
(OpenCode team) keeps shipping; we do not own their code and never will.

## What we build

Our own software-engineering product on top of it: agents, sessions, PRs, code/worktrees,
terminal, browser, chat — everything the app already has, shaped for SWE work — plus the
iPhone app in `ios/`. We reuse upstream features; we do not rewrite them.

## The one hard requirement

Upstream updates must merge into our branch, and **~90% of merges must land with zero
conflicts**. So our work is a separate layer on top of their code, not edits inside it.

## Where our code lives

| What | Where |
| --- | --- |
| UI, dialogs, commands, pages | `plugins/<id>/` (JS, hot-reloaded, zero Rust edits) |
| Real feature logic | `features/<id>/` (own crate, no cross-feature deps) |
| Reusable engine | `crates/<id>/` |
| iPhone | `ios/` |
| Docs, checks | `docs/`, `qa/` (no tests in the Rust workspace — upstream rule) |

A new screen is a new folder, not a patch to an existing screen.

## What we may touch upstream

Wiring only, additive, one line each: a workspace member in root `Cargo.toml`, one `Route`
variant or nav entry, one registration line in `Feature::register`, one command slot, one
i18n key row. Never move, rename or restructure upstream code; never change existing
behaviour. If a diff to an upstream-owned file is longer than a few lines, the code is in
the wrong place.

## Build loop

- Iterate: `cargo build --profile dev-fast -p opencode-desktop --no-default-features --features knobs`
  (~15 min the first time, then about a minute per change), or `scripts/dev-fast.sh` to launch
  with `--live --plugin-hot`. Frontier edits land in a plugin, where they need no rebuild at all.
- Release: `cargo build --release -p opencode-desktop` is fat LTO at `codegen-units = 1` —
  upstream's own note says 25–60 min. Use it only for a cut, never while iterating.
- Install (no sudo): `/tmp/opencode/install-swe.sh` copies the binary to `~/.local/bin/opencode-rune-swe`
  with an "OpenCode (Rune) SWE" menu entry.

## Merge protocol

- `origin` = our fork (`santhoshkammari/opencode-rune-swe`), `upstream` = `anomalyco/opencode-rune`.
- Start every slice from a fresh `git fetch upstream && git merge upstream/dev`.
- Our layer stays on top; upstream files stay theirs.
- A conflict inside our layer is ours to fix. A conflict inside their code means we edited
  too much — move that code into our layer instead.
- Commits: `swe(<area>): <what>`, one logical change each, no AI attribution.
- Guardrails before pushing: `scripts/guardrails.sh`.

## Our patch surface (keep it this small)

On top of `upstream/dev` we edit no upstream file except these, and only by adding:

| File | What we add |
| --- | --- |
| `apps/desktop/src/shell/nav/route.rs` | our page variants (`Route::Channels`, `LumoHome`, `Kiwi`, …) |
| `apps/desktop/src/shell/navigation/list.rs` | the 3 Lumo buttons in the action column |
| `apps/desktop/src/shell/navigation/source.rs` | the route → sidebar-selection arm |
| `apps/desktop/src/shell/view/titlebar.rs` | one nav button (top tabs) |
| `apps/desktop/src/shell/view/sidebar.rs` | the same three rows in the side-tabs sidebar |
| `apps/desktop/src/shell/view/mod.rs`, `kernel.rs`, `app.rs`, `lib.rs` | one dispatch / registration line |
| root `Cargo.toml` | our workspace members |

Everything else is ours: `features/`, `apps/desktop/src/shell/view/lumo/`, `apps/desktop/src/lumo/`,
`crates/opencode-lumo*`, `plugins/lumo-board/`, `ios/`, `qa/`.

A new page is a new file under `view/lumo/`, never a rewrite of a core screen. When a merge
wants to touch the same lines as us in an upstream file, prefer moving our code out of that
file over hand-resolving the conflict again.

## Merge log

- 5 Dec 2026 — merged `upstream/dev` (129 commits). Two conflicts, both in navigation
  (`list.rs`, `source.rs`), because upstream rewrote the nav this cycle. Resolved by re-adding
  our 3 buttons over the new action column and moving our selection arm to `source.rs`.
