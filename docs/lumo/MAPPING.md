# Lumo → OpenCode (Rune) — file-by-file mapping

Status: **reference**. Owner: @arch. Plan: [`PLAN.md`](PLAN.md). Progress: [`STATUS.md`](STATUS.md).
Channel: `#oc-rune-lumo`.

This document answers one question per file: *where does it go, and do we reuse or port it?*
It is documentation only; no code in this change.

## Sources

| Side | Rev | Notes |
|---|---|---|
| `santhoshkammari/lumo-rune` | `bb8e159` (`main`) | 42 files in `src/`, 8 in `src/serve/`, 1 plugin, `ios/` |
| `santhoshkammari/opencode-rune` | `585b4f0b` (`dev`) | board store + HTTP API + `qa/` already merged |
| `lumo/sidebar` (unmerged) | `aaeb70a1` | `Route::{Channels,LumoHome,Kiwi}`, nav entries, `shell/view/lumo/` placeholders, i18n |

Lumo already consumes three opencode-rune crates by git rev (`opencode-kit`, `session-view`,
`opencode-search`), so a large part of Lumo's Rust is **already upstream code, forked back into
`src/`**. The first job of this map is to stop those forks from being ported a second time.

## Decision legend

| Decision | Meaning |
|---|---|
| **Reuse** | Upstream already has this (often a superset). Do not port Lumo's copy; delete it from the port list. |
| **Port** | Behaviour exists only in Lumo. Copy the logic, rewrite against upstream types and the Rune UI rules. |
| **Rebuild** | Lumo's version is tied to its own shell/state. Write new code against `opencode-ui` + kernel slots. |
| **Upstream** | Fix/extend the shared crate in `anomalyco/opencode-rune`/`rune` first, then use it. |
| **Leave** | Not part of parity; do not port. |

## Target topology

```
crates/opencode-lumo-board      store, schema, turn, tools, access, server (board/media/notify/automations)
crates/opencode-lumo-code       git, local PRs, GitHub, talk/convo, code routes
crates/opencode-lumo-dash       dash.csv tasks (storage only)
crates/opencode-lumo-usage      fuel cache, providers, usage/fuel routes
features/lumo-board             app feature: server lifecycle, board state cache, host trait
features/lumo-chat              channel transcript, board composer glue, gallery/lightbox
features/lumo-home              Home grid registry + 16 cards
features/lumo-dash              Dash screen
features/lumo-code              Code/PR screens (diffs reuse features/review)
features/lumo-usage             Usage/Fuel/Skills screens
plugins/lumo-board              Psychoscript plugin, manifest id `lumo` (tools are `lumo_*`)
apps/desktop/src/shell/view/lumo/  thin page functions that delegate to the features above
ios/                            copy of LumoPhone + LumoLogic + scripts
```

Feature packages must be named `opencode-feature-<dir>` (guardrail rule 11a): a
`features/lumo-board/` directory is package `opencode-feature-lumo-board`.

New app state goes in `opencode_kernel::StateSlots` through `Feature::register`, not in
`struct App` fields (the 94-field cap is real).

---

## 1. `src/*.rs` — application modules

### 1.1 Session/chat/composer layer — almost entirely upstream already

