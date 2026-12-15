# Ferret Development Strategy & Roadmap (`v0.4.0` – `v0.15.0`)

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
  - [ ] Navigate open tabs away from an ejected mount
  - [ ] Detect busy files and list the processes holding the device (`lsof`/`fuser`)
- [ ] **Toolbar Density Margins**: apply the density factor to toolbar, breadcrumb and tab-strip paddings.
  - [ ] Scale toolbar button height and spacing
  - [ ] Scale breadcrumb segment padding
  - [ ] Scale tab height in the tab strip
  - [ ] Snapshot test per density preset
- [ ] **Columns View Density & Pills**: bring the List selection pill, hover fade and density to Miller columns.
  - [ ] Selection pill + accent bar in `column_row`
  - [ ] Animated hover respecting `reduced_motion`
  - [ ] Chevron alignment at every density
- [ ] **Video Thumbnails**: first-frame thumbnails for common video formats in Grid view.
  - [ ] Optional `ffmpegthumbnailer`/`ffmpeg` backend in a background worker
  - [ ] Play-glyph overlay and duration badge
  - [ ] Cache thumbnails on disk under the XDG cache dir
  - [ ] Graceful fallback to the file icon when no backend exists
- [ ] **Thumbnail Cache & Eviction**: persistent, size-bounded thumbnail cache.
  - [ ] Key by path + mtime + size
  - [ ] LRU eviction with a configurable size cap
  - [ ] `Settings → Advanced → Clear thumbnail cache`
- [ ] **Drive Health (SMART) Badge**: optional health indicator on My PC drive cards.
  - [ ] Read SMART status via `smartctl --json` when available
  - [ ] Green / amber / red dot with tooltip details
  - [ ] Hide silently when unsupported or unprivileged
- [ ] **Device Details Panel Polish**: richer details for a selected drive.
  - [ ] Device path, file system, mount options, UUID/label
  - [ ] Copy buttons for each value
  - [ ] Read-only / encrypted (LUKS/BitLocker) indicators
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

### `v0.5.0` — Theme Studio & Per-User Visual Customization
- [ ] **In-App Theme Editor**: live editor in `Settings → Themes` for background, surface, raised card, accent, border, and text colors with real-time WCAG contrast indicator.
- [ ] **Accent Color & Corner Radius Overrides**: let users pick custom accent colors and corner roundness (`Sharp`, `Rounded`, `Pill`) on top of any built-in or TOML theme.
- [ ] **Custom Font & Monospace Picker**: allow choosing UI font family, preview monospace font, and independent scaling for sidebar/list/previewer.
- [ ] **Theme Export & Share**: export/import single-file `.toml` themes directly from the UI and preview them before applying.

#### Expanded tasks
- [ ] **Theme Data Model**: a serializable theme struct in `ferret-core` covering every color token.
  - [ ] Token list: background, surface, raised, border, text, muted, accent, selection, hover, focus, danger, success, warning
  - [ ] Versioned TOML schema with defaults for missing keys
  - [ ] Validation with user-friendly errors
- [ ] **Live Color Pickers**: editable swatches with instant preview.
  - [ ] HSV/hex picker per token
  - [ ] Eyedropper from the current window (where supported)
  - [ ] Undo/redo stack for edits
- [ ] **WCAG Contrast Checker**: real-time contrast ratios for text/background pairs.
  - [ ] AA/AAA badges per pair
  - [ ] Auto-fix suggestion that nudges lightness
  - [ ] Warning before saving a failing theme
- [ ] **Theme Preview Canvas**: mini mock explorer showing list, sidebar, toolbar and dialogs with the draft theme.
  - [ ] Side-by-side light/dark preview
  - [ ] Toggle between draft and current theme
- [ ] **Corner Radius Presets**: `Sharp`, `Rounded`, `Pill` applied through crisol style.
  - [ ] Separate control vs container radius
  - [ ] Persist in settings
  - [ ] Snapshot tests
- [ ] **Elevation & Shadow Controls**: slider for shadow strength and a flat mode.
  - [ ] Feed `paint_card_shadow` from settings
  - [ ] Flat mode removes shadows for low-end GPUs
- [ ] **Font Family Picker**: choose UI and monospace fonts from system fonts.
  - [ ] Enumerate system fonts (fontdb)
  - [ ] Fallback chain for CJK/emoji
  - [ ] Live reload of egui font definitions
- [ ] **Per-Area Text Scaling**: independent scaling for sidebar, list and previewer.
  - [ ] Three sliders in Appearance
  - [ ] Respect global text size as a base
