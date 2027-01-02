# Settings

Open Settings with <kbd>Ctrl</kbd>+<kbd>,</kbd>, the gear button in the toolbar or
**Edit › Settings…**. Changes apply and save immediately.

![Settings](/screenshots/settings.png)

| Page | What it controls |
|---|---|
| **Themes & Mode** | The theme, following the system light/dark mode, reduced motion, custom themes, accent color, density, **text size** and **interface scale** |
| **Behavior** | Opening with one click, folders first, what typing does, history and tips |
| **Plugins** | Installed plugins, switching each on or off, loading errors |
| **Shortcuts** | Every keyboard shortcut |
| **Copy Engine** | Verification and its algorithm, the conflict rule, the buffer size, when a finished copier window closes |
| **General** | Default view, hidden files, previewer, and **Forget** to clear the views remembered per folder |

Settings starts with the most used options; **All settings** shows the rest. The search
box finds an option on any page and takes you to it.

## Language

Ferret speaks English and Spanish, and has drafts in Portuguese, French, German, Italian and
simplified Chinese that [anybody can correct](../develop/translating.md). It follows the language of the system; **Settings ›
General** chooses another one.

## Taking your settings elsewhere

**Settings › General › Export Settings…** writes themes, shortcuts, layout and options to
one file. Folders, labels, servers and plugin permissions stay out of it, and importing
keeps the ones you have. **Reset All Settings…** goes back to the defaults the same way.

If `settings.toml` has a mistake, Ferret says on which line, uses the defaults and keeps
your file as `settings.toml.broken`.

## Ferret on a USB stick

Make a folder called `ferret-portable-data` next to the program (or next to the AppImage) and
Ferret keeps everything in it: settings, themes, plugins and their data, and what it remembers of
folders. Nothing of it stays on the computer, except the passwords that you ask it to remember,
which the system keeps. **Settings › General** says when Ferret is portable. Take the folder away,
and Ferret uses the settings of the computer again.

## Toolbar, sidebar and layouts

Right-click the toolbar, the sidebar, the list header or the status bar to choose what
they show. **Settings › General › Toolbar** changes the order by dragging. The titles of
the sidebar fold their section, and their menu moves it. Right-click a folder there for
**Icon and Color…**. **View › Save Layout…** keeps the open panels and their widths.

**View › Save These Tabs…** keeps the open folders with a name. Write that name in the Command
Palette (<kbd>Ctrl</kbd>+<kbd>K</kbd>) to change to them; **Back** returns to the ones before.

## Text size and interface scale

Both are under **Themes & Mode › Size**, as percentages, 100 % by default.

- **Text size** (75 % to 150 %) enlarges only the letters: file names, menus, the
  previewer, dialogs. Rows grow with the text so nothing is cut off.
- **Interface scale** (75 % to 200 %) enlarges everything (text, icons, spacing and
  panels), like the zoom of a web browser. <kbd>Ctrl</kbd>+<kbd>+</kbd> and
  <kbd>Ctrl</kbd>+<kbd>-</kbd> step through it, <kbd>Ctrl</kbd>+<kbd>0</kbd> goes back
  to 100 %, and **View › Zoom In / Zoom Out / Actual Size** do the same.

Both are saved and restored on the next start.

## The settings file

Settings live in `settings.toml` in the [config folder](/customize/files). Ferret
writes it atomically (to a temporary file, then renamed), so it is never left half
written. You can edit it by hand while Ferret is closed. Unknown or missing keys take
their default values.

```toml
theme = "github-dark"          # a built-in id, or "custom:<file name>"
follow_system = false          # switch light/dark with the system
reduced_motion = false
accent = "#58a6ff"             # optional: overrides the theme's accent
density = "default"            # "compact" | "default" | "comfortable"
icon_set = "material"          # "material" | "neon" | "classic"
window_opacity = 100           # percent, from 40: lower lets the desktop be seen
text_size = 100                # percent: 75 | 90 | 100 | 110 | 125 | 150
ui_scale = 100                 # percent: 75 | 90 | 100 | 110 | 125 | 150 | 175 | 200
list_columns = [170, 140]      # widths of the list's Size and Modified columns
show_hidden = false
hidden_items = []              # what you hid in Ferret
open_media_here = true         # a double click plays sound and video, and shows pictures, in Ferret
cleanup_tools = false          # Clean Up in the File menu
scan_exclude = []              # left out of usage reports: "node_modules", "*.iso", "~/VMs"
scan_exclude_sizes = false     # leave them out of folder sizes and the disk usage map too
show_preview = true
sort_key = "name"              # "name" | "size" | "modified" | "kind"
sort_dir = "asc"               # "asc" | "desc"
view = "list"                  # default view: "list" | "grid" | "columns"
favorites = ["/home/me/Projects"]
enabled_plugins = ["word-count"]

[preview_with]                 # the plugin that shows each kind; "" is Ferret's own preview
csv = "official-csv"
"/repository" = ""             # Git repositories; "/folder" is any other folder

[folder_views]                 # the view remembered for each folder
"/home/me/Pictures" = "grid"

[copy]
verify = false                 # re-read and compare checksums after copying
hash = "blake3"                # "blake3" | "sha256"
conflict = "ask"               # "ask" | "overwrite" | "overwrite-if-newer" | "skip" | "rename"
buffer_kib = 1024              # copy buffer size in KiB
auto_close_secs = 4            # close the copier window this long after a clean finish; 0 keeps it
```

## Built-in theme ids

`github-light`, `github-dark`, `github-dark-dimmed`, `dracula`, `dracula-soft`,
`alucard`, `one-dark-pro`, `one-dark-pro-darker`, `one-dark-pro-light`.
