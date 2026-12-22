# Ferret Development Strategy & Roadmap (`v0.4.0` – `v0.20.0`)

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
- [ ] **Toolbar Density Margins**: apply the density factor to toolbar, breadcrumb and tab-strip paddings.
  - [ ] Scale toolbar button height and spacing
  - [ ] Scale breadcrumb segment padding
  - [ ] Scale tab height in the tab strip
  - [ ] Snapshot test per density preset
- [ ] **Columns View Density & Pills**: bring the List selection pill, hover fade and density to Miller columns.
  - [ ] Selection pill + accent bar in `column_row`
  - [ ] Animated hover respecting `reduced_motion`
  - [ ] Chevron alignment at every density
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
- [ ] **Empty & Loading States**: consistent illustrations and messages for empty folders, permission errors and loading.
  - [ ] Shared `empty_state` widget (icon, title, hint, action)
  - [ ] Skeleton rows while a large folder loads
  - [ ] Permission-denied state with `Open as administrator` hint
- [ ] **Focus Rings & Keyboard Visuals**: uniform focus ring style across list, grid, columns, sidebar and My PC.
  - [ ] One `paint_focus_ring` helper
  - [ ] Visible focus on eject and star buttons
  - [ ] Accessibility labels for new buttons
- [ ] **Selection Count Chip**: floating chip showing `N selected · total size` while multi-selecting.
  - [ ] Animated appear/disappear
  - [ ] Click to open a selection summary
  - [ ] Hidden in Compact density when the status bar shows it
- [ ] **Scrollbar & Divider Styling**: thinner, theme-aware scrollbars and column dividers.
  - [ ] Auto-hide scrollbars after inactivity
  - [ ] Hover-expand scrollbar handle
  - [ ] Divider contrast tuned for light/dark themes
- [ ] **Visual Regression Tests**: `egui_kittest` snapshots for v0.4.0 visuals.
  - [ ] List/Grid/Columns at each density
  - [ ] My PC cards with each drive kind
  - [ ] CI job that fails on snapshot drift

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
> Shipped: editor, contrast, radius/flat presets, import/export. Deferred to a later release: onboarding wizard, Simple/Advanced settings, font pickers, per-area scaling, icon styles, system accent & schedule.
- [ ] **First-run welcome & onboarding**: 3-step wizard shown once (skippable, reopenable from Help).
  - [ ] Step 1: pick a look (theme gallery with live preview, light/dark/follow system)
  - [ ] Step 2: pick a behavior preset — *Like Windows Explorer*, *Like macOS Finder*, *Like GNOME Files*, *Power user*
  - [ ] Step 3: pick density and text size with a live sample list; pin favorite folders
- [ ] **Simple / Advanced settings**: Simple mode shows the ~15 most-used options; Advanced reveals everything.
  - [ ] Per-setting "Reset to default" and page-level "Reset this page"
  - [ ] Live preview for every visual setting before it is saved
- [x] **Theme data model in `ferret-core`**: one serializable struct for every color token.
  - [x] Tokens: background, surface, raised, border, text, muted, accent, selection, hover, focus, danger, warning, success
  - [ ] Versioned TOML schema (`schema = 2`) with defaults for missing keys and migration from v1 theme files
  - [ ] Validation errors that name the key and line
- [x] **Live Theme Editor (`Settings → Themes`)**: edit a draft theme with instant preview.
  - [x] Hex/HSV picker per token, copy/paste hex
  - [x] Undo/redo of edits, "Revert to saved"
  - [x] Draft is never applied to disk until **Save**
- [x] **WCAG contrast checker**: live ratios for every text/background pair.
  - [x] AA / AAA badges, failing pairs listed first
  - [x] "Fix" nudges lightness until AA passes
  - [x] Warn before saving a theme that fails AA
- [ ] **Preview canvas**: mock explorer (sidebar, toolbar, list, dialog, toast) painted with the draft.
  - [ ] Toggle draft/current; light/dark side-by-side
