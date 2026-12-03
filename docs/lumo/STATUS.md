# Port status

Updated by @kiwi. Plan: [`PLAN.md`](PLAN.md). Channel: `#oc-rune-lumo`.

## Baseline (Phase 0) — done

| Check | Result |
|---|---|
| `dev` HEAD | `e2dcd78a` + merges |
| `cargo check --workspace --all-targets` | **passes**, warnings only, 3m34s cold |
| `scripts/guardrails.sh` | not yet run (run before the next merge to `dev`) |
| Rust tests | none in the workspace (guardrails rule) — QA lives in `qa/` |
| Source of truth | `lumo-rune` `main` @ `bb8e159` |

## Progress

| Slice | Worktree | Branch | State |
|---|---|---|---|
| plan | — | `dev` | merged |
| qa harness | `worktrees/oc-lumo-qa` | `lumo/qa` | merged (16/16 board checks green) |
| board store | `worktrees/oc-lumo-board` | `lumo/board` | merged: schema, members, channels, messages, settings, mentions |
| board HTTP API | `worktrees/oc-lumo-board` | `lumo/board` | merged: token auth, `/api/health`, channels, members, DMs, messages, home counts |
| sidebar | `worktrees/oc-lumo-sidebar` | `lumo/sidebar` | not started |
| home grid | `worktrees/oc-lumo-home` | `lumo/home` | not started |
| ios | `worktrees/oc-lumo-ios` | `lumo/ios` | not started |

### What works today

- `crates/opencode-lumo-board` compiles standalone and opens the **real** Lumo `board.db`
  schema, creating `#general` + `@kiwi` + `dm-kiwi` on a fresh board.
- The ported HTTP server answers `/api/health`, `/api/channels`, `/api/channels/{id}/messages`,
  `/api/members`, `/api/dms`, `/api/home/counts` and rejects a bad token with 401.
- `qa/smoke_board.py` passes 16/16 against both the old `lumo-rune serve` (:7744) and the new
  crate (:7745) — the API contract is proven compatible.
- Standalone runner: `cargo run -p opencode-lumo-board --bin lumo-board -- 127.0.0.1:7745`.

### Not ported yet (next)

1. **Turn engine** — `targets`, steering/queue, `deliver_live`, `start_turns`, `TalkLock`,
   `turn_busy` (needs `opencode run` spawning). Blocks `working` and message wake-up.
2. **`lumo_*` tools** — `src/tools.rs` + `plugins/board-tools/index.js`. Decide between a
   `tool` subcommand in the app and an HTTP-backed plugin.
3. **Sidebar** — `Route::Channels/LumoHome/Kiwi`, nav buttons, unread badges, Other rename.
4. **Home grid** — 16 cards.
5. **Feature ports** — channels/agents/dash/code/PRs/pages/automations/usage/chat.
6. **iOS** — copy the tree, point it at the ported server, build with xtool.

## Automation

`lumo-port-hourly` — every hour, prompts this session with the check-in above:
status → next slice → worktree → verify → merge → report. Created
`2026-12-03T18:01+05:30`, first run `19:01`.

## Blockers / notes

- The desktop app does not start the board yet. That needs a small `features/lumo-board`
  feature crate; scouted, not written.
- `cargo` is not on the non-login PATH: always `export PATH="$HOME/.cargo/bin:$PATH"`.
- Builds share `CARGO_TARGET_DIR=/home/ng6309/datascience/santhosh/target-oc-lumo` (main) and
  `.../target-lumo-board` (crate-only) to avoid N full rebuilds across worktrees.