- [ ] **Icon Pack & Style**: switch between icon styles (Lucide outline, filled, colorful file icons).
  - [ ] Icon pack trait and registry
  - [ ] Per-extension color mapping
  - [ ] Monochrome mode
- [ ] **Theme Import/Export**: single-file `.toml` share flow.
  - [ ] Export current/draft theme
  - [ ] Import with preview-before-apply
  - [ ] Drag a `.toml` theme onto the window to install
- [ ] **Theme Gallery**: browse built-in and user themes as cards.
  - [ ] Rename, duplicate, delete user themes
  - [ ] Mark favorites; quick switch from title bar
- [ ] **Follow System Accent**: use the OS accent color when available.
  - [ ] Linux portal `org.freedesktop.appearance.accent-color`
  - [ ] Windows `DwmGetColorizationColor`
  - [ ] macOS `NSColor.controlAccentColor`
- [ ] **Schedule Light/Dark**: switch theme at sunset/sunrise or fixed times.
  - [ ] Time-based scheduler
  - [ ] Smooth cross-fade respecting reduced motion

### `v0.6.0` — Customizable Workspace, Toolbar & Keybindings
- [ ] **Toolbar & Status Bar Customization**: toggle individual toolbar buttons (Back/Forward/Up, View Switcher, Previewer, Settings, Terminal, New Folder) and status bar segments (item count, selection size, free space, transfer progress).
- [ ] **Sidebar Section Manager**: collapse, reorder, or hide `Quick Access` / `Places`, `Starred`, and `Devices` sections; assign custom Lucide icons and accent colors to pinned folders.
- [ ] **Interactive Keybinding Editor**: view, search, rebind, and reset all global and list shortcuts in `Settings → Shortcuts` with conflict detection.
- [ ] **Per-Folder View Profiles**: remember view mode, sort key/direction, hidden-file visibility, and column widths per folder with an option to "Apply to all subfolders".

#### Expanded tasks
- [ ] **Toolbar Model**: declarative list of toolbar items persisted in settings.
  - [ ] Item ids, order and visibility
  - [ ] Separator and flexible spacer items
  - [ ] Migration from the fixed toolbar
- [ ] **Toolbar Customize Mode**: drag-and-drop editor for toolbar items.
  - [ ] Palette of available items
  - [ ] Reset to default
  - [ ] Icon-only / icon+label modes
- [ ] **Status Bar Widgets**: toggleable status segments.
  - [ ] Item count, selection size, free space, transfer progress
  - [ ] Git branch for repositories
  - [ ] Click actions per widget
- [ ] **Sidebar Section Manager**: reorder, collapse and hide sections.
  - [ ] Persist collapsed state
  - [ ] Section drag handles
  - [ ] Hide empty sections automatically
- [ ] **Custom Icons & Colors for Pinned Folders**: Lucide icon picker and color tag per pinned place.
  - [ ] Searchable icon grid
  - [ ] Color swatches from the theme palette
- [ ] **Keybinding Registry**: single source of truth for all shortcuts.
  - [ ] Context scopes (global, list, preview, dialog)
  - [ ] Serialize to `keybindings.toml`
- [ ] **Keybinding Editor UI**: `Settings → Shortcuts` with search and rebinding.
  - [ ] Capture-key widget
  - [ ] Conflict detection and resolution prompt
  - [ ] Reset single / reset all
- [ ] **Keymap Presets**: preset keymaps.
  - [ ] Default, Windows Explorer, macOS Finder, Vim-style (`hjkl`)
  - [ ] Import/export keymap
- [ ] **Per-Folder View Profiles**: remember view, sort, hidden files and column widths per folder.
  - [ ] Storage keyed by canonical path
  - [ ] `Apply to all subfolders` action
  - [ ] Forget profile / reset to defaults
- [ ] **Workspace Layouts**: save and recall pane/panel arrangements.
  - [ ] Layouts: single, previewer, inspector, dual (prep for v0.7.0)
  - [ ] Quick switch from View menu
- [ ] **Command Palette**: `Ctrl+Shift+P` fuzzy palette for every command.
  - [ ] Fuzzy matcher
  - [ ] Shows bound shortcut
  - [ ] Recent commands first
- [ ] **Settings Search**: search box across all settings pages.
  - [ ] Index of setting labels and keywords
  - [ ] Highlight and scroll to match