- [x] **Accent override**: custom accent on top of any built-in or TOML theme.
  - [ ] Derive hover/selection/focus shades from the accent automatically
- [x] **Corner radius presets**: `Sharp`, `Rounded`, `Pill`.
  - [ ] Separate control vs container radius; persisted; snapshot tests
- [x] **Elevation controls**: shadow strength slider and *Flat* mode for low-end GPUs.
  - [ ] All shadows go through `paint_card_shadow`
- [ ] **Font pickers**: UI font and monospace font from installed system fonts.
  - [ ] Enumerate fonts with `fontdb`; CJK/emoji fallback chain
  - [ ] Live reload of egui font definitions without restart
- [ ] **Per-area text scaling**: independent sidebar / list / previewer scale on top of global text size.
- [ ] **Icon styles**: outline vs filled Lucide, colorful vs monochrome file icons, per-extension color map.
- [x] **Theme import/export & gallery**: single-file `.toml` share flow.
  - [ ] Export draft/current; import with preview-before-apply; drop a `.toml` on the window to install
  - [ ] Gallery cards: rename, duplicate, delete, favorite
- [ ] **System accent & schedule**: follow OS accent (XDG portal, `DwmGetColorizationColor`, `NSColor.controlAccentColor`); switch light/dark at set times with a reduced-motion-aware cross-fade.

### `v0.6.0` — Workspace, Toolbar & Command Palette
> Shipped; still open: drag-and-drop toolbar editor, section reordering, pinned folder icons, workspace layouts, tips, help menu, undo toasts
- [ ] **Contextual tips**: one-time, dismissible hints the first time a feature matters (e.g. "Press Space to preview", "Drag here to star").
  - [ ] "Don't show tips" switch; reset tips from Help
- [ ] **Help menu & in-app guide**: searchable help pages, "What's new" after updates, keyboard shortcut sheet.
- [ ] **Undo toast for every destructive action**: "Moved 3 items to Trash · Undo" with a timer.
- [ ] **Right-click everywhere**: every surface (empty area, header, tab, sidebar, status bar) has a relevant context menu.
- [ ] **Toolbar model**: ordered, persisted list of toolbar item ids.
  - [ ] Separators and flexible spacers; migration from the fixed toolbar
- [x] **Toolbar customize mode**: drag items from a palette, reset to default, icon-only / icon+label.
- [x] **Status bar widgets**: item count, selection size, free space, transfer progress, Git branch.
  - [x] Toggle each segment; click actions (e.g. free space → My PC)
- [x] **Sidebar section manager**: reorder, collapse, hide Quick Access / Places, Starred, Devices.
  - [ ] Persist collapsed state; auto-hide empty sections
- [ ] **Pinned folder icons & colors**: searchable Lucide icon grid and theme color swatches.
- [ ] **Workspace layouts**: single, previewer, inspector (and dual from v0.8.0), saved and recalled.
  - [ ] Quick switch from View menu; per-window layout
- [x] **Command palette (`Ctrl+Shift+P`)**: fuzzy search over every `Command`.
  - [x] Shows bound shortcut; recent commands first; also jumps to folders/bookmarks
- [ ] **Settings search**: search box across all settings pages with highlight and scroll-to.
- [ ] **Selection count chip**: floating `N selected · size` chip while multi-selecting.
- [ ] **Breadcrumb upgrades**: dropdown of siblings per segment, overflow menu, editable path with completion.
- [ ] **Remaining v0.4.0 polish**: toolbar/breadcrumb/tab margins follow density; Columns view gets the selection pill and hover fade.
- [ ] **Empty & loading states**: shared empty-state widget, skeleton rows, permission-denied state.

