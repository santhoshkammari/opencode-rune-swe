# Lumo × OpenCode (Rune) — Port Plan

Status: **active**. Owner: @kiwi. Tracking channel: `#oc-rune-lumo`.
Source of features: `santhoshkammari/lumo-rune` (the Lumo desktop + iPhone app).
Target: `santhoshkammari/opencode-rune` (fork of `anomalyco/opencode-rune`), branch `dev`.

Goal: one app. OpenCode (Rune)'s existing chat, tabs, sessions, settings, plugins, terminal,
browser and build stay exactly as they are. Lumo's board (channels, DMs, agents, Kiwi),
Lumo's Home grid and Lumo's iPhone app are added on top.

---

## 0. Hard rules (non-negotiable)

1. **Do not move, rename or restructure existing OpenCode (Rune) code.** New behaviour lives in
   new crates/features/files. Edits to existing files are additive and as small as possible
   (one `Route` variant, one nav button, one wiring line in `Feature::register`).
2. **Existing chat stays.** Session view, composer, timeline, tabs, worktrees, terminal,
   browser, settings, plugins, i18n: no visual or behavioural change unless a task says so.
3. **Rune is the only UI language.** No HTML/JS UI. Every Lumo screen is built with
   `rune`/`opencode-ui` elements (`el`, `col`, `row`, `text`), the design-system palette,
   the existing font scales and the cursor rules from `AGENTS.md`.
4. **All Rust code must pass guardrails** (`scripts/guardrails.sh`): no tests inside the Rust
   workspace, ≤800 lines per hand-written file, crate layering, dialog sizes, i18n keys.
5. **Tests live outside the Rust workspace** in `qa/` (shell + Python + HTTP smoke), so the
   "zero automated tests" rule keeps passing.
6. **One logical change per commit.** Many small commits. No Claude co-author trailer.
   Commit format: `lumo(<area>): <what>` — e.g. `lumo(board): add channels table`.
7. **Work happens in git worktrees**, one per slice, branched from `dev`:
   `/home/ng6309/datascience/santhosh/worktrees/oc-lumo-<slice>`.
   Each slice merges back to `dev` only when its QA checklist is green.
8. **Data stays compatible.** Board DB is `~/.lumo/board.db` (same schema as Lumo), so the
   iPhone app and the desktop see the same data. `LUMO_WORKSPACE` / `BOARD_DB` overrides kept.

---

## 1. Feature inventory (high level)

Copied from `lumo-rune` — classify every one as **port**, **reuse**, or **leave**.

### 1.1 Board server + tools (Phase 1 — first)