| Lumo file | Lines | What it is | Target | Decision |
|---|---:|---|---|---|
| `agents.rs` | 2713 | Agents space: OpenCode sessions, catalog, pending, status, keys, pickers | `apps/desktop/src/session/*` + `crates/session-view` | **Reuse.** Do not fork the session view. Port only the board agent catalog/status/editor glue into `features/lumo-board`. |
| `agents_view.rs` | 572 | Agents timeline + composer wiring | `crates/session-view`, `apps/desktop/src/session/pages` | **Reuse.** |
| `chat.rs` | 1502 | Composer state: attachments, slash, @ choices, history, children | `features/composer-input` + `features/mentions` + `session_view::composer` | **Reuse**; port only board-channel composer deltas. |
| `suggest.rs` | 865 | `@` / `/` / history suggestion machine | `features/composer-input/src/suggestions/{machine,popover,history}.rs` | **Reuse.** Upstream is the same machine with more. |
| `mentions.rs` | 694 | Mention index, search, wire encoding | `features/mentions` | **Reuse.** |
| `session_chips.rs` | 249 | Session chip menu + markdown rewrite | `crates/session-view/src/session_chips.rs` | **Reuse.** |
| `rich.rs` | 466 | Message bodies, file links, inline images | `session_view` markdown + `features/files` link/preview | **Reuse**; port only the board "open in right panel" glue. |
| `media.rs` | 977 | Board chat thumbnails, gallery, lightbox, cache | `features/lumo-chat` on `session_view::images::MediaStore` | **Port** the gallery/lightbox only; reuse the media store and `features/files` previews. |
| `reply_image.rs` | 206 | Reply-with-image, live flow | `features/composer-input/src/attachments/reply_image.rs` | **Upstream.** Upstream's file is a `--scene` fixture; Lumo's is the real flow. Extend upstream, do not add a Lumo fork. |
| `dropzone.rs` | 403 | Drag/drop overlay + routing | `features/composer-input/src/dropzone.rs` | **Reuse.** |
| `uploads.rs` | 631 | Remote upload state machine | `features/composer-input/src/attachments/uploads.rs` | **Reuse.** |
| `prompt_history.rs` | 182 | Durable prompt history | `features/composer-input/src/prompt_history.rs` | **Reuse.** |
| `history_view.rs` | 256 | Shift+↑ history popover | `features/composer-input/src/suggestions/history.rs`, `session_view::recall` | **Reuse.** |
| `composer_chrome.rs` | 115 | Submit glyph/label/heights | `session_view::composer` | **Reuse.** |
| `composer_mode.rs` | 151 | Prompt/shell mode machine | `session_view::composer::mode` | **Reuse.** |
| `chat_keys.rs` | 142 | Chat keyboard chords | `apps/desktop` keymap | **Reuse.** |
| `routing.rs` | 561 | Ready/stopping, delivery, queue, stop guards | `features/inbox` + `session_view` run state | **Reuse.** |
| `echo.rs` | 285 | Optimistic user echoes | `crates/session-view/src/arrivals.rs` | **Reuse.** |
| `selection.rs` | 126 | Selection → composer context card | `features/annotations` | **Reuse.** |
| `seen.rs` | 151 | Unread/viewed/archive | `features/session-menu` + `apps/desktop/src/session/meta/viewed.rs` | **Reuse.** |
| `session.rs` | 96 | Saved window/tab state | `features/restore`, tabs persistence | **Reuse.** |
| `ctx.rs` | 397 | One right-click menu for the app | `apps/desktop/src/shell/menus` + `features/session-menu` | **Reuse**; add Lumo targets. |
| `palette.rs` | 295 | Ctrl+K over places/channels/agents/PRs | `features/switcher` | **Reuse**; add Lumo command entries. |
| `theme.rs` | 305 | Theme presets + custom 3-colour | `rune_theme_opencode` / `opencode-ui` palette | **Reuse.** Default is already OpenCode's theme. Custom presets optional, **leave** for now. |
| `projects.rs` | 192 | Open-folder list | `features/projects`, `workspace/projects.rs` | **Reuse.** |
| `page.rs` | 322 | Generated `.html`/`.svg` pages in a separate WebKit window (`wry`/`tao`), live reload | `features/files` HTML preview + watcher | **Reuse.** Do not port the second web engine: Rune-only UI, and the preview already watches files. |
| `launcher.rs` | 47 | Linux `.desktop` entry | installer / platform packaging | **Leave.** Out of app parity. |

### 1.2 Lumo-only screens and stores — port or rebuild

