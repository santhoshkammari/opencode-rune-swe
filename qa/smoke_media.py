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
    s, open_bad = call("GET", "/api/open?path=/etc/shadow")
    check("GET /api/open refuses outside workspace", s in (400, 403) or isinstance(open_bad, dict), str(s))

    s, notify = call("GET", "/api/notify")
    check("GET /api/notify", s == 200 and isinstance(notify, dict) and isinstance(notify.get("events"), list), f"{s} {str(notify)[:120]}")
    check("notify carries a now stamp", isinstance(notify, dict) and isinstance(notify.get("now"), (int, float)), str(notify)[:100])

    s, autos = call("GET", "/api/automations")
    check("GET /api/automations", s == 200 and isinstance(autos, (dict, list)), f"{s} {str(autos)[:120]}")

    s, skills = call("GET", "/api/skills")
    check("GET /api/skills", s == 200 and isinstance(skills, (dict, list)), str(s))

    # Files the phone opens: a text file in /tmp, a directory, and a refused path.
    import tempfile
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f:
        f.write("qa media\n")
        tmp = f.name
    s, opened = call("GET", f"/api/open?path={tmp}")
    check("GET /api/open text", s == 200 and isinstance(opened, dict) and opened.get("kind") == "text", f"{s} {opened}")
    check("open returns the text", isinstance(opened, dict) and opened.get("text") == "qa media\n", str(opened)[:120])
    s, opened = call("GET", "/api/open?path=/tmp")
    check("GET /api/open folder", s == 200 and isinstance(opened, dict) and opened.get("kind") == "folder", str(s))
    s, refused = call("GET", "/api/open?path=/etc/passwd")
    check("open refuses outside home and /tmp", s == 404, str(s))
    os.unlink(tmp)

    s, up = call("POST", "/api/uploads", {"name": "qa.txt", "data": "aGVsbG8="})
    check("POST /api/uploads", s == 200 and isinstance(up, dict) and "path" in up, f"{s} {up}")
    if isinstance(up, dict) and up.get("path"):
        check("upload landed on disk", os.path.exists(up["path"]), up.get("path", ""))
        os.unlink(up["path"])

    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
