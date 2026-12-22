# Plugins

Plugins teach Ferret new things: to preview more kinds of files, to add actions to the
right-click menu, or to show the state of a Git repository.

## Installing one

1. Open **Settings › Plugins** and choose **Marketplace**.
2. Press **Install** on the one you want.
3. Switch it on with the eye of its card, under **Installed**. A plugin does nothing until
   you do.

Its help appears here, under **Plugins**, as soon as it is installed, and leaves when you
uninstall it. The question mark of its card opens it too.

## When several can show the same

The previewer has a button, **Shown with…**, to choose which one shows it. Ferret remembers it
for all the files of that kind.

## Your files are safe

- On Linux with bubblewrap, plugins run in a **sandbox**: they can read files, but not change
  them or use the internet.
- One that needs more **asks the first time**. You can change your answer in its card.
- Without the sandbox, a plugin runs with your permissions, like any program. Only install
  those you trust.
- A plugin that hangs is stopped, and Ferret never waits for it.

## Making one

A plugin is a folder with a `plugin.toml` and a program in any language. See
[how to write one](/plugins/writing).
