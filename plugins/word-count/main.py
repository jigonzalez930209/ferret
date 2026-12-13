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
MAX_BYTES = 64 * 1024 * 1024
CHUNK_SIZE = 1024 * 1024

rows, total = [], [0, 0, 0]
for path in req["params"]["paths"]:
    try:
        lines = words = chars = read_bytes = 0
        in_word = False
        truncated = False
        with open(path, encoding="utf-8", errors="replace") as f:
            while read_bytes < MAX_BYTES:
                chunk = f.read(min(CHUNK_SIZE, MAX_BYTES - read_bytes))
                if not chunk:
                    break
                read_bytes += len(chunk.encode("utf-8", errors="replace"))
                lines += chunk.count("\n")
                chars += len(chunk)
                for ch in chunk:
                    if ch.isspace():
                        in_word = False
                    elif not in_word:
                        in_word = True
                        words += 1
            if f.read(1):
                truncated = True
    except OSError as e:
        rows.append(f"{path}: {e.strerror}")
        continue
    counts = [lines, words, chars]
    total = [a + b for a, b in zip(total, counts)]
    suffix = " (truncated at 64 MiB)" if truncated else ""
    rows.append(f"{path}: {counts[0]} lines, {counts[1]} words, {counts[2]} chars{suffix}")
summary = f"{total[0]} lines, {total[1]} words, {total[2]} chars"
reply({"message": summary, "text": "\n".join(rows)})
