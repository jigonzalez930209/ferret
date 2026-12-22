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

## Also in CI

- `tests/drift.rs` compares the layout of each view with `tests/drift/*.txt`. After an
  intended change, `UPDATE_DRIFT=1 cargo test -p ferret-app --test drift` writes them again.
- `tests/budget.rs` (release, `--ignored`) fails if starting, listing, searching or memory
  go over their budget.
- `fuzz/` breaks the text and archive readers with random input; `cargo deny check` looks
  for known problems in the dependencies.
- `scripts/test-keyring.sh` tests saved passwords in a keyring of its own.
