#!/usr/bin/env bash
# Lumo x OpenCode QA runner. Suites live outside the Rust workspace on purpose:
# opencode-rune's guardrails forbid automated tests inside the Cargo workspace.
#
# Usage: qa/run.sh [suite ...]        (default: all suites)
# Env:   LUMO_BASE (default http://127.0.0.1:7744)
#        LUMO_TOKEN (default ~/.lumo/serve.token)
set -uo pipefail

cd "$(dirname "$0")/.."
: "${LUMO_BASE:=http://127.0.0.1:7744}"
: "${LUMO_TOKEN:=$(cat "$HOME/.lumo/serve.token" 2>/dev/null || true)}"
export LUMO_BASE LUMO_TOKEN

suites=("$@")
if [ ${#suites[@]} -eq 0 ]; then
  suites=(board agents code media dash ui nav)
fi

fail=0
for s in "${suites[@]}"; do
  echo
  echo "== qa: $s =="
  case "$s" in
    board)  python3 qa/smoke_board.py ;;
    agents) python3 qa/smoke_agents.py ;;
    code)   python3 qa/smoke_code.py ;;
    media)  python3 qa/smoke_media.py ;;
    dash)   python3 qa/smoke_dash.py ;;
    ui)     for t in qa/ui_code.sh qa/ui_prs.sh qa/ui_usage.sh qa/ui_skills.sh qa/ui_chat.sh; do bash "$t" || exit 1; done ;;
    nav)    bash qa/smoke_nav.sh ;;
    *)      echo "unknown suite: $s"; fail=1; continue ;;
  esac
  rc=$?
  if [ $rc -ne 0 ]; then
    echo "FAIL $s (exit $rc)"
    fail=1
  else
    echo "PASS $s"
  fi
done

echo
if [ $fail -ne 0 ]; then echo "qa: FAILED"; exit 1; fi
echo "qa: all suites passed"
