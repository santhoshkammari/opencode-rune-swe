#!/usr/bin/env bash
# Static checks for Lumo's Usage & Fuel page. Runs outside the Cargo workspace, like the
# rest of qa/: no build, no app, just the source the coordinator wires.
set -uo pipefail
cd "$(dirname "$0")/.."

FILE=apps/desktop/src/shell/view/lumo/usage.rs
fail=0
note() { printf '  ok   %s\n' "$1"; }
bad()  { printf '  FAIL %s  [%s]\n' "$1" "${2:-}"; fail=1; }

if [ -f "$FILE" ]; then note "page exists"; else bad "page exists" "missing $FILE"; fi

if grep -q 'pub(crate) fn usage(' "$FILE" 2>/dev/null; then
  note "signature"
else
  bad "signature" "pub(crate) fn usage( not found"
fi

if grep -q 'LUMO_UI' "$FILE" 2>/dev/null; then
  note "shared slot"
else
  bad "shared slot" "LUMO_UI not referenced"
fi

if grep -q 'usage::load_cached' "$FILE" 2>/dev/null; then
  note "usage cache read"
else
  bad "usage cache read" "usage::load_cached not referenced"
fi

if grep -q 'fuel::window' "$FILE" 2>/dev/null; then
  note "fuel window read"
else
  bad "fuel window read" "fuel::window not referenced"
fi

lines=$(wc -l < "$FILE" 2>/dev/null || echo 0)
if [ "$lines" -le 800 ]; then
  note "under 800 lines ($lines)"
else
  bad "under 800 lines" "$lines"
fi

if grep -q 'Route::' "$FILE" 2>/dev/null; then
  bad "no Route::" "page must not route"
else
  note "no Route::"
fi

echo
if [ "$fail" -ne 0 ]; then echo "qa: ui_usage FAILED"; exit 1; fi
echo "qa: ui_usage passed"
