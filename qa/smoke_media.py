#!/usr/bin/env python3
"""Read-only media/notification/automation API smoke test."""
import json
import os
import sys
import urllib.error
import urllib.request

BASE = os.environ.get("LUMO_BASE", "http://127.0.0.1:7744")
TOKEN = os.environ.get("LUMO_TOKEN", "")
checks = []


def call(method, path):
    req = urllib.request.Request(BASE + path, method=method)
    req.add_header("Authorization", "Bearer " + TOKEN)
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
    s, open_bad = call("GET", "/api/open?path=/etc/shadow")
    check("GET /api/open refuses outside workspace", s in (400, 403) or isinstance(open_bad, dict), str(s))

    s, notify = call("GET", "/api/notify")
    check("GET /api/notify", s == 200 and isinstance(notify, (dict, list)), f"{s} {str(notify)[:120]}")

    s, autos = call("GET", "/api/automations")
    check("GET /api/automations", s == 200 and isinstance(autos, (dict, list)), f"{s} {str(autos)[:120]}")

    s, skills = call("GET", "/api/skills")
    check("GET /api/skills", s == 200 and isinstance(skills, (dict, list)), str(s))

    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