### `v0.7.0` — Dual-Pane Mode & Tab Power Features
- [ ] **Dual-Pane (Split View) Workspace**: `F3` / toolbar toggle for side-by-side independent explorer panes (`Left` / `Right`), with `Tab` to switch active pane and one-click `Copy to Other Pane` (`F5`) / `Move to Other Pane` (`F6`).
- [ ] **Cross-Pane Drag-and-Drop**: instant drag-and-drop between panes with Move/Copy modifier indicator and live target highlight.
- [ ] **Tab Enhancements**: drag-to-reorder tabs, tab color/lock ("Pin Tab"), "Close Tabs to the Right", and session restore per window.
- [ ] **Synchronized Scrolling & Compare Mode**: optional directory diff highlight (only in left, only in right, newer/different size) between the two panes.

#### Expanded tasks
- [ ] **Pane Abstraction**: refactor `App` so each pane owns tabs, selection and history.
  - [ ] `Pane` struct with its own tab list
  - [ ] Active pane tracking
  - [ ] Unit tests for pane switching
- [ ] **Dual-Pane Layout**: `F3` toggle with resizable splitter.
  - [ ] Horizontal and vertical split
  - [ ] Persist split ratio
  - [ ] Active pane highlight
- [ ] **Copy/Move to Other Pane**: `F5`/`F6` operations.
  - [ ] Confirmation dialog with destination preview
  - [ ] Hook into `ferret-copy` transfer window
- [ ] **Cross-Pane Drag-and-Drop**: drag between panes with live target highlight.
  - [ ] Move/Copy/Link modifier indicator
  - [ ] Drop on pane background, folders and breadcrumb
- [ ] **Tab Drag-to-Reorder**: reorder tabs in the strip.
  - [ ] Insertion marker
  - [ ] Move tab to the other pane
- [ ] **Pinned & Colored Tabs**: pin tab and color label.
  - [ ] Pinned tabs shrink to icon
  - [ ] Pinned tabs cannot be closed by `Ctrl+W`
- [ ] **Tab Context Actions**: close others, close to the right, duplicate, reopen closed (`Ctrl+Shift+T`).
  - [ ] Closed-tab history stack
- [ ] **Session Restore**: restore panes, tabs, scroll and selection on start.
  - [ ] Per-window session file
  - [ ] Recovery after crash
- [ ] **Directory Compare Mode**: diff two panes.
  - [ ] Only-left / only-right / newer / different size highlights
  - [ ] Compare by size+mtime or hash
  - [ ] Sync actions (copy missing → other side)
- [ ] **Synchronized Scrolling & Navigation**: lock panes to scroll and navigate together.
  - [ ] Relative path navigation in both panes
- [ ] **Pane Swap & Mirror**: swap panes (`Ctrl+U`) and open same folder in other pane.
- [ ] **Dual-Pane Tests**: kittest coverage for every pane workflow.
  - [ ] F5/F6, Tab switching, DnD, compare mode

### `v0.8.0` — Batch Rename, Quick Filters & Smart Collections
- [ ] **Interactive Batch Rename Dialog**: multi-file rename with regex/find-replace, numbering counters (`{n:03}`), case transforms, date tokens (`{mtime:YYYY-MM-DD}`), and live before/after preview table with collision detection.
- [ ] **Inline Quick Filter Bar & Saved Searches**: filter by extension, size range (`> 100 MB`), modified date (`today`, `this week`), and save queries as Smart Collections in the sidebar.
- [ ] **File Tags & Color Labels**: lightweight user-defined color tags stored in `ferret-core` metadata/xattrs, filterable and visible as subtle dots in List/Grid/Columns.

#### Expanded tasks
- [ ] **Rename Engine in Core**: pure `ferret-core::rename` module.
  - [ ] Token parser (`{name}`, `{ext}`, `{n:03}`, `{mtime:...}`, `{exif:...}`)
  - [ ] Regex find/replace
  - [ ] Collision and invalid-character detection
  - [ ] Property tests
- [ ] **Batch Rename Dialog**: live before/after table.
  - [ ] Rule stack (add/remove/reorder rules)
  - [ ] Error highlighting per row
  - [ ] Undo whole batch
- [ ] **Case & Transliteration Transforms**: upper/lower/title/camel/snake/kebab, strip accents.
- [ ] **Rename Presets**: save and reuse rule stacks.
- [ ] **Quick Filter Bar**: `Ctrl+F` inline filter.
  - [ ] Query syntax: `ext:`, `size:>100MB`, `modified:today`, `kind:image`
  - [ ] Chips for active filters
  - [ ] Instant filtering on visible list
