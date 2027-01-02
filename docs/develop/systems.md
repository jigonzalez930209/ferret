# What depends on the system

Linux, Windows and macOS do some things in their own way. In Ferret each of those things has
**one door**: a file with the same functions for every system. The rest of the program asks the
door, for example `trash::put(…)` or `default_manager::CAN`, and never which system it is.

`crates/ferret-core/tests/doors.rs` has the list of doors, and fails when another file asks for the
system. To bring Ferret to a new system, these seven are the first to look at:

| Door | Linux | Windows | macOS |
|---|---|---|---|
| **Trash**: `ferret-core/src/trash.rs` | The one of freedesktop.org, seen as a folder | The recycle bin, seen as a list | Files go to it. Listing and putting back are missing |
| **Drives**: `ferret-core/src/devices.rs`, `drive_tools.rs`, `network_drives.rs`, `places.rs` | `sysinfo`, `lsblk`, UDisks | `sysinfo`, and what Windows says of each drive | `sysinfo` and `diskutil`. Disk images and drive details are missing |
| **Icons**: `ferret-app/src/system_icons.rs` | The icon theme of the desktop | Those of the shell | Missing: Ferret's own are shown |
| **Menu of other programs**: `ferret-core/src/shell_menu.rs` | There is none: the plugins have that part | The one of the shell, asked in a second Ferret, in `ferret-confine` | Missing |
| **Default manager**: `ferret-core/src/default_manager.rs` | `xdg-mime`, *Show in folder*, Open and Save | The registry of the user | Missing |
| **Dragging and clipboard**: `ferret-app/src/dnd.rs`, `file_clipboard.rs` | Wayland and X11 | OLE | Dragging out is written and not tried. The clipboard for files is missing |
| **Sandbox of plugins**: `ferret-plugins/src/sandbox.rs` | `bwrap` | A restricted token and a job object, in `ferret-confine` | Missing: it says that there is none |
| **Updates**: `ferret-app/src/updater.rs` | The `.tar.gz` is put in its place. For the packages it is said where to get the new one | The `.zip` is put in its place. For the installers it is said where to get the new one | The `.zip` is opened, and the user moves the program |

Where something is missing, its door says so (`CAN`, `CAN_LIST`), and the window does not offer it.
