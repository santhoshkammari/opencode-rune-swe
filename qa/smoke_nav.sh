#!/usr/bin/env bash
# Static checks for the Lumo port that need no running server.
# Green on day one; each phase adds lines to this file as it lands.
set -uo pipefail
cd "$(dirname "$0")/.."

fail=0
note() { printf '  ok   %s\n' "$1"; }
bad()  { printf '  FAIL %s  [%s]\n' "$1" "${2:-}"; fail=1; }
skip() { printf '  skip %s  [%s]\n' "$1" "${2:-}"; }

[ -f docs/lumo/PLAN.md ] && note "plan present" || bad "plan present" "missing docs/lumo/PLAN.md"

# Guardrails forbid automated tests inside the Cargo workspace.
if git grep -nE '#\[cfg\(test\)\]|^#\[test\]' -- '*.rs' ':!qa' ':!vendor' >/dev/null 2>&1; then
  bad "no Rust test code" "found #[test]/#[cfg(test)]"
else
  note "no Rust test code"
fi

# Guardrails' hard cap is 1,500 lines for hand-written Rust (apps/browser-engine and
# apps/office-engine are excluded from the 800-line ratchet, so they are excluded here too).
long=$(find apps crates features -name '*.rs' -not -path '*/target/*' \
  -not -path 'apps/browser-engine/*' -not -path 'apps/office-engine/*' 2>/dev/null | while read -r f; do
  [ "$(wc -l < "$f")" -gt 1500 ] && echo "$f"
done | head -5)
[ -z "$long" ] && note "no Rust file over 1500 lines" || bad "no Rust file over 1500 lines" "$long"

# qa/ lives outside the workspace.
[ -f qa/run.sh ] && note "qa harness present" || skip "qa harness present"

echo
if [ "$fail" -ne 0 ]; then echo "qa: nav FAILED"; exit 1; fi
echo "qa: nav passed"
