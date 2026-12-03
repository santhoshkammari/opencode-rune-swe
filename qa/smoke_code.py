#!/usr/bin/env python3
"""Read-only code/PR API smoke test: repos, worktrees, branches, changes, PRs, github."""
import json
import os
import sys
import urllib.error
import urllib.request
import urllib.parse

BASE = os.environ.get("LUMO_BASE", "http://127.0.0.1:7744")
TOKEN = os.environ.get("LUMO_TOKEN", "")
checks = []


def call(method, path):
    req = urllib.request.Request(BASE + path, method=method)
    req.add_header("Authorization", "Bearer " + TOKEN)
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            raw = r.read().decode()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        raw = e.read().decode()
        try:
            return e.code, json.loads(raw)
        except json.JSONDecodeError:
            return e.code, raw


def check(name, ok, detail=""):
    checks.append((name, ok))
    print(("  ok   " if ok else "  FAIL ") + name + (f"  [{detail}]" if detail and not ok else ""))


def main():
    s, repos = call("GET", "/api/repos")
    check("GET /api/repos", s == 200 and isinstance(repos, list), f"{s} {str(repos)[:120]}")
    if not (s == 200 and repos):
        print("  (no repos registered; worktree/branch checks skipped)")
        return finish()

    path = repos[0] if isinstance(repos[0], str) else repos[0].get("path", "")
    q = urllib.parse.quote(path)
    for name, api in [
        ("worktrees", f"/api/worktrees?repo={q}"),
        ("branches", f"/api/branches?repo={q}"),
        ("changes", f"/api/changes?repo={q}"),
        ("commits", f"/api/commits?repo={q}"),
        ("prs", f"/api/prs?repo={q}"),
    ]:
        s, body = call("GET", api)
        check(f"GET /api/{name}", s == 200, f"{s} {str(body)[:120]}")
    finish()


def finish():
    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
