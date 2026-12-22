//! Every user action is one `Command`, reachable from menus, shortcuts and buttons.
use std::collections::BTreeMap;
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
    /// Extract the selected archives (or the selection inside one) next to it.
    ExtractHere,
    /// Extract into a folder typed by the user.
    ExtractTo,
    /// Pack the selection into a new archive.
    CompressTo,
    /// Read every entry of the selected archives to find damage.
    TestArchive,
    /// Line diff of the two selected files.
    CompareFiles,
    /// Rotate / flip / strip metadata of the selected images.
    ImageOp(ferret_core::image_ops::ImageOp),
    ResizeImages,
    ConvertImages,
    /// Large thumbnails in Grid view.
    ToggleGallery,
    /// The Map view's usage report of the current folder.
    UsageReport,
    /// The Connect to Server dialog, empty or on a saved profile.
    ConnectServer(Option<usize>),
    /// Connects a saved profile (asking for a password only if the server wants one).
    ConnectProfile(usize),
    /// Opens the dialog on a server found on the network.
    ConnectDiscovered(String),
    /// Mounts a phone, camera or cloud drive (address, name) and opens it.
    OpenDevice(String, String),
    /// Disconnects the server at this address.
    DisconnectServer(String),
    RemoveProfile(usize),
    /// The Automation Rules window.
    AutomationRules,
    /// The Clean Up window on one of its tabs.
    Cleanup(crate::cleanup_ui::CleanupTab),
    CloseTab(usize),
    CloseCurrentTab,
    /// Pins or unpins the current tab.
    TogglePinTab,
    CloseOtherTabs,
    CloseTabsToRight,
    MoveTabLeft,
    MoveTabRight,
    MoveTab(usize, usize),
    TogglePinTabAt(usize),
    TearOffTab(usize),
    /// Let go outside the window: another window may take it.
    OfferTab(usize),
    /// Selects what differs from the next tab's folder.
    CompareWithNextTab,
    SelectTab(usize),
    // Selection
    SelectAll,
    // File operations
    NewFolder,
    NewFile,
    Rename,
    /// Opens the batch rename dialog for the selection.
    BatchRename,
    Undo,
    Redo,
    /// The Undo button of a toast: takes back this step if it is still the last one.
    UndoStep(Box<ferret_core::undo::Step>),
    UndoHistory,
    UpdatePlugins,
    /// Permissions, owner and dates of the selected files.
    Attributes,
    /// Forgets the files opened and folders visited.
    ClearHistory,
    /// Goes to the item's folder and selects it.
    Reveal(PathBuf),
    RevealInNewTab(PathBuf),
    /// Sets (or with `None` clears) the color label of the selection.
    SetLabel(Option<String>),
    /// Saves the filter text as a smart collection in the sidebar.
    SaveFilterAsCollection,
    RunCollection(usize),
    RemoveCollection(usize),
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
    /// The current folder's view applies to every subfolder without its own.
    ApplyViewToSubfolders,
    SortBy(SortKey),
    ToggleHidden,
    TogglePreview,
    TogglePreviewLightbox,
    ToggleSidebar,
    /// Shows or hides the second folder pane (`F3`).
    ToggleSplit,
    /// The two folders of a split change sides.
    SwapPanes,
    OpenInOtherPane(PathBuf),
    MoveTabToOtherPane(usize),
    /// Both panes navigate and scroll together.
    ToggleSyncPanes,
    /// Copies to the other pane what is missing or older there, after a preview.
    SyncToOther,
    /// Color label of a tab.
    SetTabColor(usize, Option<String>),
    /// The current folder keeps its own order, or goes back to the general one.
    ToggleFolderSort,
    /// Drops the view, order and column widths of the current folder.
    ForgetFolder,
    /// The other pane becomes the one that receives keys and the toolbar.
    FocusOtherPane,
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
    CustomizeToolbar,
    ToggleFoldersFirst,
    ResetColumns,
    /// Folds or unfolds a sidebar section.
    ToggleSection(&'static str),
    MoveSection {
        id: &'static str,
        delta: i32,
    },
    /// Shows or hides a sidebar section or a part of the status bar.
    ToggleSidebarSection(&'static str),
    ToggleStatusItem(&'static str),
    /// Chooses the icon and color of a folder of the sidebar.
    PlaceIcon(PathBuf),
    ApplyWorkspace(Box<ferret_core::settings::Workspace>),
    SaveWorkspace,
    Welcome,
    Guide,
    WhatsNew,
    Feedback,
    Diagnostics,
    ExportSettings,
    ImportSettings,
    ExportKeys,
    ImportKeys,
    /// Every shortcut on one screen (`?`).
    CheatSheet,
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
    ("F3", "Split into two folders"),
    ("F8", "Use the other folder"),
    ("Ctrl++ / Ctrl+- / Ctrl+0", "Zoom in / out / reset"),
    ("Ctrl+,", "Settings"),
    ("Ctrl+Q", "Quit"),
];

/// Where a shortcut is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Works everywhere, even while a text field has focus.
    Global,
    /// Only on the file list (skipped while typing).
    List,
}

/// One rebindable shortcut.
#[derive(Clone, Debug)]
pub struct Binding {
    /// Stable id stored in `keybindings` settings.
    pub id: &'static str,
    pub label: &'static str,
    pub scope: Scope,
    pub mods: Modifiers,
    pub key: Key,
    pub command: Command,
    /// Extra default keys of the same action; not shown or rebindable on their own.
    pub alias: bool,
}

fn b(id: &'static str, label: &'static str, scope: Scope, mods: Modifiers, key: Key, command: Command) -> Binding {
    Binding {
        id,
        label,
        scope,
        mods,
        key,
        command,
        alias: false,
    }
}

/// Every shortcut with its default key. Longer chords come first: the first match
/// consumes the key.
pub fn bindings() -> Vec<Binding> {
    use Scope::{Global as G, List as L};
    let ctrl = Modifiers::COMMAND;
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    let ca = Modifiers::COMMAND | Modifiers::ALT;
    let alt = Modifiers::ALT;
    let none = Modifiers::NONE;
    let mut v = vec![
        b(
            "reopen_tab",
            "Reopen closed tab",
            G,
            cs,
            Key::T,
            Command::ReopenClosedTab,
        ),
        b("compare", "Compare two files", G, alt, Key::D, Command::CompareFiles),
        b("duplicate_tab", "Duplicate tab", G, cs, Key::D, Command::DuplicateTab),
        b("prev_tab", "Previous tab", G, cs, Key::Tab, Command::PrevTab),
        b("next_tab", "Next tab", G, ctrl, Key::Tab, Command::NextTab),
        b("palette", "Command palette", G, ctrl, Key::K, Command::CommandPalette),
        b(
            "palette_alt",
            "Command palette (alternate key)",
            G,
            cs,
            Key::P,
            Command::CommandPalette,
        ),
        b(
            "lightbox",
            "Expand preview in lightbox",
            G,
            Modifiers::SHIFT,
            Key::Space,
            Command::TogglePreviewLightbox,
        ),
        b("new_tab", "New tab", G, ctrl, Key::T, Command::NewTab),
        b("pin_tab", "Pin / unpin tab", G, ctrl, Key::P, Command::TogglePinTab),
        b("tab_left", "Move tab left", G, cs, Key::PageUp, Command::MoveTabLeft),
        b(
            "tab_right",
            "Move tab right",
            G,
            cs,
            Key::PageDown,
            Command::MoveTabRight,
        ),
        b("close_tab", "Close tab", G, ctrl, Key::W, Command::CloseCurrentTab),
        b("edit_path", "Edit path", G, ctrl, Key::L, Command::EditPath),
        b("find", "Search in this folder", G, ctrl, Key::F, Command::Find),
        b("refresh", "Refresh", G, ctrl, Key::R, Command::Refresh),
        b("new_folder", "New folder", G, cs, Key::N, Command::NewFolder),
        b("new_file", "New file", G, ca, Key::N, Command::NewFile),
        b(
            "view_list",
            "List view",
            G,
            ctrl,
            Key::Num1,
            Command::SetView(ViewMode::List),
        ),
        b(
            "view_grid",
            "Grid view",
            G,
            ctrl,
            Key::Num2,
            Command::SetView(ViewMode::Grid),
        ),
        b(
            "view_columns",
            "Columns view",
            G,
            ctrl,
            Key::Num3,
            Command::SetView(ViewMode::Columns),
        ),
        b(
            "view_map",
            "Disk usage map",
            G,
            ctrl,
            Key::Num4,
            Command::SetView(ViewMode::Map),
        ),
        b(
            "analyze",
            "Analyze disk usage in a new tab",
            G,
            cs,
            Key::U,
            Command::AnalyzeUsage(None),
        ),
        b("hidden", "Show hidden files", G, ctrl, Key::H, Command::ToggleHidden),
        b("settings", "Settings", G, ctrl, Key::Comma, Command::Settings),
        b("quit", "Quit", G, ctrl, Key::Q, Command::Quit),
        b("back", "Back", G, alt, Key::ArrowLeft, Command::Back),
        b("forward", "Forward", G, alt, Key::ArrowRight, Command::Forward),
        b("up", "Parent folder", G, alt, Key::ArrowUp, Command::Up),
        b("home", "Home folder", G, alt, Key::Home, Command::Home),
        b("details", "Details", G, alt, Key::Enter, Command::Details),
        b(
            "terminal",
            "Open in terminal",
            G,
            none,
            Key::F4,
            Command::OpenInTerminal(None),
        ),
        b("sidebar", "Toggle sidebar", G, none, Key::F9, Command::ToggleSidebar),
        b(
            "split",
            "Split into two folders",
            G,
            none,
            Key::F3,
            Command::ToggleSplit,
        ),
        b(
            "other_pane",
            "Use the other folder",
            G,
            none,
            Key::F8,
            Command::FocusOtherPane,
        ),
        b(
            "swap_panes",
            "Swap the two folders",
            G,
            ctrl,
            Key::U,
            Command::SwapPanes,
        ),
        b("zoom_in", "Zoom in", G, ctrl, Key::Equals, Command::ZoomIn),
        b("zoom_out", "Zoom out", G, ctrl, Key::Minus, Command::ZoomOut),
        b("zoom_reset", "Reset zoom", G, ctrl, Key::Num0, Command::ZoomReset),
        // The list.
        b("copy_path", "Copy path", L, cs, Key::C, Command::CopyPath),
        b("copy", "Copy", L, ctrl, Key::C, Command::Copy),
        b("cut", "Cut", L, ctrl, Key::X, Command::Cut),
        b("paste", "Paste", L, ctrl, Key::V, Command::Paste),
        b("select_all", "Select all", L, ctrl, Key::A, Command::SelectAll),
        b(
            "open_default",
            "Open with default application",
            L,
            ctrl,
            Key::Enter,
            Command::OpenWithDefault,
        ),
        b(
            "delete_permanently",
            "Delete permanently",
            L,
            Modifiers::SHIFT,
            Key::Delete,
            Command::DeletePermanently,
        ),
        b("trash", "Move to trash", L, none, Key::Delete, Command::Trash),
        b(
            "label_clear",
            "Clear label",
            L,
            none,
            Key::Num0,
            Command::SetLabel(None),
        ),
        b(
            "label_red",
            "Label: Red",
            L,
            none,
            Key::Num1,
            Command::SetLabel(Some("red".into())),
        ),
        b(
            "label_orange",
            "Label: Orange",
            L,
            none,
            Key::Num2,
            Command::SetLabel(Some("orange".into())),
        ),
        b(
            "label_yellow",
            "Label: Yellow",
            L,
            none,
            Key::Num3,
            Command::SetLabel(Some("yellow".into())),
        ),
        b(
            "label_green",
            "Label: Green",
            L,
            none,
            Key::Num4,
            Command::SetLabel(Some("green".into())),
        ),
        b(
            "label_blue",
            "Label: Blue",
            L,
            none,
            Key::Num5,
            Command::SetLabel(Some("blue".into())),
        ),
        b(
            "label_purple",
            "Label: Purple",
            L,
            none,
            Key::Num6,
            Command::SetLabel(Some("purple".into())),
        ),
        b(
            "label_gray",
            "Label: Gray",
            L,
            none,
            Key::Num7,
            Command::SetLabel(Some("gray".into())),
        ),
        b("redo", "Redo", L, cs, Key::Z, Command::Redo),
        b("undo", "Undo", L, ctrl, Key::Z, Command::Undo),
        b(
            "rename",
            "Rename (several files: batch rename)",
            L,
            none,
            Key::F2,
            Command::Rename,
        ),
        b("copy_to", "Copy to…", L, none, Key::F5, Command::CopyTo),
        b("move_to", "Move to…", L, none, Key::F6, Command::MoveTo),
        b("open", "Open", L, none, Key::Enter, Command::OpenSelection),
        b(
            "up_backspace",
            "Parent folder (Backspace)",
            L,
            none,
            Key::Backspace,
            Command::Up,
        ),
        b(
            "preview",
            "Toggle previewer",
            L,
            none,
            Key::Space,
            Command::TogglePreview,
        ),
    ];
    let alias = |id, mods, key, command| Binding {
        id,
        label: "",
        scope: Scope::Global,
        mods,
        key,
        command,
        alias: true,
    };
    v.push(alias("zoom_in_plus", ctrl, Key::Plus, Command::ZoomIn));
    v.push(alias("zoom_in_cs_eq", cs, Key::Equals, Command::ZoomIn));
    v.push(alias("zoom_in_cs_plus", cs, Key::Plus, Command::ZoomIn));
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
        v.push(alias("select_tab", alt, key, Command::SelectTab(i)));
    }
    v
}

