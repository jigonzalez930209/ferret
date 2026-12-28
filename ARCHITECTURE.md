# Ferret — Architecture

Ferret is a native desktop file explorer built on **crisol 1.21.0** (egui 0.38 workbench, from crates.io).

## 1. What is reused from `~/github`

| Source | Reused pattern |
|---|---|
| `crisol` (1.21.0, crates.io) | `WorkbenchApp` + `show_workbench`, `TitleBar`/`title_menu`, `TabStrip`, `Tree`, `split_panes`, `StatusBar`, `Dialog`/`ConfirmDialog`/`NameDialog`, `Toasts`, `Icons` + `MaterialIcons` (file icons), `ThemeState` (9 themes, follow system, accent, `set_custom` for hot-loaded themes), `WorkbenchStyle` (density/corners), `Keymap<Command>` |
| `crisol/templates/app` | One `Command` enum handled in one `App::handle`; `logic` before `ui`; settings saved atomically (tmp + rename) in the XDG config dir; `Appearance` → `style::set` + `set_accent` |
| `md-view-rs` | Workspace layout `crates/*`, `[workspace.lints]` (`unsafe_code = forbid`, `unwrap/expect/panic = deny`, allowed in tests via `clippy.toml`), `rust-toolchain.toml`, `rustfmt.toml max_width = 120`, worker modules (`search_worker.rs`, `load_job.rs`) that post results through channels and call `ctx.request_repaint()`, `env_logger` logging, `dirs` + `open` crates, dual MIT/Apache-2.0 licence |
| `git-herder/crates/plugin-host` | Plugin model: folder with a `plugin.toml` manifest + a program speaking **JSON-RPC 2.0 over stdio**, permissions declared in the manifest, consent before activation, timeouts. Chosen over WASM because it needs no runtime, plugins can be written in any language (shell, Python, Rust) and the host stays small. |
| `crossbeam-channel` (git-herder) | All worker ↔ UI communication. |

## 2. Crates

