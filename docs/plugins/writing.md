# Writing a plugin

This walk-through builds **Line count**: an action that counts the lines of the
selected files.

> Prefer to start from working code? Copy a template from `plugins/templates`
> (`python`, `javascript` or `rust`). Each has:
> - a batch action that also appears as a toolbar button;
> - a previewer;
> - a My PC widget;
> - the `write` permission request.

## 1. The folder

```
line-count/
├── plugin.toml
└── main.py
```

Put it in the user plugins folder, or point `FERRET_PLUGIN_PATH` at its parent folder
while you develop it.

## 2. The manifest

```toml
id = "line-count"            # unique, lower case
name = "Line count"
version = "0.1.0"
description = "Counts the lines of the selected files."
api = 1                      # protocol version (1 is enough here; the last one is 4)
command = ["python3", "main.py"]   # run inside the plugin folder

[[actions]]
id = "count"
title = "Count lines"
when = "file"                # file | dir | any | background
extensions = ["txt", "md", "rs", "py"]   # optional: only for these
```

On Windows, Ferret runs `python` (or the `py` launcher) when `python3` is missing, so
the same manifest works everywhere.

## 3. The program

```python
#!/usr/bin/env python3
import json, sys

request = json.loads(sys.stdin.readline())
paths = request["params"]["paths"]

lines = []
for path in paths:
    with open(path, encoding="utf-8", errors="replace") as f:
        lines.append(f"{path}: {sum(1 for _ in f)} lines")

print(json.dumps({
    "jsonrpc": "2.0",
    "id": request["id"],
    "result": {"message": f"{len(paths)} files counted", "text": "\n".join(lines)},
}), flush=True)
```

## 4. Try it

1. Open **Settings › Plugins** and enable **Line count**.
2. Right-click a text file: **Count lines** is in the menu.
3. The `message` shows as a notification; the `text` opens in a result window.

You can also test the program without Ferret:

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"action/run","params":{"action":"count","paths":["/etc/hostname"]}}' \
  | python3 main.py
```

## A previewer

Add a `[[previewers]]` table and answer the `preview/render` method:

```toml
[[previewers]]
extensions = ["log"]
```

```python
if request["method"] == "preview/render":
    path = request["params"]["path"]
    with open(path, encoding="utf-8", errors="replace") as f:
        tail = f.readlines()[-50:]
    reply = {"text": "".join(tail)}
```

The `text` is shown in the previewer in a monospace font.

A heavy previewer, or one of long documents, can use API 4: a program that
[stays ready](protocol.md#sessions-api-4), [pages on demand](protocol.md#preview-page-api-4) and
[controls](protocol.md#controls-api-4) in the header.

## Its help

Put a `help.md` in the folder of the plugin, next to `plugin.toml`. Its page appears in
**Help › User Guide**, under **Plugins**, as soon as the plugin is installed. Add other
languages as `help.es.md`, `help.fr.md`…

```
line-count/
├── plugin.toml
├── help.md
├── help.es.md
└── main.py
```

- Ferret already draws what the plugin adds and shows its version and its switch: tell how to
  use it, what it does not do and what to do when something fails.
- It is Markdown: headings, lists, tables, `code`, <kbd>keys</kbd> and links. Pictures and
  HTML are not shown.
- Up to 256 KB. Without a `help.md`, the page is made from the manifest.
- Ferret versions before 0.25 ignore these files.

## Tips

- Read exactly **one** line and print exactly **one** line. Anything printed on
  stderr is ignored (and shown in the log when it fails).
- Return `"refresh": true` when your action changed files in the folder, so Ferret
  reloads it.
- Report problems with a JSON-RPC `error` object: its `message` is shown to the user.
