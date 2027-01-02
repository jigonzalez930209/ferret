# Ferret Development Strategy & Roadmap (`v0.4.0` – `v0.55.0`)

Ferret's roadmap balances **visual polish**, **deep personalization**, **power-user file management**, and **rock-solid cross-platform packaging**. Every milestone keeps `ferret-core` headless and testable, `ferret-app` responsive via background workers, and all workspace lints (`unsafe_code = "forbid"`, zero `unwrap`/`expect`/`panic` in production) strictly enforced.

---

## Strategic Pillars

1. **Visual Polish & Depth**
   - Consistent elevation, soft multi-layer shadows, recessed storage/progress bars, crisp 1 px borders, and smooth GPU-friendly micro-animations (respecting `reduced_motion`).
   - Adaptive, high-contrast typography and iconography across List, Grid, Columns, My PC, Details, and Disk Usage Map views.
   - Zero-jitter borderless window chrome across Linux (Wayland/X11), Windows (Glow/Wgpu), and macOS.
2. **Maximum Personalization**
   - Live Theme Studio (custom accent colors, surface elevation, corner radius, density presets, font family/size, icon pack/style, per-folder view/sort/column overrides).
   - Customizable sidebar sections (visibility toggles, unified drag-and-drop ordering, custom icon/color tags on pinned folders).
   - Customizable toolbar, status bar widgets, keyboard shortcuts, and workspace layouts (single pane, dual pane, previewer, inspector).
3. **Power-User Functionality**
   - Split/Dual-pane browsing, tabs with tear-off/reattach, batch rename, archive browsing & extraction, checksum verification, smart filters/saved searches, and native OS drag-and-drop everywhere.
   - Fast background indexing for instant search, folder sizes, and disk usage analysis.
4. **Packaging & Quality**
   - Zero-warning Linux (`.tar.gz`, `.deb`, `.rpm`, `.AppImage`, `.flatpak`), Windows (NSIS/WiX MSI with verified Start Menu & Desktop shortcuts), and macOS (`.dmg`) releases.
   - Automated `egui_kittest` UI/integration tests for every new workflow.

---

## Product North Star: Usable by Anyone, Configurable by Everyone

Ferret wins users by being **the easiest file explorer to pick up** and **the most adaptable one to grow into**. Every feature from `v0.5.0` on is judged against these principles:

1. **Works great with zero setup** — sensible defaults; a new user never has to open Settings to be productive.
2. **Feels familiar on day one** — behavior presets that mimic Windows Explorer, macOS Finder and GNOME Files (shortcuts, double-click, sorting, layout).
3. **Progressive disclosure** — Simple settings by default, an *Advanced* toggle for power options; nothing powerful is hidden, nothing advanced is in the way.
4. **Discoverable** — every action is reachable from a menu, the command palette and a tooltip that shows its shortcut; contextual tips explain features the first time they matter.
5. **Everything is configurable, searchable and resettable** — each setting can be found by search, previewed live, and reset individually or as a whole.
6. **Nothing is scary** — destructive actions go to Trash, can be undone, and say clearly what will happen before they happen.
7. **Accessible by default** — keyboard-only use, screen readers, high contrast, large text and reduced motion are first-class, not afterthoughts.

**Usability gate for every release**: a first-time user can complete the release's new workflows without documentation; every new option has a default, a tooltip, a search keyword and a reset; every new action appears in the command palette and has an undo or a confirmation.

---

## Release Roadmap

### `v0.4.0` — Visual Polish, Density Presets & AppStream Cleanliness
- [x] **Linux AppStream metadata fix**: ship `usr/share/metainfo/ferret-rs.appdata.xml` in `.AppImage` so `appimagetool` builds with zero warnings.
- [x] **UI Density & Spacing Presets**: add `Compact`, `Cozy`, and `Spacious` density modes in `Settings → Appearance` affecting row heights, grid padding, sidebar spacing, and toolbar margins.
- [x] **Card & List Visual Refinement**: unify elevation shadows (`paint_card_shadow`), hover transitions, active selection pills, and subtle zebra/divider options in List view.
- [x] **My PC Visual Upgrades**: add drive health/type badges (NVMe/SSD/HDD/USB/Network), mount-point copy action, and smoother Treemap cell hover/selection animations.
- [x] **Grid View Thumbnails & Badges**: improve image/video thumbnail framing with subtle drop shadows, aspect-ratio-safe letterboxing, and file-extension badges.

#### Expanded tasks
- [x] **Safe Eject for Removable Drives**: eject button on USB cards in sidebar and My PC, plus context-menu entry.
  - [x] Linux: `udisksctl unmount` + `power-off`, fallback `gio mount -u` / `umount`
  - [x] macOS: `diskutil eject`; Windows: Shell `Eject` verb
  - [x] Toast with success / busy-device error
  - [x] Navigate open tabs away from an ejected mount
  - [x] Detect busy files and list the processes holding the device (`lsof`/`fuser`)
- [x] **Toolbar Density Margins**: apply the density factor to toolbar, breadcrumb and tab-strip paddings.
  - [x] Scale toolbar button height and spacing
  - [x] Scale breadcrumb segment padding
  - [x] Scale tab height in the tab strip
  - [x] Snapshot test per density preset
- [x] **Columns View Density & Pills**: bring the List selection pill, hover fade and density to Miller columns.
  - [x] Selection pill + accent bar in `column_row`
  - [x] Animated hover respecting `reduced_motion`
  - [x] Chevron alignment at every density
- [x] **Video Thumbnails**: first-frame thumbnails for common video formats in Grid view.
  - [x] Optional `ffmpegthumbnailer`/`ffmpeg` backend in a background worker
  - [x] Play-glyph overlay and duration badge
  - [x] Cache thumbnails on disk under the XDG cache dir
  - [x] Graceful fallback to the file icon when no backend exists
- [x] **Thumbnail Cache & Eviction**: persistent, size-bounded thumbnail cache.
  - [x] Key by path + mtime + size
  - [x] LRU eviction with a configurable size cap
  - [x] `Settings → General → Pictures & video → Clear`
- [x] **Drive Health (SMART) Badge**: optional health indicator on My PC drive cards.
  - [x] Read SMART status via `smartctl --json` when available
  - [x] Green / red badge (healthy / failing) with temperature, days in use and wear
  - [x] Hide silently when unsupported or unprivileged
- [x] **Device Details Panel Polish**: richer details for a selected drive.
  - [x] Device path, file system, mount options, UUID/label
  - [x] Copy buttons for each value
  - [x] Read-only / encrypted (LUKS/BitLocker) indicators
- [x] **Empty & Loading States**: consistent illustrations and messages for empty folders, permission errors and loading.
  - [x] Shared `empty_state` widget (icon, title, hint, action)
  - [x] Skeleton rows while a large folder loads
  - [x] Permission-denied state with `Open as administrator` hint
- [x] **Focus Rings & Keyboard Visuals**: uniform focus ring style across list, grid, columns, sidebar and My PC.
  - [x] One `paint_focus_ring` helper
  - [x] Visible focus on eject and star buttons
  - [x] Accessibility labels for new buttons
- [x] **Selection Count Chip**: floating chip showing `N selected · total size` while multi-selecting.
  - [x] Animated appear/disappear
  - [x] Click to open a selection summary
  - [x] Hidden in Compact density when the status bar shows it
- [x] **Scrollbar & Divider Styling**: thinner, theme-aware scrollbars and column dividers.
  - [x] Auto-hide scrollbars after inactivity
  - [x] Hover-expand scrollbar handle
  - [x] Divider contrast tuned for light/dark themes
- [x] **Visual Regression Tests**: `egui_kittest` snapshots for v0.4.0 visuals.
  - [x] List/Grid/Columns at each density
  - [x] My PC cards with each drive kind
  - [x] CI job that fails on snapshot drift

### Release overview (`v0.5.0` – `v0.20.0`)

| Version | Theme | Pillar |
|---|---|---|
| `v0.5.0` | Theme Studio | Personalization |
| `v0.6.0` | Workspace, Toolbar & Command Palette | Personalization |
| `v0.7.0` | Keybindings & Per-Folder Profiles | Personalization |
| `v0.8.0` | Dual-Pane & Tab Power Features | Power user |
| `v0.9.0` | Batch Rename & Undo Journal | Power user |
| `v0.10.0` | Search, Filters, Smart Collections & Tags | Power user |
| `v0.11.0` | Archives | Power user |
| `v0.12.0` | Rich Document Previews | Power user |
| `v0.13.0` | Media, Images & Lightbox | Power user |
| `v0.14.0` | Disk Usage Analyzer 2.0 | Power user |
| `v0.15.0` | Duplicates & Storage Cleanup | Power user |
| `v0.16.0` | Remote Filesystems & Resumable Transfers | Power user |
| `v0.17.0` | Devices, Phones & Cloud Integration | Power user |
| `v0.18.0` | Plugin Ecosystem 2.0 & Automation | Extensibility |
| `v0.19.0` | Performance, Accessibility & Multi-Window | Quality |
| `v0.20.0` | `1.0` Release Candidate | Packaging & Quality |