| Lumo file | Lines | What it is | Target | Decision |
|---|---:|---|---|---|
| `view.rs` | 1641 | Whole Lumo window: folder sidebar, tab strip, PR panel | OpenCode shell stays | **Leave** the shell. **Port** only `pr_panel`/`code_view` bodies into `features/lumo-code`. |
| `space.rs` | 1088 | Workspace spaces state (Home/Dash/Channels/Agents/Chat/Settings), background poll | `features/lumo-board` (host), `features/lumo-dash`, `features/lumo-usage` | **Rebuild** as explicit state machines; split by screen. |
| `space_view.rs` | 966 | Views for those spaces + clock card + fuel strip | `features/lumo-*` + `shell/view/lumo/` | **Port** the UI bodies, split per screen (≤800 lines). |
| `home_view.rs` | 439 | Home tiles, unreads, channels, DMs; Automations page | `features/lumo-home`; Automations → `apps/desktop/src/surfaces/automations` | **Rebuild** as the 16-card grid; reuse the Automations surface. |
| `dash.rs` | 732 | `dash.csv` tasks + archive | `crates/opencode-lumo-dash` + `features/lumo-dash` | **Port**, storage separate from view, drop `#[cfg(test)]`. |
| `fuel.rs` | 165 | ai-usage cache + refresh | `crates/opencode-lumo-usage::fuel` + `features/lumo-usage` | **Port.** `plugins/usage` covers OpenCode usage, not the ai-usage cache. |
| `providers.rs` | 190 | Fuel provider prefs in board settings | `crates/opencode-lumo-usage::providers` | **Port**, reading settings through `opencode-lumo-board::store`. |
| `git.rs` | 353 | `git` CLI: worktrees, branches, status | `crates/opencode-lumo-code::git` | **Port** (server-side only; UI reuses `features/review`/`workspace-tools`). |
| `prs.rs` | 166 | Local PRs in `<git>/lumo/prs.tsv` | `crates/opencode-lumo-code::prs` | **Port.** No upstream equivalent. |
| `remote.rs` | 698 | fetch/pull, GitHub PRs/issues via `gh` | `crates/opencode-lumo-code::remote` | **Port.** Keep `gh` invocation server-side, never on the UI thread. |
| `convo.rs` | 239 | PR/assistant conversations, `@tag` turns | `crates/opencode-lumo-code::convo` | **Port.** Turns must go through `opencode-kit`, not `opencode run`. |
| `access.rs` | 157 | Per-agent permission level → `~/.config/opencode/agents/lumo-<handle>.md` | `crates/opencode-lumo-board::access` | **Port**, with a path audit (writes outside the app dir) and no test module. |
| `tools.rs` | 916 | Board tools: `ls`, `dispatch`, `read_channel`, `update_agent`, `export_channel`, `create_channel` | `crates/opencode-lumo-board::tools` + `plugins/lumo-board` | **Port**, one file per tool. |
| `work.rs` | 1697 | Board store, turns, targets, steering, `TalkLock`, `deliver_live`, fuel | `opencode-lumo-board::{store,turn}`; fuel → usage crate | **Port in pieces.** `store`/`dirs`/`mentions` are already ported. `turn` is the missing half. |
| `main.rs` | 1324 | App entry + `serve`/`tool`/`turn`/`page` commands + module wiring | `apps/desktop/src/main.rs` (additive) + `features/lumo-board` lifecycle | **Port** the CLI surface only. `turn` should disappear (see risk 2); `page` is replaced by `features/files`. |

### 1.3 Files to reuse, not port

`agents.rs`, `agents_view.rs`, `chat.rs`, `suggest.rs`, `mentions.rs`, `session_chips.rs`,
`rich.rs`, `dropzone.rs`, `uploads.rs`, `prompt_history.rs`, `history_view.rs`,
`composer_chrome.rs`, `composer_mode.rs`, `chat_keys.rs`, `routing.rs`, `echo.rs`,
`selection.rs`, `seen.rs`, `session.rs`, `ctx.rs`, `palette.rs`, `theme.rs`, `projects.rs`,
`page.rs`, `launcher.rs`, and the shell half of `view.rs`.

That is roughly **11.7k of Lumo's 25.7k lines** that upstream already owns (or that are out of
scope). Porting them would create the exact fork the plan forbids; the Lumo deltas go into the
shared crates as small upstream changes.

---

## 2. `src/serve/*.rs` — HTTP API

The board crate already implements `http.rs`, `routes.rs` (channels/members/DMs/messages/home
counts/health), `store`, `schema`, `mentions`, `dirs`. What remains:

