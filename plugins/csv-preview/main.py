#!/usr/bin/env python3
"""Ferret example previewer: renders the first 200 rows of a CSV/TSV as a text table."""
import csv
import json
import sys

req = json.loads(sys.stdin.readline())
out = {"jsonrpc": "2.0", "id": 1}
try:
    path = req["params"]["path"]
    delimiter = "\t" if path.lower().endswith(".tsv") else ","
    with open(path, newline="", encoding="utf-8", errors="replace") as f:
        rows = [row for _, row in zip(range(200), csv.reader(f, delimiter=delimiter))]
    widths = [0] * max((len(r) for r in rows), default=0)
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = min(max(widths[i], len(cell)), 40)
    lines = []
    for n, row in enumerate(rows):
        lines.append(" | ".join(cell[:40].ljust(widths[i]) for i, cell in enumerate(row)).rstrip())
        if n == 0:
            lines.append("-+-".join("-" * w for w in widths))
    out["result"] = {"text": "\n".join(lines)}
except Exception as e:  # report any failure to the host
    out["error"] = {"code": 1, "message": str(e)}
print(json.dumps(out), flush=True)