```
crates/
  ferret-core     # no UI: listing, sorting, filtering, search, file ops, trash,
                  # properties (recursive size, perms/chmod, hashes), preview loading,
                  # thumbnails, mounts, settings + theme files (TOML, XDG)
  ferret-copy     # TeraCopy-style transfer engine: job queue, workers, pause/resume/
                  # cancel, metrics (speed/avg/ETA), verification, conflicts, error log
  ferret-plugins  # manifest discovery, enable/disable, JSON-RPC process host
  ferret-confine  # Windows only: starts a plugin inside a Job Object with low integrity. The only crate with `unsafe`
                  # (manifest.rs, protocol.rs, runner.rs, sandbox.rs)
  ferret-app      # binary `ferret-rs`: crisol UI only; owns state + Command enum
                  # big screens are split as `foo.rs` + `foo/*.rs` (app/, views/,
                  # preview/, help/, settings_ui/)
plugins/          # example plugins (shipped, installable)
themes/           # bundled custom theme TOMLs (Ferret design tokens)
```

Rule: `ferret-app` never touches the file system on the render thread. Every
read/scan/decode/hash goes through a `ferret-core` job (`std::thread` + channel) whose
result is drained in `App::logic` and followed by `ctx.request_repaint()` from the worker.
Jobs carry a generation id / `Arc<AtomicBool>` cancel flag so stale results (e.g. preview
of a previous selection) are dropped.

## 3. Screen → crisol mapping

### 3.1 Explorer + previewer

| Mockup element | crisol |
|---|---|
| Undecorated window, app name, search glyph, menu | `show_title_bar` + `title_menu` (File/Edit/View/Go/Help), window buttons |
| Sidebar: Home, Recent, Starred, Network, Trash / user dirs / disk usage card | `WorkbenchApp::sidebar` with custom rows (`Icons` Lucide glyph + label), `section_header`, disk card with progress bar from `statvfs` (worker) |
| Back / forward, breadcrumbs, Ctrl+L editable path | `IconButton` + breadcrumb buttons; toggles to `TextField` on Ctrl+L |
| View switch list / grid / columns, preview toggle, settings | `SegmentedControl`-style `IconButton`s (selected state) |
| Tabs Ctrl+T, Alt+1..9 | `TabStrip` (`tab_strip`), one `Tab` model per tab with its own history |
| Detailed list: chevron, icon, name, size/items, modified, star | Virtualised `egui::ScrollArea::show_rows`, sortable header row, `MaterialIcons` file/folder icons, star toggles favourites |
| Grid view with thumbnails | Wrapped tiles, thumbnails decoded by a worker (`image` crate) into an LRU texture cache |
| Column (Miller) view | Horizontal scroll of column lists |
| Context menu (new file / folder, copy F5, details Alt+Enter…) | `response.context_menu` with `MenuButton` rows; plugin actions appended |
| Status bar `24 elem. · 48.2 KB` + key hints | `StatusBar` |
| Right previewer (300 pt): code, metadata, Details / Open buttons | `right_panel`: plugin blocks and frames, plain-text fallback, image texture, metadata grid, `Button`s |

### 3.2 Folder views + details dialog

`Dialog` (width 460) with header icon + name + type/size; key/value grid in mono font:
location, MIME, size (recursive, live from a worker), item count, created/modified/
accessed, permissions as `rwx` checkboxes + octal (applied with `chmod`), symlink target,
SHA-256 / BLAKE3 computed on demand with progress.

### 3.3 Native copier

Non-modal `egui::Window`-free overlay built with `Dialog`-style frame: header with live
speed, totals line `Copying X of Y`, `source → dest`, progress bar + percent + ETA,
speed sparkline (crisol `Plot` line series of the last 60 samples), conflict banner with
Replace / Skip / Replace if newer / Rename / *apply to all*, per-file list with state
badges (`Badge` tones: pending/copying/verified/skipped/error), "Verify hash" switch,
Pause/Resume, Cancel, error log. The engine itself is `ferret-copy`.

The mockup's "io_uring", "16 hilos" and "ZSTD" labels are decorative; Ferret reports the
real engine (buffered copy, 1 worker per job) and does not fake compression.

### 3.4 Settings, themes and plugins

`Dialog` (width 760) with left nav (Themes & mode, Plugins, Shortcuts, Copy engine,
General) and right page. Themes page: follow-system switch, grid of theme cards (the
9 built-in `ThemeId`s plus custom themes from `~/.config/ferret-rs/themes/*.toml`, reloaded
when the folder changes — polled by a watcher thread), accent, density. Plugins page:
discovered plugins with enable switch, permissions and description.

### 3.5 Design tokens → crisol

| Token (design system) | crisol |
|---|---|
| dark/light `primary`, `surface*`, `outline-variant`, `error`, … | `Theme` tokens: built-in `GithubDark`/`GithubLight` already match (`#0D1117`, `#161B22`, `#30363D`); the bundled `themes/ferret-dark.toml` / `ferret-light.toml` encode the design-system values exactly (`accent #58A6FF/#0969DA`, `surface #161B22`, `surface_raised #1C2128`, …) through `Theme { .. }` and `ThemeState::set_custom` |
| `success / warning / info` | `Theme::success`, `warning`, `accent` → `Tone::{Success, Warning, Accent}` |
| Inter / JetBrains Mono | crisol default proportional font; `egui::FontFamily::Monospace` for paths, sizes, perms, hashes |
| spacing 4/8/16/24/32 | `metrics` + `ui.add_space` constants in `ferret-app::ui::spacing` |
| radius 4/6/8 | `WorkbenchStyle` (`control()` = 6, `container()` = 8) |
| title 40 / tabs 32 / sidebar 224 / preview 300 / status 26 | `metrics::TITLE_HEIGHT`, `TAB_HEIGHT`, sidebar default width 224, right panel 300, `STATUS_HEIGHT` |
| motion 80 ms, reduced motion | crisol `ANIMATION_TIME`, `ThemeState::reduced_motion` |

## 4. Plugins

`~/.local/share/ferret-rs/plugins/<id>/plugin.toml` (and bundled `plugins/`):

```toml
id = "word-count"
name = "Word count"
version = "0.1.0"
description = "Counts lines and words of text files."
api = 3                              # 1 and 2 still load
command = ["sh", "main.sh"]          # run with the plugin folder as cwd
[[actions]]                          # context-menu entries
id = "count"
title = "Count words"
when = "file"                        # file | dir | any | selection
[[previewers]]                       # custom previewer by extension
extensions = ["csv"]
```

Protocol: one JSON object per line. Host → plugin
`{"jsonrpc":"2.0","id":1,"method":"action/run","params":{"action":"count","paths":[...]}}`
or `preview/render`. Plugin → host result `{ "message": "...", "text": "...", "refresh": bool }`.
Each call runs the process with a timeout on a worker thread; output is length-limited
and treated as plain text. Plugins are disabled until enabled in Settings (state stored
in `settings.toml`). Examples: `plugins/word-count` (action) and `plugins/csv-preview`
(previewer, aligns CSV columns).

## 5. Persistence

`~/.config/ferret-rs/settings.toml` (atomic write): theme, follow system, accent, density,
default view, per-folder view modes, show hidden, favourites, enabled plugins, copy
defaults (verify, hash algorithm, conflict policy). Missing/invalid file → defaults.

## 6. Phases

1. **Base + design system + explorer**: workspace, lints, core listing/sort/filter/
   search, file ops + trash, app shell (title bar, sidebar, tabs, breadcrumbs, history,
   list view, context menu, shortcuts). Tests for core.
2. **Views + details + previewer**: grid (thumbnails) and columns views, per-folder view
   persistence, properties dialog with recursive size, chmod, hashes; async previewer
   with cancellation. Tests for size walker / hashing / chmod.
3. **Copy engine**: `ferret-copy` + dialog. Integration tests in temp dirs: pause/resume,
   cancel, conflicts, verification, error tolerance.
4. **Settings + themes + plugins**: dialog, TOML themes hot-loaded, plugin host + 2
   example plugins. Tests for settings round-trip, theme parsing, plugin RPC.
5. **Polish**: shortcuts table, packaging (`.desktop` file, `scripts/package.sh`).

Each phase ends with `cargo check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test`.
