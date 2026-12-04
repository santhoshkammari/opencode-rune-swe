#!/usr/bin/env bash
# Structural check for the Lumo Code page. The Rust app itself is built by the coordinator;
# this script only asserts the page's shape so a broken file never lands.
set -uo pipefail

cd "$(dirname "$0")/.."
file="apps/desktop/src/shell/view/lumo/code.rs"
fail=0

pass() { echo "  ok   $1"; }
bad() { echo "  FAIL $1"; fail=1; }

if [ -f "$file" ]; then pass "file exists"; else bad "file exists"; fi

if grep -qF 'pub(crate) fn code(' "$file"; then
  pass "has pub(crate) fn code("
else
  bad "has pub(crate) fn code("
fi

if grep -qF 'LUMO_UI' "$file"; then
  pass "uses LUMO_UI"
else
  bad "uses LUMO_UI"
fi

for needle in 'opencode_lumo_board::git::worktrees' 'file_patch' 'git::commit'; do
  if grep -qF "$needle" "$file"; then
    pass "calls $needle"
  else
    bad "calls $needle"
  fi
done

if [ -f "$file" ]; then
  lines=$(wc -l < "$file")
  if [ "$lines" -le 800 ]; then
    pass "line count $lines <= 800"
  else
    bad "line count $lines <= 800"
  fi
else
  bad "line count <= 800 (file missing)"
fi

if grep -qF 'Route::' "$file"; then
  bad "does not reference Route::"
else
  pass "does not reference Route::"
fi

if [ "$fail" -ne 0 ]; then
  echo "FAIL ui_code"
  exit 1
fi
echo "PASS ui_code"
