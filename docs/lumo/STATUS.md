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
| board tools | `lumo/board` | in progress (`tools/`): ls, ask, read, update, export, create_channel + plugin |
| Agents page | `lumo/agents` | in progress |
| iOS build | `lumo/ios` | in progress: xtool status + API smoke |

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
