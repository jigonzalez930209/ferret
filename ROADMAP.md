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

### `v0.5.0` — Theme Studio & Per-User Visual Customization
- [ ] **In-App Theme Editor**: live editor in `Settings → Themes` for background, surface, raised card, accent, border, and text colors with real-time WCAG contrast indicator.
- [ ] **Accent Color & Corner Radius Overrides**: let users pick custom accent colors and corner roundness (`Sharp`, `Rounded`, `Pill`) on top of any built-in or TOML theme.
- [ ] **Custom Font & Monospace Picker**: allow choosing UI font family, preview monospace font, and independent scaling for sidebar/list/previewer.
- [ ] **Theme Export & Share**: export/import single-file `.toml` themes directly from the UI and preview them before applying.

### `v0.6.0` — Customizable Workspace, Toolbar & Keybindings
- [ ] **Toolbar & Status Bar Customization**: toggle individual toolbar buttons (Back/Forward/Up, View Switcher, Previewer, Settings, Terminal, New Folder) and status bar segments (item count, selection size, free space, transfer progress).
- [ ] **Sidebar Section Manager**: collapse, reorder, or hide `Quick Access` / `Places`, `Starred`, and `Devices` sections; assign custom Lucide icons and accent colors to pinned folders.
- [ ] **Interactive Keybinding Editor**: view, search, rebind, and reset all global and list shortcuts in `Settings → Shortcuts` with conflict detection.
- [ ] **Per-Folder View Profiles**: remember view mode, sort key/direction, hidden-file visibility, and column widths per folder with an option to "Apply to all subfolders".

### `v0.7.0` — Dual-Pane Mode & Tab Power Features
- [ ] **Dual-Pane (Split View) Workspace**: `F3` / toolbar toggle for side-by-side independent explorer panes (`Left` / `Right`), with `Tab` to switch active pane and one-click `Copy to Other Pane` (`F5`) / `Move to Other Pane` (`F6`).
- [ ] **Cross-Pane Drag-and-Drop**: instant drag-and-drop between panes with Move/Copy modifier indicator and live target highlight.
- [ ] **Tab Enhancements**: drag-to-reorder tabs, tab color/lock ("Pin Tab"), "Close Tabs to the Right", and session restore per window.
- [ ] **Synchronized Scrolling & Compare Mode**: optional directory diff highlight (only in left, only in right, newer/different size) between the two panes.

### `v0.8.0` — Batch Rename, Quick Filters & Smart Collections
- [ ] **Interactive Batch Rename Dialog**: multi-file rename with regex/find-replace, numbering counters (`{n:03}`), case transforms, date tokens (`{mtime:YYYY-MM-DD}`), and live before/after preview table with collision detection.
- [ ] **Inline Quick Filter Bar & Saved Searches**: filter by extension, size range (`> 100 MB`), modified date (`today`, `this week`), and save queries as Smart Collections in the sidebar.
- [ ] **File Tags & Color Labels**: lightweight user-defined color tags stored in `ferret-core` metadata/xattrs, filterable and visible as subtle dots in List/Grid/Columns.

### `v0.9.0` — Archive Browsing, Creation & Extraction
- [ ] **Virtual Archive Navigation**: browse inside `.zip`, `.tar.gz`, `.tar.zst`, and `.7z` files directly as read-only folders with full preview support.
- [ ] **Integrated Archive Creation & Extraction**: `Compress to…` and `Extract Here` / `Extract to <folder>/` using background workers with progress in the transfer window.
- [ ] **Archive Drag-and-Drop**: drag files out of an archive into any folder or drag files onto an archive to extract/inspect.

### `v0.10.0` — Rich Previews, Media & Document Inspector
- [ ] **Expanded Previewer & Lightbox (`Shift+Space`)**: syntax-highlighted code with line numbers & search, Markdown/HTML rendered preview, SVG vector preview, and EXIF/audio/video metadata inspector.
- [ ] **Side-by-Side Diff Preview**: select two text/code files and press `Space` or `Alt+D` to inspect a unified/side-by-side diff in the Previewer or Lightbox.
- [ ] **Quick Actions in Previewer**: rotate/resize images, copy formatted code, open in terminal, and compute/verify SHA-256/BLAKE3 directly from the preview header.

### `v0.11.0` — Disk Usage Analyzer 2.0 & Storage Cleanup
- [ ] **Interactive Multi-Level Treemap in My PC & Map View**: zoomable breadcrumb drill-down, file-type breakdown legend (Code, Media, Archives, Binaries, Other), and largest-files top-20 table.
- [ ] **Duplicate File Finder**: background hash-verified duplicate scan (size pre-filter → partial hash → full BLAKE3) with safe batch-select rules ("Keep newest", "Keep in shortest path").
- [ ] **Safe Space Reclaim**: quick cleanup suggestions for build caches (`target/`, `node_modules/`, `__pycache__`), thumbnails, and old trash items with Trash-first deletion.

### `v0.12.0` — Remote & Network Filesystems + Cloud Mounts
- [ ] **SFTP / SSH & SMB Browser**: mount/browse remote servers from **My PC → Network Locations** with saved connection profiles and key-based auth.
- [ ] **GVFS / KIO / Windows Network Integration**: seamless discovery of mounted network shares, MTP phones, and cloud sync folders in `My PC` and sidebar `Devices`.
- [ ] **Remote-Aware Transfers**: stream copies/moves with bandwidth throttling, resume support, and pause/resume in `ferret-copy`.

### `v0.13.0` — Plugin Ecosystem 2.0 & Automation Workflows
- [ ] **Context-Menu & Toolbar Action Plugins**: allow JSON-RPC plugins to register custom context-menu actions, batch processors, and custom sidebar/My PC widgets.
- [ ] **Built-in Automation Rules**: "Watch Folder" / "Auto-Organize" rules (e.g., move `.pdf` older than 7 days, auto-extract downloads) with dry-run preview.
- [ ] **Plugin Sandbox & Permissions UI**: explicit per-plugin capability grants (read-only, write, network, external process) visible in `Settings → Plugins`.

### `v0.14.0` — Performance, Accessibility & Multi-Window Polish
- [ ] **100k+ Entry Virtualization & Async Icon Atlas**: sub-millisecond scrolling and zero frame drops in massive folders via incremental sorting and LRU thumbnail/icon eviction.
- [ ] **Full Screen Reader & Keyboard Accessibility**: complete `AccessKit` roles/labels across My PC cards, Treemap cells, Dual-Pane headers, and Drag-and-Drop keyboard fallback (`Cut`/`Move here`).
- [ ] **Wayland, X11, Windows & macOS DnD Parity**: unified native drag-and-drop polish across all platforms, including multi-window tab tear-off and merge.

### `v0.15.0` — `1.0` Release Candidate Readiness & Packaging Audit
- [ ] **Automated Cross-Platform Release Verification**: end-to-end smoke tests for Linux (`.deb`, `.rpm`, `.AppImage`, `.flatpak`), Windows (NSIS + MSI install/uninstall/shortcut/Wgpu frame checks), and macOS (`.dmg` notarization/signing checks).
- [ ] **Crash-Safe Settings & State Migrations**: schema versioning, automatic backups of `settings.toml` and `folder-sizes.redb`, and one-click diagnostic bundle export.
- [ ] **Complete Localization (i18n) Framework**: extract all UI strings with community-ready translations (English, Spanish, and extensible locale files) selectable in `Settings → General`.
