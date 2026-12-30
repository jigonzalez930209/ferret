//! SFTP and FTP servers opened by Ferret itself: what the commands of the explorer do in
//! one. Its files are not in any folder of the system, so everything that needs a real
//! file works on a copy.
use std::path::{Path, PathBuf};

use ferret_core::archive::ArchiveError;
use ferret_core::entry::{Entry, EntryKind};
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::net_client::{self as net, Moved, NetError};
use ferret_core::remote::{self, Profile};
use ferret_core::trf;
use ferret_core::worker::Cancel;

use crate::app::{App, OpDone};
use crate::archive_ui::{ArchiveAction, ArchiveMsg};
use crate::commands::Command;
use crate::menu::Menu;
use crate::tab::Location;

/// Bigger files are not brought just to preview them.
pub(crate) const PREVIEW_LIMIT: u64 = 16 << 20;

/// Something that takes a while, with its card in the corner. `base` is the address of
/// the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerWork {
    Download {
        base: String,
        inner: Vec<String>,
        dest: PathBuf,
    },
    Upload {
        base: String,
        folder: String,
        sources: Vec<PathBuf>,
    },
    Delete {
        base: String,
        inner: Vec<String>,
    },
    /// Opens a copy of a file with its app.
    Open {
        base: String,
        inner: String,
    },
}

impl ServerWork {
    pub(crate) fn title(&self) -> String {
        match self {
            Self::Download { base, .. } => trf!("Copying from {name}", name = host(base)),
            Self::Upload { base, .. } => trf!("Copying to {name}", name = host(base)),
            Self::Delete { base, .. } => trf!("Deleting from {name}", name = host(base)),
            Self::Open { inner, .. } => {
                trf!(
                    "Opening {unwrap_or}",
                    unwrap_or = inner.rsplit('/').next().unwrap_or(inner)
                )
            }
        }
    }

    pub(crate) fn run(self, cancel: &Cancel, progress: &mut dyn FnMut(u64, u64)) -> ArchiveMsg {
        let done = match self {
            Self::Download { base, inner, dest } => {
                net::download(&base, &inner, &dest, cancel, progress).map(|m| copied(&m, &dest.display().to_string()))
            }
            Self::Upload { base, folder, sources } => net::upload(&base, &folder, &sources, cancel, progress)
                .map(|m| copied(&m, &net::address(&base, &folder).display().to_string())),
            Self::Delete { base, inner } => {
                net::delete(&base, &inner, cancel, progress).map(|n| trf!("Deleted {x}", x = format::items(n)))
            }
            Self::Open { base, inner } => {
                let copy = net::copy_to_open(&base, &inner, cancel, progress);
                return ArchiveMsg::Opened(
                    copy.map(|(folder, file)| {
                        // Kept: the app that opens it reads it whenever it wants.
                        let _ = folder.keep();
                        file
                    })
                    .map_err(card_error),
                );
            }
        };
        ArchiveMsg::Done(done.map_err(card_error))
    }
}

fn copied(moved: &Moved, to: &str) -> String {
    let mut text = trf!(
        "Copied {items} ({size}) to {path}",
        items = format::items(moved.files),
        size = format::size(moved.bytes),
        path = to
    );
    if !moved.skipped.is_empty() {
        text.push_str(&trf!(
            " · {n} skipped (links and names that cannot be used)",
            n = moved.skipped.len()
        ));
    }
    text
}

fn card_error(e: NetError) -> ArchiveError {
    match e {
        NetError::Cancelled => ArchiveError::Cancelled,
        e => ArchiveError::Corrupt(e.to_string()),
    }
}

/// `sftp://ana@nas:2222` → `ana@nas:2222`, and the title of a place of a plugin.
pub(crate) fn host(base: &str) -> String {
    match net::place(base) {
        Some(place) => place.title(),
        None => base.split_once("://").map_or(base, |(_, h)| h).to_owned(),
    }
}

/// What a folder of a server shows.
pub(crate) fn entries(base: &str, inner: &str, show_hidden: bool) -> Result<Vec<Entry>, String> {
    let folder = net::address(base, inner);
    let items = net::list(base, inner).map_err(|e| e.to_string())?;
    let shown = items.into_iter().filter(|i| show_hidden || !i.name.starts_with('.'));
    Ok(shown
        .map(|i| Entry {
            hidden: i.name.starts_with('.'),
            cloud: None,
            path: folder.join(&i.name),
            kind: if i.is_dir { EntryKind::Dir } else { EntryKind::File },
            is_symlink: i.is_symlink,
            size: if i.is_dir { 0 } else { i.size },
            items: None,
            total: None,
            modified: i.modified,
            name: i.name,
        })
        .collect())
}