/// "Ctrl+Shift+P" for a shortcut.
pub fn format_shortcut(mods: Modifiers, key: Key) -> String {
    let mut out = String::new();
    if mods.command || mods.ctrl {
        out.push_str("Ctrl+");
    }
    if mods.alt {
        out.push_str("Alt+");
    }
    if mods.shift {
        out.push_str("Shift+");
    }
    out.push_str(key.name());
    out
}

/// Parses what [`format_shortcut`] writes.
pub fn parse_shortcut(text: &str) -> Option<(Modifiers, Key)> {
    let mut mods = Modifiers::NONE;
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let key_name = parts.pop().filter(|k| !k.is_empty())?;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" | "command" => mods |= Modifiers::COMMAND,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            _ => return None,
        }
    }
    let key = Key::from_name(key_name)?;
    Some((mods, key))
}

/// The effective key of a binding: the user's override when it parses, else the default.
pub fn effective(binding: &Binding, overrides: &BTreeMap<String, String>) -> (Modifiers, Key) {
    overrides
        .get(binding.id)
        .and_then(|text| parse_shortcut(text))
        .unwrap_or((binding.mods, binding.key))
}

/// Whether pressing `pressed` would trigger a binding of `pattern`, the way egui matches
/// shortcuts: Ctrl/Cmd must be equal, Alt and Shift of the pattern must be held, extra
/// Alt / Shift are ignored.
pub fn triggers(pattern: Modifiers, pressed: Modifiers) -> bool {
    pressed.matches_logically(pattern)
}

