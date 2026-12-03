# qa/ — Lumo port test suites

These suites live **outside** the Cargo workspace on purpose: `opencode-rune`'s guardrails
forbid automated tests inside `apps/`, `crates/` and `features/`. Everything here is plain
shell/Python against a running board server, so the Rust rules stay green.

```sh
qa/run.sh              # every suite
qa/run.sh board        # one suite
```

Environment:
- `LUMO_BASE` — board server (default `http://127.0.0.1:7744`)
- `LUMO_TOKEN` — bearer token (default `~/.lumo/serve.token`)

| Suite | File | Covers |
|---|---|---|
| board | `smoke_board.py` | channels, messages, working, DMs, clear/delete, auth |
| agents | `smoke_agents.py` | catalog, member create/delete, sessions, home counts, rewrite |
| code | `smoke_code.py` | repos, worktrees, branches, changes, commits, PRs (read-only) |
| media | `smoke_media.py` | open guard, notifications, automations, skills |
| nav | `smoke_nav.sh` | plan, no Rust tests, 800-line cap, qa harness |

Suites are idempotent: they create throwaway channels/agents and remove them.