Every release also carries: `egui_kittest` coverage for new workflows, CHANGELOG + AppStream `<release>` entry, version bump in `Cargo.toml`/`packager.toml`, docs in `docs/`, and zero clippy warnings.

### `v0.5.0` — Theme Studio
> Shipped: editor, contrast, radius/flat presets, import/export. The rest came in 0.20 and 0.21.
- [x] **First-run welcome & onboarding**: 3-step wizard shown once (skippable, reopenable from Help).
  - [x] Step 1: pick a look (theme gallery with live preview, light/dark/follow system)
  - [x] Step 2: pick a behavior preset — *Like Windows Explorer*, *Like macOS Finder*, *Like GNOME Files*, *Power user*
  - [x] Step 3: pick density and text size with a live sample list; pin favorite folders
- [x] **Simple / Advanced settings**: Simple mode shows the ~15 most-used options; Advanced reveals everything.
  - [x] Per-setting "Reset to default" and page-level "Reset this page"
  - [x] Live preview for every visual setting before it is saved
- [x] **Theme data model in `ferret-core`**: one serializable struct for every color token.
  - [x] Tokens: background, surface, raised, border, text, muted, accent, selection, hover, focus, danger, warning, success
  - [x] Versioned TOML schema (`schema = 2`) with defaults for missing keys and migration from v1 theme files
  - [x] Validation errors that name the key and line
- [x] **Live Theme Editor (`Settings → Themes`)**: edit a draft theme with instant preview.
  - [x] Hex/HSV picker per token, copy/paste hex
  - [x] Undo/redo of edits, "Revert to saved"
  - [x] Draft is never applied to disk until **Save**
- [x] **WCAG contrast checker**: live ratios for every text/background pair.
  - [x] AA / AAA badges, failing pairs listed first
  - [x] "Fix" nudges lightness until AA passes
  - [x] Warn before saving a theme that fails AA
- [x] **Preview canvas**: mock explorer (sidebar, toolbar, list, dialog, toast) painted with the draft.
  - [x] Toggle draft/current; light/dark side-by-side
- [x] **Accent override**: custom accent on top of any built-in or TOML theme.
  - [x] Derive hover/selection/focus shades from the accent automatically
- [x] **Corner radius presets**: `Sharp`, `Rounded`, `Pill`.
  - [x] Separate control vs container radius; persisted; snapshot tests
- [x] **Elevation controls**: shadow strength slider and *Flat* mode for low-end GPUs.
  - [x] All shadows go through `paint_card_shadow`
- [x] **Font pickers**: UI font and monospace font from installed system fonts.
  - [x] Enumerate fonts with `fontdb`; CJK/emoji fallback chain
  - [x] Live reload of egui font definitions without restart
- [x] **Per-area text scaling**: independent sidebar / list / previewer scale on top of global text size.
- [x] **Icon styles**: outline or filled file icons (Lucide only has outlines: the filled ones are drawn by Ferret).
  - [x] Colorful vs plain file icons, color per extension
- [x] **Theme import/export & gallery**: single-file `.toml` share flow.
  - [x] Export draft/current; import with preview-before-apply; drop a `.toml` on the window to install
  - [x] Gallery cards: rename, duplicate, delete, favorite
- [x] **System accent & schedule**: follow OS accent (XDG portal, `DwmGetColorizationColor`, `NSColor.controlAccentColor`); switch light/dark at set times with a reduced-motion-aware cross-fade.

### `v0.6.0` — Workspace, Toolbar & Command Palette
> Shipped; completed in 0.20 and 0.21
- [x] **Contextual tips**: one-time, dismissible hints the first time a feature matters (e.g. "Press Space to preview", "Drag here to star").
  - [x] "Don't show tips" switch; reset tips from Help
- [x] **Help menu & in-app guide**: searchable help pages, "What's new" after updates, keyboard shortcut sheet.
- [x] **Undo toast for every destructive action**: "Moved 3 items to Trash · Undo" with a timer.
- [x] **Right-click everywhere**: every surface (empty area, header, tab, sidebar, status bar) has a relevant context menu.
- [x] **Toolbar model**: ordered, persisted list of toolbar item ids.
  - [x] Separators and flexible spacers; migration from the fixed toolbar
- [x] **Toolbar customize mode**: drag items from a palette, reset to default, icon-only / icon+label.
- [x] **Status bar widgets**: item count, selection size, free space, transfer progress, Git branch.
  - [x] Toggle each segment; click actions (e.g. free space → My PC)
- [x] **Sidebar section manager**: reorder, collapse, hide Quick Access / Places, Starred, Devices.
  - [x] Persist collapsed state; auto-hide empty sections
- [x] **Pinned folder icons & colors**: searchable Lucide icon grid and theme color swatches.
- [x] **Workspace layouts**: single, previewer, inspector (and dual from v0.8.0), saved and recalled.
  - [x] Quick switch from View menu; per-window layout
- [x] **Command palette (`Ctrl+Shift+P`)**: fuzzy search over every `Command`.
  - [x] Shows bound shortcut; recent commands first; also jumps to folders/bookmarks
- [x] **Settings search**: search box across all settings pages with highlight and scroll-to.
- [x] **Selection count chip**: floating `N selected · size` chip while multi-selecting.
- [x] **Breadcrumb upgrades**: dropdown of siblings per segment, overflow menu, editable path with completion.
- [x] **Remaining v0.4.0 polish**: toolbar/breadcrumb/tab margins follow density; Columns view gets the selection pill and hover fade.
- [x] **Empty & loading states**: shared empty-state widget, skeleton rows, permission-denied state.

### `v0.7.0` — Keybindings & Per-Folder Profiles
> Shipped; completed in 0.20.
- [x] **Behavior presets**: one switch that applies a full set of familiar behaviors (Explorer / Finder / GNOME Files / Power user).
  - [x] Covers keymap, single vs double click to open, folders-first sorting, typeahead vs filter, Backspace = Up vs Back
  - [x] Shows a diff of what will change before applying; individual settings stay editable afterwards
- [x] **Keybinding registry**: single source of truth with scopes (global, list, preview, dialog).
  - [x] Serialized to `keybindings.toml`; unknown keys ignored with a warning
- [x] **Keybinding editor (`Settings → Shortcuts`)**: search, capture-key widget, rebind, reset one/all.
  - [x] Conflict detection with "swap" / "replace" prompt
- [x] **Keymap presets**: Default, Windows Explorer, macOS Finder, Vim-style (`hjkl`, `gg`, `G`, `/`).
  - [x] Import/export keymaps
- [x] **Chorded shortcuts**: sequences like `g h` (go home), `g d` (Downloads).
- [x] **Per-folder view profiles**: view mode, sort key/dir, hidden files, column widths per folder.
  - [x] "Apply to all subfolders"
  - [x] Keyed by canonical path; "Forget this folder"
- [x] **Folder profile inheritance**: nearest ancestor profile applies when a folder has none.
- [x] **Profile indicator**: subtle icon in the status bar when a folder has its own profile.
- [x] **Mouse gestures & buttons**: back/forward mouse buttons, middle-click open in new tab, configurable double-click.
  - [x] Back/forward side buttons and middle-click to open a folder in a new tab
  - [x] Configurable single vs double click to open
- [x] **Shortcut cheat sheet**: `?` overlay listing active shortcuts for the focused scope.
- [x] **Settings migration tests**: old `folder_views` map migrates into profiles losslessly.

### `v0.8.0` — Dual-Pane & Tab Power Features
> Shipped; completed in 0.20 and 0.21
- [x] **Pane abstraction**: each side owns its tabs, selection and history (`SidePane`, swapped with the side that has the keyboard).
  - [x] Active pane tracking; unit tests for pane switching
- [x] **Dual-pane layout (`F3`)**: horizontal split, resizable, ratio persisted, active pane highlight. Each pane keeps its own tabs and folder.
- [x] **Copy/Move to other pane (`F5`/`F6`)**: confirm dialog prefilled with the other pane's folder, runs in `ferret-copy`. `F8` switches which pane receives the keyboard.
- [x] **Cross-pane drag-and-drop**: Move/Copy/Link indicator, live target highlight.
- [x] **Tab drag-to-reorder**: insertion marker; drag to the other pane.
- [x] **Pinned & colored tabs**: pinned tabs shrink to icon and ignore `Ctrl+W`.
- [x] **Tab actions**: close others / to the right, duplicate, reopen closed (`Ctrl+Shift+T`).
- [x] **Session restore**: panes, tabs, scroll and selection per window; crash recovery.
- [x] **Directory compare mode**: only-left, only-right, newer, different size; compare by size+mtime or hash.
  - [x] Sync actions: copy missing to other side, mirror with preview
