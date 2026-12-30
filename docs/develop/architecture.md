# Architecture

Ferret is a Cargo workspace of small crates. Everything that touches the disk lives
outside the UI crate and is tested on its own.

```
crates/
├── ferret-core     listing, sorting, search, file operations, places, previews,
│                   properties, hashing, settings, theme files, workers, platform layer
├── ferret-copy     the copy/move engine (plan, transfer, verify, conflicts)
├── ferret-plugins  manifest parsing, discovery, JSON-RPC calls with timeouts
└── ferret-app      the window: crisol/egui UI, commands, keymaps, views, dialogs
examples/           command-line programs using the crates (no window)
plugins/            bundled example plugins
themes/             bundled TOML themes
```

## The UI thread never waits

egui redraws the window every frame, so anything slow would freeze it. Ferret
follows one rule: **no blocking I/O on the UI thread.**

- `ferret_core::worker::spawn` runs a closure on a thread and returns a `Job`: a
  channel receiver plus a cancel flag. Dropping the `Job` cancels the work.
- Workers send results in batches and wake the UI with `request_repaint`; the UI
  drains the channels at the start of each frame (`App::poll_workers`).
- Long loops (search, size counting, hashing, copying) check the cancel flag between
  steps, so a cancel is immediate.

Folder listings, recursive search, previews, thumbnails, Miller columns, properties,
hashes, plugin calls and copies all follow this pattern.

## Commands

Every user action (menu, shortcut, button, context menu) becomes a `Command` value
handled in one place, `App::handle`. Menus are built as data (`menu::Menu`), measured,
then drawn, so all rows share one width and the tests can open and measure them.
Keyboard shortcuts are two `Keymap<Command>` tables: global ones that always work, and
list ones that are skipped while a text box has focus.

## The copy engine

`ferret_copy::start(spec)` plans the job (walks the sources), then transfers on its own
thread and talks to the UI through two channels: **events** out (planned items, per-file
state, progress, conflicts, log lines, the summary) and **controls** in (pause, resume,
cancel, conflict answers, verification). Files are written to `.name.ferret-part` and
renamed when complete; same-disk moves are renames. Speed is smoothed with an
exponential moving average, which also gives the ETA.

## Cross-platform

The code compiles for Linux, Windows and macOS from one source. The few differences
(permission bits, owner ids, inode identity, symbolic links) are in
`ferret_core::platform`. Disks come from `sysinfo`, the trash from `trash`, opening
files from `open`, and config folders from `dirs`. Each thing that a system does in its own way
is behind [one door](./systems).

## Plugins

A plugin is an external process: Ferret writes one JSON-RPC request line and reads one
response line, on a worker, with a timeout. Out-of-process plugins cannot crash
Ferret, can be written in any language, and need no stable Rust ABI. See the
[protocol](/plugins/protocol).
