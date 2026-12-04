#!/usr/bin/env bash
# Static checks for the Lumo chat page. No running server and no Cargo build.
set -uo pipefail
cd "$(dirname "$0")/.."

f=apps/desktop/src/shell/view/lumo/chat.rs
fail=0
note() { printf '  ok   %s\n' "$1"; }
bad()  { printf '  FAIL %s  [%s]\n' "$1" "${2:-}"; fail=1; }

if [ -f "$f" ]; then note "chat page present"; else bad "chat page present" "missing $f"; fi

check() { # check <label> <pattern>
  if grep -qF -- "$2" "$f" 2>/dev/null; then note "$1"; else bad "$1" "no $2"; fi
}

check "chat signature" 'pub(crate) fn chat('
check "shared UI slot" 'LUMO_UI'
check "reads chat::notes" 'chat::notes'
check "sends via chat::send" 'chat::send'
check "starts a new chat" 'chat::new_chat'
check "one-second cache" 'elapsed() < TTL'

if grep -qF -- 'Route::' "$f" 2>/dev/null; then
  bad "no Route in chat page" "found Route::"
else
  note "no Route in chat page"
fi

lines=$(wc -l < "$f" 2>/dev/null || echo 0)
if [ "$lines" -le 800 ] 2>/dev/null; then
  note "under 800 lines ($lines)"
else
  bad "under 800 lines" "$lines"
fi

echo
if [ "$fail" -ne 0 ]; then echo "qa: chat FAILED"; exit 1; fi
echo "qa: chat passed"
