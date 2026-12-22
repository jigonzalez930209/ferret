<p align="center"><img src="assets/logo.svg" width="96" alt=""></p>

# Ferret

[![CI](https://github.com/jigonzalez930209/ferret/actions/workflows/ci.yml/badge.svg)](https://github.com/jigonzalez930209/ferret/actions/workflows/ci.yml)
[![Docs](https://github.com/jigonzalez930209/ferret/actions/workflows/docs.yml/badge.svg)](https://jigonzalez930209.github.io/ferret/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

A fast, native file explorer for **Linux, Windows and macOS**, written in Rust on
[crisol](https://github.com/jigonzalez930209/crisol) (egui). Nothing blocks the window:
listing, search, previews, hashing and copies run in the background.

**[Documentation](https://jigonzalez930209.github.io/ferret/)** ·
**[Download](https://github.com/jigonzalez930209/ferret/releases)** ·
[Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

![Ferret](docs/public/screenshots/list-preview.png)

- **Explorer**: sidebar (Home, Recent, Starred, Trash, user folders, disks with usage),
  tabs, back/forward history, breadcrumbs with an editable path (Ctrl+L), instant filter
  and recursive search (Enter), list / grid (cached thumbnails) / Miller-column views
  remembered per folder, inline rename, context menus, trash and permanent delete.
- **Disk usage map**: interactive 4-mode visualizer (**Treemap**, **Rings chart / Sunburst**,
  **Icicle cascade**, and **Packed bubbles**) with 4-level depth, distinct colors for
  folders and files, synced legend, and drill-down navigation.
- **Previewer**: images, hex dump for binaries, structured folder contents (icons,
  folders first, name and size), metadata. Markdown, HTML, highlighted code, PDF, Office
  and SVG come from official plugins. Loaded on a worker and cancelled when the
  selection moves.
- **Details**: MIME type, live recursive size, timestamps, owner, editable permissions
  (chmod), symlink target, SHA-256 / BLAKE3 on demand.
- **Copier**: own copy/move engine with a queue, per-file state, pause/resume/cancel,
  live and average speed, ETA, speed history, optional checksum verification, conflict
  resolution with "apply to all", and an error log that never stops the batch.
- **Settings**: 9 built-in crisol themes plus TOML themes hot-loaded from
  `~/.config/ferret-rs/themes/`, accent, density, text size and interface scale, plugins, shortcuts, copy engine.
- **Plugins**: `plugin.toml` + any program speaking JSON-RPC on stdio. Examples:
  [`plugins/word-count`](plugins/word-count) (context action) and
  [`plugins/csv-preview`](plugins/csv-preview) (previewer).

## Install

Download the package for your system from the
[releases page](https://github.com/jigonzalez930209/ferret/releases):
`.tar.gz` for Linux, `.zip` for Windows and a `Ferret.app` zip for macOS. See the
[installation guide](https://jigonzalez930209.github.io/ferret/guide/installation).

## Build and run

```bash
cargo run --release -p ferret-app -- ~/some/folder
cargo test                                   # core, copier, plugins, UI (headless)
cargo clippy --all-targets -- -D warnings
FERRET_SCREENSHOTS=/tmp/shots cargo test -p ferret-app --test ui   # PNGs of each screen
scripts/package.sh                           # dist/ferret-rs-<ver>-linux-<arch>.tar.gz
PREFIX=~/.local scripts/package.sh install
```

crisol is a path dependency: clone it next to this repository (`../crisol`).
Runnable command-line examples of the crates are in [`examples/`](examples).

## Files

| Linux | Windows | macOS | Content |
|---|---|---|---|
| `~/.config/ferret-rs/settings.toml` | `%APPDATA%\ferret-rs\settings.toml` | `~/Library/Application Support/ferret-rs/settings.toml` | Settings |
| `~/.config/ferret-rs/themes/` | `%APPDATA%\ferret-rs\themes\` | `~/Library/Application Support/ferret-rs/themes/` | Custom themes |
| `~/.local/share/ferret-rs/plugins/` | `%APPDATA%\ferret-rs\plugins\` | `~/Library/Application Support/ferret-rs/plugins/` | User plugins |

## Writing a plugin

```toml
id = "hello"
name = "Hello"
version = "0.1.0"
api = 1
command = ["python3", "main.py"]   # run inside the plugin folder

[[actions]]                        # when = file | dir | any | background
id = "greet"
title = "Say hello"
when = "any"

[[previewers]]
extensions = ["log"]
```

Ferret writes one line, `{"jsonrpc":"2.0","id":1,"method":"action/run","params":{"action":"greet","paths":[…]}}`
(or `preview/render` with `{"path": …}`), and reads one line back:
`{"jsonrpc":"2.0","id":1,"result":{"message":"…","text":"…","refresh":false}}`.
Plugins are disabled until switched on in Settings › Plugins; each call has a timeout.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at
your option.
