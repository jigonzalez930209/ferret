# Selecting and file operations

## Selecting

| Action | How |
|---|---|
| Select one | Click |
| Add or remove one | <kbd>Ctrl</kbd>+click |
| Select a range | <kbd>Shift</kbd>+click or <kbd>Alt</kbd>+click, or <kbd>Shift</kbd>+arrows |
| Select with a box | Drag from the empty space, or from a row away from its icon and name |
| Add a box to the selection | <kbd>Shift</kbd>+drag or <kbd>Alt</kbd>+drag; <kbd>Ctrl</kbd>+drag swaps what it touches |
| Select all | <kbd>Ctrl</kbd>+<kbd>A</kbd> |
| Move the cursor | <kbd>↑</kbd> <kbd>↓</kbd>, <kbd>Home</kbd>, <kbd>End</kbd>, <kbd>Page Up</kbd>, <kbd>Page Down</kbd> |
| Clear | Click the empty space |

## Operations

| Operation | Shortcut | Notes |
|---|---|---|
| New folder | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | Asks for a name |
| New file | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>N</kbd> | Empty file |
| Rename | <kbd>F2</kbd> | In place; <kbd>Enter</kbd> saves, <kbd>Esc</kbd> cancels |
| Copy / Cut | <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> | |
| Paste | <kbd>Ctrl</kbd>+<kbd>V</kbd> | Into the current folder, or **Paste Into Folder** from a folder's menu |
| Copy to… / Move to… | <kbd>F5</kbd> / <kbd>F6</kbd> | Choose a target folder |
| Move to trash | <kbd>Delete</kbd> | Uses the system trash (recycle bin on Windows) |
| Delete permanently | <kbd>Shift</kbd>+<kbd>Delete</kbd> | Always asks first |
| Copy path | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Full paths, one per line |
| Open with default app | <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Files open with <kbd>Enter</kbd> too |

All copies and moves go through [the copier](/explorer/copier), so they never block
the window. A copy into the same folder gets a free name (`report (2).pdf`).

## The clipboard and other programs

Files copied or cut in Ferret paste in other file managers (the Explorer of Windows, GNOME
Files, Dolphin, Thunar…), and those of other programs paste in Ferret, with
<kbd>Ctrl</kbd>+<kbd>V</kbd> or from the menu. When they were cut, they are moved. In a terminal
or a text editor you get their paths.

## Context menus

Right-click a file or folder for its actions, including **Open in New Tab**,
**Add to Starred**, plugin actions and **Details**. Right-click the empty space of a
folder for **New Folder**, **New File**, **Paste**, **Select All**, **Show Hidden
Files**, **Refresh** and **Folder Details**.

The sliders at the top of the menu of a file open **Settings → General → Right-click menu**: change the order,
put entries under **More…** or hide them. What is hidden is still found by typing its name, and **Menu as It Came**
brings everything back.

## Converting

**Convert to…** in the menu of the files shows the formats in which all the chosen ones can be
written: pictures by Ferret, and others by the plugins that you have. The new file goes next to the
original, which stays as it was, and <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes it back.

## Templates

Files in the folder of templates of the system (`~/Templates` on Linux) are in the **New** menu of every folder. Right
click any file or folder and choose **Use as a Template** to add it; **Folder of Templates** opens where they are.

## Links

**Create Link** makes a link beside the original, and **Paste as Link** links in this folder what was copied. Links
have a small arrow, and those whose original is gone have a broken chain. **Go to Where It Points** shows the original.
**Create Hard Link** gives a file a second name in the same drive.

On Windows, links need developer mode or an administrator; without them Ferret makes a shortcut.

## Dragging with the right button

When you let go it asks: **Copy Here**, **Move Here** or **Link Here**.

## As administrator

When something is refused for want of permission, the message has the button **As Administrator**. The system asks for
your password and only that operation is done; Ferret itself never runs as administrator. It never writes over what is
there, and it cannot be undone from Ferret.

## Undo

<kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last move, copy, new item, deletion to the
trash, rename or label, also after closing Ferret. **Edit › Undo History…** lists them.
An undo never overwrites anything: if something is in the way it stops and says so.
A copy that replaced or skipped files cannot be undone. Copies that are undone go to the
trash.

## Two folders

<kbd>F3</kbd> splits the window. **View › Mark Differences** shows what is only on one
side, newer or different; **View › Update Other Side…** lists what is missing or older on
the other side and copies it, and can move to the trash what is only there.

<kbd>Shift</kbd>+<kbd>F3</kbd> adds a third and a fourth folder, and <kbd>Ctrl</kbd>+<kbd>F3</kbd> closes the one in front.
**View** puts them in a row of columns, in two columns or one above the other.

## The drawer

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd> gathers the selection in a drawer below the files, from as many folders as you
like; there you copy or move it all to the folder in front. It also opens while files are dragged.
Files held over a folder open it, so you can go down without letting go.

## Archives

Open an archive like a folder. Drag items out to extract just those, or drop files on it
to add them. When a file exists already, the question shows both, with their pictures.
