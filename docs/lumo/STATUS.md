# Port status

Updated by @kiwi. Plan: [`PLAN.md`](PLAN.md). Channel: `#oc-rune-lumo`.

## Baseline (Phase 0) — done

| Check | Result |
|---|---|
| `cargo check --workspace --all-targets` | **passes** (warnings only, 3m34s cold) |
| `cargo build -p opencode-desktop` | **links**, 2m07s cold |
| `scripts/guardrails.sh` | **11/11 pass** |
| Rust tests | none in the workspace (guardrails rule) — QA lives in `qa/` |
| Source of truth | `lumo-rune` `main` @ `bb8e159` |

## Progress

| Slice | Branch | State |
|---|---|---|
| plan | `dev` | merged |
| qa harness | `lumo/qa` | merged; `qa/smoke_board.py` 16/16 |
| board store | `lumo/board` | merged: schema, members, channels, messages, settings, mentions, locks, turn engine, message wake-up |
| board HTTP API | `lumo/board` | merged: token auth, health, channels, members, DMs, messages, home counts |
| sidebar | `lumo/sidebar` | merged: Channels, Home, Kiwi entries + Other rename + routes |
| Home grid | `dev` | merged: 16 live cards, board snapshot 2 s cache |
| Channels | `dev` | merged: channel list, live transcript, composer that posts and wakes agents |
| Kiwi | `dev` | merged: `dm-kiwi` transcript + composer |
| iOS tree | `lumo/ios` | merged: `ios/` copied as-is (39 files, 10k lines) |
| board tools | `lumo/board` | **merged**: ls, ask, read, update, export, create_channel, `tool` CLI mode and `plugins/lumo-board/` — `qa/smoke_tools.py` 12/12 |
| Agents page | `lumo/agents` | **merged**: agent list with working/unread, opens each DM transcript |
| iOS | `lumo/ios` | **merged**: API defaults, build status (`BUILD-STATUS.md`), contract smoke |
| API surface | `lumo/api` | **merged**: sessions, catalog, tasks, skills, repos, notify, home counts |
| Code API | `lumo/code` | **merged**: worktrees, branches, changes, files, file, diff, commits, commit patch, stage/unstage, commit, pull/push |
| PRs | `lumo/code` | **merged**: local PRs (create/list/diff/merge/status) and GitHub reads via `gh` |
| Dash | `lumo/dash` | **merged**: full task store (add/edit/comment/archive/restore) + Dash page |
| Media | `lumo/media` | **merged**: `/api/open` (image/pdf/text/folder, home+tmp containment) and `/api/uploads` |
| Automations | `lumo/automations` | **merged**: list, pause/resume/delete, create-by-asking-kiwi |
| Notify | `lumo/notify` | **merged**: `/api/notify` mention/DM/automation feed |
| Fuel | `lumo/fuel` | **merged**: `/api/fuel` tokens, calls, cost and per-model breakdown |
| Usage | `lumo/usage` | **merged**: ai-usage cache reader and `/api/usage` |
| Follow-up | `dev` | **merged**: `/api/settings/follow-up`, applied to every session prompt |
| Rewrite | `lumo/rewrite` | **merged**: `/api/rewrite` + rewrite settings, the phone composer ✨ |
| Repo discovery | `dev` | **merged**: `/api/repos/discover` |
| Session actions | `dev` | **merged**: read, unread, archive, unarchive |
| Chat / talk | `dev` | **merged**: `/api/chat` (+new, background kiwi reply) and `/api/talk` PR notes |

## What works today

- The desktop app **starts the board server** on launch (`LumoBoardFeature`, `apps/desktop/src/lumo/mod.rs`),
  on `:7744` (`LUMO_PORT` override), failing softly if a standalone server holds the port.
- The Lumo pages are real, not placeholders:
  - **Home** — 4×4 grid; unread/channels/DMs/agents/working/idle/sessions are live, every card
    routes somewhere, board errors show instead of fake zeros.
  - **Channels** — list of channels and DMs with unread badges, transcript of the selected
    channel, composer that posts as the human and wakes the agents the message tags.
  - **Kiwi** — `dm-kiwi` transcript + composer.
- The board crate opens the **real** `~/.lumo/board.db` schema (no migration) and seeds
  `#general`, `@kiwi`, `dm-kiwi` on a fresh board.
- Standalone runner: `cargo run -p opencode-lumo-board --bin lumo-board -- 127.0.0.1:7745`.

## Verified this session

- Board API contract: 16/16 checks against the ported server (`LUMO_OPENCODE=/bin/true` so QA
  never spawns a real turn).