| Lumo file | Lines | Endpoints | Target | Decision |
|---|---:|---|---|---|
| `serve/mod.rs` | 550 | listener, bearer auth, limits, `--remote` OpenTunnel, route table | `crates/opencode-lumo-board::server` | **Port** routing/auth/limits (done); **port** the rest of the route table; decide remote separately (risk 3). |
| `serve/board.rs` | 279 | channels, messages, members, working, rewrite, settings | `server/routes.rs` + `board::turn` | **Port** remaining: `working`, `rewrite`, rewrite settings. |
| `serve/agents.rs` | 211 | sessions list/create/prompt/stop, catalog, read/unread/archive, follow-up | `server/routes.rs` over `opencode-kit` | **Port** thin routes; no second session driver. |
| `serve/home.rs` | 181 | tasks, Lumo chat, skills, usage, fuel, counts | `crates/opencode-lumo-dash`, `features/lumo-chat`, `crates/opencode-lumo-usage`, board counts | **Port** split by owner. |
| `serve/code.rs` | 495 | repos, worktrees, branches, changes, diff, commit, push, PRs, talk, GitHub | `crates/opencode-lumo-code::routes` | **Port** whole file into the new crate. |
| `serve/media.rs` | 168 | upload/download, `open`, page files, PDFs | `opencode-lumo-board::server::media` | **Port.** Keep the 64 MiB base64 cap and owner-only uploads dir. |
| `serve/notify.rs` | 66 | notification polling | `opencode-lumo-board::server::notify` | **Port.** |
| `serve/automations.rs` | 95 | list/create/pause/resume/delete | board server routes + `surfaces/automations` | **Port** routes; reuse the existing Automations screen. |

The iPhone is the contract: response shapes must stay byte-compatible with `ios/LumoPhone/Sources/LumoPhone/API.swift`.
`qa/smoke_board.py` already proves the ported subset against both servers.

---

## 3. `plugins/board-tools/index.js` — 452 lines

| Source | Target | Decision |
|---|---|---|
| `plugins/board-tools/index.js` | `plugins/lumo-board/{plugin.toml,index.js}` | **Port/reimplement.** |

Lumo's plugin spawns `lumo-rune tool <name>` with `node:child_process`. Psychoscript plugins
**have no `child_process`**; they get `ctx.AddMcpTool(spec)` and `ctx.GetService("Http")`
(`Http.FetchAsync`). So:

- Tools become `AddMcpTool` entries whose `call` hits the board HTTP API on `:7744`.
- Tool names are `<plugin>_<name>`, so the manifest **id must be `lumo`** to keep `lumo_ls`,
  `lumo_ask`, `lumo_post_channel`, `lumo_read_channel`, `lumo_create_agent`,
  `lumo_update_agent`, `lumo_export_channel`, `lumo_create_channel`, `lumo_dash`.