### `v0.7.0` — Keybindings & Per-Folder Profiles
> Shipped; still open: chord shortcuts, keymap presets/import-export, sort and column widths per folder, configurable click-to-open, cheat sheet
- [x] **Behavior presets**: one switch that applies a full set of familiar behaviors (Explorer / Finder / GNOME Files / Power user).
  - [ ] Covers keymap, single vs double click to open, folders-first sorting, typeahead vs filter, Backspace = Up vs Back
  - [x] Shows a diff of what will change before applying; individual settings stay editable afterwards
- [x] **Keybinding registry**: single source of truth with scopes (global, list, preview, dialog).
  - [ ] Serialized to `keybindings.toml`; unknown keys ignored with a warning
- [x] **Keybinding editor (`Settings → Shortcuts`)**: search, capture-key widget, rebind, reset one/all.
  - [x] Conflict detection with "swap" / "replace" prompt
- [ ] **Keymap presets**: Default, Windows Explorer, macOS Finder, Vim-style (`hjkl`, `gg`, `G`, `/`).
  - [ ] Import/export keymaps
- [ ] **Chorded shortcuts**: sequences like `g h` (go home), `g d` (Downloads).
- [x] **Per-folder view profiles**: view mode, sort key/dir, hidden files, column widths per folder.
  - [x] "Apply to all subfolders"
  - [ ] Keyed by canonical path; "Forget this folder"
- [x] **Folder profile inheritance**: nearest ancestor profile applies when a folder has none.
- [ ] **Profile indicator**: subtle icon in the status bar when a folder has its own profile.
- [ ] **Mouse gestures & buttons**: back/forward mouse buttons, middle-click open in new tab, configurable double-click.
  - [x] Back/forward side buttons and middle-click to open a folder in a new tab
  - [ ] Configurable single vs double click to open
- [ ] **Shortcut cheat sheet**: `?` overlay listing active shortcuts for the focused scope.
- [ ] **Settings migration tests**: old `folder_views` map migrates into profiles losslessly.

### `v0.8.0` — Dual-Pane & Tab Power Features
> Shipped; still open: cross-pane drag-and-drop, tab drag-to-reorder, tab colors, compare highlights in the list and sync actions
- [ ] **Pane abstraction**: refactor `App` so each `Pane` owns tabs, selection, history.
  - [ ] Active pane tracking; unit tests for pane switching
- [x] **Dual-pane layout (`F3`)**: horizontal split, resizable, ratio persisted, active pane highlight. Each pane keeps its own tabs and folder.
- [x] **Copy/Move to other pane (`F5`/`F6`)**: confirm dialog prefilled with the other pane's folder, runs in `ferret-copy`. `F8` switches which pane receives the keyboard.
- [ ] **Cross-pane drag-and-drop**: Move/Copy/Link indicator, live target highlight.
- [ ] **Tab drag-to-reorder**: insertion marker; drag to the other pane.
- [x] **Pinned & colored tabs**: pinned tabs shrink to icon and ignore `Ctrl+W`.
- [x] **Tab actions**: close others / to the right, duplicate, reopen closed (`Ctrl+Shift+T`).
- [x] **Session restore**: panes, tabs, scroll and selection per window; crash recovery.
- [x] **Directory compare mode**: only-left, only-right, newer, different size; compare by size+mtime or hash.
  - [ ] Sync actions: copy missing to other side, mirror with preview
- [ ] **Synchronized navigation & scrolling**; pane swap (`Ctrl+U`) and "open here in other pane".
- [ ] **Tests**: kittest coverage for F3/F5/F6, Tab switching, cross-pane DnD, compare mode.

### `v0.9.0` — Batch Rename & Undo Journal
> Shipped; still open: rename presets, edit-names-in-text-buffer, undo for move/copy/trash, bulk attribute editor, conflict dialog 2.0
- [x] **Rename engine (`ferret-core::rename`)**: pure, property-tested.
  - [x] Tokens `{name}`, `{ext}`, `{n:03}`, `{mtime:YYYY-MM-DD}`, `{parent}`
  - [ ] Token `{exif:DateTimeOriginal}`
  - [x] Regex find/replace with capture groups
  - [x] Collision, invalid character and reserved-name (Windows) detection
