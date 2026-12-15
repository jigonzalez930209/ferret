//! Every user action is one `Command`, reachable from menus, shortcuts and buttons.
use std::path::PathBuf;

use crisol::app::Keymap;
use crisol::egui::{Key, Modifiers};
use ferret_core::entry::SortKey;
use ferret_core::settings::ViewMode;

use crate::tab::Location;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    // Navigation
    Go(Location),
    Open(PathBuf),
    OpenSelection,
    OpenWithDefault,
    Back,
    Forward,
    Up,
    Home,
    Refresh,
    EditPath,
    Find,
    // Tabs
    NewTab,
    DuplicateTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    OpenInNewTab(PathBuf),
    OpenInNewWindow(PathBuf),
    OpenInTerminal(Option<PathBuf>),
    /// Puts text on the system clipboard (e.g. a mount point).
    CopyText(String),
    /// Safely removes a USB stick or external drive mounted at the path.
    Eject(PathBuf),
    CloseTab(usize),
    CloseCurrentTab,
    SelectTab(usize),
    // Selection
    SelectAll,
    // File operations
    NewFolder,
    NewFile,
    Rename,
    Copy,
    Cut,
    Paste,
    PasteInto(PathBuf),
    CopyTo,
    MoveTo,
    Trash,
    DeletePermanently,
    CopyPath,
    ToggleFavorite(PathBuf),
    TogglePinnedPlace(PathBuf),
    MoveFavorite {
        path: PathBuf,
        delta: isize,
    },
    MovePinnedPlace {
        path: PathBuf,
        delta: isize,
    },
    Details,
    // View
    SetView(ViewMode),
    SortBy(SortKey),
    ToggleHidden,
    TogglePreview,
    TogglePreviewLightbox,
    ToggleSidebar,
    /// Opens a disk usage map tab of this folder (`None`: the selected folder, or the
    /// current one).
    AnalyzeUsage(Option<PathBuf>),
    /// Measures the map's folder again, reading every folder.
    Rescan,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    // App
    CommandPalette,
    OpenMarketplace,
    Settings,
    CheckUpdates,
    About,
    RunPluginAction {
        plugin: String,
        action: String,
    },
    Quit,
}

/// The shortcut table, shown in Settings › Shortcuts. Longer chords come first: the
/// first match consumes the key.
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+K", "Command palette"),
    ("Ctrl+T", "New tab"),
    ("Ctrl+K / Ctrl+Shift+P", "Command palette"),
    ("Ctrl+Shift+D", "Duplicate tab"),
    ("Ctrl+Shift+T", "Reopen closed tab"),
    ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
    ("Ctrl+W", "Close tab"),
    ("Alt+1..9", "Go to tab"),
    ("Alt+Left / Alt+Right", "Back / Forward"),
    ("Alt+Up / Backspace", "Parent folder"),
    ("Alt+Home", "Home folder"),
    ("Ctrl+L", "Edit path"),
    ("Ctrl+F", "Search in this folder"),
    ("Ctrl+R", "Refresh"),
    ("Enter", "Open"),
    ("Ctrl+Enter", "Open with default application"),
    ("F4", "Open in terminal"),
    ("Ctrl+Shift+N", "New folder"),
    ("Ctrl+Alt+N", "New file"),
    ("F2", "Rename"),
    ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / Cut / Paste"),
    ("F5 / F6", "Copy to… / Move to…"),
    ("Delete", "Move to trash"),
    ("Shift+Delete", "Delete permanently"),
    ("Ctrl+A", "Select all"),
    ("Ctrl+Shift+C", "Copy path"),
    ("Alt+Enter", "Details"),
    ("Ctrl+1 / 2 / 3 / 4", "List / Grid / Columns / Disk usage map"),
    ("Ctrl+Shift+U", "Analyze disk usage in a new tab"),
    ("Ctrl+H", "Show hidden files"),
    ("Space", "Toggle previewer"),
    ("Shift+Space", "Expand preview in lightbox"),
    ("F9", "Toggle sidebar"),
    ("Ctrl++ / Ctrl+- / Ctrl+0", "Zoom in / out / reset"),
    ("Ctrl+,", "Settings"),
    ("Ctrl+Q", "Quit"),
];