impl App {
    /// The address of the server's folder in front.
    pub(crate) fn server_folder(&self) -> Option<PathBuf> {
        let (base, inner) = self.tab().location.server()?;
        Some(net::address(base, inner))
    }

    /// Commands that are another thing on a server, or that cannot be done there. True
    /// when nothing else is to be done.
    pub(crate) fn server_command(&mut self, command: &Command) -> bool {
        let on_server = |p: &PathBuf| net::split(p).is_some();
        let refused = match command {
            // Of something named, which may be in the sidebar while a server is in front.
            Command::ToggleFavorite(p)
            | Command::TogglePinnedPlace(p)
            | Command::PlaceIcon(p)
            | Command::OpenInNewWindow(p)
            | Command::OpenInTerminal(Some(p))
            | Command::AnalyzeUsage(Some(p)) => on_server(p),
            _ if self.tab().location.server().is_none() => return false,
            Command::Trash | Command::DeletePermanently => {
                // There is no trash on the other side.
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    self.confirm_delete = Some(paths);
                }
                return true;
            }
            Command::Rename => self.tab().selected.len() > 1,
            Command::Cut
            | Command::MoveTo
            | Command::BatchRename
            | Command::CompressTo
            | Command::ExtractHere
            | Command::ExtractTo
            | Command::TestArchive
            | Command::CompareFiles
            | Command::ImageOp(_)
            | Command::ResizeImages
            | Command::ConvertTo
            | Command::SetLabel(_)
            | Command::Attributes
            | Command::MakeLink(_)
            | Command::PasteLink
            | Command::UseAsTemplate
            | Command::Details
            | Command::AnalyzeUsage(None)
            | Command::UsageReport
            | Command::OpenInTerminal(None)
            | Command::SyncToOther
            | Command::RunPluginAction { .. } => true,
            _ => false,
        };
        if refused {
            self.toasts.info(tr(
                "That cannot be done on this server: copy it to this computer first.",
            ));
        }
        refused
    }

    /// Copies between this computer and a server. False when both sides are here.
    pub(crate) fn server_transfer(&mut self, sources: &[PathBuf], dest: &Path) -> bool {
        let to = net::split(dest);
        let from: Vec<(String, String)> = sources.iter().filter_map(|p| net::split(p)).collect();
        match (to, from.is_empty()) {
            (None, true) => return false,
            (Some(_), false) => {
                self.toasts.info(tr(
                    "That cannot be done on this server: copy it to this computer first.",
                ));
            }
            (Some((base, folder)), true) => {
                let sources: Vec<PathBuf> = sources.to_vec();
                self.run_archive(ArchiveAction::Server(ServerWork::Upload { base, folder, sources }));
            }
            (None, false) => {
                for (base, inner) in by_server(from) {
                    let dest = dest.to_path_buf();
                    self.run_archive(ArchiveAction::Server(ServerWork::Download { base, inner, dest }));
                }
            }
        }
        true
    }

    /// Opens a copy of a file of a server. False for a file that is here.
    pub(crate) fn open_from_server(&mut self, path: &Path) -> bool {
        let Some((base, inner)) = net::split(path) else {
            return false;
        };
        self.run_archive(ArchiveAction::Server(ServerWork::Open { base, inner }));
        true
    }

    pub(crate) fn delete_on_server(&mut self, paths: &[PathBuf]) -> bool {
        let there: Vec<(String, String)> = paths.iter().filter_map(|p| net::split(p)).collect();
        if there.is_empty() {
            return false;
        }
        for (base, inner) in by_server(there) {
            self.run_archive(ArchiveAction::Server(ServerWork::Delete { base, inner }));
        }
        true
    }

    /// A short question to a server, and what to select when it has been done.
    fn ask_server(&mut self, ask: impl FnOnce() -> net::Result<PathBuf> + Send + 'static) {
        self.run_op(move || {
            let (result, select) = match ask() {
                Ok(path) => (Ok(String::new()), Some(path)),
                Err(e) => (Err(e.to_string()), None),
            };
            OpDone {
                result,
                select,
                rename: false,
                undo: None,
            }
        });
    }

    pub(crate) fn make_on_server(&mut self, name: String, folder: bool) {
        let Some((base, inner)) = self.tab().location.server() else {
            return;
        };
        let (base, inner) = (base.to_owned(), inner.to_owned());
        self.ask_server(move || {
            let name = if folder {
                net::make_folder(&base, &inner, &name)?
            } else {
                net::make_file(&base, &inner, &name)?
            };
            Ok(net::address(&base, &inner).join(name))
        });
    }

    pub(crate) fn rename_on_server(&mut self, path: &Path, name: &str) -> bool {
        let Some((base, inner)) = net::split(path) else {
            return false;
        };
        let (name, new) = (name.trim().to_owned(), path.with_file_name(name.trim()));
        self.ask_server(move || net::rename(&base, &inner, &name).map(|()| new));
        true
    }

    /// Connects again to the server in front, asking for the password when it is not kept.
    pub(crate) fn reconnect_server(&mut self) {
        let Some((base, inner)) = self.tab().location.server() else {
            return;
        };
        let (base, inner) = (base.to_owned(), inner.to_owned());
        let saved = self
            .settings
            .remote_profiles
            .iter()
            .find(|p| net::base_of(p) == base)
            .cloned();
        let known = saved.is_some();
        let Some(mut profile) = saved.or_else(|| Profile::parse(&base)) else {
            return;
        };
        profile.path = inner;
        if known {
            self.connect(profile, None);
        } else {
            self.handle_dialog_for(profile);
        }
    }

    fn handle_dialog_for(&mut self, profile: Profile) {
        self.open_connect(None);
        if let Some(d) = &mut self.remote.dialog {
            d.address = profile.uri();
            d.profile = profile;
        }
    }

    /// Whether Ferret opens this server itself.
    pub(crate) fn opens_itself(&self, profile: &Profile) -> bool {
        remote::own_client(profile.protocol) || self.remote.always_own && net::PROTOCOLS.contains(&profile.protocol)
    }

    /// Sends the tabs that are in `base` home, and forgets the connection.
    pub(crate) fn leave_server(&mut self, base: &str) {
        net::disconnect(base);
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let other = self
            .other
            .iter_mut()
            .chain(&mut self.more)
            .flat_map(|side| side.tabs.iter_mut());
        for tab in self.tabs.iter_mut().chain(other) {
            if tab.location.server().is_some_and(|(b, _)| b == base) {
                tab.location = Location::Dir(home.clone());
            }
        }
        self.reload_all();
    }

    pub(crate) fn server_item_menu(&self, entry: &Entry) -> Menu {
        let single = self.tab().selected.len() <= 1;
        let mut m = if entry.is_dir() {
            Menu::new()
                .item("folder-open", tr("Open"), "Enter", Command::Open(entry.path.clone()))
                .item(
                    "square-plus",
                    tr("Open in New Tab"),
                    tr("Middle click"),
                    Command::OpenInNewTab(entry.path.clone()),
                )
        } else {
            Menu::new().item(
                "external-link",
                tr("Open a Copy with Default App"),
                "Enter",
                Command::OpenWithDefault,
            )
        };
        m = m
            .separator()
            .item("copy", tr("Copy"), "Ctrl+C", Command::Copy)
            .item("zap", tr("Copy to…"), "F5", Command::CopyTo)
            .separator()
            .item("pencil", tr("Rename"), "F2", Command::Rename)
            .enabled(single);
        m.item("link", tr("Copy Address"), "", Command::CopyPath)
            .separator()
            .item(
                "x",
                tr("Delete Permanently…"),
                "Shift+Delete",
                Command::DeletePermanently,
            )
            .danger()
    }

    pub(crate) fn server_background_menu(&self) -> Menu {
        Menu::new()
            .item("folder-plus", tr("New Folder…"), "Ctrl+Shift+N", Command::NewFolder)
            .item("file-plus", tr("New File…"), "Ctrl+Alt+N", Command::NewFile)
            .separator()
            .item("clipboard-paste", tr("Paste"), "Ctrl+V", Command::Paste)
            .enabled(self.clipboard.is_some())
            .item("list-checks", tr("Select All"), "Ctrl+A", Command::SelectAll)
            .separator()
            .toggle(
                "eye",
                tr("Show Hidden Files"),
                "Ctrl+H",
                self.settings.show_hidden,
                Command::ToggleHidden,
            )
            .item("refresh-cw", tr("Refresh"), "Ctrl+R", Command::Refresh)
    }
}

fn by_server(items: Vec<(String, String)>) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut all: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (base, inner) in items {
        all.entry(base).or_default().push(inner);
    }
    all
}