- [x] **Synchronized navigation & scrolling**; pane swap (`Ctrl+U`) and "open here in other pane".
- [x] **Tests**: kittest coverage for F3/F5/F6, Tab switching, cross-pane DnD, compare mode.

### `v0.9.0` — Batch Rename & Undo Journal
> Shipped; completed in 0.20 and 0.21.
- [x] **Rename engine (`ferret-core::rename`)**: pure, property-tested.
  - [x] Tokens `{name}`, `{ext}`, `{n:03}`, `{mtime:YYYY-MM-DD}`, `{parent}`
  - [x] Token `{exif:DateTimeOriginal}`
  - [x] Regex find/replace with capture groups
  - [x] Collision, invalid character and reserved-name (Windows) detection
- [x] **Batch rename dialog**: rule stack with live before/after table and per-row errors.
- [x] **Case & transliteration**: upper/lower/title/camel/snake/kebab, strip accents, trim/collapse spaces.
- [x] **Rename presets**: save, reuse and share rule stacks.
- [x] **Rename from list**: edit names in a text editor buffer (one per line) and apply.
- [x] **Undo journal**: undo/redo for rename, move, copy, new folder, trash, tags.
  - [x] `Ctrl+Z` / `Ctrl+Shift+Z` for rename batches
  - [x] Persisted across restarts; history panel; undo for move, copy, trash and tags
- [x] **Bulk attribute editor**: permissions, owner (Unix), mtime/atime for many files.
- [x] **Safe operations**: rename preflight on case-insensitive file systems; atomic two-phase rename for swaps.
- [x] **Conflict dialog 2.0**: per-file decisions with preview thumbnails and "apply to all".
- [x] **Tests**: rename engine fuzzing; undo of every operation type.

### `v0.10.0` — Search, Filters, Smart Collections & Tags
> Shipped; completed in 0.20 and 0.21
- [x] **Quick filter bar (`Ctrl+F`)**: query syntax `ext:`, `size:>100MB`, `modified:today`, `kind:image`, `tag:`.
  - [x] Active filters as removable chips
- [x] **Recursive search 2.0**: content search (grep), `.gitignore` respect toggle, regex, result grouping by folder.
- [x] **Background index (opt-in)**: per-location file index for instant search.
  - [x] Watcher-driven updates; index size cap; exclusions
- [x] **Smart collections**: saved queries in the sidebar with live refresh; edit/rename/delete.
- [x] **Tags storage**: `user.xdg.tags` xattrs on Linux, Finder tags on macOS, sidecar DB fallback (Windows/unsupported FS).
  - [x] Tags follow move/rename
- [x] **Tags UI**: color dots in all views, context menu + keys `1`–`7`, Tags section in sidebar.
- [x] **Recent files & frequent folders**: tracked history with privacy toggle and clear.
- [x] **Search result actions**: reveal in folder, open containing folder in new tab, copy paths.
- [x] **Search performance**: parallel walk, cancel on new query, streaming results.
- [x] **Tests**: query parser, tag round-trip, index consistency.
  - [x] Query parser (words, `ext:`, `kind:`, `size:`, `modified:`, `tag:`)
  - [x] Labels follow a move or rename
  - [x] Index consistency

### `v0.11.0` — Archives
> Shipped; completed in 0.21
- [x] **Archive VFS layer**: `Location::Archive` with trait-based backends and lazy entry index; nested archives.
- [x] **ZIP backend**: read/write incl. ZIP64; encrypted entry detection.
- [x] **TAR family**: `.tar`, `.gz`, `.xz`, `.zst`, `.bz2`.
- [x] **7z / RAR read support**: pure Rust where possible, optional system binary fallback.
- [x] **Preview inside archives**: stream entries to the previewer, temp extraction with cleanup.
- [x] **Extract Here / Extract To**: background workers, progress in the transfer window, tarbomb-safe folder creation.
- [x] **Compress To… dialog**: format, level, name, exclude patterns, optional split volumes.
- [x] **Password-protected archives**: prompt and remember for the session.
- [x] **Archive drag-and-drop**: drag entries out; drop files onto an archive to add.
- [x] **Integrity test**: "Test archive" with a report.
- [x] **Security hardening**: zip-slip and zip-bomb protection (ratio/size limits), parser fuzzing.

### `v0.12.0` — Rich Document Previews
> Shipped; checksums are compared with the clipboard since 0.31; SVG, PDF and Office previews come from the official plugin catalog (ferret-official-plugin), not the core.
- [x] **Syntax highlighting**: official `official-code` plugin (`syntect` grammars, theme-matched colors, line numbers).
- [x] **In-preview search**: `Ctrl+F` with match navigation.
- [x] **Markdown & HTML**: rendered view with toggle to source (official `official-markdown` / `official-html` plugins).
- [x] **SVG preview** via `resvg` (official `official-svg` plugin).
- [x] **PDF preview**: first pages with optional backend (official `official-pdf` plugin).
- [x] **Office/ODF text extraction**: plain-text preview of `.docx`, `.odt`, `.xlsx` (official `official-docs` / `official-office` plugins).
- [x] **Hex viewer**: offsets, hex and ASCII columns, jump to offset.
- [x] **Diff preview (`Alt+D`)**: unified and side-by-side diff of two selected files, word-level highlights.
- [x] **Large file safety**: streamed previews with size limits and "load more".
- [x] **Checksum actions in preview header**: SHA-256/BLAKE3 compute and verify against clipboard.
- [x] **Copy actions**: copy formatted code, copy as Markdown, open in terminal/editor.

### `v0.13.0` — Media, Images & Lightbox
> Shipped; sound and video play through ffmpeg; HEIC / AVIF / JPEG XL too; camera RAW shows the picture inside the file (`official-raw` plugin).
- [x] **Video thumbnails**: first-frame via optional `ffmpeg`/`ffmpegthumbnailer`, play glyph and duration badge.
- [x] **Persistent thumbnail cache**: keyed by path+mtime+size, LRU size cap, "Clear cache" setting.
- [x] **Media metadata inspector**: EXIF (with GPS link), audio tags, video streams; copy all.
- [x] **Audio/video playback** in the previewer (play/pause/seek).
- [x] **Image quick actions**: rotate, flip, resize, convert format, strip metadata.
- [x] **Lightbox 2.0**: arrow-key navigation through the folder, zoom/pan, fit/fill, slideshow.
- [x] **HEIC / AVIF / JPEG XL** previews and thumbnails through `ffmpeg` when those decoders are built in.
- [x] **Camera RAW** decoding (CR2, NEF, ARW, DNG, …).
- [x] **Gallery view**: large-thumbnail masonry mode for photo folders.
- [x] **Batch image ops**: resize/convert a selection with progress.
- [x] **Animated GIF/WebP preview**.

### `v0.14.0` — Disk Usage Analyzer 2.0
> Shipped; completed in 0.31 (exclusions in the folder-size column and map, folder sizes on several threads).
- [x] **Treemap drill-down**: click to zoom, breadcrumb, animated transitions, back/up within the map.
- [x] **File-type breakdown**: Code, Media, Archives, Binaries, Other with legend toggles.
- [x] **Largest files table**: top-20 with reveal / trash actions.
- [x] **Incremental rescans**: watcher-driven updates instead of full rescans.
- [x] **Scan exclusions**: ignore paths, mounts and patterns.
- [x] **Compare snapshots**: what grew since the last scan.
- [x] **Map view parity in My PC**: same treemap engine and interactions in the Device Details panel.
- [x] **Export reports**: CSV/JSON of scans.
- [x] **Old/large files report**: not accessed in N months.
- [x] **Performance**: parallel scanning with `folder-sizes.redb` cache reuse; cancel anytime.

### `v0.15.0` — Duplicates & Storage Cleanup
> Shipped; still open: listing and restoring the trash is not available on macOS (the system offers no API for it).
- [x] **Duplicate engine**: size → partial hash → full BLAKE3, hardlink-aware, cancelable.
- [x] **Duplicate review UI**: grouped results, preview, keep rules (newest, oldest, shortest path, in folder X).
- [x] **Replace with hardlinks/reflinks** option where supported.
- [x] **Similar images** (perceptual hash), optional.
- [x] **Cleanup suggestions**: `target/`, `node_modules/`, `__pycache__`, `.cache`, package caches with reclaimable size.
- [x] **Trash management**: view trash, restore, empty items older than N days.
- [x] **Empty folders & broken symlinks finder**.
- [x] **Trash-first deletion everywhere** with a summary of reclaimed space.
- [x] **Scheduled cleanup reminders** (opt-in).
- [x] **Tests**: duplicate detection correctness and safety of keep rules.

