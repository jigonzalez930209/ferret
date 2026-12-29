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

CI does this on Linux and Windows (macOS is paused) and uploads the images as artifacts. The
pictures in this documentation come from it.

## Files between Ferret and other programs

| | X11 | Wayland | Windows |
|---|---|---|---|
| Copy or cut in Ferret, paste in another | Tried with Thunar | Tried with `wl-paste` on Sway | Test in CI, read by PowerShell |
| Copy or cut in another, paste in Ferret | Tried with Thunar and `xclip` | Tried with `wl-copy` on Sway | Not tried with the Explorer |
| Drag from Ferret to another | Tried with Thunar | Not tried again since 0.35 | Not tried again since 0.35 |
| Drag from another to a folder of Ferret | Tried with Thunar | Not tried again since 0.35 | Not tried with the pointer of 0.38 |

It is tried by hand, in a container with its own screen (Xvfb and `xdotool`, or Sway and `wtype`):
tests do not touch the clipboard nor the pointer of whoever runs them.

## Also in CI

- `tests/drift.rs` compares the layout of each view with `tests/drift/*.txt`. After an
  intended change, `UPDATE_DRIFT=1 cargo test -p ferret-app --test drift` writes them again.
- `tests/budget.rs` (release, `--ignored`) fails if starting, listing, searching or memory
  go over their budget.
- `fuzz/` breaks the readers of text, archives, solids and plugins with random input; `cargo deny check` looks
  for known problems in the dependencies.
- `scripts/test-keyring.sh` tests saved passwords in a keyring of its own.