/// The other binding that `(mods, key)` would clash with in a scope that can clash with
/// `id` (the global scope clashes with everything): the same key, and either chord
/// would also fire the other one.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct KeysFile {
    keybindings: BTreeMap<String, String>,
}

pub fn keys_to_file(keys: &BTreeMap<String, String>, path: &std::path::Path) -> std::io::Result<()> {
    let file = KeysFile {
        keybindings: keys.clone(),
    };
    let text = toml::to_string_pretty(&file).map_err(std::io::Error::other)?;
    ferret_core::settings::write_atomic(path, text.as_bytes())
}

/// The shortcuts of a file, and the entries that mean nothing to this version.
pub fn keys_from_file(path: &std::path::Path) -> Result<(BTreeMap<String, String>, Vec<String>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: KeysFile = toml::from_str(&text).map_err(|e| e.message().to_owned())?;
    let known = bindings();
    let (good, bad): (BTreeMap<_, _>, BTreeMap<_, _>) = file
        .keybindings
        .into_iter()
        .partition(|(id, keys)| known.iter().any(|b| !b.alias && b.id == id) && parse_shortcut(keys).is_some());
    Ok((good, bad.into_keys().collect()))
}

/// Shortcuts and typing habits of other file managers: name, what it changes, typing,
/// Backspace goes back, rebound keys.
#[allow(clippy::type_complexity)]
pub fn keymap_presets() -> [(
    &'static str,
    &'static str,
    ferret_core::settings::Typing,
    bool,
    &'static [(&'static str, &'static str)],
); 4] {
    use ferret_core::settings::Typing;
    [
        ("Ferret", "The default shortcuts.", Typing::Select, false, &[]),
        (
            "Windows Explorer",
            "F5 refreshes, F7 copies to a folder, Alt+D edits the path, Alt+P shows the previewer, Backspace goes back.",
            Typing::Select,
            true,
            &[
                ("refresh", "F5"),
                ("copy_to", "F7"),
                ("compare", "Ctrl+Alt+D"),
                ("edit_path", "Alt+D"),
                ("preview", "Alt+P"),
            ],
        ),
        (
            "macOS Finder",
            "Enter renames, Ctrl/⌘ with ↓ opens and with ↑ goes up, with Backspace moves to the trash.",
            Typing::Select,
            false,
            &[
                ("rename", "Enter"),
                ("open", "Ctrl+Down"),
                ("up", "Ctrl+Up"),
                ("trash", "Ctrl+Backspace"),
                ("details", "Ctrl+I"),
                ("edit_path", "Ctrl+Shift+G"),
                ("hidden", "Ctrl+Shift+Period"),
            ],
        ),
        (
            "Vim",
            "h j k l move, gg and G jump to the ends, / searches, yy dd pp copy, cut and paste.",
            Typing::Vim,
            false,
            &[],
        ),
    ]
}