### `v0.16.0` — Remote Filesystems & Resumable Transfers
> Shipped. Servers are connected by the system (GVFS on Linux, its own tools on Windows and macOS), which gives them a path that every part of Ferret understands. SFTP and FTP on Windows and macOS, which those systems do not mount, are opened by Ferret itself since v0.23, which also finds Windows computers (WS-Discovery) besides mDNS.
- [x] **Servers on Windows and macOS**: SMB and WebDAV, through the system instead of a file system inside Ferret.
- [x] **SFTP and FTP on Windows and macOS**: a client inside Ferret, without mounting (v0.23).
  - SSHFS-Win was tried for SFTP on Windows (#21) and left out: creating a file is denied the first time, disconnecting can fail, and it does not check who the server is.
- [x] **SFTP/SSH**: key, agent and password auth; known-hosts verification.
- [x] **SMB**: browse shares with credentials.
- [x] **WebDAV**: Nextcloud/ownCloud compatible.
- [x] **FTP/FTPS** (read/write).
- [x] **Connection profiles**: saved in settings, secrets in the OS keyring (Linux, where servers work).
  - [x] Profiles saved in settings and editable from My PC (passwords never stored)
- [x] **Network Locations in My PC**: profiles and discovered shares (mDNS/WS-Discovery).
- [x] **Resumable transfers in `ferret-copy`**: resume, retry, pause/resume, bandwidth limit.
  - [x] Honest speed and ETA (periodic flush, 3 s window, pauses and skips excluded)
  - [x] Redesigned copier window; hidden jobs as a bottom-left progress card
- [x] **Offline & latency UX**: timeouts, reconnect, cached listings, progress for slow listings.
  - [x] Connection timeout (configurable) with clear error messages
- [x] **Remote previews**: ranged reads for thumbnails and text.

### `v0.17.0` — Devices, Phones & Cloud Integration
> Shipped: the Restart Manager of Windows, KIO and renaming and formatting came in `v0.36.0` and `v0.39.0`.
- [x] **Eject 2.0**: move tabs off an ejected mount; list processes holding the device (`lsof`/`fuser`, Restart Manager on Windows).
- [x] **Unmount network shares** from the same eject button.
- [x] **Drive health (SMART)**: `smartctl --json` when available, colored indicator with details.
- [x] **Device details**: device path, UUID/label, mount options, read-only and encryption (LUKS/BitLocker) indicators; copy buttons.
- [x] **Mount unmounted partitions** from My PC (udisks2 / diskutil / Windows).
- [x] **GVFS/KIO integration**: MTP phones, smb/sftp mounts, Google Drive via GVFS.
- [x] **Windows network drives**: mapped drives and UNC browsing.
- [x] **Cloud sync badges**: Dropbox, OneDrive, Nextcloud, iCloud state per file.
- [x] **Device notifications**: toast when a device is plugged in with "Open" action.
- [x] **Format / rename volume** (guarded, platform tools). In `v0.39.0`.

### `v0.18.0` — Plugin Ecosystem 2.0 & Automation
> Shipped. Plugins are confined on Windows and the exec permission is enforced since `v0.35.0`.
- [x] **Plugin API v2**: versioned JSON-RPC with capability negotiation.
- [x] **Context-menu actions** with file-type filters.
- [x] **Toolbar, sidebar and My PC widgets** provided by plugins.
  - [x] Toolbar buttons (`toolbar = true`)
  - [x] My PC widgets (`widget/render`)
- [x] **Batch processor plugins** over selections with progress.
- [x] **Permissions model**: read, write, network, exec; prompt on first use; revoke in `Settings → Plugins`.
- [x] **Sandbox**: process isolation and resource limits.
- [x] **Tools, not only previews** (official plugins 0.6): PDF tools (merge, extract, split, turn, shrink, protect), text in images (OCR), electronic invoices, 3D models, video and audio, Docker, the origin of a picture, encryption with a password, comparing files and CAD plans. What comes next is in [Next official plugins](#next-official-plugins).
- [x] **Marketplace upgrades**: one by one or all together, and signed. Ratings are [left out](#left-out-and-why).
  - [x] Updates one by one or all together; signature of the catalog checked when it has one
- [x] **Automation rules engine**: trigger → condition → action.
- [x] **Watch-folder rules**: auto-organize Downloads, auto-extract, with dry-run preview and logs with undo.
- [x] **Plugin SDK**: templates in Rust, Python and JS plus docs.

### `v0.19.0` — Performance, Accessibility & Multi-Window
- [x] **Usability pass**: the tasks of somebody new are done by a script in a real desktop (`v0.41.0`). With people, see [what is left out](#left-out-and-why).
- [x] **Large-text & touch mode**: bigger hit targets, touch scrolling and long-press context menus for tablets/convertibles.
- [x] **100k+ entry virtualization**: incremental sort and render, no frame drops.
- [x] **Icon cache** that lets go of sizes no longer shown. Measured: an icon takes under 0.5 ms to draw at 256 px and about 0.03 ms in a list, so drawing them in the background is not worth it.
- [x] **Startup and memory budgets** enforced in CI with profiling.
- [x] **Benchmark suite** (criterion) for listing, sort, search.
- [x] **AccessKit coverage**: roles/labels for all widgets incl. My PC, treemap cells, panes.
- [x] **Keyboard-only workflows** and DnD keyboard fallback (Cut / Move here).
- [x] **High-contrast themes** (light/dark).
- [x] **Multi-window**: new window, move tabs between windows.
- [x] **Tab tear-off & merge**.
- [x] **DnD parity** across Wayland and X11 (`v0.41.0`). Windows is in the matrix of `v0.38.0`.
  - macOS comes back in `v0.55.0` (it was deferred here and in every milestone through `v0.40.0`: its CI, packages, sandbox, signing and tests stay paused so Linux and Windows receive full engineering focus).

### `v0.20.0` — `1.0` Release Candidate
- [x] **Settings profiles**: export/import the whole configuration (theme, keymap, layouts, profiles) as one file to move between machines.
- [x] **Opt-in, privacy-first feedback**: in-app "Send feedback" that opens a prefilled GitHub issue; no telemetry by default.
- [x] **Installer smoke tests** in CI for `.deb`, `.rpm`, `.AppImage`, `.flatpak`, NSIS, MSI, `.dmg`.
  - [x] `.deb`, `.rpm`, `.AppImage`, `.flatpak`, NSIS and MSI
  - [x] `.dmg` and `.pkg`, in a workflow of their own that is started by hand while macOS is paused
- [x] **Signed updates and plugins** with a key of the project. Authenticode and notarization are [left out](#left-out-and-why).
- [x] **Auto-update hardening**: signature verification (once the project makes its key, see `docs/develop/releasing.md`) and rollback.
- [x] **Settings schema versioning** with migrations and automatic backups.
- [x] **Diagnostic bundle & crash reporter** (local, opt-in submission).
- [x] **i18n**. Right-to-left languages are [left out](#left-out-and-why).
  - [x] Fluent texts, the interface and the guide complete in English and Spanish, language switcher, plurals
- [x] **Documentation site** covering every feature.
- [x] **Security audit**: `cargo audit`/`deny`, fuzzing, threat model.
- [x] **Performance regression gate** in CI.
- [x] **Release candidate work**: done version by version. Calling it 1.0 is [a decision of its own](#left-out-and-why).

---

## Next Wave: `Ferret v0.30.0` – `v0.40.0` & `Official Plugins v0.8.0` – `v0.12.0`

With `v0.29.0` and `ferret-official-plugin v0.7.2` shipped, development from `v0.30.0` to `v0.40.0` follows a 16-part execution plan across four synchronized phases. All platform work in this cycle targets **Linux and Windows** (`macOS` comes back in `v0.55.0`).

### Phase Overview (`P1` – `P16`)

| Part | Target Release | Focus |
|---|---|---|
| **P1** | `Ferret v0.30.0` (part 1) | Behavior-preserving modularization of `ferret-plugins`, `ferret-core::settings`, and large `ferret-app` modules (`app`, `views`, `preview`, `settings_ui`, `help`) |
| **P2** | `Ferret v0.30.0` | Active Ed25519 signing keys (`update-key.pub`, `plugin-key.pub`), CI signature rejection tests, dependency/Dependabot sync, architecture & changelog docs |
| **P3** | `Ferret v0.31.0` | Parallel `dirsize` scanner (`rayon` + `redb` batching), shared scan exclusions in column/map, 1-click clipboard hash check, inline side-by-side duplicate preview |
| **P4** | `Plugins v0.8.0` | Signed catalog, visual spreadsheet & `.odp` rendering (`GridCraft`), offline invoice signature verification (`official-bills`), plus **`official-pim`** and **`official-qr`** (34 plugins) |
| **P5** | `Ferret v0.32.0` | **Plugin API 4 (Core)**: `plugin.api4.toml`, persistent `session` worker pool (< 2 ms warm calls, 90 s idle reaper), lazy pagination (`preview/page`), declarative header `controls` |
| **P6** | `Ferret v0.33.0` | **Plugin API 4 (UI & Tasks)**: typed multi-field `forms`, virtualized `DataGrid` (`data/query`, 1M+ rows at 60 FPS), user-controlled background `listeners` with status-bar pill |
| **P7** | `Plugins v0.9.0` | Interactive `official-pdf` 2.0 (page reorder, AcroForm fill, PAdES check), lazy paging & offline **Export to PDF** in `official-docs`/`official-markdown`, full `official-epub`/`official-comic` chapters, plus **`official-diagram`** (35 plugins) |
| **P8** | `Ferret v0.34.0` | **Viewer 2.0**: interactive 2D `overlays` (calibrated distance/area ruler, selectable OCR boxes, visual diff curtain), side-by-side block diff, and `FERRET3D` `scene-v2` (part tree, X/Y/Z section cut plane, wireframe, volume HUD) |
| **P9** | `Plugins v0.10.0` | `official-cad` 2.0 (layers, ruler, PDF/SVG export), `official-model` 2.0 (**STEP** `.step`/`.stp`, section cuts, volume/weight), Data 2.0 (`csv`, `sqlite`, `parquet` + Arrow/Avro, `notebook` plots), **bidirectional LocalSend + Wi-Fi QR drop** (`official-nearby` 2.0), creative upgrades (`psd` layers, `raw` demosaic, `font` glyphs/axes, `svg` export, `compare` visual diff), plus **`official-audio`** and **`official-geo`** (37 plugins) |
| **P10** | `Ferret v0.35.0` | **Windows Sandbox** (Job Objects memory/process caps + Restricted Tokens), enforced `Permission::Exec` on Linux & Windows, and Permissions Audit Matrix in `Settings → Plugins` |
| **P11** | `Ferret v0.36.0` | **Devices 2.0**: Windows Restart Manager for busy-drive processes, KDE `KIO` integration on Linux, guarded removable USB rename & format |
| **P12** | `Ferret v0.37.0` | **Automation & Search 2.0**: watch-folder `RuleAction::Plugin` proposal inbox (with full `undo::Journal` integration) and rich media/metadata search index filters |
| **P13** | `Plugins v0.11.0` | **Local Vision AI** (`official-assistant` 2.0 VLM + folder Q&A + batch table extraction), searchable OCR PDFs & extra alphabets (`official-ocr` 2.0), speaker diarization & subtitle muxing (`official-transcribe` / `official-media` 2.0), DevOps/Security 2.0 (`git` session/worktrees, `docker`/Podman per-service + widget, `package` MSI/AppImage/Flatpak, `cert` P12/CSR/SSH/PGP, `origin` folder audit, `encrypt` SSH keys & vault peek, `torrent` magnet/verify), plus **`official-diskimg`**, **`official-binary`**, and **`official-redact`** (40 plugins) |
| **P14** | `Ferret v0.38.0` | True USB Portable Mode (`ferret-portable-data/`), saved tab-group workspaces, and certified Wayland/X11/Windows Drag-and-Drop & clipboard matrix |
| **P15** | `Ferret v0.39.0` | Coordinated `crisol`/`egui`/`winit` upgrade, full AccessKit & keyboard-only coverage across all API 4 widgets (Orca + NVDA/Narrator), and scripted usability pass |
| **P16** | `Ferret v0.40.0` + `Plugins v0.12.0` | Feature freeze, expanded `cargo-fuzz` targets (plugin RPC/manifests, `scene-v2`, `query`, `theme_file`), CI speed/memory budgets, and full E2E certification of all **40 official plugins** on Linux and Windows |

---

### Detailed Milestones (`v0.30.0` – `v0.40.0`)

#### `v0.30.0` — Modular Architecture, Cryptographic Signing & Docs Alignment
- [x] **Modularize large crates (zero behavior change)**:
  - [x] Split `ferret-plugins` into `manifest`, `protocol`, `runner`, and `sandbox` modules
  - [x] Split `ferret-core::settings` into schema, layout/folder profiles, portable bundles, and atomic persistence submodules
  - [x] Split `ferret-app` monoliths (`app.rs`, `views.rs`, `preview.rs`, `settings_ui.rs`, `help.rs`) into focused domain submodules of about 800 lines at most (the two largest, `app/handle.rs` and `preview/panel.rs`, have under 900)
- [x] **Active Ed25519 release & plugin signing**:
  - [x] Commit project public keys in `packaging/update-key.pub` and `packaging/plugin-key.pub`
  - [x] Enforce signing in `release.yml` for both Ferret updates and `plugins.json`
  - [x] Add automated rejection tests for tampered or unsigned payloads when a key is present
- [x] **Repository & documentation hygiene**:
  - [x] Integrate pending Dependabot updates and document `macOS` deferral (`≥ v0.55.0`)
  - [x] Align `ARCHITECTURE.md`, `README.md`, and `CHANGELOG.md` links with API 3/4 and `crisol 1.21`

#### `v0.31.0` — Parallel Folder Sizes & Core Workflow Polish
- [x] **Parallel `dirsize` 2.0**: multi-threaded cold walks (`rayon`) with batched `folder-sizes.redb` commits and instant cancellation.
- [x] **Unified scan exclusions**: optionally apply `scan_exclude` rules to the folder-size column and all four Disk Usage Map modes.
- [x] **One-click clipboard checksum verification** in Details with instant match/mismatch badge.
- [x] **Inline duplicate comparison**: side-by-side preview (thumbnail, text snippet, metadata) directly inside Clean Up's duplicate review view.

#### `v0.32.0` — Plugin API 4 (Sessions, Lazy Pages & Controls)
- [x] **`API_VERSION = 4` & `plugin.api4.toml`**: full backwards compatibility with API 1–3 plugins.
- [x] **Persistent `session` worker pool**: keep warm JSON-RPC stdio workers alive per plugin with request `id` correlation, 90 s idle reaper, memory cap, and crash recovery (< 2 ms warm round-trip).
- [x] **Lazy page streaming (`preview/page`, `lazy-pages`)**: fetch page ranges on scroll/search and re-render crisp tiles on deep zoom without 20–30 page limits.
- [x] **Declarative viewer `controls`**: dropdowns, toggles, chips, and short inputs in the preview header passed back via `params.options`.

#### `v0.33.0` — Plugin API 4 (Typed Forms, Virtualized DataGrid & Listeners)
- [x] **Multi-field typed action `forms`**: validated `text`, `password`, `number`, `select`, `checkbox`, and `page_range` fields with localized labels (`en`/`es`).
- [x] **Virtualized `DataGrid` block (`data/query`)**: 60 FPS scrolling, sorting, filtering, cell copy, and export across million-row tables.
- [x] **Controlled background `listeners`**: opt-in listener lifecycle (`[[listeners]]`) with a live status-bar pill, 1-click stop, and `listener/event` approval prompts.

#### `v0.34.0` — Viewer 2.0 (2D Overlays, Visual Diff & `FERRET3D` `scene-v2`)
- [x] **Interactive 2D `overlays`**: selectable OCR text boxes, calibrated point-to-point distance & area ruler, and visual image-diff slider/mask.
- [x] **Synchronized side-by-side block diff** for document and table comparisons.
- [x] **`FERRET3D` `scene-v2`**: named sub-mesh/part hierarchy (hide/isolate part), interactive X/Y/Z cross-section cut plane, wireframe overlay, and dimensions/volume HUD.

#### `v0.35.0` — Cross-Platform Sandbox (Windows + Linux) & Permission Audit
- [x] **Windows plugin confinement**: Job Objects (`JobMemoryLimit`, active process limits, `KILL_ON_JOB_CLOSE`, UI restrictions) and low integrity without privileges when sandboxing is enabled. The network is not cut on Windows.
- [x] **Enforce `Permission::Exec`** on Linux and Windows so plugins without `exec` cannot spawn external child programs.
- [x] **Permissions Audit Matrix** in `Settings → Plugins` with bulk revoke and per-plugin memory limits.

#### `v0.36.0` — Devices 2.0 (Windows Restart Manager, KDE KIO & Guarded USB Tools)
- [x] **Windows Restart Manager** integration to identify processes holding a busy drive during safe eject.
- [x] **KDE `KIO` integration** on Linux alongside `GVFS` for MTP phones and network shares.
- [x] **Guarded removable volume rename & format**: restricted to removable USB media with explicit confirmation safeguards and native OS tools.

#### `v0.37.0` — Automation 2.0 & Enriched Search Index
- [x] **Plugin-powered watch-folder rules**: connect `RuleAction::Plugin` to a reviewable Proposal Inbox (or opt-in auto-apply) backed by `undo::Journal`.
- [x] **Rich query & index filters**: media duration/dimensions filters and instant matching-line previews from the background index.

#### `v0.38.0` — Portable Mode 2.0, Saved Workspaces & Linux/Windows DnD Matrix
- [x] **USB Portable Mode**: automatic `ferret-portable-data/` directory detection next to the binary for self-contained settings, themes, plugins, and `plugin-data`.
- [x] **Named tab-group workspaces** switchable from the Command Palette.
- [x] **Drag-and-drop and clipboard interoperability matrix** of Wayland, X11 and Windows. *Done in `v0.41.0`: Wayland and X11, each with the other, and Windows Server 2025, with a real pointer in CI.*

#### `v0.39.0` — Graphics Stack Upgrade, Full Accessibility & Usability Pass
- [x] **Coordinated `crisol` + `egui` / `winit` upgrade**: all on their latest versions (crisol 1.21, egui 0.38, winit 0.30.13). What is ours in `vendor/` is only dragging and the clipboard, that winit does not have.
- [x] **Complete AccessKit & keyboard-only navigation** across all API 4 views (`DataGrid`, `controls`, `forms`, `overlays`, `scene-v2`). *Done in `v0.41.0`: every one is reached and named with the keys alone, and Orca is heard in a real desktop. On Windows, what is told to UI Automation, which Narrator and NVDA read, is checked in CI.*
- [x] **Scripted first-time user pass** on Linux (`scripts/desktop`) and Windows (`tests/platforms.rs`), with the guide in both languages (`v0.41.0`).

#### `v0.40.0` — Hardening, Expanded Fuzzing & 40-Plugin Certification
- [x] **Expanded `cargo-fuzz` suite**: plugin manifest & JSON-RPC parsers, `FERRET3D` `scene-v2`, `query`, and `theme_file`.
- [x] **Strict CI budgets**: < 120 ms start, 100k-entry responsiveness, memory of the plugins kept ready, and installer smoke tests on Linux and Windows. The last ones in `v0.41.0`.
- [x] **Joint certification** of `Ferret v0.41.0` with `ferret-official-plugin v0.13.0` (all 40 official plugins) on clean Ubuntu 22.04/24.04/26.04 and Windows Server 2025 runners.

---

## `Ferret v0.42.0`: what other file managers do well

The behaviour is taken from [Cajonera](https://github.com/javicordero/cajonera); the code and the look are Ferret's own.

- [x] **Up to four folders** in a window, in three arrangements.
- [x] **Drawer** to gather files, and folders that open while files are held over them.
- [x] **Photos view** by date, and **files under headings** in every view.
- [x] **Filter menu**, search and pinned entries in the menus of files, and a look into a folder.
- [x] **Phones of KDE Connect** on Linux, tried against a service that pretends to be one.
- [x] **Default file manager** on Linux and Windows, where a new tab opens, and a fuller My PC.
- [x] **Two more families of icons** (Neon and Classic) and a **see-through window**.
- [x] **The icon of Ferret on Windows**, checked in the program, the installers and the window.
- [x] **Windows 10 and 11, just installed**: the installers, the `.zip`, the desktop and the default manager are checked in both.
- [x] **Ferret opens without the library of Visual C++**, that a clean Windows does not have.

Left as it was on purpose: web bookmarks and pictures as the background of the window.
Languages other than English and Spanish are not in this version.

---

## The road to `v0.55.0` (`v0.42.1` – `v0.55.0`, with plugins `v0.14.0` – `v0.20.0`)

What goes in, and in which order, comes from [a study of what users value](https://github.com/jigonzalez930209/ferret/blob/main/docs/project/users.md):
first that nothing fails, then that Ferret can be found, then that it replaces the file manager of the system in
everything, and last macOS, which waits for `v0.55.0`.

**Rules of this wave**
- **Basics first.** An open issue about losing, locking or not showing files stops the next version.
- **Nothing is injected** into other programs, and nothing is sent anywhere.
- **Ferret stays a file manager**: no dock, no weather, no email.
- Up to `v0.54.x`, the work is for Linux and Windows. **macOS is `v0.55.0`**, and that version brings nothing else that is big. `v0.54.0` already ships preliminary packages for Apple silicon.
- Every version passes on a fresh Windows 10 and 11, on Windows Server 2025 and on Ubuntu 22.04, 24.04 and 26.04.
- What a past version left without a mark has moved to the version that will do it.

| Version | Theme | Goes with | Why |
|---|---|---|---|
| `v0.42.1` | The three open issues | — | People have them today |
| `v0.43.0` | Always up to date, and fast with files | Plugins `v0.14.0` | Speed and trust are why people switch |
| `v0.44.0` | Easy to get | Plugins `v0.15.0` | Only on GitHub, only x86-64, two languages |
| `v0.45.0` | At home in the system | Plugins `v0.16.0` | Right-click menu (270 votes), icons (46), templates (30) |
| `v0.46.0` | Tree, and finding anything | — | The tree is the first request of Files (93) |
| `v0.47.0` | Plugin API 5 | Plugins `v0.17.0` | Plugins that add columns, pictures and places |
| `v0.48.0` | Open and Save, and more places | Plugins `v0.18.0` | Asked for in four projects (up to 46 votes) |
| `v0.49.0` | Freeze, measure and prepare | Plugins `v0.19.0` | macOS starts from something that does not move |
| `v0.50.0` | Simpler, with a terminal inside | Plugins `v0.16.0` (Git, Docker) | The fourth round of testing |
| `v0.51.0` | Easy to get | Plugins `v0.17.0` | Only on GitHub, only x86-64, two languages |
| `v0.52.0` | Windows as a home | Plugins `v0.18.0` | What was written and never tried there |
| `v0.53.0` | Freeze and measure | Plugins `v0.19.0` | macOS starts from something that does not move |
| `v0.55.0` | **macOS** | Plugins `v0.20.0` | Third request of Arke (44) |

### `v0.42.1` — The three open issues
- [x] **A folder shows what was just copied into it** ([#54](https://github.com/jigonzalez930209/ferret/issues/54)): the previewer, the look into a folder and its count forget what they knew after each operation.
- [x] **A trash that fails says why, and what can be done** ([#56](https://github.com/jigonzalez930209/ferret/issues/56)): a drive without a recycle bin, a name that Windows does not take, a file in use. Deleting for good is offered, never done alone.
- [x] The installation page says what is really published: `.deb`, `.rpm`, AppImage, Flatpak, `.msi` and `setup.exe`, and where the only official downloads are.

### `v0.43.0` — Always up to date, and fast with files
- [x] **The system tells Ferret what changes** (inotify, ReadDirectoryChangesW) in every open pane, instead of looking at the date each 1.5 s. Servers and disks that do not tell are still asked. The selection, the scroll and a name being written stay as they are.
- [x] **Several small files at once** in the copier, only where it helps: not on a spinning disk. With **Verify** as safe as today.
- [x] **Copy queue**: one after another or all at once, for each disk, and to put one first.
- [x] **Conflicts with both files in view**: picture, size and date of each, and the same answer for the rest.
- [x] **A file in use** names the program that has it on Windows, with **Try again**. Linux lets it be copied, moved and deleted all the same.
- [x] **A server that does not answer** never stops the window, and says so in its tab.

*Done when*: a folder of 100,000 files that changes all the time can be scrolled without jumps, and copying 20,000 small files on an SSD is not slower than the file manager of the system.

### `v0.44.0` — Easy to get

### `v0.45.0` — At home in the system
- [x] **Choose what the menu has**: order, hide and group, with a way back.
- [x] **New from a template**: the folder of templates of Linux, those of Windows, and any file made a template.
- [x] **Links**: create symbolic links, hard links and shortcuts; a mark on them; follow them to where they go; notice a broken one.
- [x] **As administrator**: one operation at a time, with the window of the system (polkit, UAC). Ferret itself never runs as administrator.
- [x] **Which terminal opens**, among those installed.
- [x] **Dragging with the right button** asks: copy, move or link.
- [x] **Two fingers to go back and forward** on a touchpad.
- [x] **"Show in folder"** of other programs opens Ferret on Linux (`org.freedesktop.FileManager1`), with the file selected.

### `v0.46.0` — Tree, and finding anything
- [x] **Folder tree** in the sidebar, that follows where you are and takes files dropped on it.
- [x] **Folders that open inside the list**, with their arrow and with the keys → and ←.
- [x] **Go anywhere** by writing part of its name, the most visited first. What was visited stays on the computer and can be erased or turned off.
- [x] **An index always up to date**, with the notices of `v0.43.0`.
- [x] **Search as people write**: accents and small mistakes, and the filters as pieces that can be clicked.
- [x] **Vertical tabs**, as an option.

*Done when*: any file of a disk with a million is found in under 100 ms while writing, and a new file appears in the search in under 2 s.

### `v0.47.0` — Plugin API 5
- [x] **`columns`**: a plugin adds columns to the list (camera, artist, pages, state in Git), that can be sorted and filtered.
- [x] **`thumbnails`**: a plugin gives the small picture of its formats in the grid.
- [x] **`text`**: a plugin gives the text of its formats to the search, so that PDFs, Office and scanned pages are found by what they say.
- [x] **`places`**: a plugin gives a place that can be browsed as a folder, with copies by the copier of Ferret.
- [x] **`convert`**: what turns one format into another appears in one single **Convert to…** menu.
- [x] **Catalogs of others**: add one by its address, with its key, always told apart from the official one.
- [x] **A template that works in five minutes**: **New Plugin** in Settings. Plugins of API 1 to 4 keep working.

### `v0.48.0` — Open and Save, and more places
- [x] **Ferret as the Open and Save window on Linux**, through the portal of the desktop (`org.freedesktop.impl.portal.FileChooser`), chosen by the user and with a way back.
- [x] **On Windows, without injecting anything**: study a key that takes the Open or Save window in front to the folder of Ferret. If it cannot be done cleanly, it is not done, and it is said. *Studied, and not done: it needs Ferret always listening for a key, and writing in the window of another program, which Windows does not promise to keep working and which fails with programs that run as administrator. Copying the path and pasting it in the name does the same, and the documentation says how.*
- [x] **Servers that stay** in the sidebar, connect on opening them and say if they are not there.
- [x] **Synchronize two folders**: a saved pair, what would change before doing it, and in one or both ways.

### `v0.49.0` — Freeze, measure and prepare
- [x] **What depends on the system, behind one door**: trash, drives, icons, default manager, dragging, sandbox and updates. Without changing what they do on Linux and Windows. *The list is in `docs/develop/systems.md`, and a test keeps it.*

### `v0.50.0` — Simpler, with a terminal inside
- [x] **A simpler interface**: what is seen on the first day is what is used every day; the rest is one click away, and whoever had it keeps it.
- [x] **A terminal inside Ferret**: a panel under the files that follows the folder, with real programs, colors, several tabs, search, copy and paste, and no lag with much output.
- [x] **Git**: the history in groups by day that can be read at a glance, and its actions while inside a repository, not only with it selected.
- [x] **Docker**: an error of connection says why and what to do.
- [x] Floating windows close with Esc and with a click outside.
- [x] The path is told apart, and the filter has its magnifier.
- [x] Media opened from the recent files or a folder preview plays in Ferret; recent files are cards.
- [x] Subtitles and a choice of sound track.
- [x] The folders of the photos view are cards with a cover.

### `v0.51.0` — Easy to get
*Published with the packages for ARM and the site that offers the one of each system. What is not ticked needs accounts or people, and comes when they are there.*

- [ ] **Catalogs**: winget and Scoop; Flathub and the AUR. Each release sends its new version to them. *`scripts/catalogs.py` writes the files of winget, Scoop and the AUR, and the last one has been installed on Arch. Sending them needs an account in each one; Flathub also needs its sources without network.*
- [x] **ARM64** packages for Windows and Linux, tried on machines of that kind.
- [ ] **Signature on Windows**: ask [SignPath Foundation](https://signpath.org/) for its free one for open source. Until then, each release is sent to Microsoft Defender before it is announced.
- [x] **Languages**: done in `v0.54.0`, as drafts.
- [x] **A page that explains Ferret in one minute**: done in `v0.54.0`.
- **Three people** trying each version: left out, there is nobody to organize it. What stops a person is corrected as issues arrive.
- [ ] **Open with…**: what is missing or fails is still to be told by who reported it.

### `v0.52.0` — Windows as a home
- [x] **Deleting in Google Drive** ([#55](https://github.com/jigonzalez930209/ferret/issues/55)): read-only marks are taken off, it waits for a program that holds the folder for a moment, and that program is named. *Tried in CI on Windows; with the real Google Drive it is corrected by issues.*
- [x] A test for each on Windows, with a drive that has no recycle bin.
- [x] **The menu of other programs on Windows** (7-Zip, VS Code, cloud drives), in another process, so that a bad one does not take Ferret with it. *Written: Other Programs in the right-click menu of the files (not yet in the one of the folder's background). `scripts/platform/windows-menu.ps1` tries it in CI, where Windows Server 2025 answered with the menu of 7-Zip. Tried with the mouse on Windows 10, 11 and Server 2025 (`v0.53.0`).*
- [x] **The icons of the system**, as one more family. Ferret's own stay as they come. *Seen on Linux, and on Windows 10, 11 and Server 2025 (`v0.53.0`).*
- [x] On Windows, reading the table of NTFS is studied as an option: it asks for administrator. *Studied in `v0.54.0`: not for now.*
- [x] **Cloud folders on Windows**: keep on this device, free up space, and their state. *`windows-drives.ps1` tries it in CI on a folder made as OneDrive makes its own; with the real OneDrive it is corrected by issues.*

*Published with the menu of other programs and the repair of drops on X11. What is not ticked is still to be tried, on a desktop Windows, with OneDrive and with Google Drive.*

### `v0.53.0` — Freeze and measure
- [x] **Published times** with the script that takes them: opening 1,000, 100,000 and 1,000,000 files; copying, deleting and to the trash 20,000; memory. Against the Explorer, GNOME Files and Dolphin. *`scripts/times.sh`, and the windows against GNOME Files with `scripts/desktop/window-times.py`; the Explorer is measured in CI, and Dolphin where it is installed.*
- [x] No new features. Every issue open is closed or answered. *#54, #55 and #56, repaired in `v0.42.1`, are answered and closed.*
- [x] The times of `v0.43.0` taken again: none is worse. *Both versions side by side on one computer (`docs/project/times.md`).*
- [x] Reading with Orca, Narrator and NVDA, automated: Orca (`scripts/desktop`), what Narrator reads (`windows-desktop.ps1`) and what NVDA says (`windows-nvda.ps1`). The rest is corrected by issues.
- [ ] **The decisions about macOS**: the payment of the signature and the oldest macOS (proposed: 13, tried on 15 and 26). *Decided: Apple silicon only, no Intel. Preliminary checks run in CI since `v0.54.0`.*

### `v0.54.0` — Before macOS
- [x] **Other Programs on the folder's background** too, on Windows: what other programs add to the menu of a folder. *Windows answers and runs the entry in CI; not yet seen with the mouse.*
- [x] The drag check on GNOME that fails now and then. *The other program (GTK) sometimes tells Ferret only once the button is up: the check tries that gesture once more.*
- [x] **NTFS table**, studied: what reading it gains in searching and sizes, against asking for administrator. *Not now: `docs/project/ntfs-table.md`.*
- [x] **Languages**: Portuguese, French, German, Italian and Simplified Chinese, and a page where anybody can correct them. *In as machine-written drafts (decided on 2027-01-02, instead of waiting for who reads them); the guide inside Ferret is not translated. `docs/develop/translating.md` says how to correct them.*
- [x] **A page that explains Ferret in one minute**: a video, the times and the packages for the system that visits it. *`docs/one-minute.md`; the video is made with `scripts/tour.sh`.*

- [x] **Preliminary packages for macOS** (Apple silicon), installed and started in the release, not notarized.

### `v0.55.0` — macOS
Published first as `v0.55.0-beta.1`, and as many more as it takes. Linux and Windows do not wait for it: if they need a repair, it goes in a `v0.54.x`.

**1. It builds and it is tried**
- [ ] The checks of Linux and Windows also on macOS 15 and 26 with Apple silicon, for each change.
- [ ] Drawing with Metal, sharp on Retina, and with the colors of the screen.

**2. It is a Mac program**
- [ ] The menu bar of the system, ⌘ keys, full screen, and the three buttons of the window where they go.
- [ ] Trash with **Put Back**, if there is a clean way; if not, it opens the one of the Finder.
- [ ] Tags of the Finder, aliases, packages (`.app`) seen as one file, `.DS_Store` out of sight.
- [ ] Drives, disk images (`.dmg`) and network folders; files of iCloud that are not downloaded, with their state.
- [ ] Dragging to and from the Finder, Mail and the browser, also files that do not exist yet.
- [ ] VoiceOver, with the same checks as Orca.

**3. It can be trusted**
- [ ] **Permissions**: explain Full Disk Access the first time, take the user to it, and work without it in what can be done.
- [ ] **Sandbox of the plugins**, that macOS does not have yet. Without one, plugins ask before each first use and it is said clearly.
- [ ] Signed and notarized, if the signature is paid. If not, a catalog of our own for Homebrew and a page with each step.
- [ ] **Opening folders with Ferret** instead of the Finder: only if the trial of `v0.49.0` finds a safe way that can be undone.

**4. It is published**
- [ ] `.dmg` and Homebrew, updating by itself, tried from a clean macOS until uninstalled, as on Windows 10 and 11.
- [ ] The 40 plugins and the new ones (plugins `v0.20.0`).

*Done when*: a person who only knows the Finder does the first tasks without help, and there is no open issue about losing files.

### After `v0.55.0`
Not planned yet: right-to-left languages, a store of ratings, a command line for scripts, and calling it `1.0`.

---

## Official Plugin Catalog Roadmap (`v0.7.2` → `v0.13.0`, 32 → 40 Plugins)

All official plugins live in [ferret-official-plugin](https://github.com/jigonzalez930209/ferret-official-plugin), enforce `unsafe_code = "forbid"`, run offline by default, and never overwrite existing user files.

### Eight New Official Plugins (`v0.8` – `v0.11`)
- [x] **`official-pim`** (`v0.8`): readable agenda & contact cards for `.ics` calendars and `.vcf` vCards, plus batch export to Excel/CSV.
- [x] **`official-qr`** (`v0.8`): offline QR/Aztec/DataMatrix/barcode scanner across images & PDFs, plus PNG/SVG QR generator for URLs, text, and Wi-Fi credentials.
- [x] **`official-diagram`** (`v0.9`): offline renderer for `.drawio`, `.excalidraw`, `.mmd`/Mermaid, and Graphviz `.dot` with theme/page controls and SVG/PNG/PDF export.
- [x] **`official-audio`** (`v0.10`): pure-Rust waveform & spectrogram preview (`symphonia` + `lofty`, no FFmpeg required), lossless stream diagnostics, cover art, `.lrc` lyrics, and batch ID3/Vorbis/MP4 tag editing & tag-based rename proposals.
- [x] **`official-geo`** (`v0.10`): offline vector route & polygon preview for `.gpx`, `.kml`, `.kmz`, `.geojson`, `.fit`, and `.tcx` with elevation/pace charts, format conversion, and GPS timestamp privacy stripping.
- [x] **`official-diskimg`** (`v0.12`): rootless partition-table (MBR/GPT), bootability, and filesystem inspector + safe file extraction for `.iso`, `.img`, `.vhd`, `.vhdx`, `.qcow2`, `.vmdk`, and `.wim`.
- [x] **`official-binary`** (`v0.12`): PE/ELF/WASM inspector for `.exe`, `.dll`, `.so`, `.elf`, `.wasm`, `.a`, and `.rlib` (architecture, missing dynamic libraries, symbols, ASLR/DEP/PIE hardening flags, WASM imports/exports).
- [x] **`official-redact`** (`v0.12`): offline secret, PII, and hidden-metadata auditor & sanitizer producing clean redacted copies of PDFs, Office files, images, and logs/JSON.

### Upgrades Across All 32 Existing Plugins (`v0.8` – `v0.11`)
- [x] **Documents & Reading**:
  - `official-pdf`: unlimited `lazy-pages`, visual page reorder/delete, AcroForm filling, PAdES signature check, page-to-image export. *Done.*
  - `official-office`: visual `GridCraft` spreadsheet rendering (styles, borders, merged cells, charts), sheet selector (`controls`), `datagrid` mode, visual `.odp` slides, and PDF export. *Done; PDF export in `v0.13`.*
  - `official-docs` & `official-markdown`: unlimited `lazy-pages`, heading navigation, GFM alerts/frontmatter, and offline **Export to PDF**. *Done; `official-docs` makes the PDF of Markdown too.*
  - `official-bills`: offline cryptographic signature verification (XAdES, XMLDSig, CFDI), Peppol BIS 3.0, and folder-level invoice/tax ledger summary. *Done; the seal of a CFDI in `v0.13`.*
  - `official-ocr`: **searchable PDF** generation, selectable text `overlays`, table-to-CSV/Excel extraction, and downloadable CJK/Cyrillic/Arabic model packs. *Done; the other alphabets in `v0.13`.*
  - `official-epub` & `official-comic`: full chapter/TOC picker, `.fb2`/`.cb7` support, unlimited lazy paging, and two-page comic spread toggle. *Done.*
  - `official-html`: OpenGraph/metadata summary, local image rendering, and HTML-table-to-CSV extraction. *Done in `v0.12`.*
- [x] **Data, Code & Comparison**:
  - `official-csv`, `official-sqlite` & `official-parquet`: `session`-backed virtualized `DataGrid` for multi-GB files, column profiling, read-only SQL `SELECT` & ER summary in SQLite, **Arrow/Feather/Avro** support, and cross-export (`CSV ↔ Parquet ↔ Excel`). *Done; `SELECT`s and the column profile in `v0.13`.*
  - `official-notebook`: embedded `image/png` & `image/svg+xml` plots, dataframe tables, and HTML/Markdown/`.py` export. *Done.*
  - `official-code`: large-file paging, exact line/column syntax diagnostics for JSON/TOML/YAML/XML, and Format/Minify actions. *Done in `v0.12`.*
  - `official-compare`: side-by-side text/table diff and visual pixel-diff `overlays` for images and PDF pages. *Done.*
- [x] **CAD, 3D, Design & Photography**:
  - `official-cad`: layer visibility toggles (`controls`), calibrated distance/area measurement (`overlays`), and PDF/SVG sheet export. *Done.*
  - `official-model`: pure-Rust **STEP (`.step`, `.stp`)** triangulation, `scene-v2` part tree & X/Y/Z section cuts, dimensions/volume/weight estimator, and `.stl`/`.glb` export. *Done.*
  - `official-psd`: layer tree, per-layer isolation, and export layers to PNG for `.psd`/`.psb`/`.xcf`/`.kra`/`.ora`. *Done.*
  - `official-svg`: `viewBox`/palette inspector, background toggle, and 1x/2x/4x PNG & PDF export. *Done.*
  - `official-raw`: full RAW demosaic fallback when embedded previews are tiny, camera/exposure card + RGB histogram, and batch RAW export. *Done; the demosaic, our own, in `v0.13`.*
  - `official-font`: custom sample text (`controls`), full Unicode glyph map, and Variable Font axes / OpenType feature inspector. *Done.*
- [x] **DevOps, Security, Local AI & Media**:
  - `official-git`: persistent `session` worker (< 2 ms `folder/marks`), selective file commit form, worktree/submodule support, stash picker, and conflict diff launcher. *Done; the session and the conflicts in `v0.13`.*
  - `official-docker`: transparent Podman support, per-service start/stop/logs, container stats, and optional My PC / Sidebar active-stacks widget. *Done; the card in My PC in `v0.13`.*
  - `official-package`, `official-cert` & `official-torrent`: `.msi`/`.appimage`/`.flatpak`/`.nupkg`/`.crate` support; `.p12`/`.csr`/`.crl`/SSH/PGP public keys & expiry warnings; Magnet URI copy & downloaded-piece verification. *Done in `v0.12`.*
  - `official-nearby`: **bidirectional LocalSend receive** (`listeners`), text/clipboard share, and zero-install **local Wi-Fi QR browser drop**. *Done.*
  - `official-assistant`: **local vision models (VLM)** for photo naming/descriptions, multi-file folder Q&A, and batch structured extraction to CSV/Excel. *Done in `v0.12`.*
  - `official-transcribe` & `official-media`: speaker diarization, soft/burned subtitle muxing into video, live FFmpeg `progress`, batch video processing, clip concat, and EBU R128 loudness normalization. *Done in `v0.12`.*
  - `official-origin` & `official-encrypt`: folder-wide C2PA/AI audit table; SSH public-key (`age` recipient) encryption and archive listing preview before extraction. *Done in `v0.12`.*

---

## For `v1.0.0`

- [ ] **The plugin kit published** in crates.io, which needs the account of the project.

---

## Left out, and why

These are not pending work: something that is not code is missing for each one.

| What | What it needs |
|---|---|
| Notarization for macOS | 99 USD a year in the name of a person or a company; decided in `v0.49.0`. For Windows, a free signature is asked for in `v0.44.0` |
| Ratings in the marketplace | A server, which Ferret does not have |
| Right-to-left languages | Text laid out from right to left in egui |
| Calling it 1.0 | A decision, and not a task |
