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

## Merge protocol

- `origin` = our fork (`santhoshkammari/opencode-rune-swe`), `upstream` = `anomalyco/opencode-rune`.
- Start every slice from a fresh `git fetch upstream && git merge upstream/dev`.
- Our layer stays on top; upstream files stay theirs.
- A conflict inside our layer is ours to fix. A conflict inside their code means we edited
  too much — move that code into our layer instead.
- Commits: `swe(<area>): <what>`, one logical change each, no AI attribution.
- Guardrails before pushing: `scripts/guardrails.sh`.

## Known hotspots (clean these up as we touch them)

- `apps/desktop/src/shell/navigation/{list,view_model}.rs` — the sidebar port edited these, so
  merging `upstream/dev` conflicts there today (checked 5 Dec 2026 with `git merge-tree`).
  A sidebar entry should be a registration in our layer, not an edit to their nav files.
