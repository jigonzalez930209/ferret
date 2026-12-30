"""One question as a line of JSON comes in, and one answer as a line of JSON goes out."""
import html
import json
import os
import sys


def read(path):
    with open(path, encoding="utf-8", errors="replace") as file:
        return file.read()


def lines_of(path):
    return len(read(path).splitlines())


def answer(method, params):
    if method == "action/run":
        paths = params["paths"]
        text = "\n".join("%6d  %s" % (lines_of(p), os.path.basename(p)) for p in paths)
        return {"message": "%d lines" % sum(map(lines_of, paths)), "text": text}
    if method == "preview/render":
        return {"text": read(params["path"])[:20000]}
    if method == "files/columns":
        folder, names = params["path"], params["names"]
        return {"columns": {n: {"lines": lines_of(os.path.join(folder, n))} for n in names}}
    if method == "convert/run":
        with open(params["out"], "w", encoding="utf-8") as new:
            new.write("<!doctype html><meta charset=utf-8><pre>%s</pre>\n" % html.escape(read(params["path"])))
        return {}
    raise ValueError("unknown question: " + method)


request = json.loads(sys.stdin.buffer.readline())
reply = {"jsonrpc": "2.0", "id": request["id"]}
try:
    reply["result"] = answer(request["method"], request["params"])
except Exception as error:  # Ferret shows it to the user.
    reply["error"] = {"code": 1, "message": str(error)}
print(json.dumps(reply), flush=True)
