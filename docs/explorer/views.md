# List, grid, columns and the disk usage map

Switch views with the toolbar buttons, the **View** menu or
<kbd>Ctrl</kbd>+<kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> / <kbd>4</kbd> /
<kbd>5</kbd>. Ferret remembers the view
you choose **for each folder**. Folders you have never changed use the default view
from Settings.

## List

![List view](/screenshots/list-preview.png)

Name, size and modification date in columns. Click a column title to sort by it, and
click it again to reverse the order: an arrow icon right of the title shows the
direction. Folders always come first, and names sort naturally (`file2` before
`file10`).

**Resizing columns.** Drag the line between two column titles; the name column takes
the rest of the width and long names end in "…" at the column line. Double-click a line
to restore the default widths. Widths are saved, and when the window is too narrow the
size and date columns shrink before the names do.

**Columns of the plugins.** Right-click on the titles to show or hide those of the plugins that
you have (pages, artist, camera…). They can be sorted, resized and used in the filter by their
name, as in `pages:>10`.

**Folder sizes.** A folder shows its number of items and the size of everything inside
it, `12 items / 3.4 GB`. While a folder is being measured, moving dots follow the item
count. Sorting by size uses these sizes once they are in.

Sizes are measured on a background thread and **remembered between runs** in a small
database in your cache folder (`folder-sizes.redb`). Measuring a folder again only
reads the folders that changed since the last time, so it is quick even for large
trees. To keep the numbers right:

- a folder whose content changed (an entry added, removed or renamed) is read again;
- what is remembered is read again after three days, which also catches files that
  grew in place;
- <kbd>Ctrl</kbd>+<kbd>R</kbd> (Refresh) and any change made through Ferret measure
  again; **Rescan** in the disk usage map reads everything again.

Measuring stays on the folder's own disk (other mounted file systems are not counted)
and does not follow symbolic links. **Settings › General › Disk usage** can leave names,
patterns or folders out of the sizes and the map, as it does with the usage reports.

### Folders that open inside the list

The arrow of a folder shows what it has below its line, without leaving where you are. With the keyboard, <kbd>→</kbd>
opens it and <kbd>←</kbd> closes it. It works while the files are not under headings, and
**Settings › Behavior › Folders open inside the list** turns it off.

## Grid

![Grid view](/screenshots/grid.png)

Large tiles with **thumbnails** for images (PNG, JPEG, GIF, WebP, BMP, ICO, TIFF). Two
background threads decode them; the most recent 600 are kept in memory, so scrolling
back is instant.

## Columns

![Columns view](/screenshots/columns.png)

Miller columns, as in macOS Finder: selecting a folder opens its contents in the next
column, so you can walk a deep tree without losing your place. Each column loads on a
worker.

## Disk usage map

![Disk usage map](/screenshots/map.png)

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>U</kbd>, **Analyze Disk Usage** in a folder's
context menu or **View › Disk Usage Map** (<kbd>Ctrl</kbd>+<kbd>4</kbd> in the current
tab) shows where the space goes in four visualization modes:

- **Treemap**: proportional rectangles with nested sub-folders, every folder and file
  colored distinctly.
- **Rings chart (Sunburst)**: concentric rings up to 4 levels deep with an interactive
  center hub (click the hub to go Up).
- **Icicle cascade**: top-down horizontal bars showing size and share across up to 4
  levels.
- **Packed bubbles**: proportional circles clustered by size for quick visual comparison.

Common interactions across all modes:

- Point at any item for its size and percentage; click to select it, right-click for
  the usual menu.
- Double-click a folder (or a sub-folder inside it) to open its map; Back, Forward, Up
  and the breadcrumbs move through the maps while keeping your chosen view and mode.
- In a wide window a synced legend lists everything by size, with a bar for each share.
- The refresh icon button (**Rescan folder sizes**) reads every folder again.

The map opens in its own tab (with a chart icon) and is never remembered as a folder's
view.

## Photos

<kbd>Ctrl</kbd>+<kbd>5</kbd> shows only the pictures and videos of the folder, whole and side by side, under the
month they were taken (the date of the camera, or else that of the file). Buttons above change to years or days
and go straight to one; the slider, or <kbd>Ctrl</kbd> with the wheel, changes their size. Folders
are above, one click away.

## Files under headings

**View › Group by Kind** (or Date, First Letter, Size) puts the files of any view under headings: kind, date, first letter or size.
A click on a heading selects its files.

## A look into a folder

Rest the mouse on a folder and Ferret shows its first files. **Settings › Behavior › Show what is
in a folder under the mouse** switches it off.

## Cloud files

In the folders of Dropbox, OneDrive, Nextcloud and iCloud Drive a small mark says whether
a file is only online, on this computer, always kept here, or a copy in conflict. Point at
it to read it. Only what the service itself writes on the disk is used: Ferret does not
sign in to your account.

On Windows, right-click one of these files or folders for **Always Keep on This Computer** and **Free Up Space**. The
service does it in its own time.

## Hidden files

<kbd>Ctrl</kbd>+<kbd>H</kbd> shows or hides hidden files, in every view and tab:
those whose name starts with a dot, those that Windows marks as hidden, and the ones you hide.

To hide something, right-click it and choose **Hide in Ferret**. The file does not change and
other programs still see it: it is a list of Ferret's own, which follows what you rename or
move. With hidden files in sight, **Stop Hiding** in the same menu shows it again;
**Settings › General** does it for all of them at once.
