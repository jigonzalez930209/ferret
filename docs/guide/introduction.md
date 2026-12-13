# Introduction

Ferret is a desktop file explorer for **Linux, Windows and macOS**. It is a single
native program written in Rust on [crisol](https://github.com/jigonzalez930209/crisol),
an egui-based workbench library. It has no web view and needs no runtime.

![Ferret](/screenshots/list-preview.png)

## What makes it different

- **The window never freezes.** Reading folders, searching, previewing, making
  thumbnails, hashing and copying all happen on background workers. Moving the
  selection cancels the work that is no longer needed.
- **A real copier.** Ferret has its own copy engine with a queue, pause and resume,
  speed and ETA, checksum verification, conflict rules and an error log. One unreadable
  file never stops the whole batch. See [The copier](/explorer/copier).
- **Keyboard first, mouse friendly.** Every command has a shortcut, and the mouse side
  buttons go back and forward. See [Keyboard and mouse](/customize/shortcuts).
- **Yours to shape.** Nine built-in themes, TOML themes that reload as you save them,
  and [plugins](/plugins/) written in any language.

## Where to go next

- [Install Ferret](/guide/installation)
- [First steps](/guide/first-steps): a five-minute tour
- [The window at a glance](/guide/interface)
