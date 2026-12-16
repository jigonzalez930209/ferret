"""A Ferret plugin: one JSON-RPC request on stdin, one response on stdout."""
import datetime
import json
import os
import sys


def shout(paths):
    made = []
    for path in paths:
        stem, ext = os.path.splitext(path)
        target = stem + ".upper" + ext
        with open(path, encoding="utf-8", errors="replace") as src:
            text = src.read()
        with open(target, "w", encoding="utf-8") as out:
            out.write(text.upper())
        made.append(os.path.basename(target))
    return {"message": "Made " + ", ".join(made), "refresh": True}


def preview(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return {"text": f.read(20000)}


def widget(name):
    now = datetime.datetime.now()
    return {"message": now.strftime("%A %d"), "text": now.strftime("%B %Y · week %V")}


def main():
    request = json.loads(sys.stdin.readline())
    params = request.get("params", {})
    method = request.get("method")
    try:
        if method == "action/run" and params.get("action") == "shout":
            result = shout(params["paths"])
        elif method == "preview/render":
            result = preview(params["path"])
        elif method == "widget/render":
            result = widget(params.get("widget"))
        else:
            raise ValueError("unknown request: %s" % method)
        reply = {"jsonrpc": "2.0", "id": request.get("id"), "result": result}
    except Exception as e:  # Shown to the user as the error message.
        reply = {"jsonrpc": "2.0", "id": request.get("id"), "error": {"code": 1, "message": str(e)}}
    print(json.dumps(reply))


main()
