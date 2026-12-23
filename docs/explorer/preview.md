# Previewer

The panel on the right shows the selected item. Toggle it with <kbd>Space</kbd>, the
toolbar button or **View › Previewer**.

| Kind | What you see |
|---|---|
| Text | Plain source, up to 2,000 lines (256 KB). **Load more** reads further |
| Images | The picture, centered, and its original size (files up to 80 MB) |
| Binary files | A hex and ASCII dump of the first bytes |
| Folders | Structured list of folders and files with icons and sizes (or item counts); double-click to open |
| Plugin formats | Whatever an enabled [previewer plugin](/plugins/) renders: Markdown, HTML, highlighted code, PDF, Office, SVG, CSV tables |

## Pictures, documents and plans

They all move in the same way:

- <kbd>Ctrl</kbd> and the wheel, or two fingers on the touchpad, zoom where the pointer is.
  Drag to move around, and press the percentage to go back to the whole picture.
- A picture that can be seen through has a checkerboard behind.
- The pages of a PDF, a Word document or a presentation are one under another. The bar tells
  the page you are on and goes to the next one, and a search goes to the page of the word.
- <kbd>Shift</kbd>+<kbd>Space</kbd>, or a double click, opens it in the whole window. There,
  <kbd>←</kbd> and <kbd>→</kbd> go to the other files of its kind, and <kbd>↑</kbd> and
  <kbd>↓</kbd> to the other pages.

## Choosing what shows it

When a plugin can show the item, a button under its name says which one does: **Shown with
Git**. Click it to change to another plugin, or to **Ferret's own preview**. In a Git
repository, for example, you choose between its history and the files in it.

Ferret remembers it for everything of that kind: all the `.csv` files, all the folders or all
the Git repositories. The choices are together in **Settings › Plugins**, under **What shows
each kind**; **Automatic** goes back to letting Ferret decide.

## Sound and video

Songs and videos play right there, with pause, position and volume. It uses `ffmpeg` and
`ffplay`; without them, the file opens in your usual player.

Below the preview: size, permissions and modification time, plus **Details** and
**Open**.

Previews load on a background worker. Moving the selection quickly cancels the
previews you skipped, so a huge file never holds up the next one.
