//! Every user action is one `Command`, reachable from menus, shortcuts and buttons.
use ferret_core::i18n::tr;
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
    /// One entry that another program added to the menu of Windows.
    ShellItem(u32),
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
    /// Another name for the USB stick or card at the path, or a clean one.
    DriveTool(crate::drive_ui::Task, PathBuf),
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
    /// The menu with the formats that the selection can be written in.
    ConvertTo,
    ConvertInto(String),
    ForgetConvert,
    /// Shows or hides a column that a plugin fills in.
    ToggleColumn(ferret_core::columns::ColumnId),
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
    /// What the plugins of the rules propose.
    RuleProposals,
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
    NewFromTemplate(PathBuf),
    /// Keeps a copy of the selection among the templates.
    UseAsTemplate,
    OpenTemplates,
    /// Links to the selection, beside it.
    MakeLink(ferret_core::links::Kind),
    PasteLink,
    FollowLink(PathBuf),
    /// Shows the rest of the menu that is open.
    MenuMore,
    /// Opens where the menu of the files is changed.
    ArrangeMenu,
    /// What was refused, again with the permission of the administrator.
    AsAdmin(ferret_core::admin::Task),
    /// What to do with what was dragged with the right button.
    DropAs(crate::links_ui::DropAs),
    ForgetDrop,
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
    ToggleDrawer,
    ToggleTerminal,
    ToggleSimple,
    /// Gathers the selection in the drawer.
    AddToDrawer,
    ClearDrawer,
    DrawerCopyHere,
    DrawerMoveHere,
    /// Puts an entry of the file menus first, or back in its place.
    PinMenuEntry(String),
    Trash,
    DeletePermanently,
    /// Asks before deleting for good these, that the trash did not take.
    DeleteThese(Vec<PathBuf>),
    /// To the trash again, once the program that had them is closed.
    TrashThese(Vec<PathBuf>),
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
    GroupBy(ferret_core::group::GroupBy),
    PhotosBy(ferret_core::photos::Period),
    /// The program that opens folders on this desktop.
    MakeDefaultManager,
    GiveBackFolders,
    /// The Open and Save window of the other programs: taken, or given back.
    TakeFileWindow(bool),
    /// The selected files of a cloud service: always here, or only online.
    KeepFromCloud(bool),
    UseIcons(ferret_core::settings::IconSet),
    OpenPhone(String),
    SendToPhone(String),
    ToggleHidden,
    /// Hides these files in Ferret (true), or stops hiding them.
    SetHidden(Vec<PathBuf>, bool),
    HideSelection,
    TogglePreview,
    TogglePreviewLightbox,
    ToggleSidebar,
    /// Shows or hides the second folder pane (`F3`).
    ToggleSplit,
    /// The two folders of a split change sides.
    SwapPanes,
    OpenInOtherPane(PathBuf),
    MoveTabToOtherPane(usize),
    /// A tab goes to the pane in this place of the split.
    MoveTabToPane(usize, usize),
    /// A tab becomes one more pane.
    TabToNewPane(usize),
    /// One more folder in the split, up to four.
    AddPane,
    /// Closes the pane in this place, or the one in front.
    ClosePane(Option<usize>),
    FocusPane(usize),
    SetPaneLayout(ferret_core::settings::PaneLayout),
    /// Both panes navigate and scroll together.
    ToggleSyncPanes,
    /// Copies to the other pane what is missing or older there, after a preview.
    SyncToOther,
    /// The window of the folders that are kept the same.
    SyncPairs,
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
    /// Write a part of the name of any folder or file.
    GoAnywhere,
    ToggleVerticalTabs,
    /// Opens or closes a folder inside the list.
    Unfold(PathBuf),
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
    /// Keeps the open tabs with a name.
    SaveTabGroup,
    /// Changes the open tabs for those of a group.
    OpenTabGroup(Box<ferret_core::settings::TabGroup>),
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
    /// An action on something a plugin shows: a commit or a branch of its graph.
    StartListener {
        plugin: String,
        listener: String,
    },
    StopListener {
        plugin: String,
        listener: String,
    },
    RunPluginOn(Box<crate::plugin_v3::Pending>),
    Quit,
}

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
            tr("Reopen closed tab"),
            G,
            cs,
            Key::T,
            Command::ReopenClosedTab,
        ),
        b(
            "compare",
            tr("Compare two files"),
            G,
            alt,
            Key::D,
            Command::CompareFiles,
        ),
        b(
            "duplicate_tab",
            tr("Duplicate tab"),
            G,
            cs,
            Key::D,
            Command::DuplicateTab,
        ),
        b("prev_tab", tr("Previous tab"), G, cs, Key::Tab, Command::PrevTab),
        b("next_tab", tr("Next tab"), G, ctrl, Key::Tab, Command::NextTab),
        b(
            "palette",
            tr("Command palette"),
            G,
            ctrl,
            Key::K,
            Command::CommandPalette,
        ),
        b(
            "palette_alt",
            tr("Command palette (alternate key)"),
            G,
            cs,
            Key::P,
            Command::CommandPalette,
        ),
        b(
            "lightbox",
            tr("Expand preview in lightbox"),
            G,
            Modifiers::SHIFT,
            Key::Space,
            Command::TogglePreviewLightbox,
        ),
        b("go_anywhere", tr("Go anywhere"), G, ctrl, Key::G, Command::GoAnywhere),
        b("new_tab", tr("New tab"), G, ctrl, Key::T, Command::NewTab),
        b("pin_tab", tr("Pin / unpin tab"), G, ctrl, Key::P, Command::TogglePinTab),
        b(
            "tab_left",
            tr("Move tab left"),
            G,
            cs,
            Key::PageUp,
            Command::MoveTabLeft,
        ),
        b(
            "tab_right",
            tr("Move tab right"),
            G,
            cs,
            Key::PageDown,
            Command::MoveTabRight,
        ),
        b("close_tab", tr("Close tab"), G, ctrl, Key::W, Command::CloseCurrentTab),
        b("edit_path", tr("Edit path"), G, ctrl, Key::L, Command::EditPath),
        b("find", tr("Search in this folder"), G, ctrl, Key::F, Command::Find),
        b("refresh", tr("Refresh"), G, ctrl, Key::R, Command::Refresh),
        b("new_folder", tr("New folder"), G, cs, Key::N, Command::NewFolder),
        b("new_file", tr("New file"), G, ca, Key::N, Command::NewFile),
        b(
            "view_list",
            tr("List view"),
            G,
            ctrl,
            Key::Num1,
            Command::SetView(ViewMode::List),
        ),
        b(
            "view_grid",
            tr("Grid view"),
            G,
            ctrl,
            Key::Num2,
            Command::SetView(ViewMode::Grid),
        ),
        b(
            "view_columns",
            tr("Columns view"),
            G,
            ctrl,
            Key::Num3,
            Command::SetView(ViewMode::Columns),
        ),
        b(
            "view_map",
            tr("Disk usage map"),
            G,
            ctrl,
            Key::Num4,
            Command::SetView(ViewMode::Map),
        ),
        b(
            "view_photos",
            tr("Photos view"),
            G,
            ctrl,
            Key::Num5,
            Command::SetView(ViewMode::Photos),
        ),
        b(
            "analyze",
            tr("Analyze disk usage in a new tab"),
            G,
            cs,
            Key::U,
            Command::AnalyzeUsage(None),
        ),
        b(
            "hidden",
            tr("Show hidden files"),
            G,
            ctrl,
            Key::H,
            Command::ToggleHidden,
        ),
        b("settings", tr("Settings"), G, ctrl, Key::Comma, Command::Settings),
        b("quit", tr("Quit"), G, ctrl, Key::Q, Command::Quit),
        b("back", tr("Back"), G, alt, Key::ArrowLeft, Command::Back),
        b("forward", tr("Forward"), G, alt, Key::ArrowRight, Command::Forward),
        b("up", tr("Parent folder"), G, alt, Key::ArrowUp, Command::Up),
        b("home", tr("Home folder"), G, alt, Key::Home, Command::Home),
        b("details", tr("Details"), G, alt, Key::Enter, Command::Details),
        b(
            "terminal",
            tr("Open in terminal"),
            G,
            Modifiers::SHIFT,
            Key::F4,
            Command::OpenInTerminal(None),
        ),
        b(
            "terminal_panel",
            tr("Show or hide the terminal"),
            G,
            none,
            Key::F4,
            Command::ToggleTerminal,
        ),
        b(
            "drawer",
            tr("Open or close the drawer"),
            G,
            ca,
            Key::B,
            Command::ToggleDrawer,
        ),
        b(
            "add_to_drawer",
            tr("Add to the drawer"),
            G,
            cs,
            Key::B,
            Command::AddToDrawer,
        ),
        b(
            "sidebar",
            tr("Toggle sidebar"),
            G,
            none,
            Key::F9,
            Command::ToggleSidebar,
        ),
        b(
            "other_pane",
            tr("Use the other folder"),
            G,
            none,
            Key::F8,
            Command::FocusOtherPane,
        ),
        b(
            "add_pane",
            tr("Add another folder to the split"),
            G,
            Modifiers::SHIFT,
            Key::F3,
            Command::AddPane,
        ),
        b(
            "close_pane",
            tr("Close this side of the split"),
            G,
            ctrl,
            Key::F3,
            Command::ClosePane(None),
        ),
        b(
            "split",
            tr("Split into two folders"),
            G,
            none,
            Key::F3,
            Command::ToggleSplit,
        ),
        b(
            "swap_panes",
            tr("Swap the two folders"),
            G,
            ctrl,
            Key::U,
            Command::SwapPanes,
        ),
        b("zoom_in", tr("Zoom in"), G, ctrl, Key::Equals, Command::ZoomIn),
        b("zoom_out", tr("Zoom out"), G, ctrl, Key::Minus, Command::ZoomOut),
        b("zoom_reset", tr("Reset zoom"), G, ctrl, Key::Num0, Command::ZoomReset),
        // The list.
        b("copy_path", tr("Copy path"), L, cs, Key::C, Command::CopyPath),
        b("copy", tr("Copy"), L, ctrl, Key::C, Command::Copy),
        b("cut", tr("Cut"), L, ctrl, Key::X, Command::Cut),
        b("paste", tr("Paste"), L, ctrl, Key::V, Command::Paste),
        b("select_all", tr("Select all"), L, ctrl, Key::A, Command::SelectAll),
        b(
            "open_default",
            tr("Open with default application"),
            L,
            ctrl,
            Key::Enter,
            Command::OpenWithDefault,
        ),
        b(
            "delete_permanently",
            tr("Delete permanently"),
            L,
            Modifiers::SHIFT,
            Key::Delete,
            Command::DeletePermanently,
        ),
        b("trash", tr("Move to trash"), L, none, Key::Delete, Command::Trash),
        b(
            "label_clear",
            tr("Clear label"),
            L,
            none,
            Key::Num0,
            Command::SetLabel(None),
        ),
        b(
            "label_red",
            tr("Label: Red"),
            L,
            none,
            Key::Num1,
            Command::SetLabel(Some("red".into())),
        ),
        b(
            "label_orange",
            tr("Label: Orange"),
            L,
            none,
            Key::Num2,
            Command::SetLabel(Some("orange".into())),
        ),
        b(
            "label_yellow",
            tr("Label: Yellow"),
            L,
            none,
            Key::Num3,
            Command::SetLabel(Some("yellow".into())),
        ),
        b(
            "label_green",
            tr("Label: Green"),
            L,
            none,
            Key::Num4,
            Command::SetLabel(Some("green".into())),
        ),
        b(
            "label_blue",
            tr("Label: Blue"),
            L,
            none,
            Key::Num5,
            Command::SetLabel(Some("blue".into())),
        ),
        b(
            "label_purple",
            tr("Label: Purple"),
            L,
            none,
            Key::Num6,
            Command::SetLabel(Some("purple".into())),
        ),
        b(
            "label_gray",
            tr("Label: Gray"),
            L,
            none,
            Key::Num7,
            Command::SetLabel(Some("gray".into())),
        ),
        b("redo", tr("Redo"), L, cs, Key::Z, Command::Redo),
        b("undo", tr("Undo"), L, ctrl, Key::Z, Command::Undo),
        b(
            "rename",
            tr("Rename (several files: batch rename)"),
            L,
            none,
            Key::F2,
            Command::Rename,
        ),
        b("copy_to", tr("Copy to…"), L, none, Key::F5, Command::CopyTo),
        b("move_to", tr("Move to…"), L, none, Key::F6, Command::MoveTo),
        b("open", tr("Open"), L, none, Key::Enter, Command::OpenSelection),
        b(
            "up_backspace",
            tr("Parent folder (Backspace)"),
            L,
            none,
            Key::Backspace,
            Command::Up,
        ),
        b(
            "preview",
            tr("Toggle previewer"),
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
        ("Ferret", tr("The default shortcuts."), Typing::Select, false, &[]),
        (
            tr("Windows Explorer"),
            tr(
                "F5 refreshes, F7 copies to a folder, Alt+D edits the path, Alt+P shows the previewer, Backspace goes back.",
            ),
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
            tr("macOS Finder"),
            tr("Enter renames, Ctrl/⌘ with ↓ opens and with ↑ goes up, with Backspace moves to the trash."),
            Typing::Select,
            false,
            &[
                ("rename", "Enter"),
                ("open", "Ctrl+Down"),
                ("up", "Ctrl+Up"),
                ("trash", "Ctrl+Backspace"),
                ("details", "Ctrl+I"),
                ("edit_path", "Ctrl+Shift+G"),
                ("go_anywhere", "Ctrl+Shift+O"),
                ("hidden", "Ctrl+Shift+Period"),
            ],
        ),
        (
            tr("Vim"),
            tr("h j k l move, gg and G jump to the ends, / searches, yy dd pp copy, cut and paste."),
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
