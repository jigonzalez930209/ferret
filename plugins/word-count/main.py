#!/usr/bin/env python3
"""Ferret example plugin: one JSON-RPC request on stdin, one response on stdout."""
import json
import sys


def reply(result=None, error=None):
    msg = {"jsonrpc": "2.0", "id": 1}
    if error:
        msg["error"] = {"code": 1, "message": error}
    else:
        msg["result"] = result
    print(json.dumps(msg), flush=True)


req = json.loads(sys.stdin.readline())
if req.get("method") != "action/run":
    reply(error="unsupported method")
    sys.exit(0)
rows, total = [], [0, 0, 0]
for path in req["params"]["paths"]:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError as e:
        rows.append(f"{path}: {e.strerror}")
        continue
    counts = [text.count("\n"), len(text.split()), len(text)]
    total = [a + b for a, b in zip(total, counts)]
    rows.append(f"{path}: {counts[0]} lines, {counts[1]} words, {counts[2]} chars")
summary = f"{total[0]} lines, {total[1]} words, {total[2]} chars"
reply({"message": summary, "text": "\n".join(rows)})