- [x] **Batch rename dialog**: rule stack with live before/after table and per-row errors.
- [x] **Case & transliteration**: upper/lower/title/camel/snake/kebab, strip accents, trim/collapse spaces.
- [ ] **Rename presets**: save, reuse and share rule stacks.
- [ ] **Rename from list**: edit names in a text editor buffer (one per line) and apply.
- [x] **Undo journal**: undo/redo for rename, move, copy, new folder, trash, tags.
  - [x] `Ctrl+Z` / `Ctrl+Shift+Z` for rename batches
  - [ ] Persisted across restarts; history panel; undo for move, copy, trash and tags
- [ ] **Bulk attribute editor**: permissions, owner (Unix), mtime/atime for many files.
- [x] **Safe operations**: rename preflight on case-insensitive file systems; atomic two-phase rename for swaps.
- [ ] **Conflict dialog 2.0**: per-file decisions with preview thumbnails and "apply to all".
- [ ] **Tests**: rename engine fuzzing; undo of every operation type.

### `v0.10.0` — Search, Filters, Smart Collections & Tags
> Shipped; still open: extended attributes for labels, label dots in Columns, filter chips, content search, background index, recent files, search-result actions
- [x] **Quick filter bar (`Ctrl+F`)**: query syntax `ext:`, `size:>100MB`, `modified:today`, `kind:image`, `tag:`.
  - [ ] Active filters as removable chips
- [ ] **Recursive search 2.0**: content search (grep), `.gitignore` respect toggle, regex, result grouping by folder.
- [ ] **Background index (opt-in)**: per-location file index for instant search.
  - [ ] Watcher-driven updates; index size cap; exclusions
- [x] **Smart collections**: saved queries in the sidebar with live refresh; edit/rename/delete.
- [x] **Tags storage**: `user.xdg.tags` xattrs on Linux, Finder tags on macOS, sidecar DB fallback (Windows/unsupported FS).
  - [x] Tags follow move/rename
- [x] **Tags UI**: color dots in all views, context menu + keys `1`–`7`, Tags section in sidebar.
- [ ] **Recent files & frequent folders**: tracked history with privacy toggle and clear.
- [ ] **Search result actions**: reveal in folder, open containing folder in new tab, copy paths.
- [x] **Search performance**: parallel walk, cancel on new query, streaming results.
- [ ] **Tests**: query parser, tag round-trip, index consistency.
  - [x] Query parser (words, `ext:`, `kind:`, `size:`, `modified:`, `tag:`)
  - [x] Labels follow a move or rename
  - [ ] Index consistency (no background index yet)

### `v0.11.0` — Archives
> Shipped; still open: nested archives, RAR, split volumes, drag entries out / drop files onto an archive, extract progress in the copier window, parser fuzzing
- [x] **Archive VFS layer**: `Location::Archive` with trait-based backends and lazy entry index; nested archives.
- [x] **ZIP backend**: read/write incl. ZIP64; encrypted entry detection.
- [x] **TAR family**: `.tar`, `.gz`, `.xz`, `.zst`, `.bz2`.
- [x] **7z / RAR read support**: pure Rust where possible, optional system binary fallback.
- [x] **Preview inside archives**: stream entries to the previewer, temp extraction with cleanup.
- [x] **Extract Here / Extract To**: background workers, progress in the transfer window, tarbomb-safe folder creation.
- [x] **Compress To… dialog**: format, level, name, exclude patterns, optional split volumes.
- [x] **Password-protected archives**: prompt and remember for the session.
- [ ] **Archive drag-and-drop**: drag entries out; drop files onto an archive to add.
- [x] **Integrity test**: "Test archive" with a report.
- [x] **Security hardening**: zip-slip and zip-bomb protection (ratio/size limits), parser fuzzing.

