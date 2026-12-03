#!/usr/bin/env python3
"""Lumo board-tools smoke test.

Exercises the `lumo-board tool <name>` CLI and the CommonJS `lumo-board` plugin. Runs
against a throwaway BOARD_DB/LUMO_HOME and a stub `opencode` (`/bin/true`), so it never
touches real data and never spends a model call.

  LUMO_TOOL_BIN  the lumo-board binary (default: target/debug/lumo-board, then $PATH)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PLUGIN = os.path.join(ROOT, "plugins", "lumo-board", "index.js")
BIN = os.environ.get("LUMO_TOOL_BIN") or shutil.which("lumo-board") or os.path.join(ROOT, "target", "debug", "lumo-board")

checks = []


def check(name, ok, detail=""):
    checks.append((name, ok, detail))
    print(("  ok   " if ok else "  FAIL ") + name + (f"  [{detail}]" if detail and not ok else ""))


def run_tool(name, payload=None):
    p = subprocess.run(
        [BIN, "tool", name],
        input=json.dumps(payload or {}),
        capture_output=True,
        text=True,
        env=ENV,
        timeout=60,
    )
    return p


def tool(name, payload=None):
    p = run_tool(name, payload)
    if p.returncode != 0:
        raise RuntimeError(f"lumo-board tool {name}: {p.stderr.strip()}")
    return p.stdout.strip()


def main():
    if not os.path.isfile(BIN):
        print(f"  FAIL lumo-board binary not found at {BIN} (set LUMO_TOOL_BIN)")
        finish()
    if not os.path.isfile(PLUGIN):
        print(f"  FAIL plugin not found at {PLUGIN}")
        finish()

    # 1. ls: the seeded board.
    listing = json.loads(tool("ls"))
    handles = {a.get("handle") for a in listing.get("agents", [])}
    check("tool ls returns channels and agents", isinstance(listing.get("channels"), list) and "kiwi" in handles, f"{handles}")

    # 2. create_channel: opens once, then reuses.
    made = tool("create_channel", {"name": "tools-qa", "reason": "the board tools need a QA channel", "from": "kiwi", "agents": ["kiwi"]})
    check("tool create_channel", "✓ created #tools-qa" in made and "@kiwi" in made, made)
    again = tool("create_channel", {"name": "tools-qa", "reason": "the board tools need a QA channel", "from": "kiwi"})
    check("create_channel reuses an existing channel", "already exists" in again, again)

    # 3. dispatch to kiwi, synchronously, with a stub opencode.
    out = tool("dispatch", {"from": "kiwi", "channel": "tools-qa", "agent": "kiwi", "message": "hello there", "background": False})
    check("tool dispatch to kiwi", "posted message" in out and "@kiwi:" in out, out)

    # 4. read_channel sees the dispatch and its turn's reply.
    read = json.loads(tool("read_channel", {"channel": "tools-qa", "limit": 10}))
    bodies = [m.get("body") for m in read.get("messages", [])]
    check("tool read_channel", any("hello there" in (b or "") for b in bodies) and read.get("total", 0) >= 2, f"{bodies}")
    check("dispatch posted a reply", any(b == "(no reply)" for b in bodies), f"{bodies}")

    # 5. update_agent changes the card.
    card = json.loads(tool("update_agent", {"agent": "kiwi", "fields": {"persona": "qa helper"}}))
    check("tool update_agent", card.get("persona") == "qa helper" and card.get("handle") == "kiwi", card)

    # 6. export_channel as Markdown and JSON.
    md = tool("export_channel", {"channel": "tools-qa", "format": "md"})
    md_text = open(md).read() if os.path.isfile(md) else ""
    check("export_channel md", md_text.startswith("# #tools-qa") and "hello there" in md_text, f"{md}")
    js = tool("export_channel", {"channel": "tools-qa", "format": "json"})
    try:
        exported = json.load(open(js))
        ok_json = exported.get("channel") == "tools-qa" and len(exported.get("messages", [])) >= 2
    except (OSError, json.JSONDecodeError) as e:
        ok_json, exported = False, str(e)
    check("export_channel json", ok_json, f"{js} {exported!r}"[:200])

    # 7. dash is deliberately not ported.
    p = run_tool("dash", {"action": "list"})
    check("tool dash says it is not ported", p.returncode != 0 and "dash not ported yet" in p.stderr, f"{p.returncode} {p.stderr.strip()}")

    # 8. the plugin loads as CommonJS and reaches the CLI through LUMO_TOOL_BIN.
    plugin = subprocess.run(["node", "-e", PLUGIN_HARNESS], capture_output=True, text=True, env=ENV, timeout=60)
    check("plugin loads as CommonJS", "plugin: lumo-rune-board-tools setup: function" in plugin.stdout, f"{plugin.stdout.strip()} {plugin.stderr.strip()}"[:300])
    try:
        reply = json.loads(plugin.stdout.strip().splitlines()[-1])
        ok_ls = "channels" in reply.get("content", "")
    except (json.JSONDecodeError, IndexError):
        ok_ls, reply = False, plugin.stdout
    check("plugin lumo_ls reaches the CLI", ok_ls, f"{reply!r}"[:300])

    finish()


PLUGIN_HARNESS = r"""
const p = require(process.env.LUMO_PLUGIN);
const tools = [];
const ctx = {
  options: {},
  tool: { transform: async (fn) => fn({ namespace() {}, add(spec) { tools.push(spec); } }) },
  session: { hook: async () => {} },
};
(async () => {
  await p.setup(ctx);
  console.log(`plugin: ${p.id} setup: ${typeof p.setup}`);
  const ls = tools.find((t) => t.name === "ls");
  const out = await ls.execute({}, { sessionID: "ses_not_on_a_board" });
  console.log(JSON.stringify({ content: out && out.content }));
})();
"""


def finish():
    bad = [c for c in checks if not c[1]]
    print(f"\n  {len(checks) - len(bad)}/{len(checks)} checks passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    tmp = tempfile.mkdtemp(prefix="lumo-tools-qa-")
    ENV = dict(os.environ)
    ENV.update(
        BOARD_DB=os.path.join(tmp, "board.db"),
        LUMO_HOME=os.path.join(tmp, "home"),
        LUMO_WORKSPACE=os.path.join(tmp, "workspace"),
        LUMO_OPENCODE="/bin/true",
        OPENCODE_SERVER_URL="http://127.0.0.1:9",
        LUMO_TOOL_BIN=BIN,
        LUMO_PLUGIN=PLUGIN,
    )
    os.makedirs(ENV["LUMO_HOME"], exist_ok=True)
    os.makedirs(ENV["LUMO_WORKSPACE"], exist_ok=True)
    try:
        main()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
