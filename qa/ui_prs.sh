#!/usr/bin/env bash
# Static checks for Lumo's PRs page. Runs outside the Cargo workspace, like the other suites.
set -uo pipefail
cd "$(dirname "$0")/.."

file=apps/desktop/src/shell/view/lumo/prs.rs
fail=0
ok()  { printf '  ok   %s\n' "$1"; }
bad() { printf '  FAIL %s  [%s]\n' "$1" "${2:-}"; fail=1; }

if [ ! -f "$file" ]; then
  bad "prs page present" "missing $file"
  echo
  echo "qa: ui_prs FAILED"
  exit 1
fi
ok "prs page present"

check() { # label, fixed pattern
  if grep -qF -- "$2" "$file"; then ok "$1"; else bad "$1" "missing '$2'"; fi
}

check "prs() signature" 'pub(crate) fn prs('
check "shared Lumo slot" 'LUMO_UI'
check "loads local PRs" 'prs::load'
check "merges local PRs" 'prs::merge'
check "syncs GitHub" 'remote::sync'

lines=$(wc -l < "$file" | tr -d ' ')
if [ "$lines" -le 800 ]; then
  ok "under 800 lines ($lines)"
else
  bad "under 800 lines" "$lines lines"
fi

if grep -qF -- 'Route::' "$file"; then
  bad "no Route:: coupling" "found Route::"
else
  ok "no Route:: coupling"
fi

echo
if [ "$fail" -ne 0 ]; then
  echo "qa: ui_prs FAILED"
  exit 1
fi
echo "qa: ui_prs passed"