### `v0.12.0` — Rich Document Previews
> Shipped; still open: verifying a checksum reads it from a paste field, not straight from the clipboard; SVG, PDF and Office previews come from the official plugin catalog (ferret-official-plugin), not the core.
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
> Shipped; still open: audio / video playback inside the previewer (videos and songs open in the default player); camera RAW decoding (HEIC / AVIF / JPEG XL work through ffmpeg).
- [x] **Video thumbnails**: first-frame via optional `ffmpeg`/`ffmpegthumbnailer`, play glyph and duration badge.
- [x] **Persistent thumbnail cache**: keyed by path+mtime+size, LRU size cap, "Clear cache" setting.
- [x] **Media metadata inspector**: EXIF (with GPS link), audio tags, video streams; copy all.
- [ ] **Audio/video playback** in the previewer (play/pause/seek).
- [x] **Image quick actions**: rotate, flip, resize, convert format, strip metadata.
- [x] **Lightbox 2.0**: arrow-key navigation through the folder, zoom/pan, fit/fill, slideshow.
- [x] **HEIC / AVIF / JPEG XL** previews and thumbnails through `ffmpeg` when those decoders are built in.
- [ ] **Camera RAW** decoding (CR2, NEF, ARW, DNG, …).
- [x] **Gallery view**: large-thumbnail masonry mode for photo folders.
- [x] **Batch image ops**: resize/convert a selection with progress.
- [x] **Animated GIF/WebP preview**.

### `v0.14.0` — Disk Usage Analyzer 2.0
> Shipped; still open: exclusions apply to usage reports, not yet to the folder-size column and map (those already stay on one drive); the folder-size index itself still walks on one thread (it reuses `folder-sizes.redb` and stops when cancelled).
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
> Shipped; still open: listing and restoring the trash is not available on macOS (the system offers no API for it); duplicates are previewed by revealing them in their folder rather than in the window itself.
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
> Shipped; still open: servers are mounted through GVFS (Linux) rather than an in-process VFS, so they need gio and are not yet available on Windows or macOS; discovery is mDNS only (no WS-Discovery); profiles are kept in settings without passwords (no OS keyring yet); reconnecting and cached listings for slow servers are still to do.
- [ ] **Remote VFS abstraction**: async trait in core, shared with archives.
- [x] **SFTP/SSH**: key, agent and password auth; known-hosts verification.
- [x] **SMB**: browse shares with credentials.
- [x] **WebDAV**: Nextcloud/ownCloud compatible.
- [x] **FTP/FTPS** (read/write).
- [ ] **Connection profiles**: saved in settings, secrets in the OS keyring.
  - [x] Profiles saved in settings and editable from My PC (passwords never stored)
- [x] **Network Locations in My PC**: profiles and discovered shares (mDNS/WS-Discovery).
- [x] **Resumable transfers in `ferret-copy`**: resume, retry, pause/resume, bandwidth limit.
  - [x] Honest speed and ETA (periodic flush, 3 s window, pauses and skips excluded)
  - [x] Redesigned copier window; hidden jobs as a bottom-left progress card
- [ ] **Offline & latency UX**: timeouts, reconnect, cached listings, progress for slow listings.
  - [x] Connection timeout (configurable) with clear error messages
- [x] **Remote previews**: ranged reads for thumbnails and text.

