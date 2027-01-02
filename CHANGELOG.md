# Changelog

All notable changes to Ferret are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).
From 0.46.0, each version starts with a `Tags:` line of at least ten, that Ferret's help shows.

## [Unreleased]

## [0.54.0] - 2027-01-02

Tags: Languages · Português · Français · Deutsch · Italiano · 中文 · macOS · Apple silicon ·
Windows · Right-click menu · Other programs · My PC · Help · Screen readers

### Changed

- Help ▸ What's new shows the last ten versions, not the last three, and all of them have their tags.

### Added

- **Packages for macOS**, for Apple silicon: `.dmg`, `.pkg` and `.zip`. They are preliminary and
  not notarized: [how to open them](https://jigonzalez930209.github.io/ferret/guide/installation).
- On Windows, **Other Programs** is also in the right-click menu of the empty space of a folder:
  what other programs add to folders, and the "New" of Windows.
- **Five more languages**: Portuguese (Brazil), French, German, Italian and simplified Chinese,
  in **Settings › General**. They are drafts written by a machine that no speaker has read yet,
  and [anybody can correct them](https://github.com/jigonzalez930209/ferret/blob/main/docs/develop/translating.md). The guide inside Ferret stays in
  English for them.

### Fixed

- In **My PC**, the text shown when there are no servers wraps instead of going under the preview
  pane.
- On macOS (preliminary), folders reached through a link are followed, and the `.pkg` installs
  in **Applications** also when there is another copy of Ferret.

## [0.53.0] - 2027-01-02

Tags: Windows · Delete · Synced folders · Google Drive · OneDrive · Cloud Files · System icons ·
Right-click menu · Linux · X11 · Drag and drop · Log · Tests · Speed

### Fixed

- On Windows, deleting for good did not wait for a program that had a file open for a moment, as
  those that synchronize folders do: it said at once that it was in use. It now tries again.
- On X11, what Ferret answers to a program that drags files over it is sent at once, not with
  whatever is sent next. A drag that is refused, or dropped without being seen, is now written to
  the log.

## [0.52.0] - 2027-01-01

Tags: Windows · Right-click menu · Other programs · 7-Zip · Editors · Cloud drives · Submenus ·
Menu search · Separate process · Settings · Linux · X11 · Drag and drop · Help

### Added

- Help ▸ What's new starts each version with tags that say at a glance what it brings.
- On Windows, the right-click menu of the files has **Other Programs**: what 7-Zip, editors or
  cloud drives add to the menu of Windows, also found by typing its name. It is asked in a process
  of its own, so that a program that hangs or breaks does not take Ferret with it. It can be turned
  off in Settings ▸ General.

### Fixed

- On X11, files dragged from another program and let go at once could be lost: Ferret told that
  program that it had them and did nothing. It now waits for their names.

## [0.51.0] - 2027-01-01

Tags: ARM64 · x86-64 · Windows · Linux · Packages · Installers · Downloads · Web page · Detects your system · Easy to get

### Added

- Packages for computers with an ARM processor, on Windows and Linux.
- The web page offers the package of the system that visits it.

## [0.50.0] - 2027-01-01

Tags: Terminal · Tabs · Terminal search · Simple interface · Git · Commit history · Photos view · Video covers ·
Subtitles · Audio tracks · Recent files · Path bar · Floating windows

### Added

- A terminal inside Ferret, under the files (`F4`): your shell with its colors and full screen
  programs, several tabs, search in what went by, copy and paste, links with `Ctrl`+click and the
  names of the selected files at the cursor. On Linux it follows the folder in front while it waits
  for a command. `Shift+F4` opens the terminal of the system, as `F4` did.
- A simple interface for who opens Ferret for the first time: the previewer closed, and in the
  toolbar only the list and grid views (and the one in use). View ▸ Simple Interface shows the rest;
  whoever already had Ferret sees it as before.
- Inside a repository, with nothing selected, the previewer shows it with what can be done: commit,
  pull, push and its history, under a heading for each day (with the Git plugin 0.16.0).
- The folders of the photos view are cards with their first picture or video as cover.
- Videos have subtitles: those inside the file and the `.srt`, `.vtt` or `.ass` files of its folder,
  the one with its name shown without asking. A file with several sound tracks lets one be chosen.

### Fixed

- A song, a video or a picture opened from the recent files or from the preview of a folder opens in
  Ferret, not in the application of the system.

### Changed

- The recent files of My PC are cards with their name and folder.
- The path of the folder is framed and led by a folder, and the filter has its magnifier.
- Floating windows such as Automation Rules or Compress close with Esc and with a click outside. The
  copy window stays.

## [0.49.2] - 2026-12-31

Tags: Context menus · Copy engine · Settings · Plugin marketplace · Remembered views · Trash · Toolbar ·
Tabs · New button · Previewer width · Open and Save · Wayland · Translations

### Added

- Long right-click menus keep what is of one kind in a menu at the side, and scroll when they do not
  fit in the window.
- Each choice of the copy engine says what it is and what it changes, and General is in blocks, with
  the long editors folded under their titles.
- Several plugins can be chosen in the marketplace and installed together, the installed ones can be
  searched, and all that the chosen ones ask for can be allowed at once.
- **Each folder is found as it was left**: its view (the map by size too), its order and its grouping are
  remembered when they are not the usual ones. Settings has the default order and its direction.
- The trash can also be emptied of what was deleted before a date.
- Drag the buttons of the toolbar to move them.

### Changed

- The plugin cards show a switch and what each plugin is for; the rest is under Details. The memory
  column of the permissions says what it is.
- Closing the last tab opens My PC instead of closing Ferret.
- "New" is a plus with a menu, without the word.
- The buttons of plugins are switched on one by one in Settings; that of Docker starts off.
- The previewer can be widened until the files keep a fifth of the window, and the sidebar
  narrowed to a twentieth.

### Fixed

- The Compress window no longer has an empty band under its buttons.
- The search of the right-click menu is a box that can be clicked into, ready to write in, also with
  an input method as on Wayland.
- Open and Save Files with Ferret, and showing a file from other programs, work again after Ferret
  is updated: they were left naming a program that is not there, and are repaired on start.
- The buttons of the plugins page no longer cover each other.
- The trash is listed again after being emptied, instead of loading for ever.
- Translated: the names of the standard folders in the sidebar and of the tags of songs and videos.
- The device cards of the sidebar keep clear of its edges.
- The outline of a selected row follows its fill.
- The columns view reaches the bottom of the window.
- The same icon everywhere: the one the taskbar has.

## [0.49.1] - 2026-12-30

Tags: RAR · Split archives · Multipart · .part1.rar · .r00 · Archives · Any part · Same folder · Windows · Linux

### Added

- **RAR archives split in several parts** are opened too, from any of their parts: `name.part1.rar`,
  `name.part2.rar`… or `name.rar`, `name.r00`… All of them have to be in the same folder.

## [0.49.0] - 2026-12-30

Tags: RAR · Archives · Password · Preview · Extraction · Preparing macOS · Windows · Recycle bin · Search ·
Large text · Settings · Cleaning

This version prepares Ferret for macOS.

### Added

- **RAR archives** are opened like the other archives: what is inside is seen in the preview, they are browsed as
  folders, tested and extracted, also with a password. Ferret does not make them, and those split in several parts
  are not opened yet.

### Changed

- What depends on the system is now behind one door for each thing (trash, drives, icons, default manager, dragging,
  sandbox and updates). What they do on Linux and Windows does not change.

### Fixed

- On Windows, the keys that go to the trash (`g` `t`) looked for a folder that does not exist there. They open the
  list of the recycle bin.
- On Windows, the search did not see what changed after Ferret had read the folders.
- With large text or long names, the settings could become wider than the window.
- With large text, the cleaning window went out of the screen when the trash had long names.

## [0.48.0] - 2026-12-30

Tags: Open and Save · Linux · Synchronized folders · Preview of changes · Trash · Conflicts · Servers · Sidebar ·
Cloud folders · Free up space · Windows

### Added

- **The Open and Save window** of other programs on Linux can be Ferret, for those that ask the desktop for it. It is
  chosen in Settings, with a way back.
- **Synchronized Folders**: saved pairs, in one or both ways. Everything that would change is shown first; deletions go
  to the trash, and a file that changed on both sides is never touched without asking.
- **Servers in the sidebar**: the saved ones stay there and connect with one click. One that does not answer says so.
- **Cloud folders on Windows**: **Always Keep on This Computer** and **Free Up Space**.

## [0.47.0] - 2026-12-30

Tags: Plugin API 5 · Columns · Filters · Thumbnails · Content search · Places · Convert to · Catalogs ·
Signature keys · New plugin · Undo

### Added

- **Plugin API 5**. Plugins of API 1 to 4 keep working. A plugin can now give:
  - **columns** for the list, to sort and filter by them;
  - the **small picture** of its formats in the grid;
  - the **text** of its formats, found with `content:`;
  - **places** in the sidebar that are browsed as folders, with copies from them and to them;
  - formats for **Convert to…**.
- **Catalogs of others**, by their address and their key. Their plugins always say that they are not official, and
  cannot take the name of another one.
- **New Plugin** in Settings: a small one that works, to begin with.

### Changed

- **Convert to…** is one single menu, for pictures and for what the plugins convert. It shows only the formats that all
  the chosen files can have, and can be undone.

## [0.46.0] - 2026-12-30

Tags: Go anywhere · Ctrl+G · Folder tree · Sidebar · Expandable folders · Keyboard · Vertical tabs ·
Search · Accents · Typos · Index · Speed

### Added

- **Go anywhere** (Ctrl+G): part of a name is enough, the most visited first.
- **Folder tree** in the sidebar, that follows where you are and takes files dropped on it.
- **Folders that open inside the list**, with their arrow and with → and ←.
- **Vertical tabs**, in the sidebar.
- **Search without accents and with small mistakes**: when nothing has the exact name, those like it are shown.

### Changed

- **The index is kept in memory and up to date** with what the system tells. Among a million names, the first results
  come in under 10 ms on the computer where it was measured.

## [0.45.0] - 2026-12-30

### Added

- **New from a template**: the files in the folder of templates of the system are in the New menu, and any file or
  folder can be made one.
- **Links**: create symbolic and hard links, paste as link, and go to where one points. Broken ones have their own mark.
- **Dragging with the right button** asks whether to copy, move or link.
- **As administrator**: what is refused can be done again with the permission of the system, one operation at a time.
- **The right-click menu is yours**: change its order, put entries under More… or hide them, and go back to how it came.
- **The icons of the system**, as one more family of icons.
- **Which terminal opens**, among those installed.
- **Two fingers on the touchpad** go back and forward.
- **"Show in folder"** of other Linux programs opens Ferret with the file selected, when Ferret opens the folders.
- A script that writes the files for winget, Scoop and the AUR.

### Fixed

- **Opening a folder from the Linux desktop** showed the last tabs instead of that folder when the desktop gave it as a
  `file://` address.
- Ferret opened with a file as argument now shows it in its folder.

## [0.43.0] - 2026-12-30

### Added

- **Copies take turns** on hard disks and USB drives, where two at once are slower. One can start now or go
  next, and the settings say when they wait.
- **Try Again** in a copy with errors copies only what failed, and also when the trash finds a file in use.
- **Conflicts show both files**: their picture, size and date, side by side.
- A folder that does not answer says so, with a button to try again.
- A page with [how fast Ferret is](https://jigonzalez930209.github.io/ferret/project/times), and the script
  that measures it.

### Changed

- **The system tells Ferret what changes** in every folder in sight, also in the panes that are not in front.
  The list keeps its place, its selection and the name being written.
- **Small files are copied several at once**, and the disk is asked to keep them all in one go: 20,000 files
  that took 89 s take 1 s. The originals of a move only go after the disk confirms its copies.

## [0.42.1] - 2026-12-29

### Fixed

- **The previewer shows what has just arrived in a folder**, and a file that another program saves again. It
  went on saying that the folder was empty (#54).
- **Deleting for good what is marked as read-only on Windows**, as folders of Google Drive can be. When a
  program is using it, Ferret says which one, instead of only "Access denied" (#55).
- **When something cannot go to the trash, Ferret says why** in plain words, and offers to delete it for good
  after asking. What did go to the trash can still be undone (#56).
- The installation page has all the packages, and where the only official downloads are.

## [0.42.0] - 2026-12-29

### Added

- **Up to four folders in a window** (Shift+F3): in a row, in two columns or one above the other. A
  tab dragged to the edge opens one more.
- **A drawer below the files** (Ctrl+Shift+B) gathers files of several folders, to copy or move them
  together. It opens by itself while files are dragged.
- **Files held over a folder open it**, and the ones inside, without letting go.
- **Photos view** (Ctrl+5): whole pictures and videos by the date they were taken, in years, months or days.
- **Files under headings**: by kind, date, first letter or size.
- **A menu beside the filter** for those who do not know its language, and a search and pinned entries in the
  menus of files.
- **A look into a folder** while the mouse rests on it.
- **Phones paired with KDE Connect** (Linux): open their files and send them some.
- **Where a new tab opens** can be chosen, and My PC has the starred folders, the last files and the saved
  tabs.
- **Open Folders with Ferret** makes it the file manager of the desktop, on Linux and on Windows, where
  Win+E opens it too. It can be given back, and uninstalling Ferret on Windows does it.
- **Two more families of icons**, Neon and Classic, beside Material.
- **A see-through window**: how much of the desktop is seen is chosen in the settings.

### Fixed

- **On Windows, a drive is called by its letter** in the tab and the path, and not "/".
- **Ferret opens on a clean Windows.** It needed the library of Visual C++ (`VCRUNTIME140.dll`), that a computer
  without other programs does not have.
- **On Windows, Ferret has its icon** in the taskbar, the shortcuts and Settings > Apps. The published
  programs did not carry it inside.
- **On Windows, removing Ferret does not leave the program behind** when Windows still holds it for a moment.

## [0.41.0] - 2026-12-29

### Added

- **The command palette has what is done with files**: new folder, copy, cut, paste, rename, move to
  the trash… They were only in the menus.
- **When an update of a plugin asks for something more**, Ferret says what is new and asks. Until then
  the plugin goes on without it.

### Fixed

- **On GNOME with Wayland, files dragged or copied from other programs come in.** They were not even
  noticed. Text too goes through the same clipboard now.
- **Files dragged from Ferret on X11 to a program on Wayland** arrive: the program was not found below
  the pointer.
- **On Windows and on Wayland, files can be dragged to another program again and again.** After each
  time, the next one did not begin.
- **On Windows, when Ferret was opened with a folder**, the paths had `\\?\` before them, and other
  programs did not take the files copied in it.
- **On Windows, Ctrl+V pressed quickly** pastes the files copied in the Explorer: sometimes nothing
  happened.
- **Ctrl+C after a click in the previewer** copies the file, as it says: other programs got only its
  name. With text selected there, it copies that text and does not say that the file was copied.
- **A folder pasted inside itself** said that it had been copied, and nothing was. Now it says why not.
- **The status bar** does not write one thing over another when the window is narrow.
- **Screen readers** say the name of a file and not that it is "checked", hear where the keyboard is
  when the settings open, and have a name for the root folder and for the filter of the tables of
  plugins, which is gone through with the keys from its first cell.
- The plugins kept ready to answer at once do not take more memory the more there are.

## [0.40.0] - 2026-12-28

### Added

- **When the firewall stops what the other devices send, Ferret says so** and offers to let them in:
  only those of your own network, and only for the port of the plugin. The system asks for the
  password. On Linux with `ufw` or `firewalld`, and on Windows.
- **What comes from another device is seen in a card**, with how far it is and **Cancel**, and when it
  is saved, a button to go to it.
- A plugin can offer to turn on what it needs, and goes on by itself.

### Fixed

- **The settings are always as tall**: they grew when something was searched, and stayed so. The same
  in the command palette, the keyboard shortcuts and the icons, whatever is searched.
- **Properties and Details** went out of the window when it was small, and **Clean Up** with long paths,
  which are now cut and seen whole with the pointer over them.
- The results of plugins opened in a very wide window also for a few lines.

## [0.39.0] - 2026-12-28

With all that 0.36, 0.37 and 0.38 were going to bring, which were not published on their own.

### Added

- **Rename and format USB sticks and cards**, from their menu. The name of the drive has to be
  written to go on, and the disks of the computer are refused.
- **Phones and servers on KDE**, through KIO, where there is no GVFS (it needs `kio-fuse`).
- On Windows, when a drive cannot be ejected Ferret says **which program is using it**. Before, it
  said that it could be taken out even when Windows had refused.
- **What plugins propose in a rule waits in To review**, to accept it or not, and can be undone. A
  rule can also do it without asking, inside its folder.
- Search by **duration and size of pictures and videos** (`duration:>10m`, `width:`, `height:`,
  `dimensions:>=1920x1080`), and results of `content:` show **the line** with the text.
- **Ferret on a USB stick**: with a folder `ferret-portable-data` next to the program, all is kept in
  it and nothing on the computer.
- **Files copied or cut in Ferret paste in other programs** as files, and not only as the text of
  their paths, and the ones cut in others are moved. On Windows, files copied in the Explorer paste
  in Ferret.
- **Files dragged from Ferret to other programs on X11** too, as on Wayland and Windows, and what is
  dragged from others falls in the folder below the pointer. <kbd>Esc</kbd> cancels it.
- **Everything can be reached and named without the mouse**: 3D models turn with the arrows, the
  ruler and the texts of a picture work with the keys, the menus of a graph open with
  <kbd>Shift</kbd>+<kbd>F10</kbd>, and the edges of the panels move with the arrows. Screen readers
  hear the name of each field, and what is wrong in a form.
- **Screen readers can read Ferret.** The program was built without what they need, and they did not
  see it at all. They also say the file the arrows are on, and the command of the palette.
- **Tabs saved with a name**, to change to them from the Command Palette.
- Instant search can also remember **what is inside the files**, so that `content:` only opens those
  that may have the text.

### Fixed

- A rule that watches a folder and leaves the files there, as one that copies them, did it again
  every few seconds.
- Exported settings no longer tell which folders have instant search.

## [0.35.1] - 2026-12-28

0.35.0 was not published: these are its changes too.

### Added

- **Plugins run in a sandbox on Windows too**: without permission they cannot change files or start
  other programs, their memory has a limit, and all they start ends with Ferret. The internet
  cannot be taken away from them there, and those that may run other programs can change files with
  them.
- **Pictures in their place** in what plugins show, as the plots of a notebook under their cells
  (`picture`), and in the windows of their actions. Notebooks and Compare Files 0.11.0 use it.
- **Permissions of all plugins in a table**, in Settings › Plugins: what each one may do, a memory
  limit for each one, and taking all away from several at once.
- Ferret says which plugin shows **routes** (GPX, KML, GeoJSON, FIT), **music**, STEP models and
  Arrow, Feather and Avro tables.

### Changed

- In the sandbox, a plugin **without permission to run other programs cannot start them**. Before, it
  was only not called for its previews. A plugin that starts programs has to ask for `exec`. The CAD
  plugin has to be 0.11.0 or later to open DWG plans.

## [0.34.1] - 2026-12-28

### Added

- Documents in the whole window have buttons for the size, to see the whole page
  (<kbd>F</kbd>, or a double click) and to fit the width (<kbd>W</kbd>), which follow the window.
  Pictures have them too.
- **Put the pages in order**: the pages of a PDF, small, to drag them to another place, take them
  away or turn them. A copy is saved, and the original does not change. It needs the PDF plugin
  0.10.0; other plugins can offer it too (`arrange`).
- **Fill in the forms of a PDF** over its own pages, at full window, and save a copy. What was
  written is kept on the way to other files. It needs the PDF plugin 0.10.0 (`fill`).
- **Contents**: a button with the headings of a document, to go to each one. For long texts in
  blocks, as those of Markdown, with any version of their plugin; for documents by pages, when
  the plugin says them (`outline`: PDF, Word and diagrams 0.10.0).
- What a plugin offers with a document that is only pages, as checking its signatures, is over them.

### Changed

- A document in the whole window takes all of it, on a background of the theme, without the
  black bands over and under the page nor the narrow column when it was enlarged. It opens at the
  page of the panel, and each place keeps its own size.
- <kbd>↑</kbd> and <kbd>↓</kbd> go through a page that does not fit, and not to the next one.
- Going to a page is immediate and does not move it sideways.

### Fixed

- <kbd>Ctrl</kbd> and the wheel keep what is under the pointer in its place, in documents and
  pictures, also at their edges and when a page is narrower than the window. On pictures in the
  whole window it did nothing.

## [0.34.0] - 2026-12-27

With all that 0.31, 0.32 and 0.33 were going to bring, which were not published on their own.

### Added

- **Select files with a box**: drag from any empty space, also beside a name, and all that the
  box touches is selected, in the list, the grid and the columns. At the edge the files move on.
  <kbd>Shift</kbd> or <kbd>Alt</kbd> adds to what was selected and <kbd>Ctrl</kbd> swaps it.
- <kbd>Alt</kbd>+click selects from the last one clicked to this one, like
  <kbd>Shift</kbd>+click.
- **Compare copies** in Clean Up: the duplicates of a file side by side, with their picture or
  first lines, folder and dates, to choose which one stays.
- **Compare with the copied one** in Details: copy a checksum, or a whole `SHA256SUMS` list, and
  one click says whether the file matches.
- What is left out of usage reports can be left out of folder sizes and the disk usage map too
  (Settings › General › Disk usage).
- **Measure on a picture** in the whole window (<kbd>M</kbd>): distances and areas, in pixels or
  with the scale of a line you know.
- **Compare two pictures** (<kbd>Alt</kbd>+<kbd>D</kbd>) with a curtain between them, side by side,
  or with what changes in red.
- **Compare two documents or tables** side by side, by paragraphs and rows, with the words that
  change. It needs a plugin that reads them.
- **3D models can be cut** with a plane across X, Y or Z to see inside, and show the edges of their
  triangles, their size and their volume. The parts of a model can be hidden or left alone.
- For plugins: `overlay`, the scale of a picture and the texts in it, which can be selected and
  copied, and `scene-v2`, 3D models with named parts.
- **Plugin API 4**, for plugins that adopt it. The ones there are keep working as they are.
  - A plugin can stay ready between requests: it answers in less than a millisecond instead of
    starting again each time. It is closed after 90 seconds without work.
  - Documents of thousands of pages: each page is drawn when it is looked at, sharp when it is
    enlarged, and a search goes through all of them.
  - Lists, switches, chips and short texts in the header of a preview, to choose what it shows.
  - Forms: an action can ask for texts, passwords, numbers, options and pages before it runs, and
    Ferret says what is wrong next to each field.
  - Tables of millions of rows that scroll like small ones. They can be sorted, filtered, copied
    cell by cell, and exported as CSV to Downloads.
  - Things that go on in the background, like receiving files from another device: off until you
    turn them on, always in the status bar with a button that stops them, and asking before
    anything comes in.

### Changed

- **Folder sizes are measured on several threads**: about seven times faster on a computer with 16
  threads and an SSD, the first time and the next ones.
- `crisol` is 1.21.0, with egui 0.38: text fields no longer keep the window repainting without
  pause on Linux with Wayland.

### Fixed

- A plugin action that asks for a text and runs on several files at once got none of it.
- **Photos taken with the phone on its side are upright** in thumbnails, previews and the whole
  window. Converting, resizing or cleaning one keeps it upright too.
- The details of the camera have plain names, also in Spanish.

## [0.30.1] - 2026-12-27

### Fixed

- The window for a new folder or file opens with its name selected, ready to be typed over. The
  cursor was where it had been the last time (#43).

## [0.30.0] - 2026-12-26

### Security

- **Updates and the plugin catalog are signed.** Ferret only accepts an update or a plugin
  catalog signed with the project's Ed25519 keys; one that does not match is refused.

### Changed

- The biggest source files are split into smaller modules, with no change in behavior.
- SFTP uses russh 0.67 and 7z archives sevenz-rust2 0.30.
- macOS builds stay paused until after 0.50.0; 0.30 to 0.40 focus on Linux and Windows.

### Fixed

- On Linux, a plugin could fail to start if Docker started or stopped a container at that moment.
  Ferret tries again.

## [0.29.0] - 2026-12-25

### Added

- **Hide files in Ferret**, from their menu. The files are not touched: it is a list of Ferret's
  own, and <kbd>Ctrl</kbd>+<kbd>H</kbd> shows them. On Windows, what the system marks as hidden is
  hidden too.
- **Sound, video and pictures open in Ferret** with a double click, in the whole window.
  <kbd>Space</kbd> pauses and <kbd>Esc</kbd> goes back. Settings › Behavior turns it off, and
  <kbd>Ctrl</kbd>+<kbd>Enter</kbd> still opens the application.
- The previewer says where a Windows shortcut goes.
- **3D models are turned with the mouse**, in the previewer and in the whole window: drag to turn
  them any way, the wheel zooms and the right button moves them. They stand on a floor with a grid,
  which can be hidden. It needs the 3D Models plugin 0.7.1.
- For plugins: the capability `scene`, a 3D model that Ferret draws.

### Changed

- The player has a line for the position and another for the volume, with a button to turn the
  sound off. <kbd>Esc</kbd> pauses it, and the still picture goes away while the video plays.
- The previewer speaks plainly: "MKV video" instead of `video/x-matroska`, the size once, no
  permissions, and no bytes of a file that has no preview unless you ask for them. Checksums are in
  the details, with what they are for.
- The hint to install a plugin has a button that goes to it.
- **Clean Up is off** until it is turned on in Settings › General (All settings), and it chooses
  nothing by itself. The trash stays where it was.
- A new icon, a folder with the face of a ferret, that is understood in the taskbar. **New** has an
  icon too.

### Fixed

- The preview of a film that starts in black shows a later moment.
- Ferret closed when the picture of a video was larger than what the graphics card takes.
- Texts that Windows writes with two bytes a letter, such as `desktop.ini`, are read as text, and
  TypeScript files are no longer taken for video.
- The picture of a video goes with its sound: in computers with many cores it was up to two seconds
  behind.
- The buttons over a picture in the whole window can be read with light themes.
- Long details no longer push the previewer out of the window.

## [0.28.2] - 2026-12-24

### Fixed

- Ferret no longer waits for its database of folder sizes when it starts after it was killed or the
  session ended with it open. It checked the whole database before the window could answer, which
  took seconds with hundreds of thousands of folders, and longer on a busy disk.

## [0.28.1] - 2026-12-23

### Fixed

- The menu of a file stays with that file when the list changes while it is open, as when a
  download ends. It passed to the file that took its place, and the click could be lost.

## [0.28.0] - 2026-12-23

### Added

- **For plugins:**
  - One that takes long says how far it is, and has a Cancel button. As long as it keeps saying so,
    it can work for hours: a long recording, a big download.
  - Its answer can have a list to choose from, such as the devices nearby, each one with its button.
  - It can propose to rename or move files. Ferret shows the list, does only what is left marked
    after a yes, and <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes it back.
  - It has a folder for its data that updates do not touch, and which goes with it when it is
    uninstalled.

### Fixed

- A plugin that wrote a lot of warnings could stop forever, until its time ran out.

## [0.27.1] - 2026-12-23

### Fixed

- The tests in the window with the official plugins wait until the folder is read. On a busy
  computer they failed at random and held back the releases of the plugins. The application does
  not change.

## [0.27.0] - 2026-12-22

### Added

- **A new viewer for pictures, documents and plans.** Everything is centered, as videos are.
  <kbd>Ctrl</kbd> and the wheel zoom where the pointer is, dragging moves around, and what can be
  seen through has a checkerboard behind. The pages of a document are one under another, with the
  number of the page, and a search goes to the page of the word.
- **Documents and presentations in the whole window** too, with <kbd>Shift</kbd>+<kbd>Space</kbd>
  or a double click: up and down for the pages, left and right for the other files.
- Ferret suggests the official plugins for 3D models, signed invoices and CAD plans, and the
  actions of plugins have more icons.
- **For plugins:**
  - One that previews files can answer that it has nothing to show, and Ferret asks the next plugin
    for that kind, or shows its own preview. Until now this only worked with folders.
  - An action can be offered only in folders with a certain file (`beside`), with a certain number
    of items (`selected`) or for files with a certain name.
  - What an action makes with a chosen folder can be saved next to it.
  - Documents can send the text of each page.

### Changed

- A video no longer takes more height than the panel has.

### Fixed

- On Windows, the programs that a plugin runs find their own parts: Docker did not find Compose.

## [0.26.0] - 2026-12-22

### Added

- **Choose what shows each kind of item.** When a plugin can preview something, the previewer has
  a button with its name: change to another plugin or to Ferret's own preview, and Ferret
  remembers it for all the files of that kind, for folders or for Git repositories. The choices
  are also in **Settings › Plugins**.

### Fixed

- The cards of the Marketplace no longer grow or move when the pointer is over them, and what can
  be installed or updated always shows its button.
- With several plugins for folders, when the first had nothing to show, the others were never
  asked.
- The state of the files of a repository no longer disappears for some seconds when Git cannot
  answer once, and an old answer of a plugin never replaces a newer one in its window.

## [0.25.0] - 2026-12-22

### Added

- **The guide is a map**: five colored routes, each stop a page, with a drawing of how things
  work, buttons to try them and the next page at hand.
- **A keyboard with colors** in **Help › Keyboard Shortcuts**: each group has its own, and the
  keys show what they do. The shortcuts can be searched.
- **Help for each plugin**: when you install one, its page appears in the guide, under
  **Plugins**, with what it adds, what it asks for and how to use it. Its card in Settings has a
  button for it. Plugins bring their help in `help.md`, in several languages.

### Changed

- The windows of the Help menu, the welcome, the undo history and the updates have a new top bar,
  their buttons in one place, and tables, keys and steps that read well.

### Fixed

- On Linux, Ferret uses the font of your desktop. Many computers showed it in FreeSans and
  FreeMono, with uneven letters.

## [0.24.0] - 2026-12-22

### Added

- **Plugins can draw a history with its branches**: colored lanes, badges for branches and tags, details under each commit, search, and a menu on each one. The new version of the official **Git** plugin uses it.
- **The state of each file in a Git repository**, next to its name, with that plugin.
- Plugin API 3: actions that ask for a text or a confirmation, actions only for repositories, answers with formatted content and buttons, and texts in more than one language. Plugins for API 1 and 2 work as before.

### Fixed

- The preview of a repository no longer shows an old state when you come back to it.
- In the sandbox, a plugin can read the file it is asked about when it is in `/tmp`.

## [0.23.0] - 2026-12-22

### Added

- **SFTP, FTP and FTPS on Windows and macOS**, and on a Linux without GVFS. Ferret opens these servers itself, without mounting anything or installing another program: see folders, preview, copy in both directions, make folders, rename and delete.
- Ferret checks who an SFTP server is: it shows the fingerprint the first time, and does not connect if the server changes.
- **Computers with Windows on this network** appear in **My PC › Network Locations**, and also the NAS that announce themselves like them.

### Fixed

- Double-clicking a folder inside an archive opens it.
- Inside an archive, the filter works on the files listed and a long path shows the folder you are in.

## [0.22.0] - 2026-12-22

### Added

- **Ferret in Spanish**: the interface and its guide follow the language of the system, or the one chosen in **Settings › General**. Other languages can be added with one file.
- **Servers on Windows and macOS**: **Connect to Server** opens shared folders (SMB) and WebDAV with the tools of the system. SFTP and FTP are still for Linux only.
- **Filled icons**, for the plain file icons in one color.

### Fixed

- The rows of the command palette have a name for screen readers.
- Changing the zoom many times no longer keeps the file icons of every size in memory.

## [0.21.0] - 2026-12-22

### Added

- **Theme studio**: a sample window with the draft next to the current theme, shades worked out from the accent, themes to rename, duplicate, star and share, and errors that say the line.
- **Your look**: fonts for the interface and for code, a text size for each area, plain or colored icons, corners of buttons and cards, the accent of the system, and light and dark by the hour.
- **Sound and video** in the previewer (needs `ffmpeg`).
- **Instant search** in the folders you choose, with a size limit and exclusions.
- **Archives by dragging**: take items out, or drop files on an archive to add them.
- **Permissions, owner and dates** of many files at once.
- **Tabs between windows**: drag a tab to another Ferret window, to the other half of a split window, or out to a new one.
- **Servers**: passwords in the system's keyring, **Connect Again** after losing the connection, and folders that show their last content while the server answers.
- **Network drives of Windows** and the shared folders of a computer (`\\computer`).
- **Cloud marks** for Dropbox, OneDrive, Nextcloud and iCloud Drive files.
- **Plugins** can add widgets to the sidebar, and **Update All** updates them together.
- **Welcome** with more to choose, layouts in the View menu, spacers in the toolbar, and a reset for each page and option.

### Changed

- When a file exists already, the question shows both pictures.
- **Updates** are checked before they replace anything, and the old version comes back if the new one does not start.
- **Flat** also removes the shadows of menus and dialogs.

### Fixed

- Tabs, eject and star buttons have a name for screen readers and a visible focus.
- Folders of a server no longer count what is inside each folder, which made them slow.

## [0.20.0] - 2026-12-22

This version was not published on its own: its changes arrived with 0.21.0.

### Changed

- **Previewer**: Markdown, HTML and syntax-highlighted code move out of the core and into the official plugins (`official-markdown`, `official-html`, `official-code`). Without those plugins Ferret shows the plain source and a hint to install them from Settings › Plugins. PDF, Office, SVG and document previews stay on the official plugin catalog.
- **Folder preview plugins**: a plugin can set `directories = true` and render a selected folder. The official Git viewer uses this to show branch, status and recent commits.
- **Official catalog**: CSV, EPUB, SQLite, notebooks, packages, fonts, torrents, comics, RAW, Parquet, layered images and certificates.

### Added

- **Undo for everything**: moves, copies, new items, deletions to the trash, renames and labels, with an Undo button in the message, a history window (**Edit › Undo History**) and after restarting Ferret. Nothing is ever overwritten by an undo.
- **Two folders working together**: mark the differences in both lists, **Update Other Side** with a preview, swap them (`Ctrl+U`), move and scroll both at once, open a folder on the other side and send tabs across.
- **Typing on the list**: jump to a name, filter, two-key shortcuts (`g h` goes home) or Vim keys.
- **Shortcut styles** (Ferret, Windows Explorer, macOS Finder, Vim), export and import of shortcuts, and a sheet with all of them (`?`).
- **Open with one click**, Backspace as Back, folders before files or mixed.
- **Order and column widths per folder**, with a mark in the status bar and a way to forget them.
- **Search inside files** (`content:"some text"`), regular expressions (`re:`), skipping what Git ignores, the folder of each result, and filters that can be removed one by one.
- **Recent files and frequent folders**, which can be turned off and cleared.
- **Path bar**: completes while you type and lists the folders next to each part.
- **Welcome tour**, in-app **guide**, **What's New** after an update and one-time tips.
- **Settings search**, a short and a complete list of settings, a Behavior page, and **export / import** of all settings.
- **Toolbar editor**, sidebar sections that fold and move, icons and colors for sidebar folders, tab colors and saved window layouts.
- **Rename**: saved rules, names edited as text, and EXIF dates (`{exif:DateTimeOriginal}`).
- **Diagnostic report** and crash log, kept on your computer, and a feedback form that opens a GitHub issue.
- Clear screens for empty, missing and forbidden folders, and a summary of what is selected.

- **Find in preview** works in plugin previews: matches are marked, and next / previous scroll to them.
- **Files without an extension** (`Dockerfile`, `Makefile`) reach the plugin that previews them.
- **Nested lists** from plugins are indented (`depth` in `item` blocks).
- The hint to get an official plugin also shows for binary formats, and says "Enable" when it is installed but off.
- `scripts/test-official-plugins.sh` runs Ferret against every official plugin.

### Fixed

- **Labels** are no longer lost when the labelled file itself is renamed or moved.
- **Settings file**: a mistake in `settings.toml` is reported with its line, and the file is kept instead of being overwritten with the defaults.
- **Temporary files**: pictures written by preview plugins are deleted once shown instead of piling up in the temporary folder.
- **Permissions**: a previewer whose permission to run other programs was revoked is no longer started.

## [0.19.5] - 2026-12-21

### Fixed

- **Windows console flashes**: apply `CREATE_NO_WINDOW` to background child processes for video/FFmpeg/ffprobe, plugins (including Markdown previewers), drive ejection, and update archive extraction.
- **Software updates**:
  - Warn before downloading on Windows when the executable folder requires Administrator privileges.
  - Reuse a previously downloaded and SHA-256-verified archive instead of losing progress when reopening as Administrator.
  - Stream downloads with a real progress bar (bytes downloaded, total size, percentage, and SHA-256 verification state) and unique `.part` filenames.
  - Replace raw network errors (such as `"timeout: global"`) with clear messages, use per-connect/per-read timeouts, and add a Retry button on failure.
- **Windows Recycle Bin**: clicking Recycle Bin in the sidebar opens Ferret's built-in Trash view instead of Windows Explorer.
- **Copy path**: show a `"Path copied"` success toast when clicking "Copy path" in the preview panel or using `Ctrl+Shift+C`.
- **Pointer cursor**: keep the default arrow cursor over empty list/grid background space and show the hand cursor over files and folders (when not dragging).
- **Button hover states**: add subtle hover and active color feedback across button variants via `crate::button::Button`.
- **Markdown preview**: render clickable links (`[text](url)` and bare `http://`/`https://` URLs) and `==highlights==` in both the preview panel and the expanded lightbox (and support `highlight` / sanitized `url` in plugin `StyledSpan`).
- **Copier auto-close**: check `closes_in <= 0` before rendering so finished transfer windows close immediately instead of getting stuck at `"Closing in 1 s"`.

### Added

- **Post-install E2E verification**: added `scripts/platform/linux-installers.sh`, expanded `scripts/platform/windows-installers.ps1` (console flash monitor on FFmpeg/Markdown plugins, Copy Path clipboard, Recycle Bin check, mock update dialog), and added `crates/ferret-app/tests/qa_round2.rs`.

### Changed

- **Release pipeline**: paused macOS deployment (`if: false`) and gated GitHub Release publishing on Windows and Linux post-install E2E checks (without mixing `post-install-*` artifacts into release assets).

## [0.19.4] - 2026-12-19

### Fixed

- **Windows Recycle Bin**: opens in Explorer instead of failing with `os error 3`.
- **Plugin install**: archives unpack with the built-in extractor (PowerShell `Expand-Archive` failed); downloads use per-phase timeouts and retry.
- **Documents that are ZIPs inside** (`.epub`, `.jar`, `.apk`, `.cbz`) open in their app instead of as folders.
- **Split view**: clicking inside the unfocused pane focuses it.
- **Copy window** closes after its delay even with the pointer over it.
- **Errors** read in plain language, without `os error N` codes.
- **Path editor** uses the interface font; clickable widgets show a hand cursor.

### Added

- **Tabs**: clearer active tab, drag to reorder, pin from the context menu (pinned tabs stay grouped on the left and persist), drag a tab out of the window or use "Move to New Window" to open it in another instance, and repeated names get their parent folder.
- **Toolbar**: a "New" button (folder or file); "Copy path" in the preview panel.
- **Shortcuts to other folders** show an arrow icon with a tooltip instead of `->`.

### Changed

- "Check for Updates" lives only in the Help menu.

## [0.19.3] - 2026-12-19

### Fixed

- **Ring chart (`map.rs`)**: tessellate annular arc sectors with a quad-strip mesh instead of `Shape::convex_polygon`, size ring thickness from the actual tree depth, and draw labels after the center hub constrained to the visible ring.
- **Typography (`fonts/`)**: switch to smooth light hinting with subpixel positioning (`subpixel_binning: true`, `light: true`, `symmetric_rendering: true`, `preserve_linear_metrics: true`) matching `epaint 0.37` defaults.

## [0.19.2] - 2026-12-19

### Fixed

- **Windows (duplicate OS title bar when maximized)**: updated `crisol` to `1.18.2` (`crisol-window`), which strips `WS_THICKFRAME` on maximized borderless windows so Wine/Mutter and compositors no longer attach an OS title bar outside the custom title bar.

## [0.19.1] - 2026-12-18

### Fixed

- **Windows (maximized title bar)**: updated `crisol` to `1.18.1` (`crisol-window`), which clamps `WM_NCCALCSIZE` to the monitor work area using `MONITOR_DEFAULTTONEAREST` when maximized so the custom title bar is not shifted above the work area or clipped.

## [0.19.0] - 2026-12-17

### Added

- **System fonts and sharper text**: the interface uses the desktop sans and mono, with stems snapped to the pixel grid. Characters the UI face does not have come from another installed font.
- **Large text and touch**: Settings → Appearance. Bigger text and rows, drag to scroll, and a long press opens the item menu. Menu or Shift+F10 opens it from the keyboard.
- **High contrast themes**: High Contrast Light and High Contrast Dark.
- **Large folders**: sorting a huge listing runs off the UI thread. `cargo bench -p ferret-core` measures sort and filter.
- **Windows and macOS check**: `.github/workflows/platforms.yml` runs the first-run tasks, the split view, and a startup budget. Linux stays on the main CI workflow.

### Changed

- **Accent color** applies to every theme, including Ferret Dark and other custom themes.
- **Disk bars** are a flat meter: sunken track, thin border, and a fill that turns amber past 75% and red past 90%.
- **Row actions** (Reveal, Trash, Copy, and the same kind of button) are icons. Settings is no longer a toolbar icon next to search; it stays in the title bar.
- **Text fields** match the toolbar icon height, with the glyphs centered. Clicking the empty part of the path bar, or the current folder name, edits the path. On My PC, toolbar actions that do not apply there are disabled.
- **Split view**: each half has its own preview on its own right edge. The two preview buttons no longer share one panel.

## [0.18.2] - 2026-12-16

### Added

- **Two folders side by side**: View → Split Folders (F3) keeps a different folder in each half. F8 moves the keyboard to the other one. Copy and Move offer that folder as the destination.

### Fixed

- **Copier**: the window no longer jumps or flashes when one file finishes and the next one starts. The current-file row stays put, including for folders.
- **Dialogs**: Copy, Clean Up, Compress, Connect, Automation and Compare use the same small close mark as Settings, instead of the wide blue cross in the title bar.
- **Settings**: the switches reflow with the window. A narrow window stacks them in one column and wraps the labels.

## [0.18.1] - 2026-12-16

### Fixed

- **Linux packages**: the AppImage's app metadata file is now named after the app's id, as the current AppImage tooling requires. This stopped the v0.18.0 Linux packages, so v0.18.0 was never published; 0.18.1 contains everything in 0.18.0.

## [0.18.0] - 2026-12-16

### Added

- **Plugin API 2** (API 1 plugins keep working):
  - Every request says what this Ferret can do. A plugin can `require` capabilities, and an older Ferret refuses it with a clear "update Ferret" instead of failing later.
  - New in the manifest: permissions, toolbar buttons, batch actions and My PC widgets.
- **Plugin sandbox** (Linux, with bubblewrap):
  - Plugins read files but cannot change them, have no network, see a private `/tmp`, and have capped memory, file size and open files.
  - Permissions they ask for (change files, use the internet) are asked once, the first time an action runs, and can be revoked in Settings → Plugins.
- **Toolbar buttons and batch actions**: a plugin action can sit in the toolbar. With many files selected, a batch action runs once per file with a progress bar and Cancel.
- **Widgets in My PC**: plugins can fill cards there, refreshed every minute.
- **Automation Rules** (File menu or the palette): "when a file arrives in this folder, and it matches, do this".
  - Conditions: type, name, kind, size and age.
  - Actions: sort into folders by type, move, copy, extract archives, move to the trash, or run a plugin action.
  - Preview shows exactly what would happen before anything moves. Watching rules wait until new files stop changing, and skip partial downloads.
  - The log keeps every step, survives restarts, and each step can be undone. A ready-made "Tidy Downloads by type" rule is one click away.
- **Plugin SDK templates** in Python, JavaScript and Rust (`plugins/templates`), with updated protocol docs. Each template has an action, a previewer and a widget.

## [0.17.0] - 2026-12-16

### Added

- **Eject 2.0**:
  - Tabs showing a folder on the drive move to My PC before it goes.
  - When the drive is busy, the message names the programs using it ("Used by vlc and bash"), so you know what to close.
- **Network drives eject too**: SMB/NFS mounts and GVFS servers get the eject button; servers and phones also have Disconnect in My PC.
- **Device details** in My PC's side panel:
  - Device, model, serial, label, UUID, file system, mount point and mount options, each with a copy button.
  - Badges for read-only, encrypted (LUKS/BitLocker) and SMART health (temperature, days in use, wear), shown when `smartctl` may read the disk.
- **Phones, cameras & cloud** in My PC:
  - Android phones (MTP), cameras (PTP), iPhones and Google Drive/OneDrive accounts that GVFS knows about, opened with one click.
  - A hint for a phone that shows up empty.
- **Plugged-in notices**: a toast when a removable drive appears, with an Open button. It can be turned off in Settings.

## [0.16.0] - 2026-12-16

### Added

- **Connect to Server** (File menu, My PC or the palette) for SFTP, Windows shares (SMB), WebDAV/WebDAVS (Nextcloud, ownCloud) and FTP/FTPS:
  - Paste an address (`sftp://user@host/folder`, `smb://nas/share`…) or fill in the fields.
  - SFTP uses your SSH keys and agent, and checks the server's identity through SSH's known hosts.
  - Passwords are passed once and never saved.
  - Servers are mounted through GVFS, so browsing, previews, thumbnails and the copier work on them as on any folder, reading only what they need.
  - Clear errors (wrong password, unknown server, refused connection) and a timeout you can set.
- **Network Locations in My PC**:
  - Shows connected servers (Open, Disconnect).
  - Shows saved connections (Connect, Edit, Remove).
  - Shows servers announcing themselves on the local network (mDNS).
  - Tabs inside a server that is disconnected go back home.
- **Resumable transfers**:
  - A copy that fails keeps its partial file and the next copy continues it. The last MB is checked against the source first, and only an unchanged source is continued.
  - Read and write errors are retried (by default 3 times, with a growing pause) from where they stopped.
- **Speed limit**: set a default in Settings, and change it live in the copier window while copying.

## [0.15.0] - 2026-12-16

### Added

- **Clean Up window** (File -> Clean Up…, or the palette). It searches the current folder with five tabs:
  - **Duplicates**: compares sizes, then the first and last 64 KB, then the full BLAKE3 hash, on all cores, and can be stopped. Hard links count as one file.
    - Groups show what can be won back.
    - Keep rules: newest, oldest, shortest path, or the copy in a chosen folder. Exactly one copy is always kept, and you can change it by hand.
    - The other copies go to the trash, or are replaced by hard links or copy-on-write clones (Btrfs, XFS, APFS). Replacement is atomic, so a failure leaves the file as it was.
  - **Similar pictures**: perceptual hashing groups resized or re-saved copies, shown with thumbnails.
  - **Build files & caches**: `target/` (next to a `Cargo.toml`), `node_modules/`, `__pycache__`, pytest, mypy and Ruff caches, Gradle and Next.js output, plus package-manager caches in the home folder (Cargo, npm, pip, Yarn, pnpm, Gradle, Go). Each shows its size and a checkbox.
  - **Empty & broken**: empty folders (the outermost one of an empty tree) and links whose target is gone.
  - **Trash**: lists what was deleted, from where and when; restores or deletes single items, or deletes items older than N days (Linux and Windows).
- **Trash first, with a summary**: Delete and every cleanup move items to the trash and say how much space they took ("Moved 3 items (1.2 GB) to the trash").
- **Cleanup reminder** (opt-in): Settings -> General -> Disk usage -> "Remind me to clean up every N days".

## [0.14.0] - 2026-12-16

### Added

- **Usage report** (Map view's list button, or palette "Usage Report"): one walk of the folder on all cores that shows:
  - **File kinds**: Code, Documents, Pictures, Video, Audio, Archives, Binaries and Other as a stacked bar and a legend with bytes, file counts and shares. Unticking a kind leaves it out of the bar and the file lists.
  - **Largest files**: the top 20, with Reveal (opens the folder with the file selected) and Trash.
  - **Old files**: large files not used for N months (12 months and 10 MB by default, set in Settings -> General -> Disk usage).
  - **Changes**: what grew, shrank, appeared or went away in the folder since its previous report.
  - **Export CSV / JSON**: saved to Downloads.
- **Scan exclusions**: reports skip names (`node_modules`), patterns (`*.iso`) and paths (`~/VMs`), and by default stay on one drive.
- Hard-linked files count once, so totals match `du` (Cargo `target/` folders no longer double up).
- **Folders reload on their own** when another program changes them. Folder sizes are then measured again, re-reading only the subfolders that changed.

## [0.13.0] - 2026-12-16

### Added

- **Video thumbnails**: grid tiles and the previewer show a frame of videos (through `ffmpegthumbnailer` or `ffmpeg` when installed) with a play glyph and the video's length.
- **Saved thumbnails**: thumbnails are kept on disk between runs, keyed by path, modification time and size; least-recently-used ones are dropped past the limit (Settings -> General -> Pictures & video, default 512 MB, with a Clear button).
- **Media details**: the previewer lists a photo's EXIF (camera, lens, exposure, date, GPS with an "Open map" link) and an audio or video file's container, duration, bit rate, tags and streams (through `ffprobe`), with "Copy all".
- **Image quick actions**: Rotate Right / Left, Flip, Strip Metadata (in place), Resize… (new `name-1920px` files) and Convert… (PNG, JPEG, WebP, BMP, TIFF, GIF; originals kept) on the selected images, from the context menu or the palette, as one batch with a progress card that can be stopped.
- **Lightbox 2.0**: Shift+Space on a picture or video opens a full-window viewer at full resolution: Left / Right (or the side arrows) browse the folder's pictures, wheel zoom, drag to pan, double-click for 100 %, F fit / fill, S slideshow (seconds per picture in Settings), Esc closes.
- **HEIC / AVIF / JPEG XL** previews and thumbnails through `ffmpeg` when it was built with those decoders.
- **Gallery view**: a large-thumbnail Grid mode for photo folders (palette "Toggle Gallery", or Settings).
- **Animated GIF and WebP** play in the previewer.

## [0.12.0] - 2026-12-16

### Added

- **Previewer line numbers and search**: text and code show a line-number gutter; `Ctrl+F` over the previewer (or its search button) finds text, counts matches and steps through them with Enter / Shift+Enter.
- **HTML rendered view**: HTML files preview as readable headings, paragraphs, lists and code (scripts and styles dropped), with a toggle to the highlighted source; Markdown gets the same toggle.
- **Load more**: long text previews end with a "Load more" button that reads four times further into the file.
- **Hex viewer**: binary files show 4 KB pages with offset, hex and ASCII columns, page buttons and a jump-to-offset field (`0x1f00`, `1f00h` or decimal).
- **Checksums**: compute SHA-256 and BLAKE3 from the previewer, copy either, and paste a checksum to verify it (case-insensitive).
- **Copy as Markdown**: copies the previewed code as a fenced block tagged with its language.
- **Compare two files (`Alt+D`)**: unified or side-by-side line diff of the two selected files, with the changed words highlighted; the older file is the "before" side.
- PDF, Office/OpenDocument and SVG previews are provided by the official plugins (Settings -> Plugins -> Official Plugins).

### Fixed

- Searching in the preview no longer pins the scroll position to the current match.

## [0.11.0] - 2026-12-16

### Added

- **Browse archives like folders** (read-only): `.zip` (and `.jar`, `.epub`, `.cbz`), `.tar`, `.tar.gz`/`.tgz`, `.tar.bz2`, `.tar.xz`, `.tar.zst` and `.7z`. Double-click an archive to enter it; the breadcrumb shows *folder / archive / inside*, Up leaves it and selects the archive. Pure Rust, no external tools (new `ferret-core::archive`).
- **Open and preview files inside archives**: they are unpacked to a private temporary folder first (entries over 128 MB are not unpacked just to preview). Selecting an archive previews its top-level contents.
- **Extract Here / Extract To…** from the context menu and the command palette, for whole archives or the selection inside one. *Extract Here* never spills: an archive with several top-level items gets its own folder.
- **Compress…**: ZIP, TAR.GZ, TAR.XZ or TAR, four compression levels, and "leave out" patterns (`*.log, node_modules`). Written to a temporary file and renamed into place when complete.
- **Test Archive**: reads every entry (with CRC checks) and reports damaged ones.
- **Encrypted archives**: ZIP (ZipCrypto and AES) and 7z ask for the password and remember it until Ferret closes; a wrong password asks again.
- **Progress cards** for extract / compress / test jobs in the bottom-left corner, with a cancel button.
- **Hardened extraction**: names that escape the target (`../`, absolute paths, drive letters) are refused, links and devices in archives are never recreated, files are never written through a planted link, and zip bombs stop at an expansion ratio, entry count and total size limit.
- Setting `browse_archives` (on by default) to open archives with the default app instead.

### Changed

- **Copier redesign**: a large percentage and progress bar that changes color by state (running, paused, waiting, done, failed), From/To lines that stay readable, four stat tiles (speed, average, elapsed, files), a filled speed chart with its peak, the current file with its own bar, status icons in the file list, a conflict card that compares both files and puts the four choices in one row, and *Open Folder* when the copy is done.
- **Hide** now leaves a compact card in the bottom-left corner with the progress bar, speed and time left; clicking it brings the window back.

### Fixed

- **Absurd copy speeds.** The speed used to measure writes into the system's RAM cache (GB/s on a USB stick, then a long freeze at the end of each file); the copier now flushes every 16 MB, so speed and time left are the disk's own. Skipped and failed files no longer count toward the speed; time spent paused or answering a conflict no longer lowers the average; the speed is measured over the last 3 seconds instead of jumping every half second; and it drops to zero when the copy ends.

- **Plugged-in USB drives always show up.** Drives that the system does not mount on its own (no automounter, automount off, NTFS on a bare disk…) now appear in the sidebar and My PC as *not mounted*; clicking one mounts it (udisks, then gio, no root needed) and opens it. Eject on such a card powers the drive off. Drives appear within a second of being plugged in.
- USB sticks and USB SSDs that do not set the "removable media" flag are now recognised as USB (bus and hot-plug flags from `lsblk`), so they get the USB badge and the Eject button.
- More file systems are listed: `iso9660` and `udf` (discs, ISO sticks), `hfsplus`, `msdos`, `bcachefs`, `nfs4`, `smb3`, `sshfs`.
- A drive is named by its own label ("MY STICK") rather than its mount folder (`/mnt/usb-Kingston_DataTraveler…`).

## [0.10.0] - 2026-12-15

### Added

- **Query language** for the filter bar and recursive search: plain words, `-exclude`, `ext:pdf,docx`, `kind:image|video|audio|document|code|archive|folder`, `size:>100MB`, `modified:today|yesterday|week|month|year|>2024-01-01`, `tag:red` (new `ferret-core::query`).
- **Smart collections**: *Save Filter as Smart Collection* stores a query in the sidebar; clicking it searches below its folder.
- **Color labels**: seven labels (keys `1`–`7` on the list, `0` clears; also in the command palette), shown as dots in List and Grid, filterable with `tag:` and kept when a file is renamed.

## [0.9.0] - 2026-12-15

### Added

- **Batch rename** (select several files, `F2`): template with `{name}` `{ext}` `{n:03}` `{mtime:YYYY-MM-DD}` `{parent}`, find/replace with optional regex, case transforms (lower, UPPER, Title, snake, kebab, camel), tidy spaces, strip accents, counter start/step, and a live before → after table that flags empty, invalid, reserved, duplicate and already-existing names.
- **Safe renames**: swaps and chains go through temporary names and the whole batch rolls back if one step fails (new `ferret-core::rename`).
- **Undo / Redo of renames**: `Ctrl+Z` / `Ctrl+Shift+Z` for single and batch renames.

## [0.8.0] - 2026-12-15

### Added

- **Pinned tabs**: `Ctrl+P` pins a tab (marked with ●); pinned tabs refuse to close and survive bulk closes; pinning is saved in the session.
- **Tab commands** (palette): Close Other Tabs, Close Tabs to the Right, Move Tab Left/Right (`Ctrl+Shift+PageUp/PageDown`).
- **Compare Folder with Next Tab**: selects what is only here, newer here or of a different size, and reports the differences (new `ferret-core::compare`).

## [0.7.0] - 2026-12-15

### Added

- **Keybinding editor** (Settings → Shortcuts): search, click-to-rebind with conflict detection, per-shortcut reset and Reset all; the command palette shows your actual keys. Rebinds persist in `keybindings`.
- **Behavior presets** (Settings → General): *Like Windows Explorer*, *Like macOS Finder*, *Like GNOME Files* and *Power user*, each with a preview of the exact changes before applying.
- **Apply This View to All Subfolders**: a folder's view can be inherited by every subfolder without its own (context menu and command palette).

## [0.6.0] - 2026-12-15

### Added

- **Layout customization** (Settings → General): choose which toolbar buttons (navigation, filter, view switcher, previewer, settings, terminal, new folder), status bar segments and sidebar sections (Starred, Devices) are shown, with "Reset layout".
- **Command palette** also opens with `Ctrl+Shift+P`.

## [0.5.0] - 2026-12-15

### Added

- **Live theme editor** (Settings → Themes): edit every color token of a draft theme with instant preview, undo/redo, WCAG contrast ratios with AA/AAA badges, a one-click **Fix contrast**, and Save to the themes folder.
- **Theme export & import**: *Copy as TOML*, and *Import…* to paste a `.toml`, preview its colors and install it (never overwrites an existing theme).
- **Corner presets** (Sharp / Rounded / Pill) and a **Flat (no shadows)** mode.

## [0.4.0] - 2026-12-15

### Added

- **Density presets**: Settings → Appearance now offers **Compact**, **Cozy** and **Spacious**; the preset scales List rows, Grid tiles and sidebar rows.
- **List refinements**: selection pill with an accent bar, animated hover (respects reduced motion), optional zebra shading and row dividers (Settings → General).
- **My PC**: drive-kind badges (NVMe / SSD / HDD / USB / Network), a **Copy Mount Point** action, and animated Treemap cell hover.
- **Eject button**: USB drives get a safe-eject button on their sidebar and My PC cards (and an **Eject** context-menu entry): `udisksctl`/`gio`/`umount` on Linux, `diskutil` on macOS, Shell eject on Windows.
- **Grid thumbnails**: framed image thumbnails with a soft shadow and aspect-safe letterboxing, plus file-extension badges.

## [0.3.0] - 2026-12-15

### Added

- **My PC workspace**: added a **My PC** shortcut below **Home** with a Windows-style overview of **Quick Access** places and elevated **Devices and Drives** cards, plus a **Device Details** panel displaying a live subfolder **Treemap** when a drive is selected.
- **Native Wayland & cross-app drag-and-drop**: added outbound `wl_data_device.start_drag` support (with floating drag badge surface) on `Alt+Tab` or window-edge exit, alongside internal `egui::DragAndDrop` for dropping into Starred, sidebar Places, subfolders, tabs, and Trash.
- **Unified Places & Starred reordering**: drag-and-drop and context-menu `Move Up` / `Move Down` across built-in XDG places and pinned folders together, as well as Starred folders.
- **Open in Terminal**: added `F4`, toolbar/context-menu entries, and tab-aware launcher support (`ptyxis --tab`, `gnome-terminal --tab`, `konsole --new-tab`, `kitty`, `wezterm`, `alacritty`, etc.).
- **Title bar Settings button**: added a quick **Settings** button next to **Plugin Marketplace** in the title bar.
- **Windows packaging & diagnostics**: added `packager.toml`, updated NSIS Start Menu/Desktop shortcuts, and added Windows borderless frame probe/installer scripts and CI workflows.

### Changed

- **Compact sidebar & shadowed device cards**: tightened sidebar row spacing and upgraded sidebar device cards with elevated shadows and taller, shadowed storage bars.

### Fixed

- **Folder preview lightbox (`Shift+Space` / expand button)**: fixed blank dialog when expanding a folder preview so it now renders the folder contents and supports opening items directly.
- **Windows borderless frame & renderer**: switched to `crisol::start_window_frame` with automatic `Glow` to `Wgpu` fallback on Windows when OpenGL 2 is unavailable.

## [0.2.4] - 2026-12-15

### Changed

- Renamed the application binary, packages, installation artifacts, and user config/data/cache directories from `ferret` to `ferret-rs` to avoid colliding with Ubuntu's `ferret` apt package.

## [0.2.3] - 2026-12-14

### Added

- **Sidebar folder pinning**: pin any folder directly to the main Places section in the left sidebar (`Pin to Sidebar` / `Pin Folder to Sidebar` in folder and background context menus), alongside Starred folders.
- **Live USB / external device detection**: background volume watcher automatically refreshes **Devices** in the sidebar when external drives are connected or disconnected.
- **Help menu & About dialog**: added `Help` (`Check for Updates…` and `About Ferret…`) to the title bar, plus current and target version display in the **Software Update** dialog.
- **1 px window border**: crisp 1 px outer frame around unmaximized windows so edges remain visible over other applications.

### Fixed

- **Self-update restart (`os error 2`)**: captured the target executable path before binary replacement and stripped Unix `" (deleted)"` suffixes so `Restart Now` reliably launches the updated binary.
- **Linux desktop icon collision**: updated `app_id` and `StartupWMClass` to `io.github.jigonzalez930209.ferret` to avoid colliding with GNU Ferret.
- **Cross-platform CI**: switched Windows zip extraction to native `tar -xf` and fixed non-blocking socket handling in the macOS `update_e2e` test server.

## [0.2.2] - 2026-12-14

### Changed

- Replaced the Installed plugin `Active`/`Disabled` badge and toggle switch with an eye icon button (`eye` / `eye-off`) and an accent-colored border on active plugin cards.

## [0.2.1] - 2026-12-13

### Added

- Cross-OS end-to-end auto-update verification (`update_e2e`) running post-build in CI on Linux, Windows, and macOS (staging a previous version, downloading, verifying SHA-256, and upgrading to the newly built release binary).

### Changed

- Redesigned Plugin Marketplace toolbar (explicit Search, Clear, and Refresh icon buttons) and plugin cards (hover-revealed header icon actions with responsive `…` title truncation).

### Fixed

- Linux auto-updater now elevates via `pkexec` when replacing system-installed `/usr/bin/ferret` requires administrator privileges.
- Fixed Windows `Expand-Archive` argument passing in `install_windows_zip`.

## [0.2.0] - 2026-12-13

### Added

- **Session & layout persistence**: restores window size, position, maximized state, open tabs, active tab, sidebar visibility/width, preview width, and active disk usage map mode across restarts on Linux, Windows, and macOS.
- **Plugin Marketplace** (`Settings › Plugins` & title-bar button): browse official plugins from `ferret-official-plugin`, search by name or file extension, filter (`All`, `Available`, `Installed`, `Updates`), and one-click install, update, or uninstall with SHA-256 verification.
- **Rich plugin protocol & previewer**:
  - Structured `PreviewBlock`s (`Heading`, `Paragraph`, `Code` with colored spans & line numbers, scrollable `Table`, `Slide`, `Quote`, `Item` with checkboxes, `Rule`) and validated `ImageFrame`s.
  - In-memory LRU preview cache (keyed by path, theme, and mtime), image zoom controls (`50%`–`300%`), animated SVG play/pause, multi-page PDF navigation (`Prev` / `Next`), copy-to-clipboard button, and full-screen Lightbox preview (`Shift+Space`).
- **Command Palette** (`Ctrl+K`) and **Tab productivity**: `Duplicate Tab` (`Ctrl+Shift+D`), `Reopen Closed Tab` (`Ctrl+Shift+T`), and `Next / Previous Tab` (`Ctrl+Tab` / `Ctrl+Shift+Tab`).
- **Resizable panels**: draggable resize handles on the sidebar and previewer edges (double-click to reset to default width).

### Fixed

- Resolved bare plugin executable names in `plugin.toml` relative to the plugin's own directory before falling back to `$PATH`.

## [0.1.1] - 2026-12-13

### Added

- Multi-format installers and packages across all platforms:
  - **Windows**: WiX `.msi` installer, NSIS `setup.exe` installer, standalone `.exe`, and portable `.zip`.
  - **Linux**: `.deb`, `.rpm`, `.AppImage`, `.flatpak`, and `.tar.gz`.
  - **macOS**: `.dmg`, `.pkg`, and `.zip` for both Apple Silicon (`aarch64`) and Intel (`x86_64`).
- Built-in auto-updater (`File › Check for Updates…`, background check/download in `Settings › General`, SHA-256 verification, and `latest.json` release manifest).
- Animated new-window launch when double-clicking a folder in the Previewer, plus fast click ripples and row/map micro-animations (respecting `reduced_motion`).

### Fixed

- Fixed `places::space` on Windows when `canonicalize()` returns `\\?\` verbatim prefixes.
- Updated `toml` (1.2), `dirs` (7.0), `sha2` (0.11), `sysinfo` (0.40), `trash` (5.4.1), and GitHub Actions workflows.

## [0.1.0] - 2026-12-13

First public version.

### Added

- Explorer: sidebar with places, starred folders and disks with free space; tabs;
  back/forward history (also the mouse side buttons); breadcrumbs with an editable
  path; instant filter and recursive search that never blocks the window.
- List, grid (cached thumbnails) and Miller-column views, remembered per folder. The
  list has resizable columns (drag the line between titles, double-click to reset),
  names cut with "…" at the column line and sort arrows as icons.
- Folder sizes: "12 items / 3.4 GB", measured in the background with moving dots
  while it works, and remembered between runs in a local database (`redb`) so only
  folders that changed are read again.
- Disk usage map with four visualization modes (**Treemap**, **Rings chart / Sunburst**,
  **Icicle cascade**, and **Packed bubbles**), 4-level hierarchy depth, distinct
  colors for both folders and files, synced legend, responsive compact header with
  icon-only Rescan, and preserved view/mode when navigating Back or Forward.
- File operations: new folder and file, inline rename, cut/copy/paste (also with
  files copied in other file managers), move to trash, permanent delete with
  confirmation, open with the default application.
- Previewer for code with syntax highlighting, Markdown, images, binaries (hex) and
  structured folder contents (icons, folders first, name and size), loaded on a worker
  and cancelled when the selection changes.
- Details dialog: MIME type, live recursive size, timestamps, owner, editable
  permissions, symlink target, SHA-256 and BLAKE3 on demand.
- Copier: queue, per-file state, pause/resume/cancel, live and average speed, ETA,
  speed history, checksum verification, conflict resolution with "apply to all", and
  an error log that never stops the batch; a window that finishes cleanly closes
  itself after a few seconds (configurable, or never).
- Settings window, nine built-in themes plus TOML themes reloaded live, accent,
  density, text size (75–150 %) and interface scale (75–200 %, also
  Ctrl++ / Ctrl+- / Ctrl+0).
- Plugins over JSON-RPC on stdio, with two examples: `word-count` and `csv-preview`.
- Original cross-platform Ferret app icon (SVG, hicolor PNGs for Linux, embedded
  `.ico` for Windows, `.icns` for macOS, and runtime window icon) and builds for
  Linux, Windows and macOS.

### Security

- Strict filename and path validation (rejecting traversal, control characters,
  Windows reserved names, and root deletion).
- Exclusive symlink-safe temporary copy files (`O_CREAT | O_EXCL`), SUID/SGID bit
  stripping, canonicalized copy-into-self checks, and bounded copy buffers.
- Image decompression limits, regular-file checks before previewing or hashing,
  sanitized plugin environments and capped JSON-RPC responses, atomic private
  settings writes, and validated `redb` cache paths.

[Unreleased]: https://github.com/jigonzalez930209/ferret/compare/v0.43.0...HEAD
[0.43.0]: https://github.com/jigonzalez930209/ferret/compare/v0.42.1...v0.43.0
[0.42.1]: https://github.com/jigonzalez930209/ferret/compare/v0.42.0...v0.42.1
[0.42.0]: https://github.com/jigonzalez930209/ferret/compare/v0.41.0...v0.42.0
[0.41.0]: https://github.com/jigonzalez930209/ferret/compare/v0.40.0...v0.41.0
[0.40.0]: https://github.com/jigonzalez930209/ferret/compare/v0.39.0...v0.40.0
[0.39.0]: https://github.com/jigonzalez930209/ferret/compare/v0.35.1...v0.39.0
[0.35.1]: https://github.com/jigonzalez930209/ferret/compare/v0.34.1...v0.35.1
[0.34.1]: https://github.com/jigonzalez930209/ferret/compare/v0.34.0...v0.34.1
[0.34.0]: https://github.com/jigonzalez930209/ferret/compare/v0.30.1...v0.34.0
[0.30.1]: https://github.com/jigonzalez930209/ferret/compare/v0.30.0...v0.30.1
[0.30.0]: https://github.com/jigonzalez930209/ferret/compare/v0.29.0...v0.30.0
[0.29.0]: https://github.com/jigonzalez930209/ferret/compare/v0.28.2...v0.29.0
[0.28.2]: https://github.com/jigonzalez930209/ferret/compare/v0.28.1...v0.28.2
[0.28.1]: https://github.com/jigonzalez930209/ferret/compare/v0.28.0...v0.28.1
[0.28.0]: https://github.com/jigonzalez930209/ferret/compare/v0.27.1...v0.28.0
[0.27.1]: https://github.com/jigonzalez930209/ferret/compare/v0.27.0...v0.27.1
[0.27.0]: https://github.com/jigonzalez930209/ferret/compare/v0.26.0...v0.27.0
[0.26.0]: https://github.com/jigonzalez930209/ferret/compare/v0.25.0...v0.26.0
[0.25.0]: https://github.com/jigonzalez930209/ferret/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/jigonzalez930209/ferret/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/jigonzalez930209/ferret/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/jigonzalez930209/ferret/compare/v0.21.0...v0.22.0
[0.21.0]: https://github.com/jigonzalez930209/ferret/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/jigonzalez930209/ferret/compare/v0.19.5...v0.20.0
[0.19.5]: https://github.com/jigonzalez930209/ferret/compare/v0.19.4...v0.19.5
[0.19.4]: https://github.com/jigonzalez930209/ferret/compare/v0.19.3...v0.19.4
[0.19.3]: https://github.com/jigonzalez930209/ferret/compare/v0.19.2...v0.19.3
[0.19.2]: https://github.com/jigonzalez930209/ferret/compare/v0.19.1...v0.19.2
[0.19.1]: https://github.com/jigonzalez930209/ferret/compare/v0.19.0...v0.19.1
[0.19.0]: https://github.com/jigonzalez930209/ferret/compare/v0.18.2...v0.19.0
[0.18.2]: https://github.com/jigonzalez930209/ferret/compare/v0.18.1...v0.18.2
[0.18.1]: https://github.com/jigonzalez930209/ferret/compare/v0.18.0...v0.18.1
[0.18.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.17.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.16.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.15.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.14.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.13.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.12.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.11.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.10.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.9.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.8.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.7.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.6.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.5.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.4.0]: https://github.com/jigonzalez930209/ferret/compare/v0.3.0...v0.18.0
[0.3.0]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.3.0
[0.2.4]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.2.4
[0.2.3]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.2.3
[0.2.2]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.2.2
[0.2.1]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.2.1
[0.2.0]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.2.0
[0.1.1]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.1.1
[0.1.0]: https://github.com/jigonzalez930209/ferret/releases/tag/v0.1.0
