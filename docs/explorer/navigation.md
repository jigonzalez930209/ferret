# Navigation, tabs and history

## Moving around

| Action | How |
|---|---|
| Open a folder | Double-click, or <kbd>Enter</kbd> on the selection |
| Parent folder | <kbd>Alt</kbd>+<kbd>↑</kbd>, <kbd>Backspace</kbd>, or the ↑ toolbar button |
| Back / forward | <kbd>Alt</kbd>+<kbd>←</kbd> / <kbd>Alt</kbd>+<kbd>→</kbd>, the toolbar arrows, or the **mouse side buttons** |
| Home folder | <kbd>Alt</kbd>+<kbd>Home</kbd> |
| Type a path | <kbd>Ctrl</kbd>+<kbd>L</kbd>, then <kbd>Enter</kbd>. `~` means your home folder. <kbd>Esc</kbd> cancels. |
| Jump to a parent | Click a part of the breadcrumbs |

Each tab has its own history. Going to a folder after going back clears the forward
history, as in a web browser.

## Go anywhere

<kbd>Ctrl</kbd>+<kbd>G</kbd> asks for part of a name. The folders you visit most come first, then your places and starred
items, and then everything in the folders with [instant search](search.md#instant-search). Accents do not matter, and
neither do small mistakes when nothing has the exact name. <kbd>Enter</kbd> goes there and
<kbd>Ctrl</kbd>+<kbd>Enter</kbd> opens it in a new tab.

What you visit stays on this computer. **Settings › Behavior › Remember recent files and folders** turns it off, and
**Clear Recent Files and Folders** erases it.

## Tabs

- <kbd>Ctrl</kbd>+<kbd>T</kbd> opens a tab on the current folder.
- Middle-click a folder, or choose **Open in New Tab** from its menu, to open it in a
  new tab.
- <kbd>Alt</kbd>+<kbd>1</kbd> … <kbd>Alt</kbd>+<kbd>9</kbd> switch to a tab by
  position; <kbd>Ctrl</kbd>+<kbd>W</kbd> closes the current one.

- Drag a tab along the bar to move it, to the **other half** of a split window
  (<kbd>F3</kbd>), or **outside the window**: another Ferret window under the pointer
  takes it, and if there is none it opens in a new one.

**Settings › Behavior › A new tab opens** chooses the folder in front, Home or My PC.
My PC also has your starred folders, the last files and the saved tabs.

**Open Folders with Ferret** (Command Palette, or Settings › Behavior) makes Ferret the file manager
of the desktop, on Linux and on Windows. **Give Folders Back to the System** undoes it.

On Windows, folders, drives and <kbd>Win</kbd>+<kbd>E</kbd> open Ferret, only for your user. Removing
Ferret with its uninstaller gives them back; with the `.zip`, give them back before deleting it.
From a script: `ferret-rs --take-folders` and `ferret-rs --give-back-folders`.

## Servers and network drives

**My PC › Network Locations** connects to servers and opens them as folders:

| | SMB (Windows, NAS) | WebDAV (Nextcloud…) | SFTP | FTP |
|---|---|---|---|---|
| Linux, with GVFS or KDE | Yes | Yes | Yes | Yes |
| Windows, macOS | Yes | Yes | Yes | Yes |

Windows itself limits the files of a WebDAV server to 50 MB unless its settings are changed.

On Windows and macOS, and on a Linux without either, Ferret opens SFTP, FTP and FTPS servers by
itself:

- The first time, it shows the **fingerprint** of an SFTP server for you to accept. It is kept in
  the `known_hosts` file of SSH, and if the server is another one later, Ferret does not connect.
- SFTP uses your password, the keys of your `.ssh` folder or the SSH agent. The password also
  opens a key that has a phrase.
- You can list, preview, copy in both directions, make folders, rename and delete. Nothing is
  replaced: a name that is taken gets a number. There is no trash on a server.
- Opening a file opens **a copy**: what you change in it does not go to the server.
- FTPS needs a certificate that a public authority has signed. FTP protects nothing: use it only
  on a network you trust.

On KDE it is the system who opens the servers and the phones (it needs `kio-fuse`). It asks for
the passwords itself, and closes what is not used, so there is no **Disconnect**.

With GVFS, **Remember the password** keeps it in the system's keyring, never in Ferret's
settings. If the connection is lost the folder offers **Connect Again** and goes back to
where you were. Folders you have seen show their last content while the server answers.

Computers with Windows, and NAS that announce themselves like them, appear there when they are on
the same network; on Linux, also the servers that use mDNS. **Settings** can turn this off.

On Windows, mapped drives appear among the devices, and `\\computer` in the path bar
lists its shared folders.

Saved servers stay in the sidebar, under **Servers**, connected or not. One click connects and opens the folder. A
green dot means connected; if a server does not answer, Ferret says so and offers **Try Again**. Right-click one to
edit it, disconnect or remove it. **Settings › General** hides the section.

## USB sticks and cards

Right-click on one, in the sidebar or in **My PC**:

- **Eject** makes it safe to take out. If a program is using it, Ferret says which one. On Windows
  it looks at the files of the drive, for a few seconds: in a very full one it may not find it.
- **Rename Drive…** changes its name.
- **Format…** deletes all that is in it, and it **cannot be undone**. You have to write the name of
  the drive to go on. **exFAT** is the usual choice; **FAT32** is for old devices. On Windows its
  own window asks how.

Ferret refuses the disks of the computer, the drive it is running from, those with several parts,
and one that is not the same as when you opened the dialog. On Windows, external disks are left out
too: only sticks and cards are offered.

## Phones

On Linux, the phones paired with **KDE Connect** appear under Devices while it is running. A click
opens their files, and **Send to…** in the menu of a file sends it to them.

## The sidebar

- **Home, Recent, Starred, Trash.** *Recent* lists recently used files (on Linux, from
  the desktop's recent files list). *Starred* lists the files and folders you starred
  with **Add to Starred** in their right-click menu.
- **User folders**: Documents, Downloads, Music, Pictures, Videos and Desktop, when
  they exist.
- **Devices**: every mounted disk with a usage bar and its free space (drives on
  Windows, volumes on macOS, mounted file systems on Linux).

Right-click a sidebar entry to open it in a new tab or remove it from Starred.

Right-click an empty part of the sidebar for more:

- **Folder Tree**: folders one inside another. It opens to where you are and takes files dropped on it. With the
  keyboard, <kbd>→</kbd> opens a folder and <kbd>←</kbd> closes it.
- **Tabs in the Sidebar**: the tabs one above the other, which helps when there are many. If you hide the sidebar they
  go back above the files.

## Refreshing

Ferret reloads a folder after its own operations (copy, move, rename, delete).
Press <kbd>Ctrl</kbd>+<kbd>R</kbd> to pick up changes made by other programs.