### `v0.17.0` — Devices, Phones & Cloud Integration
> Shipped; still open: the busy-drive check uses fuser on Linux (Windows' Restart Manager is not used yet); GVFS is supported but not KDE's KIO; Windows mapped drives, cloud sync badges and formatting or renaming volumes are still to do.
- [x] **Eject 2.0**: move tabs off an ejected mount; list processes holding the device (`lsof`/`fuser`, Restart Manager on Windows).
- [x] **Unmount network shares** from the same eject button.
- [x] **Drive health (SMART)**: `smartctl --json` when available, colored indicator with details.
- [x] **Device details**: device path, UUID/label, mount options, read-only and encryption (LUKS/BitLocker) indicators; copy buttons.
- [x] **Mount unmounted partitions** from My PC (udisks2 / diskutil / Windows).
- [x] **GVFS/KIO integration**: MTP phones, smb/sftp mounts, Google Drive via GVFS.
- [ ] **Windows network drives**: mapped drives and UNC browsing.
- [ ] **Cloud sync badges**: Dropbox, OneDrive, Nextcloud, iCloud state per file.
- [x] **Device notifications**: toast when a device is plugged in with "Open" action.
- [ ] **Format / rename volume** (guarded, platform tools).

### `v0.18.0` — Plugin Ecosystem 2.0 & Automation
> Shipped; still open: the sandbox needs Linux and bubblewrap (elsewhere plugins run unconfined, and Settings says so); the exec permission is asked for but not enforced; plugins cannot add sidebar items yet; marketplace updates, signatures and ratings are still to do (downloads are already checked against their SHA-256).
- [x] **Plugin API v2**: versioned JSON-RPC with capability negotiation.
- [x] **Context-menu actions** with file-type filters.
- [ ] **Toolbar, sidebar and My PC widgets** provided by plugins.
  - [x] Toolbar buttons (`toolbar = true`)
  - [x] My PC widgets (`widget/render`)
- [x] **Batch processor plugins** over selections with progress.
- [x] **Permissions model**: read, write, network, exec; prompt on first use; revoke in `Settings → Plugins`.
- [x] **Sandbox**: process isolation and resource limits.
- [ ] **Marketplace upgrades**: updates, signatures, ratings.
- [x] **Automation rules engine**: trigger → condition → action.
- [x] **Watch-folder rules**: auto-organize Downloads, auto-extract, with dry-run preview and logs with undo.
- [x] **Plugin SDK**: templates in Rust, Python and JS plus docs.

### `v0.19.0` — Performance, Accessibility & Multi-Window
- [ ] **Usability study pass**: scripted tasks with first-time users on each platform; fix every blocker found.
- [x] **Large-text & touch mode**: bigger hit targets, touch scrolling and long-press context menus for tablets/convertibles.
- [x] **100k+ entry virtualization**: incremental sort and render, no frame drops.
- [ ] **Async icon atlas** with LRU eviction.
- [ ] **Startup and memory budgets** enforced in CI with profiling.
- [x] **Benchmark suite** (criterion) for listing, sort, search.
- [x] **AccessKit coverage**: roles/labels for all widgets incl. My PC, treemap cells, panes.
- [x] **Keyboard-only workflows** and DnD keyboard fallback (Cut / Move here).
- [x] **High-contrast themes** (light/dark).
- [ ] **Multi-window**: new window, move tabs between windows.
- [ ] **Tab tear-off & merge**.
- [ ] **DnD parity** across Wayland, X11, Windows and macOS.

### `v0.20.0` — `1.0` Release Candidate
- [ ] **Settings profiles**: export/import the whole configuration (theme, keymap, layouts, profiles) as one file to move between machines.
- [ ] **Opt-in, privacy-first feedback**: in-app "Send feedback" that opens a prefilled GitHub issue; no telemetry by default.
- [ ] **Installer smoke tests** in CI for `.deb`, `.rpm`, `.AppImage`, `.flatpak`, NSIS, MSI, `.dmg`.
- [ ] **Code signing & notarization**: Authenticode, macOS notarization.
- [ ] **Auto-update hardening**: signature verification and rollback.
- [ ] **Settings schema versioning** with migrations and automatic backups.
- [ ] **Diagnostic bundle & crash reporter** (local, opt-in submission).
- [ ] **i18n**: Fluent-based strings, English and Spanish complete, locale switcher, pluralization and RTL.
- [ ] **Documentation site** covering every feature.
- [ ] **Security audit**: `cargo audit`/`deny`, fuzzing, threat model.
- [ ] **Performance regression gate** in CI.
- [ ] **Feature freeze & bug bash**: triage, stabilization, 1.0 release notes.