/// Shortcuts that also work while a text field has focus.
pub fn global_keymap() -> Keymap<Command> {
    let ctrl = Modifiers::COMMAND;
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    let mut map = Keymap::new()
        .bind(cs, Key::T, Command::ReopenClosedTab)
        .bind(cs, Key::D, Command::DuplicateTab)
        .bind(cs, Key::Tab, Command::PrevTab)
        .bind(ctrl, Key::Tab, Command::NextTab)
        .bind(ctrl, Key::K, Command::CommandPalette)
        .bind(cs, Key::P, Command::CommandPalette)
        .bind(Modifiers::SHIFT, Key::Space, Command::TogglePreviewLightbox)
        .bind(ctrl, Key::T, Command::NewTab)
        .bind(ctrl, Key::W, Command::CloseCurrentTab)
        .bind(ctrl, Key::L, Command::EditPath)
        .bind(ctrl, Key::F, Command::Find)
        .bind(ctrl, Key::R, Command::Refresh)
        .bind(cs, Key::N, Command::NewFolder)
        .bind(Modifiers::COMMAND | Modifiers::ALT, Key::N, Command::NewFile)
        .bind(ctrl, Key::Num1, Command::SetView(ViewMode::List))
        .bind(ctrl, Key::Num2, Command::SetView(ViewMode::Grid))
        .bind(ctrl, Key::Num3, Command::SetView(ViewMode::Columns))
        .bind(ctrl, Key::Num4, Command::SetView(ViewMode::Map))
        .bind(cs, Key::U, Command::AnalyzeUsage(None))
        .bind(ctrl, Key::H, Command::ToggleHidden)
        .bind(ctrl, Key::Comma, Command::Settings)
        .bind(ctrl, Key::Q, Command::Quit)
        .bind(Modifiers::ALT, Key::ArrowLeft, Command::Back)
        .bind(Modifiers::ALT, Key::ArrowRight, Command::Forward)
        .bind(Modifiers::ALT, Key::ArrowUp, Command::Up)
        .bind(Modifiers::ALT, Key::Home, Command::Home)
        .bind(Modifiers::ALT, Key::Enter, Command::Details)
        .bind(Modifiers::NONE, Key::F4, Command::OpenInTerminal(None))
        .bind(Modifiers::NONE, Key::F9, Command::ToggleSidebar)
        // Ctrl and the key with = and + on it, whether or not Shift is held.
        .bind(ctrl, Key::Equals, Command::ZoomIn)
        .bind(ctrl, Key::Plus, Command::ZoomIn)
        .bind(cs, Key::Equals, Command::ZoomIn)
        .bind(cs, Key::Plus, Command::ZoomIn)
        .bind(ctrl, Key::Minus, Command::ZoomOut)
        .bind(ctrl, Key::Num0, Command::ZoomReset);
    let digits = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    for (i, key) in digits.into_iter().enumerate() {
        map = map.bind(Modifiers::ALT, key, Command::SelectTab(i));
    }
    map
}

/// Shortcuts on the file list only (skipped while typing).
pub fn list_keymap() -> Keymap<Command> {
    let ctrl = Modifiers::COMMAND;
    Keymap::new()
        .bind(Modifiers::COMMAND | Modifiers::SHIFT, Key::C, Command::CopyPath)
        .bind(ctrl, Key::C, Command::Copy)
        .bind(ctrl, Key::X, Command::Cut)
        .bind(ctrl, Key::V, Command::Paste)
        .bind(ctrl, Key::A, Command::SelectAll)
        .bind(ctrl, Key::Enter, Command::OpenWithDefault)
        .bind(Modifiers::SHIFT, Key::Delete, Command::DeletePermanently)
        .bind(Modifiers::NONE, Key::Delete, Command::Trash)
        .bind(Modifiers::NONE, Key::F2, Command::Rename)
        .bind(Modifiers::NONE, Key::F5, Command::CopyTo)
        .bind(Modifiers::NONE, Key::F6, Command::MoveTo)
        .bind(Modifiers::NONE, Key::Enter, Command::OpenSelection)
        .bind(Modifiers::NONE, Key::Backspace, Command::Up)
        .bind(Modifiers::NONE, Key::Space, Command::TogglePreview)
}
