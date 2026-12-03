#!/usr/bin/env python3
"""Agents/sessions API smoke test: catalog, member create/delete, sessions, settings, home counts."""
import json
import os
import sys
import time
import urllib.error
import urllib.request

BASE = os.environ.get("LUMO_BASE", "http://127.0.0.1:7744")
TOKEN = os.environ.get("LUMO_TOKEN", "")
HANDLE = "qa-agent-" + str(int(time.time()))[-6:]
checks = []


def call(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(BASE + path, data=data, method=method)
    req.add_header("Authorization", "Bearer " + TOKEN)
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=15) as r:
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
    s, catalog = call("GET", "/api/catalog")
    check("GET /api/catalog", s == 200 and isinstance(catalog, (dict, list)), str(s))

    s, _ = call("POST", "/api/members", {
        "handle": HANDLE, "display": "QA Agent", "persona": "temporary",
        "model": "opencode-go/deepseek-v4.1-flash", "directory": "/tmp",
    })
    check("POST /api/members creates agent", s == 200, str(s))

    s, members = call("GET", "/api/members")
    check("new agent listed", s == 200 and any(m.get("handle") == HANDLE for m in members), str(s))

    s, rows = call("GET", "/api/sessions")
    check("GET /api/sessions", s == 200 and isinstance(rows, list), f"{s} {str(rows)[:120]}")

    s, counts = call("GET", "/api/home/counts")
    check("GET /api/home/counts", s == 200 and isinstance(counts, dict), f"{s} {str(counts)[:120]}")

    s, rw = call("GET", "/api/settings/rewrite")
    check("GET rewrite settings", s == 200 and isinstance(rw, dict), str(s))

    s, _ = call("POST", f"/api/members/{HANDLE}/delete")
    check("POST delete agent", s == 200, str(s))

    s, members = call("GET", "/api/members")
    check("deleted agent gone", s == 200 and not any(m.get("handle") == HANDLE for m in members), str(s))

    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
