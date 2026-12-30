# Plugins

Plugins add **actions** to the right-click menu and **previewers** for file types
Ferret does not know. A plugin is a folder with:

- `plugin.toml`, the manifest: what it adds and how to run it;
- a program in **any language** (Python, a shell script, a compiled binary…).

For each call (or once, if the plugin [stays ready](protocol.md#sessions-api-4)) Ferret starts the program inside the plugin folder, writes **one JSON
line** to its standard input and reads **one JSON line** back. There is no library to
link and no ABI to match: if a program can read stdin and print JSON, it can be a plugin.

![The Plugins page in Settings](/screenshots/plugins.png)

## Installing and enabling

1. Copy the plugin folder into the user plugins folder (see
   [Files and folders](/customize/files)).
2. Open **Settings › Plugins**: the plugin is listed with its description.
3. Switch it on. **Plugins are always off until you enable them.**

If a manifest is invalid, the page shows the error and the other plugins keep working.

## Safety

- On Linux with bubblewrap installed, and on Windows, plugins run in a **sandbox**:
  - They can read files but not change them.
  - They can't start other programs.
  - They can't go online. On Windows, this one is not enforced.
  - Their memory use is capped.
- A plugin that needs more (changing files, the internet, running programs) asks
  the first time. You can revoke this in Settings → Plugins.
- Without the sandbox (other systems, or turned off), a plugin runs with **your**
  permissions, like any program you start. Only install plugins you trust.
- Calls run on background threads with a time limit (30 s for actions, 10 s for
  previews). A plugin that hangs is stopped, and Ferret never waits for it.
- Output is capped at 1 MB and shown as plain text.

## Next

- [Write a plugin](/plugins/writing) in five minutes with **New Plugin**, or start from a template in
  `plugins/templates` (Python, JavaScript or Rust).
- [Protocol reference](/plugins/protocol).
- [Bundled examples](/plugins/examples): `word-count` and `csv-preview`.
