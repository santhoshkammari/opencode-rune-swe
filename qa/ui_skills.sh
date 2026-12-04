#!/usr/bin/env bash
# Static checks for Lumo's Skills page: signature, shared slot, data source, size, no routing.
set -uo pipefail
cd "$(dirname "$0")/.."

FILE=apps/desktop/src/shell/view/lumo/skills.rs
fail=0
note() { printf '  ok   %s\n' "$1"; }
bad()  { printf '  FAIL %s  [%s]\n' "$1" "${2:-}"; fail=1; }

if [ -f "$FILE" ]; then
  note "page present"
else
  bad "page present" "missing $FILE"
  echo
  echo "qa: skills FAILED"
  exit 1
fi

if grep -qF 'pub(crate) fn skills(' "$FILE"; then
  note "signature"
else
  bad "signature" "expected pub(crate) fn skills("
fi

if grep -qF 'LUMO_UI' "$FILE"; then
  note "shared slot"
else
  bad "shared slot" "expected LUMO_UI"
fi

if grep -qF 'opencode_lumo_board::skills::list' "$FILE"; then
  note "skills source"
else
  bad "skills source" "expected opencode_lumo_board::skills::list"
fi

lines=$(wc -l < "$FILE")
if [ "$lines" -le 800 ]; then
  note "line count ($lines <= 800)"
else
  bad "line count" "$lines > 800"
fi

if grep -qF 'Route::' "$FILE"; then
  bad "no routing" "found Route::"
else
  note "no routing"
fi

echo
if [ "$fail" -ne 0 ]; then echo "qa: skills FAILED"; exit 1; fi
echo "qa: skills passed"