pub fn conflict(id: &str, mods: Modifiers, key: Key, overrides: &BTreeMap<String, String>) -> Option<Binding> {
    let all = bindings();
    // The order keys are tried in: global bindings first, then the list's.
    let order = |b: &Binding| {
        let idx = all
            .iter()
            .position(|x| x.id == b.id && x.command == b.command)
            .unwrap_or(0);
        (b.scope != Scope::Global, idx)
    };
    let me = all.iter().find(|b| b.id == id)?.clone();
    let my_pos = order(&me);
    all.iter()
        .find(|other| {
            if other.alias || other.id == id || other.command == me.command {
                return false;
            }
            if !(other.scope == me.scope || other.scope == Scope::Global || me.scope == Scope::Global) {
                return false;
            }
            let (om, ok) = effective(other, overrides);
            if ok != key {
                return false;
            }
            // Whichever binding is tried first fires for the other's chord too.
            if order(other) < my_pos {
                triggers(om, mods)
            } else {
                triggers(mods, om)
            }
        })
        .cloned()
}

fn keymap(scope: Scope, overrides: &BTreeMap<String, String>) -> Keymap<Command> {
    let all = bindings();
    // An alias is only active while its main binding keeps the default key.
    let moved = |id: &str| overrides.contains_key(id);
    let mut map = Keymap::new();
    for binding in all.iter().filter(|b| b.scope == scope) {
        if binding.alias && (moved("zoom_in") && binding.id.starts_with("zoom_in")) {
            continue;
        }
        let (mods, key) = effective(binding, overrides);
        map = map.bind(mods, key, binding.command.clone());
    }
    map
}

