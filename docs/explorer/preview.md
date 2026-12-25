# Previewer

The panel on the right shows the selected item. Toggle it with <kbd>Space</kbd>, the
toolbar button or **View › Previewer**.

| Kind | What you see |
|---|---|
| Text | Plain source, up to 2,000 lines (256 KB). **Load more** reads further |
| Images | The picture, centered, and its original size (files up to 80 MB) |
| Windows shortcuts | Where they go |
| Other files | Their icon. **Show its bytes** opens them in hexadecimal and ASCII |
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

## 3D models

With the **3D Models** plugin, drag to turn the model any way, use the wheel to zoom and drag with
the right button to move it. It stands on a floor with a grid; the buttons under it hide the
floor, go back to the first view, and make it turn by itself.

## Choosing what shows it

When a plugin can show the item, a button under its name says which one does: **Shown with
Git**. Click it to change to another plugin, or to **Ferret's own preview**. In a Git
repository, for example, you choose between its history and the files in it.

Ferret remembers it for everything of that kind: all the `.csv` files, all the folders or all
the Git repositories. The choices are together in **Settings › Plugins**, under **What shows
each kind**; **Automatic** goes back to letting Ferret decide.

## Sound and video

Songs and videos play right there, with pause, position and volume. A double click, or
<kbd>Enter</kbd>, plays them in the whole window: <kbd>Space</kbd> pauses, <kbd>←</kbd> and
<kbd>→</kbd> go to the other files, and <kbd>Esc</kbd> pauses and goes back. In the previewer,
<kbd>Esc</kbd> pauses too. It uses `ffmpeg` and `ffplay`; without them, the file opens in your
usual player.

Pictures open in Ferret in the same way. To open all of them in their applications, turn off
**Open sound, video and pictures in Ferret** in **Settings › Behavior**; for just one,
<kbd>Ctrl</kbd>+<kbd>Enter</kbd>.

Below the preview: the modification time, whether the file is read only, plus **Details** and
**Open**. Permissions and checksums are in the [details](./details).

Previews load on a background worker. Moving the selection quickly cancels the
previews you skipped, so a huge file never holds up the next one.
