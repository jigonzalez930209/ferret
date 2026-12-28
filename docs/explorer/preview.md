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
  <kbd>←</kbd> and <kbd>→</kbd> go to the other files of its kind, and <kbd>PgUp</kbd> and
  <kbd>PgDn</kbd> to the other pages. <kbd>↑</kbd> and <kbd>↓</kbd> do too, or go through a page
  that does not fit.
- In the whole window, <kbd>F</kbd> or a double click shows the whole page and <kbd>W</kbd> makes
  it as wide as the window. <kbd>+</kbd>, <kbd>-</kbd> and <kbd>0</kbd> change the size.

### Putting pages in order

When its plugin can do it, as that of PDF, a document in the whole window has the button **Put the
pages in order**:

- Drag a page to another place. <kbd>Ctrl</kbd> and <kbd>Shift</kbd> choose several, as with files.
- <kbd>Del</kbd> takes away the chosen ones, two buttons turn them, and <kbd>Ctrl</kbd>+<kbd>Z</kbd>
  undoes.
- **Save a copy** makes a new document next to this one, which does not change.

### Contents

When a document has headings or bookmarks, the button **Contents** shows them, and each one takes to
its place. In a document by pages it is next to the number of the page.

### Filling in forms

A PDF with a form says **Fill in the form** in the panel, and at full window its fields are in blue
over the page:

- Write in them, tick the boxes and choose from the lists. <kbd>Tab</kbd> goes to the next one and
  <kbd>Esc</kbd> leaves it.
- **Save a copy** makes a new document next to this one, which does not change. If a field that
  cannot be left empty is empty, it is marked in red first; press again to save anyway.
- What is written stays while you look at other files, until Ferret is closed.

### Measuring a picture

In the whole window, press <kbd>M</kbd> or **Measure**:

- Click two points for a distance, or several to follow a line. A double click ends it.
- Click the first point again to go around something and know its area.
- It is measured in pixels until there is a scale. Draw a line over something you know, press
  **Set the scale…** and write how long it is, as `25 mm`. Some plugins already say the scale.

Without the mouse, the arrows take the point, faster with <kbd>Shift</kbd>, <kbd>Space</kbd> puts it
and <kbd>Enter</kbd> ends the line.

<kbd>Esc</kbd> removes the line, and then the ruler.

### Texts in a picture

When a plugin finds texts in a picture, they are marked over it. Click one, or drag over
several, and <kbd>Ctrl</kbd>+<kbd>C</kbd> copies them. <kbd>Ctrl</kbd>+<kbd>A</kbd> selects all.

## Comparing two files

Select two files and press <kbd>Alt</kbd>+<kbd>D</kbd>:

- **Texts** go line by line, one after another or side by side.
- **Pictures** have a curtain between them that you drag. **Differences** shows in red what
  changes, and **Side by side** moves both at once. The wheel zooms and the right button moves.
- **Documents and tables** that a plugin can read go side by side, by paragraphs and rows, with
  the words that change. For a file that is also text, press **As documents**.

## 3D models

With the **3D Models** plugin, drag to turn the model any way, use the wheel to zoom and drag with
the right button to move it. It stands on a floor with a grid; the buttons under it hide the
floor, go back to the first view, and make it turn by itself. More buttons:

- **Cut it with a plane** shows what is inside. Choose the axis (X, Y or Z), drag the bar to move
  the plane, and take away one side or the other. What is solid is seen with slanted lines.
- **Edges of the triangles** draws the mesh over the model.
- **Parts**, when the model has them: the eye hides one, and its name leaves it alone.

A corner tells how large the model is and its volume. There is no volume when the surface has
holes, because then it has no inside.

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