/// Shortcuts that also work while a text field has focus.
pub fn global_keymap() -> Keymap<Command> {
    global_keymap_with(&BTreeMap::new())
}

/// Shortcuts on the file list only (skipped while typing).
pub fn list_keymap() -> Keymap<Command> {
    list_keymap_with(&BTreeMap::new())
}

pub fn global_keymap_with(overrides: &BTreeMap<String, String>) -> Keymap<Command> {
    keymap(Scope::Global, overrides)
}

pub fn list_keymap_with(overrides: &BTreeMap<String, String>) -> Keymap<Command> {
    keymap(Scope::List, overrides)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_presets_have_no_conflicts() {
        for (name, _, _, _, keys) in keymap_presets() {
            let map: BTreeMap<String, String> = keys.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect();
            for (id, keys) in &map {
                let (mods, key) = parse_shortcut(keys).unwrap_or_else(|| panic!("{name}: {keys}"));
                assert!(bindings().iter().any(|b| b.id == id), "{name}: {id}");
                if let Some(other) = conflict(id, mods, key, &map) {
                    panic!("{name}: {id} and {}", other.id);
                }
            }
        }
    }

    #[test]
    fn shortcut_text_round_trips() {
        for b in bindings().iter().filter(|b| !b.alias) {
            let text = format_shortcut(b.mods, b.key);
            assert_eq!(parse_shortcut(&text), Some((b.mods, b.key)), "{} = {text}", b.id);
        }
        assert_eq!(parse_shortcut("Ctrl+Nope"), None);
    }

    /// Bindings are tried in order (global, then list); a key must reach its own
    /// binding and not an earlier one that egui's logical matching also accepts.
    #[test]
    fn no_default_shortcut_is_shadowed_by_an_earlier_one() {
        let all = bindings();
        let ordered: Vec<&Binding> = all
            .iter()
            .filter(|b| b.scope == Scope::Global)
            .chain(all.iter().filter(|b| b.scope == Scope::List))
            .collect();
        for (i, b) in ordered.iter().enumerate() {
            if let Some(earlier) = ordered[..i]
                .iter()
                .find(|a| a.key == b.key && a.command != b.command && triggers(a.mods, b.mods))
            {
                panic!(
                    "{} ({}) is shadowed by {}",
                    b.id,
                    format_shortcut(b.mods, b.key),
                    earlier.id
                );
            }
        }
    }

    #[test]
    fn defaults_have_no_conflicts_and_overrides_are_detected() {
        let none = BTreeMap::new();
        for b in bindings().iter().filter(|b| !b.alias) {
            let c = conflict(b.id, b.mods, b.key, &none);
            assert!(c.is_none(), "{} clashes with {:?}", b.id, c.map(|c| c.id));
        }
        let c = conflict("quit", Modifiers::COMMAND, Key::T, &none);
        assert_eq!(c.map(|c| c.id), Some("new_tab"));
    }
}