- `cargo build -p opencode-desktop` links the whole app with the board, the grid and the pages.
- `scripts/guardrails.sh` 11/11 after the `net-trust` fix in the board's OpenCode client.
- `cargo` is not on the non-login PATH: `export PATH="$HOME/.cargo/bin:$PATH"`.
- Builds share `CARGO_TARGET_DIR=/home/ng6309/datascience/santhosh/target-oc-lumo` (app) and
  `.../target-lumo-board` (crate-only).

## This hour (19:08 check-in)

- Merged `lumo/agents`: Agents page, `dm_id` lookup, Home/Channels links.
- Merged `lumo/board`: the six board tools, `lumo-board tool <name>` CLI and the
  CommonJS `plugins/lumo-board/` — **12/12** tool checks (`qa/smoke_tools.py`).
- Merged `lumo/ios`: `API.swift` defaults on `:7744`, `ios/BUILD-STATUS.md` (host has no
  `xtool`/Swift; exact per-user commands recorded), smoke reads `~/.lumo/serve.token`.
- Merged `lumo/api`: `/api/sessions` (+messages/prompt/stop), `/api/catalog`,
  `/api/tasks` (+add), `/api/skills`, `/api/repos` (+add/remove), `/api/notify`,
  `/api/automations`, `/api/settings/rewrite`, and the full `/api/home/counts` key set.
- **The iPhone contract now PASSES against the ported server** (`ios/scripts/smoke_api.py`,
  all 10 GETs, 35 sessions, 1 repo). Before this hour it 404'd at `/api/repos`.
- All QA suites pass against the ported server: `qa/run.sh` → board, agents, code, media, nav.
- Guardrails 11/11 on every branch and on `dev`.

## 20:08 check-in

- Merged `lumo/code`: the real git layer behind the Code API, ported from `lumo-rune`'s
  `git.rs` — worktrees (+dirty counts), branches, status, per-file diff, commit log, commit
  patch (capped at 1.5 MB at a file boundary), files tree, file read (400 KB cap, binary
  detection, path traversal refused), stage/unstage, commit, pull/push.
- Proven against a throwaway repo: worktrees `main` + `dirty:2`, two changes, a diff patch,
  stage → `M `, commit → new sha, and the iOS contract still PASSES.
- Home **Worktrees** card is live: worktree count and changed files across every repo in
  `repos.txt`.
- `PRs` and GitHub reads are still empty lists (next slice: `prs.rs` + `gh`).

## 21:08 check-in

- Merged `lumo/code` again with **local PRs**: `prs.tsv` in the git dir, create, list, diff
  (`target...source`), merge in the target worktree, open/closed/merged status. Proven on a
  throwaway repo: create → open, diff patch, merge → `merged`, and the file landed on `main`.
- **GitHub reads** through `gh`: remote slug, PRs and issues (all states, 30 each), PR diff,
  comments, comment, create PR, create issue. An auth/network failure lands in `error`
  instead of a 500 — verified against this fork's remote.
- Home **PRs** card is live: open local PRs across every registered repo.
- All QA suites pass against the ported server; the iOS contract still PASSES; guardrails 11/11.

## 22:08 check-in

- Merged `lumo/dash`: the full Dash store ported from `dash.rs` — add, edit (title/body/group/
  kind/tags/milestone), comments as JSON, archive/restore, atomic CSV rewrite, quoted commas and
  multi-line bodies preserved. New `qa/smoke_dash.py` **12/12**.
- Added the **Dash page** (`Route::Dash`): Open/Archive toggle, one-click archive/restore per
  task, Enter adds to today. The Home **Tasks** card now routes there.
- All QA suites pass; guardrails 11/11; `cargo check -p opencode-desktop` green.

## 23:08 check-in

- Merged `lumo/media`: `/api/open` for images, PDFs, text (400 KB cut), folders (500 entries) and
  binaries, with `~/` expansion and home/`/tmp` containment; `/api/uploads` writes a base64
  attachment with a sanitised name. `qa/smoke_media.py` **10/10** (text, folder, refused
  `/etc/passwd`, upload on disk).
- Merged `lumo/automations`: the OpenCode automation list (sorted active → paused → done), and
  pause/resume/delete through the local service; create asks kiwi in its DM exactly as the phone
  does. Verified live — it returns the hourly `lumo-port-hourly` automation.
- `qa/run.sh` on the ported server: **board, agents, code, media, dash, nav all PASS**.
- Guardrails 11/11; `cargo check -p opencode-desktop` green.

## 00:08 check-in

- Merged `lumo/notify`: `/api/notify?since=` returns mentions, DMs, channel posts and automation
  runs in one call, newest last; verified with a synthetic mention (`m900`) and an empty
  default poll.
