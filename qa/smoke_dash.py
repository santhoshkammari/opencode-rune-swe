#!/usr/bin/env python3
"""Dash tasks smoke test: add, list, edit+comment, archive, list archive, restore.

Runs against a board server with its own DASH_DB, so it never touches real tasks.
The server is expected to be started with a throwaway DASH_DB; this suite still
cleans up the task it creates.
"""
import json
import os
import sys
import urllib.error
import urllib.request

BASE = os.environ.get("LUMO_BASE", "http://127.0.0.1:7744")
TOKEN = os.environ.get("LUMO_TOKEN", "")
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
    s, list_before = call("GET", "/api/tasks")
    check("GET /api/tasks", s == 200 and isinstance(list_before, list), str(s))

    s, made = call("POST", "/api/tasks", {"title": "qa: dash, with commas", "group": "office", "kind": "today", "tags": "qa,dash"})
    check("POST add", s == 200 and isinstance(made, dict) and "id" in made, f"{s} {made}")
    if not (isinstance(made, dict) and "id" in made):
        return finish()
    tid = made["id"]

    s, edited = call("POST", f"/api/tasks/{tid}", {"comment": "qa comment", "from": "qa", "body": "line one\nline two"})
    check("POST edit + comment", s == 200 and isinstance(edited, dict), f"{s}")
    if isinstance(edited, dict):
        check("title kept", edited.get("title") == "qa: dash, with commas", str(edited.get("title")))
        check("multiline body kept", edited.get("body") == "line one\nline two", repr(edited.get("body")))
        check("comment recorded", len(edited.get("comments") or []) == 1, str(edited.get("comments")))

    s, rows = call("GET", "/api/tasks")
    check("task listed as open", s == 200 and any(t.get("id") == tid for t in rows), str(s))

    s, _ = call("POST", f"/api/tasks/{tid}/archive")
    check("POST archive", s == 200, str(s))
    s, rows = call("GET", "/api/tasks")
    check("archived task leaves the open list", s == 200 and not any(t.get("id") == tid for t in rows), str(s))
    s, rows = call("GET", "/api/tasks?archive=1")
    check("archived task is in the archive", s == 200 and any(t.get("id") == tid for t in rows), str(s))

    s, _ = call("POST", f"/api/tasks/{tid}/restore")
    check("POST restore", s == 200, str(s))
    s, rows = call("GET", "/api/tasks")
    check("restored task is open again", s == 200 and any(t.get("id") == tid for t in rows), str(s))

    call("POST", f"/api/tasks/{tid}/archive")
    finish()


def finish():
    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
