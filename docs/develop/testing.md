# Testing

```bash
cargo test --workspace                                  # everything
cargo clippy --workspace --all-targets -- -D warnings   # lints, warnings are errors
cargo fmt --all --check
```

## What is tested

| Suite | What it covers |
|---|---|
| `ferret-core` unit tests | Listing, natural sort, filter, search, unique names, rename, delete, properties, sizes with hard links, hashes, settings round-trip, theme parsing |
| `ferret-copy/tests/engine.rs` | Real copies in temporary folders: tree copy with verification, pause and resume, cancel cleaning up partial files, every conflict policy, "apply to all", moves, copying a folder into itself, a failing file that is logged while the rest continues |
| `ferret-plugins` | Discovery, calls, errors and timeouts, and the bundled examples (skipped without Python) |
| `ferret-app/tests/ui.rs` | The real app, headless, with egui_kittest: listing, selection, preview, details, views, settings, plugins, the copier |
| `ferret-app/tests/shortcuts.rs` | Every keyboard shortcut through real key events; Ctrl+C / Ctrl+X / Ctrl+V including files copied in another file manager; the mouse side buttons; **every menu opened and measured** (all rows the same width, exact height, an icon on each row); dragging the title bar |

## Screenshots

The UI tests can render each screen to PNG:

```bash
FERRET_SCREENSHOTS=/tmp/shots cargo test -p ferret-app --tests
```

CI does this on Linux and Windows, and on macOS with Apple silicon as a preliminary check that does
not stop the rest, and uploads the images as artifacts. The
pictures in this documentation come from it.

## In a real desktop

`scripts/desktop` starts a GNOME of its own, that nobody sees: with its own home, its own buses,
a mouse and a keyboard, and no way out to the internet. It does not touch the desktop of whoever
runs it.

```bash
cargo build --release -p ferret-app
scripts/desktop/all.sh target/release/ferret-rs      # pictures and logs in target/desktop
```

| Check | What it does |
|---|---|
| `first` | The first quarter of an hour of somebody new: the welcome, a folder, copy and paste into it, undo, search |
| `reader` | Orca, and what it says aloud, going through the files, the command palette and the settings with the keyboard. Only one Orca runs at a time |
| `share` | Files that go to and come from another program, by dragging and with the clipboard |

It needs `gnome-shell`, `orca`, Xwayland, `python3-gi` and GTK 3. On Windows,
`scripts/platform/windows-desktop.ps1` does the same with UI Automation, which is what Narrator and
NVDA read. It moves the pointer and takes the clipboard: not on a computer in use.
`scripts/platform/windows-nvda.ps1` runs NVDA itself and reads in its log what it said aloud.

### Files between Ferret and other programs

| | Ferret on Wayland | Ferret on X11 | Windows Server 2025 |
|---|---|---|---|
| Drag from Ferret to another program | ✓ | ✓ | ✓ |
| Drag from another program to a folder of Ferret | ✓ | ✓ | ✓ |
| Copy in Ferret, paste in another | ✓ | ✓ | ✓ |
| Copy or cut in another, paste in Ferret | ✓ | ✓ | ✓ |

Under GNOME, each with the other program on Wayland and on X11. Before, by hand: Thunar on X11, and
`wl-copy` and `wl-paste` on Sway. Not tried: the Explorer of Windows 10 and 11.

## Also in CI

- `tests/drift.rs` compares the layout of each view with `tests/drift/*.txt`. After an
  intended change, `UPDATE_DRIFT=1 cargo test -p ferret-app --test drift` writes them again.
- `tests/budget.rs` (release, `--ignored`) fails if starting, listing, searching or memory
  go over their budget.
- `fuzz/` breaks the readers of text, archives, solids and plugins with random input; `cargo deny check` looks
  for known problems in the dependencies.
- `scripts/test-keyring.sh` tests saved passwords in a keyring of its own.
