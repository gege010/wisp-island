"""Smoke test for the CLI and the MCP server. Usage: python tests/smoke.py <path to wisp>"""
import json
import subprocess
import sys
import tempfile

exe = sys.argv[1]
data = tempfile.mkdtemp()


def run(args, stdin=""):
    p = subprocess.run([exe, "--data-dir", data, *args], input=stdin, capture_output=True, text=True, timeout=30)
    return p.returncode, p.stdout


usage = {"rate_limits": {"five_hour": {"used_percentage": 40}, "seven_day": {"used_percentage": 90}}, "context_window": {"used_percentage": 25}}
code, out = run(["--usage", "claude"], json.dumps(usage))
assert code == 0 and "5h 60%" in out and "7d 10%" in out and "ctx 75%" in out, out

code, out = run(["--pulse", "--json"])
src = [s for s in json.loads(out)["sources"] if s["source"] == "Claude Code"][0]
assert src["low"] and src["windows"][0]["leftPercent"] == 60, out

msgs = [
    {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "smoke", "version": "1"}}},
    {"jsonrpc": "2.0", "method": "notifications/initialized"},
    {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
    {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "wisp_toast", "arguments": {"body": "hello"}}},
]
code, out = run(["--mcp"], "\n".join(json.dumps(m) for m in msgs) + "\n")
replies = {r["id"]: r for r in map(json.loads, out.splitlines())}
names = [t["name"] for t in replies[2]["result"]["tools"]]
assert len(names) == 8 and "wisp_report_usage" in names, names
assert not replies[3]["result"].get("isError"), replies[3]

for args in (["todo", "09:30 standup", "--daily"], ["note", "hi"], ["status", "-t", "Build", "-p", "40"], ["toast", "done"]):
    code, _ = run(args)
    assert code == 0, args

code, out = run(["todo", "--list"])
assert code == 0, out
code, _ = run(["todo", "x", "--at", "25:00"])
assert code != 0

print("smoke: PASS")