- [ ] **Recursive Search Upgrades**: filter syntax in recursive search.
  - [ ] Content search (grep) option
  - [ ] Respect `.gitignore` toggle
- [ ] **Smart Collections**: saved searches in the sidebar.
  - [ ] Live refresh
  - [ ] Edit / rename / delete collections
- [ ] **Tags & Color Labels Storage**: xattrs with sidecar DB fallback.
  - [ ] `user.xdg.tags` on Linux, Finder tags on macOS, ADS/DB on Windows
  - [ ] Tag sync on move/rename
- [ ] **Tags UI**: assign tags from context menu and shortcut keys `1-7`.
  - [ ] Dots in List/Grid/Columns
  - [ ] Tags section in sidebar
  - [ ] Filter by tag
- [ ] **Recent Files & Frequent Folders**: tracked history in sidebar.
  - [ ] Privacy toggle and clear history
- [ ] **Bulk Attribute Editor**: change permissions/mtime for many files.
- [ ] **Undo Journal**: undo for rename, move, tag, delete-to-trash.
  - [ ] `Ctrl+Z` / `Ctrl+Shift+Z`
  - [ ] History panel

### `v0.9.0` — Archive Browsing, Creation & Extraction
- [ ] **Virtual Archive Navigation**: browse inside `.zip`, `.tar.gz`, `.tar.zst`, and `.7z` files directly as read-only folders with full preview support.
- [ ] **Integrated Archive Creation & Extraction**: `Compress to…` and `Extract Here` / `Extract to <folder>/` using background workers with progress in the transfer window.
- [ ] **Archive Drag-and-Drop**: drag files out of an archive into any folder or drag files onto an archive to extract/inspect.

#### Expanded tasks
- [ ] **Archive VFS Layer**: `Location::Archive` virtual filesystem in core.
  - [ ] Trait-based backends
  - [ ] Lazy index of entries
  - [ ] Nested archives
- [ ] **ZIP Backend**: read/write ZIP (incl. ZIP64, AES detection).
- [ ] **TAR Family Backend**: `.tar`, `.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2`.
- [ ] **7z & RAR Read Support**: read-only via pure-Rust or optional system binaries.
- [ ] **Preview Inside Archives**: stream entries into the previewer without full extraction.
  - [ ] Temp extraction with cleanup
- [ ] **Extract Here / Extract To**: background extraction with progress.
  - [ ] Smart folder creation (avoid tarbombs)
  - [ ] Conflict policy reuse from copier
- [ ] **Compress To… Dialog**: choose format, level, name.
  - [ ] Exclude patterns
  - [ ] Split volumes (optional)
- [ ] **Password-Protected Archives**: prompt for password, remember for session.
- [ ] **Archive Drag-and-Drop**: drag out of archives and drop to add files.
- [ ] **Archive Integrity Test**: `Test archive` action with report.
- [ ] **Security Hardening**: path traversal (zip-slip) and zip-bomb protection.
  - [ ] Max ratio and size limits
  - [ ] Fuzz tests for parsers

### `v0.10.0` — Rich Previews, Media & Document Inspector
- [ ] **Expanded Previewer & Lightbox (`Shift+Space`)**: syntax-highlighted code with line numbers & search, Markdown/HTML rendered preview, SVG vector preview, and EXIF/audio/video metadata inspector.
- [ ] **Side-by-Side Diff Preview**: select two text/code files and press `Space` or `Alt+D` to inspect a unified/side-by-side diff in the Previewer or Lightbox.
- [ ] **Quick Actions in Previewer**: rotate/resize images, copy formatted code, open in terminal, and compute/verify SHA-256/BLAKE3 directly from the preview header.

#### Expanded tasks
- [ ] **Syntax Highlighting**: code preview with line numbers.
  - [ ] `syntect` grammars loaded lazily
  - [ ] Theme-matched highlighting
- [ ] **In-Preview Search**: `Ctrl+F` inside text previews with match navigation.
- [ ] **Markdown & HTML Rendering**: rendered preview with toggle to source.
- [ ] **SVG Preview**: vector rendering via `resvg`.
- [ ] **PDF Preview**: first pages rendering (optional backend).
- [ ] **Media Metadata Inspector**: EXIF, audio tags, video streams.
  - [ ] GPS map link
  - [ ] Copy all metadata