| Lumo source | What it is | Decision |
|---|---|---|
| `src/serve/mod.rs` | HTTP server on `:7744`, bearer token, `--remote` OpenTunnel, routing | **Port** as `crates/opencode-lumo-board` + `serve` command in the new feature |
| `src/serve/board.rs` | channels, DMs, messages, members, working state, rewrite | **Port** |
| `src/serve/agents.rs` | OpenCode agent + model catalog for the phone | **Port** |
| `src/serve/home.rs` | Dash tasks, Lumo chat, skills/usage/settings endpoints | **Port** (home slice may trim) |
| `src/serve/automations.rs` | Automation list/pause/resume/delete API | **Port** |
| `src/serve/code.rs` | repos, worktrees, branches, diffs, commits, PRs, talk | **Port** (reuse `git`/`gh` calls) |
| `src/serve/media.rs` | upload/download/*page* files, images, PDFs | **Port** |
| `src/serve/notify.rs` | notification polling | **Port** |
| `src/work.rs` | board storage, turns, targets, steering, `load_board`, `Setting` keys | **Port** into `crates/opencode-lumo-board::store` (+ `turn`) |
| `src/agents.rs` | agent session lifecycle, OpenCode server calls, models, prompts | **Port** into `crates/opencode-lumo-board::agents` |
| `plugins/board-tools/index.js` | Psychoscript plugin exposing `lumo_ls`, `lumo_read_channel`, `lumo_ask`, `lumo_post_channel`, `lumo_create_agent`, `lumo_update_agent`, `lumo_export_channel` | **Port** as `plugins/lumo-board/` (CommonJS, matches `plugins/opencode.d.ts`) |
| `board.db` schema | `members, channels, channel_members, messages, reactions, reads, agent_sessions, settings` | **Same schema**, created on first run |

### 1.2 Shell / navigation (Phase 2)

| Lumo source | What it is | Decision |
|---|---|---|
| `src/home_view.rs` | Lumo Home: 4×4 grid of cards (unreads, channels, agents, PRs, tasks, usage…), channel list | **Port** as new Home (Phase 2/3) |
| `src/space_view.rs`, `src/space.rs` | channel/DM screen: transcript, composer, mentions, working state | **Port** |
| `src/agents_view.rs` | Agents list + live status + transcript | **Port** (or reuse OpenCode session view where it is already better) |
| `src/chat.rs`, `src/convo.rs`, `src/rich.rs`, `src/mentions.rs`, `src/suggest.rs` | chat transcript, rich text, mentions, autocomplete | **Port** the board-specific parts; do not fork OpenCode's session view |
| `src/session_chips.rs`, `src/session.rs` | agent session chips | **Port** |
| `src/dash.rs` | Dash tasks screen | **Port** |
| `src/git.rs`, `src/work.rs` | Code screen: worktrees, changes, stage, commit, pull/push | **Port**; prefer existing `features/*` where they already do it |
| `src/prs.rs` | local + GitHub PRs and issues | **Port** |
| `src/pages/page.rs`, `src/media.rs`, `src/reply_image.rs` | inline pages (`.html`/`.svg`/PDF), images, attachments | **Port** |
| `src/palette.rs`, `src/theme.rs` | command palette, Lumo theme tokens | **Port** palette entries; **reuse** OpenCode theme |
| `src/projects.rs`, `src/launcher.rs` | project/agent launcher | **Port** only what the grid needs |
| `src/fuel.rs`, `src/providers.rs` | usage/fuel | **Port** (optional, behind a card) |
| `src/remote.rs`, `src/access.rs` | remote access + token | **Port** with board server |
| `src/uploads.rs`, `src/dropzone.rs` | file uploads + drag/drop | **Reuse** OpenCode composer attachments; add board upload endpoint |

### 1.3 Sidebar (Phase 2)

Add to the Sessions-mode nav list (`apps/desktop/src/shell/navigation/list.rs`) and the
project sidebar (`shell/view/sidebar.rs`):

- **Channels** — opens the channel list; unread badge.
- **Home** — the new Lumo Home grid (4×4 cards).
- **Kiwi** — opens the default-helper agent DM (`dm-kiwi`), same session view as chat.

OpenCode's existing **Home** becomes **Other** (label only; route + content untouched).
Existing nav entries (New, Search, Automations, Settings) keep their order and keys.

### 1.4 Home grid (Phase 3)

New `apps/desktop/src/shell/view/home_lumo/` (leaves `home.rs` untouched):

- 4×4 grid of cards, each own widget, each fully functional:
  1. Unread messages · 2. Channels · 3. DMs · 4. Agents working
  5. Agents unread · 6. Dash tasks (today) · 7. Worktrees · 8. Open PRs
  9. Recent sessions · 10. Usage (tokens/cost) · 11. Fuel · 12. Skills
  13. Automations · 14. Lumo chat · 15. Quick actions · 16. Workspace/system
- Every card has: title, live count, loading/empty/error state, click-through route.
- Grid is responsive: 4 columns ≥1200 px, 2 columns ≥760 px, 1 column below.
- Backed by board API + OpenCode sessions, not hard-coded numbers.

### 1.5 iPhone app (Phase 4)

Copy `lumo-rune/ios/` **as-is** into `opencode-rune/ios/` (SwiftUI + LumoLogic + scripts).
Only change: the workspace/URL config points at the ported board server. Build with xtool as
before (`ios/scripts/build.sh`); smoke test `ios/scripts/smoke_api.py` against the new server.
No redesign, no new screens.

---

## 2. Phases, slices, worktrees

Each slice = one worktree, one branch `lumo/<slice>`, one merge commit (squash-free, keep
history) back to `dev`. Every slice ends with: `cargo check`, `cargo build`, `scripts/guardrails.sh`,
`qa/run.sh <slice>`, then merge.

### Phase 0 — Baseline (branch `lumo/baseline`)
- Record `git rev-parse HEAD`, `cargo build` result, binary size, guardrails output.
- Add `qa/` skeleton: `qa/run.sh`, `qa/lib.sh`, `qa/smoke_board.py`.
- Commit: `lumo(qa): baseline harness`.

### Phase 1 — Board server (branch `lumo/board`)
1. `crates/opencode-lumo-board` — schema + store (channels, DMs, members, messages, reads,
   reactions, settings) with the `board.db` schema copied verbatim.
2. `crates/opencode-lumo-board::turn` — `targets`, `deliver_live`, `start_turns`,
   `turn_busy`, steering/queue, `TalkLock` dedup.
3. `crates/opencode-lumo-board::server` — HTTP router + token auth (`serve` command).
4. `features/lumo-board` — lifecycle: start/stop server, token file, port, health.
5. `plugins/lumo-board/` — the seven `lumo_*` tools (CommonJS, typed by `plugins/opencode.d.ts`).
6. Endpoints: `/api/channels`, `/api/members`, `/api/dms`, messages, working, rewrite,
   `/api/catalog`, `/api/tasks`, `/api/automations`, `/api/repos|worktrees|changes|diff|commit|push|prs`,
   `/api/media`, `/api/notify`.
7. Reuse `~/.lumo/board.db`; migrate nothing; if absent, create.

QA: `qa/smoke_board.py` — create channel, post as human, list, DM, create agent, export.
Acceptance: iPhone API surface answers; two agents can chat through the board tools.

### Phase 2 — Sidebar (branch `lumo/sidebar`)
- New `Route::Channels`, `Route::LumoHome`, `Route::Kiwi` (additive).
- New nav buttons + unread badges; existing keys untouched.
- Existing Home label → `Other` (i18n key, both locales).
- Kiwi opens `dm-kiwi` in the normal session view.
QA: `qa/smoke_nav.sh` (grep-level) + manual scene screenshots via `--scene`.

### Phase 3 — Home grid (branch `lumo/home`)
- `home_lumo/` with 16 cards, one file each (≤200 lines).
- Card registry + grid layout + empty/error states.
- Wire counts to board + session store.
- Rename old home entry only; no rewrite of `home.rs`.
QA: `--scene lumo-home` renders 16 cards; each click routes correctly.

### Phase 4 — Feature port (branches `lumo/channels`, `lumo/agents`, `lumo/dash`,
`lumo/code`, `lumo/prs`, `lumo/pages`, `lumo/automations`, `lumo/usage`, `lumo/chat`)
Each branch is independent and merges after its own QA. Reuse OpenCode features where they
already exist (`features/projects`, `surfaces/review`, `surfaces/automations`); only add Lumo's
board-specific glue.

### Phase 5 — iOS (branch `lumo/ios`)
- Copy the tree, adjust config/host, run `ios/scripts/build.sh`, `smoke_api.py`.
- Acceptance: app builds, connects, all tabs render, dictation builds.

### Phase 6 — Review + release (branch `lumo/review`)
- Three reviewers (`pr1`, `pr2`, `pr3`) read the full diff: regressions, security, API,
  guardrails, file size, cursor allow-list.
- Full `cargo build --release`, `scripts/clippy.sh`, `scripts/guardrails.sh`, web check,
  iOS build. Fix loop until all green.
- Tag `lumo-v0.1.0`.

---

## 3. Test strategy (`qa/`)

| Suite | Tool | What it proves |
|---|---|---|
| `qa/smoke_board.py` | Python + HTTP | channels/DMs/messages/members/working/rewrite |
| `qa/smoke_agents.py` | Python + HTTP | catalog, create agent, session start, steer/queue |
| `qa/smoke_code.py` | Python + HTTP + temp git repo | worktrees, changes, diff, commit, push (local bare) |
| `qa/smoke_media.py` | Python | upload, download, page, PDF |
| `qa/smoke_nav.sh` | shell/grep + `--scene` | routes, nav keys, i18n keys, file sizes |
| `qa/run.sh <slice>` | orchestrator | runs the suites for a slice, prints PASS/FAIL |
| `scripts/guardrails.sh` | repo | the non-negotiable Rust rules |
| `ios/scripts/smoke_api.py` | Python | iPhone API contract |

Fix loop: run suite → capture failing endpoint/test → patch → commit → rerun. Never merge on red.

---

## 4. Agent roster (new)

| Handle | Role | First job |
|---|---|---|
| `arch` | architect/scout | map lumo-rune modules → target crates; keep this plan current |
| `board` | board server + tools | Phase 1 |
| `shell` | sidebar + navigation | Phase 2 |
| `home` | Home 4×4 grid | Phase 3 |
| `feat` | channels/agents/dash/code/PRs/pages | Phase 4 |
| `ios` | iPhone app copy + build | Phase 5 |

Existing `pr1`/`pr2`/`pr3` review; `scout1`/`scout2` scout. I (@kiwi) coordinate, merge,
and run the hourly check.

Each agent: scout → short plan in its DM → implement in its worktree → `qa/run.sh` → commit
small → report back here. No agent edits outside its slice.

---

## 5. Commit & merge policy

- Branch names: `lumo/<slice>`; worktrees under `.../worktrees/oc-lumo-<slice>`.
- Commit at every green step (schema, one endpoint, one card, one test).
- Merge to `dev` with `git merge --no-ff lumo/<slice>` after QA green + guardrails green.
- Keep `dev` always building. Never leave `dev` red overnight.
- Tag checkpoints: `lumo-phase-1`, `lumo-phase-2`, …

## 6. Risks / open questions

- **OpenCode's session view vs Lumo's transcript**: fork risk. Rule: reuse session view;
  only channel messages use the board transcript.
- **Board server vs OpenCode server**: two HTTP servers. Rule: board on `:7744` in its own
  feature; OpenCode keeps its port; agents are still OpenCode sessions.
- **Guardrails "no tests"** conflicts with the request for tests. Resolved by `qa/` outside
  the workspace; guardrails stay green.
- **iOS toolchain on Linux** (xtool): unchanged from Lumo; Phase 5 verifies.
- **1000+ commits**: achieved by small slices, one commit per endpoint/card/test; never
  fake commits — each commit must build or be a pure doc/test step.

## 7. Definition of done

1. `cargo build --release` green; `scripts/guardrails.sh` green.
2. Sidebar shows Channels / Home / Kiwi; Other keeps old home.
3. Board server on `:7744` with the full API and the seven `lumo_*` tools working.
4. Home grid shows 16 live, clickable cards.
5. Existing OpenCode chat/session/tabs/terminal unchanged (smoke + visual).
6. iPhone app builds and drives the new server.
7. All `qa/` suites green; reviewers sign off.