- `lumo_create_agent`/`lumo_create_channel` stay gated to board-agent sessions via the session
  context/DB check (Lumo's `boardUp`/`HUMAN` logic moves server-side).
- The MCP tool call is capped at 30 s. `lumo_ask` must enqueue a turn and return a message id
  or "queued", never block for the whole turn.

---

## 4. `ios/` — copy as-is

| Source | Target | Decision |
|---|---|---|
| `ios/LumoPhone/` (25 Swift files, 10.2k lines with `LumoLogic`) | `opencode-rune/ios/LumoPhone/` | **Port as-is.** |
| `ios/LumoLogic/` (Swift package + tests) | `opencode-rune/ios/LumoLogic/` | **Port as-is.** Swift tests are outside the Rust workspace, so guardrails do not see them. |
| `ios/scripts/` (`build.sh`, `ipa.sh`, `install.sh`, `smoke_api.py`) | same paths | **Port**, adjust host/token. |
| `ios/AGENTS.md` | same | **Port**, update token path and `serve` command. |

One concrete mismatch: the iOS smoke script and docs read `~/.config/lumo/serve.token`, but the
real token is `~/.lumo/serve.token` (the old path is only a one-time migration source). Fix the
script/docs as part of the iOS slice — it is a config change, not a redesign.

iOS depends on exact JSON keys (`smoke_api.py` lists them). Any board endpoint change is an iOS
contract change.

---

## 5. Board schema and data paths (already compatible)

| Item | Location | State |
|---|---|---|
| `members, channels, channel_members, messages, reactions, reads, agent_sessions, settings` | `~/.lumo/board.db` (or `BOARD_DB`) | Ported in `opencode-lumo-board::schema` |
| Workspace/agent folder | `LUMO_WORKSPACE`, legacy `~/Master/Projects/workspace`, else `~/.lumo` | Ported in `dirs.rs` |
| Token | `~/.lumo/serve.token`, owner-only 0600 | Ported in `server/http.rs` |
| Exports | `~/.lumo/exports/` | Still in `tools.rs` (to port) |
| Dash | `dash.csv` | Not ported |

Do not migrate or rewrite the schema; the iPhone and any existing Lumo install are the same data.

---

## 6. Reuse ledger — use these instead of porting

| Need | Upstream asset |
|---|---|
| Session timeline/composer | `crates/session-view` |
| Chat state machine, suggestions, history, dropzone, uploads, reply image | `features/composer-input` |
| @ mentions, session chips, wire encoding | `features/mentions`, `crates/session-view/src/session_chips.rs` |
| Queue/steer/outbox | `features/inbox` |
| Unread/viewed/archive, session menus | `features/session-menu`, `apps/desktop/src/session/meta/viewed.rs` |
| Window/tab restore | `features/restore` |
| Command palette | `features/switcher` |
| Worktrees, changes, diffs | `features/review`, `features/workspace-tools` |
| File previews (HTML/Markdown/images/PDF-ish) | `features/files` |
| Automations screen | `apps/desktop/src/surfaces/automations` |
| OpenCode server client, sessions, prompts, events | `crates/opencode-kit` (`client`, `session_ops`, `EventHub`) |
| Usage/limits dialog | `plugins/usage` |
| Design system, palette, dialogs, focus | `crates/opencode-ui` |

---

## 7. The three riskiest items

### Risk 1 — Rune fork/rev divergence and the "Rune-only UI" rule

Lumo pins `santhoshkammari/rune` at `68d599e` with `native-file-dialog`, plus `[patch]` entries
for `winit`, `wgpu-hal`, `naga`, `accesskit_*`, `parley_engine`, `sctk-adwaita`. opencode-rune
pins `anomalyco/rune` at `3845da2` and `AGENTS.md` requires one rev across the workspace, only
`dev`-branch revs, and fixes landed upstream first. Lumo's UI is written against
`rune_kit::{Kit, Markdown, Menu}`, `rune::machine`, and its own icon set; opencode-rune's design
system is `opencode-ui`.

Porting the *code* would drag in a second Rune rev and a second palette, and would fail
`scripts/arch-check.sh` (single rev pin) and the cursor allow-list.

**Mitigation:** port visuals and behaviour, never the UI code. Every screen is rebuilt with
`opencode-ui` elements and the existing palette/font scales. Any missing Rune primitive is added
in `anomalyco/rune` on `dev` and the rev is bumped in one place. Lumo's 5 pointer calls
(3 `.cursor`, 2 `.selectable`: `media.rs` 2, `rich.rs` 2, `view.rs` 1) must be re-justified
against the official app or dropped.

### Risk 2 — Two turn engines for the same sessions

Lumo's `work.rs` drives agents by spawning `opencode run --format json`, then follows the session
with `follow_session`, guards concurrency with `TalkLock`/`turn_busy`, and reimplements session
creation, steering and queued wakes. opencode-rune already runs an OpenCode server and drives it
in-process through `opencode-kit` (`create_session_as`, prompt, steer, `EventHub`). Keeping both
means two drivers writing the same session: double replies, lost steers, and locks that disagree
with the server.

**Mitigation:** reimplement `turn` on `opencode-kit` — create/attach session, send prompt, read
events, post the reply — and keep `board.db` locks as the only dedup. Delete the `turn` CLI and
the subprocess path. Prove it with `qa/smoke_agents.py` (create, prompt, steer, queue) and by
checking a channel with two agents does not double-post.

### Risk 3 — A second HTTP server, its auth, and a plugin that cannot spawn

The board adds a listener on `:7744` next to OpenCode's server, a bearer token file, a 64-connection
semaphore, and an optional OpenTunnel (`opentunnel` crate) for `--remote`. The plugin port has no
`child_process`, so every tool becomes an HTTP call with a 30 s cap while Lumo's tools deliberately
had *no* deadline. Remote access exposes every repo, file and agent on the machine.

**Mitigation:** keep the board server in `features/lumo-board` with explicit start/stop/health
states; bind `127.0.0.1` by default and make `--remote` opt-in with its own state machine; make
tool calls enqueue-and-return; keep the token 0600 and out of logs; add `qa/smoke_media.py`-style
auth checks (401 on bad token, no token echoed).

### Secondary risks (tracked, not top 3)

- **Guardrail file cap:** 10 Lumo files exceed 800 lines (`agents` 2713, `work` 1697, `view` 1641,
  `chat` 1502, `main` 1324, `space` 1088, `media` 977, `space_view` 966, `tools` 916, `suggest` 865).
  Every ported file must be split; plan slices accordingly.
- **No Rust tests:** 10 Lumo files contain `#[test]`/`#[cfg(test)]`. Those blocks are deleted, and
  the behaviour moves to `qa/` (already the pattern).
- **`struct App` field cap:** Lumo state cannot be added as App fields; use `StateSlots` and
  `Feature::register`.
- **i18n:** every new visible string needs a key in `en.json` and `de.json`
  (`scripts/tables-check.sh`); the sidebar slice already added the first Lumo keys.
- **Cursor allow-list:** every `.cursor()`, `.link`, `.selectable` needs an entry in
  `scripts/cursor-allow.txt` with an official-app citation.

---

## 8. Slice order this map implies

1. **board turn engine** — `opencode-lumo-board::turn` on `opencode-kit`; delete the `turn` CLI.
2. **board tools + plugin** — `board::tools`, `plugins/lumo-board` with id `lumo`.
3. **board API completion** — media, notify, automations, working, rewrite, remaining home counts.
4. **`opencode-lumo-code`** — git/prs/remote/convo + `serve/code.rs` routes.
5. **`opencode-lumo-dash` + `opencode-lumo-usage`** — tasks, fuel, providers, usage routes.
6. **`features/lumo-board` + `features/lumo-chat`** — server lifecycle, channel screen, gallery.
7. **`features/lumo-home`** — 16 cards, one file each.
8. **`features/lumo-code`** — Code/PR screens on `features/review`.
9. **iOS** — copy tree, fix token path, build, smoke.

Each slice: one worktree, `cargo check`, `cargo build`, `scripts/guardrails.sh`,
`qa/run.sh <slice>`, then merge.

---

## 9. Deltas this map makes to `PLAN.md`

- **§1.2 says "port" for chat/session/composer files that are already upstream.** They should be
  **reuse**. Porting them would violate rule 1 (do not fork existing OpenCode code).
- **§1.1 plugin:** the plugin cannot spawn the binary; it must use `AddMcpTool` + HTTP, and its
  manifest id must be `lumo` for `lumo_*` names.
- **§1.2 `page.rs`:** a second WebKit window (`wry`/`tao`) conflicts with "Rune is the only UI
  language". Use `features/files` HTML preview + watch instead.
- **§1.5 iOS:** the smoke script's token path is stale; adjust it in the iOS slice.
- **§2 Phase 1 item 2 (`turn`):** specify `opencode-kit`, not `opencode run` subprocesses.
- **§2 Phase 4:** the file split for the 10 over-800-line files needs to be explicit in each
  slice's checklist.
- **New crates** `opencode-lumo-code`, `opencode-lumo-dash`, `opencode-lumo-usage` are not in the
  plan; either add them or fold their modules into the board crate. Recommendation: add them, so
  the board crate stays the board and `features/lumo-board` stays lifecycle + host.