- [ ] **Audio/Video Playback**: basic play/pause preview for media.
- [ ] **Diff Preview**: unified and side-by-side diff of two files.
  - [ ] `Alt+D` shortcut
  - [ ] Word-level highlighting
- [ ] **Hex Viewer**: binary preview with offset/ASCII columns.
- [ ] **Image Quick Actions**: rotate, flip, resize, convert format.
- [ ] **Checksum Actions in Header**: SHA-256/BLAKE3 compute and verify against clipboard.
- [ ] **Lightbox Navigation**: arrow keys through folder, zoom/pan, slideshow.

### `v0.11.0` — Disk Usage Analyzer 2.0 & Storage Cleanup
- [ ] **Interactive Multi-Level Treemap in My PC & Map View**: zoomable breadcrumb drill-down, file-type breakdown legend (Code, Media, Archives, Binaries, Other), and largest-files top-20 table.
- [ ] **Duplicate File Finder**: background hash-verified duplicate scan (size pre-filter → partial hash → full BLAKE3) with safe batch-select rules ("Keep newest", "Keep in shortest path").
- [ ] **Safe Space Reclaim**: quick cleanup suggestions for build caches (`target/`, `node_modules/`, `__pycache__`), thumbnails, and old trash items with Trash-first deletion.

#### Expanded tasks
- [ ] **Treemap Drill-Down**: click to zoom with breadcrumb.
  - [ ] Animated zoom transition
  - [ ] Back/up within the map
- [ ] **File-Type Breakdown**: legend by category with toggles.
- [ ] **Largest Files Table**: top-20 files with reveal/delete actions.
- [ ] **Incremental Rescan**: watch-based updates instead of full rescans.
- [ ] **Duplicate Finder Engine**: size → partial hash → full BLAKE3 pipeline.
  - [ ] Hardlink awareness
  - [ ] Cancelable background worker
- [ ] **Duplicate Review UI**: grouped results with selection rules.
  - [ ] Keep newest/oldest/shortest path
  - [ ] Replace with hardlinks option
- [ ] **Cleanup Suggestions**: detect `target/`, `node_modules/`, `__pycache__`, caches.
  - [ ] Reclaimable size estimate
  - [ ] Trash-first deletion
- [ ] **Old Trash & Thumbnails Cleanup**: empty items older than N days.
- [ ] **Large & Old Files Report**: files not accessed in N months.
- [ ] **Export Reports**: CSV/JSON export of scans.
- [ ] **Scan Exclusions**: ignore paths and mounts.

### `v0.12.0` — Remote & Network Filesystems + Cloud Mounts
- [ ] **SFTP / SSH & SMB Browser**: mount/browse remote servers from **My PC → Network Locations** with saved connection profiles and key-based auth.
- [ ] **GVFS / KIO / Windows Network Integration**: seamless discovery of mounted network shares, MTP phones, and cloud sync folders in `My PC` and sidebar `Devices`.
- [ ] **Remote-Aware Transfers**: stream copies/moves with bandwidth throttling, resume support, and pause/resume in `ferret-copy`.

#### Expanded tasks
- [ ] **Remote Location Abstraction**: async remote VFS trait in core.
- [ ] **SFTP Backend**: key/agent/password auth via `russh`.
  - [ ] Known-hosts verification
- [ ] **SMB Backend**: browse shares with credentials.
- [ ] **WebDAV Backend**: Nextcloud/ownCloud compatible.
- [ ] **Connection Profiles**: saved connections with secrets in OS keyring.
- [ ] **Network Locations in My PC**: section listing profiles and discovered shares.
- [ ] **GVFS/KIO Integration**: detect mounted MTP, smb, sftp, cloud folders.
- [ ] **Windows Network Drives**: mapped drives and UNC browsing.
- [ ] **Remote-Aware Transfers**: resume, retry and throttling in `ferret-copy`.
  - [ ] Pause/resume
  - [ ] Bandwidth limit setting
- [ ] **Offline & Latency UX**: timeouts, reconnect, cached listings.
- [ ] **Cloud Sync Badges**: show sync state for Dropbox/OneDrive/Nextcloud folders.

### `v0.13.0` — Plugin Ecosystem 2.0 & Automation Workflows
- [ ] **Context-Menu & Toolbar Action Plugins**: allow JSON-RPC plugins to register custom context-menu actions, batch processors, and custom sidebar/My PC widgets.
- [ ] **Built-in Automation Rules**: "Watch Folder" / "Auto-Organize" rules (e.g., move `.pdf` older than 7 days, auto-extract downloads) with dry-run preview.
- [ ] **Plugin Sandbox & Permissions UI**: explicit per-plugin capability grants (read-only, write, network, external process) visible in `Settings → Plugins`.

