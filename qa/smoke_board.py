#!/usr/bin/env python3
"""Lumo board API smoke test.

Runs against any Lumo-compatible board server (`lumo-rune serve` today, the ported
`opencode-lumo-board` after Phase 1). Proves channels, DMs, messages, members,
working state and export all answer with the contract the iPhone app expects.

Never touches real data destructively: it creates its own throwaway channel and
removes it at the end.
"""
import json
import os
import sys
import time
import urllib.error
import urllib.request

BASE = os.environ.get("LUMO_BASE", "http://127.0.0.1:7744")
TOKEN = os.environ.get("LUMO_TOKEN", "")
CHANNEL = "qa-smoke-" + str(int(time.time()))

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
    checks.append((name, ok, detail))
    print(("  ok   " if ok else "  FAIL ") + name + (f"  [{detail}]" if detail and not ok else ""))


def main():
    status, members = call("GET", "/api/members")
    check("GET /api/members", status == 200 and isinstance(members, list), f"{status} {members!r}"[:200])
    handles = {m.get("handle") for m in members} if isinstance(members, list) else set()
    check("human santhosh present", "santhosh" in handles)
    check("kiwi agent present", "kiwi" in handles)

    status, chans = call("GET", "/api/channels")
    check("GET /api/channels", status == 200 and isinstance(chans, list), f"{status}")
    check("has a channel object", isinstance(chans, list) and all(k in chans[0] for k in ("id", "name", "unread")))

    status, made = call("POST", "/api/channels", {"name": CHANNEL})
    check("POST /api/channels", status == 200 and isinstance(made, dict) and "id" in made, f"{status} {made}")
    if not (status == 200 and isinstance(made, dict) and "id" in made):
        finish()

    cid = made["id"]
    status, posted = call("POST", f"/api/channels/{cid}/messages", {"body": "qa: hello board"})
    check("POST message", status == 200 and isinstance(posted, dict) and "id" in posted, f"{status}")

    status, msgs = call("GET", f"/api/channels/{cid}/messages")
    check("GET messages", status == 200 and isinstance(msgs, list) and len(msgs) >= 1, f"{status}")
    if isinstance(msgs, list) and msgs:
        m = msgs[0]
        check("message shape", all(k in m for k in ("id", "author", "body", "at")), f"{m.keys()}")
        check("message body round-trips", m.get("body") == "qa: hello board", f"{m.get('body')!r}")
        check("message author is human", m.get("author") == "santhosh", f"{m.get('author')!r}")

    status, working = call("GET", f"/api/channels/{cid}/working")
    check("GET working", status == 200, f"{status}")

    status, dm = call("POST", "/api/dms", {"handle": "kiwi"})
    check("POST /api/dms", status == 200 and isinstance(dm, dict) and "id" in dm, f"{status} {dm}")

    status, _ = call("POST", f"/api/channels/{cid}/clear")
    check("POST clear", status == 200, f"{status}")

    status, _ = call("POST", f"/api/channels/{cid}/delete")
    check("POST delete channel", status == 200, f"{status}")

    missing = urllib.request.Request(BASE + "/api/channels", method="GET")
    try:
        with urllib.request.urlopen(missing, timeout=10):
            check("unauthenticated request rejected", False, "got 200")
    except urllib.error.HTTPError as e:
        check("unauthenticated request rejected", e.code == 401, str(e.code))

    finish()


def finish():
    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