- Merged `lumo/fuel`: tokens, output, calls, cost, sessions, prompts, per-model and per-hour —
  read-only from OpenCode's DB. Live numbers: **88,344,596 tokens / 784 calls / 14 sessions** in
  24 h, deepseek-v4.1-flash 87.7M and hy4-flash 688K.
- Home cards now live: **Fuel** (compact 24 h tokens) and **Automations** (active count), both
  cached for a minute so the grid never scans the DB per frame.
- Guardrails 11/11; `cargo check -p opencode-desktop` green.

## 01:08 check-in

- Merged `lumo/usage`: the `ai-usage` cache reader (`~/.cache/ai-usage/cache.json`), window
  parsing including Claude's derived 5 h reset, and a background refresh that never blocks the
  request. Verified with a synthetic cache: `5h` reset derived, `7d` 63 % with its own reset.
  `/api/usage` answers a clear error when no cache exists (this host has none).
- Home **Usage** card is live: provider count from the cache.
- `/api/settings/follow-up` added and now **applied to every session prompt** (steer/queue),
  stored in `board.db`; verified GET steer → POST queue → GET queue.
- Guardrails 11/11; `cargo check -p opencode-desktop` green.

### Known API gaps (phone)

None: every `/api/*` path `ios/LumoPhone/Sources/LumoPhone/*.swift` calls now answers on the
ported server.

## 02:08 check-in

- Merged `lumo/rewrite`: the ✨ endpoint with the full built-in prompt, per-agent/model/OpenCode
  agent settings in `board.db`, and the "return the draft unchanged" contract for disabled,
  unreachable or invalid replies. Verified all three paths.
- `/api/channels/{id}/working` now reports the real busy agents from the turn locks instead of `[]`.
- Fixed a real bug: the follow-up setting was stored under two keys (`follow_up` in the turn
  engine, `follow-up` in the API). Both now use `turn::FOLLOW_UP_KEY`.
- Merged repo discovery (`/api/repos/discover?q=`), verified finding `lumo-rune`.
- QA now passes against **both** servers: the old `lumo-rune :7744` and the ported crate —
  board, agents, code, media, dash, nav. (The Dash suite was too strict about Lumo's CLI-shaped
  edit reply; it now reads the list instead.)

## 02:35 run

- Added the phone's session actions: `POST /api/sessions/{id}/read` (records the view, clears the
  manual flag), `/unread` (manual flag in `board.db` under `seen.manual`, reported as `unread` by
  the list), `/archive` and `/unarchive`. Verified on a real session and with a bad id (clean 502
  `SessionNotFoundError`).
- Remaining phone API gaps: `/api/chat`, `/api/chat/new`, `/api/talk`.

## Verification gate — PASSED (03:15 IST)

| Check | Result |
|---|---|
| `cargo build --release -p opencode-desktop` | **PASS**, 9m24s, 145 MB binary |
| `bash scripts/guardrails.sh` | **11/11** |
| `qa/run.sh` vs ported server | **board, agents, code, media, dash, ui, nav all PASS** |
| `ios/scripts/smoke_api.py` vs ported server | **PASS** (10 GETs) |
| Phone API gaps | **none** |
| `dev` pushed and clean | **yes** |
| Desktop pages | **Code, PRs, Usage, Skills, Chat built and routed** |
| iOS native build | environment-blocked: no xtool/Swift on this host (`ios/BUILD-STATUS.md`); contract smoke is the iOS check |

## Port complete

The Lumo port is verified: the board server (store, turns, tools, API), the sidebar entries
(Channels, Home, Kiwi, Other), the 4×4 Home grid, Channels/Agents/Kiwi/Dash pages, the Code
surface (worktrees, diffs, commits, local PRs, GitHub), media, automations, notifications,
fuel/usage, chat and PR conversations, and the iPhone app tree with a passing API contract.

## Next

1. Finish the tools slice (`lumo/board`): `ls/ask/read/update/export/create_channel`, `tool`
   subcommand, `plugins/lumo-board/`.
2. Merge the Agents page (`lumo/agents`).
3. Remaining API surface: `/api/catalog`, `/api/sessions`, `/api/tasks`, `/api/skills`,
   `/api/usage`, `/api/fuel`, `/api/notify`, `/api/automations`, `/api/open`, `/api/uploads`,
   then code/PRs/GitHub.
4. Make the remaining Home cards live (tasks, worktrees, PRs, usage, fuel, skills).
5. iOS build result + smoke.

## Automation

`lumo-port-hourly` — every hour: status → next slice → verify → merge → report.
