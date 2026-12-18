#!/usr/bin/env python3
"""Tiny client of the IDE's MCP server (POST /mcp).  mcp.py PORT call TOOL [JSON]  |  mcp.py PORT find NAME [ROLE] [ROOT]  |  mcp.py PORT tree [ROOT]"""
import json, sys, urllib.request

port, cmd = sys.argv[1], sys.argv[2]

def rpc(method, params):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
    req = urllib.request.Request(f"http://127.0.0.1:{port}/mcp", body, {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"})
    text = urllib.request.urlopen(req, timeout=120).read().decode()
    for line in text.splitlines():
        if line.startswith("data:"):
            text = line[5:]
    return json.loads(text)

def call(tool, args):
    r = rpc("tools/call", {"name": tool, "arguments": args})
    if "error" in r:
        raise SystemExit(json.dumps(r["error"]))
    res = r["result"]
    if res.get("structuredContent") is not None:
        return json.dumps(res["structuredContent"])
    return "".join(c.get("text", "") for c in res.get("content", []))

def walk(n, out):
    out.append(n)
    for c in n.get("children", []) or []:
        walk(c, out)

if cmd == "closedlg":
    d = json.loads(call("get_dialog", {}))
    if not d.get("open"):
        sys.exit(1)
    names = {str(b["name"]).replace("&", "").strip().lower(): b for b in d.get("buttons", []) if not b.get("disabled")}
    for want in ("don't save", "discard", "no", "close"):
        if want in names:
            call("ui_click", {"id": names[want]["id"]})
            print("closed with", want)
            sys.exit(0)
    call("ui_key", {"key": "Escape"})
    print("Escape")
elif cmd == "call":
    print(call(sys.argv[3], json.loads(sys.argv[4]) if len(sys.argv) > 4 else {}))
elif cmd in ("find", "tree"):
    a = sys.argv[3:]
    root = a[-1] if cmd == "tree" and a else (a[2] if len(a) > 2 else "window")
    t = json.loads(call("get_ui_tree", {"root": root, "interactive_only": False}))
    nodes = []
    walk(t["tree"], nodes)
    if cmd == "tree":
        for n in nodes:
            print(n.get("id"), n.get("role"), repr(n.get("name")), n.get("value", ""), n.get("bounds", ""))
    else:
        want, role = a[0].lower(), (a[1].lower() if len(a) > 1 and a[1] else "")
        nth = int(a[3]) if len(a) > 3 else 0
        for n in nodes:
            if want in str(n.get("name", "")).replace("&", "").lower() and (not role or role in str(n.get("role", "")).lower()):
                if nth > 0:
                    nth -= 1
                    continue
                print(n["id"]); break
        else:
            sys.exit(1)
