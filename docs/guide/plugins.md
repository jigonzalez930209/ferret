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

## What they add

Besides previews and actions, a plugin can add (Ferret 0.47):

- **Columns** to the list: right-click on the titles to choose them.
- **Small pictures** of its files in the grid, and their **text** for the search with `content:`.
- Formats for **Convert to…**, in the menu of the files.
- **Places** in the sidebar, that open as a folder.

## Catalogs of others

At the end of the **Marketplace**, **Catalogs of others** adds one by its address and its key, which
whoever publishes it gives you. Its plugins always say **Not official** and where they are from, and
they cannot take the name of another one. Nobody at Ferret looks at them: add only those you trust.

## When several can show the same

The previewer has a button, **Shown with…**, to choose which one shows it. Ferret remembers it
for all the files of that kind.

## Your files are safe

- On Linux with bubblewrap, plugins run in a **sandbox**: they can read files, but not change
  them, use the internet or start other programs.
- On Windows (Ferret 0.35) they run in a **sandbox** too: they cannot change files or start other
  programs. It cannot take the internet away from them there.
- One that needs more **asks the first time**. You can change your answer in its card.
- **Settings › Plugins › Permissions** has all of them in a table: what each one may do and its
  memory. Choose several to take all their permissions away at once.
- Without the sandbox, a plugin runs with your permissions, like any program. Only install
  those you trust.
- A plugin that hangs is stopped, and Ferret never waits for it.

## Making one

A plugin is a folder with a `plugin.toml` and a program in any language. See
[how to write one](/plugins/writing).