#### Expanded tasks
- [ ] **Plugin API v2**: versioned JSON-RPC protocol with capabilities.
- [ ] **Context-Menu Actions**: plugins register menu items with file-type filters.
- [ ] **Toolbar & Sidebar Widgets**: plugin-provided buttons and panels.
- [ ] **Batch Processor Plugins**: run plugins over selections with progress.
- [ ] **Permissions Model**: read, write, network, exec grants.
  - [ ] Prompt on first use
  - [ ] Revoke in Settings → Plugins
- [ ] **Plugin Sandbox**: process isolation and resource limits.
- [ ] **Marketplace Upgrades**: ratings, updates, signatures.
- [ ] **Automation Rules Engine**: trigger → condition → action rules.
- [ ] **Watch Folder Rules**: auto-organize downloads, auto-extract.
- [ ] **Dry-Run Preview**: show what rules would do before enabling.
- [ ] **Rule Logs**: history of executed actions with undo.
- [ ] **Plugin SDK & Docs**: templates in Rust, Python and JS.

### `v0.14.0` — Performance, Accessibility & Multi-Window Polish
- [ ] **100k+ Entry Virtualization & Async Icon Atlas**: sub-millisecond scrolling and zero frame drops in massive folders via incremental sorting and LRU thumbnail/icon eviction.
- [ ] **Full Screen Reader & Keyboard Accessibility**: complete `AccessKit` roles/labels across My PC cards, Treemap cells, Dual-Pane headers, and Drag-and-Drop keyboard fallback (`Cut`/`Move here`).
- [ ] **Wayland, X11, Windows & macOS DnD Parity**: unified native drag-and-drop polish across all platforms, including multi-window tab tear-off and merge.

#### Expanded tasks
- [ ] **100k+ Entry Virtualization**: incremental sort and render.
- [ ] **Async Icon Atlas**: LRU icon/thumbnail eviction.
- [ ] **Startup Time Budget**: cold start under target with profiling in CI.
- [ ] **Memory Budget**: cap caches and measure in tests.
- [ ] **AccessKit Coverage**: roles and labels for all widgets.
- [ ] **Keyboard-Only Workflows**: every action reachable without mouse.
- [ ] **High-Contrast Themes**: built-in high-contrast light/dark.
- [ ] **Multi-Window Support**: new window, move tabs between windows.
- [ ] **Tab Tear-Off & Merge**: drag a tab out to a new window.
- [ ] **DnD Parity**: consistent native DnD on Wayland, X11, Windows, macOS.
- [ ] **Benchmark Suite**: criterion benches for listing, sort, search.

### `v0.15.0` — `1.0` Release Candidate Readiness & Packaging Audit
- [ ] **Automated Cross-Platform Release Verification**: end-to-end smoke tests for Linux (`.deb`, `.rpm`, `.AppImage`, `.flatpak`), Windows (NSIS + MSI install/uninstall/shortcut/Wgpu frame checks), and macOS (`.dmg` notarization/signing checks).
- [ ] **Crash-Safe Settings & State Migrations**: schema versioning, automatic backups of `settings.toml` and `folder-sizes.redb`, and one-click diagnostic bundle export.
- [ ] **Complete Localization (i18n) Framework**: extract all UI strings with community-ready translations (English, Spanish, and extensible locale files) selectable in `Settings → General`.

#### Expanded tasks
- [ ] **Installer Smoke Tests**: CI install/uninstall checks per package format.
- [ ] **Code Signing & Notarization**: Windows Authenticode, macOS notarization.
- [ ] **Auto-Update Hardening**: signature verification and rollback.
- [ ] **Settings Schema Versioning**: migrations with backups.
- [ ] **Diagnostic Bundle**: one-click export of logs and config.
- [ ] **Crash Reporter**: local crash dumps with opt-in submission.
- [ ] **i18n Framework**: Fluent-based string extraction.
  - [ ] English and Spanish complete
  - [ ] Locale switcher
- [ ] **RTL & Pluralization**: layout and grammar support.
- [ ] **Documentation Site**: user guide covering every feature.
- [ ] **Security Audit**: `cargo audit`/`deny`, fuzzing, threat model.
- [ ] **Performance Regression Gate**: CI fails on benchmark regressions.
- [ ] **1.0 Feature Freeze & Bug Bash**: triage, stabilization, release notes.
