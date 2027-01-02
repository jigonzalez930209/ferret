//! Item and folder-background context menus across views.
use std::path::Path;

use crisol::egui;
use ferret_core::entry::Entry;
use ferret_core::i18n::tr;
use ferret_core::image_ops::ImageOp;
use ferret_core::trf;

use crate::app::App;
use crate::commands::Command;
use crate::menu::Menu;
use crate::tab::Location;

impl App {
    /// Context menu for one or more selected items.
    pub fn item_menu_def(&self, entry: &Entry) -> Menu {
        if self.tab().location.server().is_some() {
            return self.server_item_menu(entry);
        }
        if self.tab().location.archive().is_some() {
            // Inside an archive: open, and ways to get the files out.
            let open = if entry.is_dir() {
                Menu::new().item("folder-open", tr("Open"), "Enter", Command::Open(entry.path.clone()))
            } else {
                Menu::new().item(
                    "external-link",
                    tr("Open with Default App"),
                    "Enter",
                    Command::Open(entry.path.clone()),
                )
            };
            return open
                .separator()
                .item("package-open", tr("Extract Here"), "", Command::ExtractHere)
                .item("folder-output", tr("Extract To…"), "", Command::ExtractTo);
        }
        let selection = self.tab().selected_entries().into_iter().cloned().collect::<Vec<_>>();
        let actions = self.plugin_actions_for(&selection);
        let starred = self.settings.is_favorite(&entry.path);
        let single = selection.len() <= 1;
        let mut m = if entry.is_dir() {
            Menu::new()
                .item(
                    "folder-open",
                    tr("Open"),
                    "Enter",
                    Command::Go(Location::Dir(entry.path.clone())),
                )
                .item(
                    "square-plus",
                    tr("Open in New Tab"),
                    tr("Middle click"),
                    Command::OpenInNewTab(entry.path.clone()),
                )
                .item(
                    "terminal",
                    tr("Open in Terminal"),
                    "",
                    Command::OpenInTerminal(Some(entry.path.clone())),
                )
        } else if single && self.opens_here(&entry.path) {
            let (icon, label) = if ferret_core::preview::is_image(&entry.path) {
                ("image", tr("View in Ferret"))
            } else {
                ("play", tr("Play in Ferret"))
            };
            Menu::new()
                .item(icon, label, "Enter", Command::Open(entry.path.clone()))
                .item(
                    "external-link",
                    tr("Open with Default App"),
                    "Ctrl+Enter",
                    Command::OpenWithDefault,
                )
        } else {
            Menu::new().item(
                "external-link",
                tr("Open with Default App"),
                "Enter",
                Command::OpenWithDefault,
            )
        };
        m = m.separator().item("scissors", tr("Cut"), "Ctrl+X", Command::Cut).item(
            "copy",
            tr("Copy"),
            "Ctrl+C",
            Command::Copy,
        );
        if entry.is_dir() && single {
            let into = if self.clipboard.as_ref().is_some_and(|clip| clip.cut) {
                tr("Move into folder")
            } else {
                tr("Paste Into Folder")
            };
            m = m
                .item("clipboard-paste", into, "", Command::PasteInto(entry.path.clone()))
                .enabled(self.clipboard.is_some());
        }
        m = m
            .item("zap", tr("Copy to…"), "F5", Command::CopyTo)
            .item("folder-input", tr("Move to…"), "F6", Command::MoveTo)
            .item("archive", tr("Add to the Drawer"), "Ctrl+Shift+B", Command::AddToDrawer)
            .separator()
            .item("pencil", tr("Rename"), "F2", Command::Rename)
            .enabled(single)
            .item(
                if starred { "star-off" } else { "star" },
                if starred {
                    tr("Remove from Starred")
                } else {
                    tr("Add to Starred")
                },
                "",
                Command::ToggleFavorite(entry.path.clone()),
            );
        if single && self.tab().location.dir() != entry.path.parent() {
            m = m
                .item(
                    "folder-search",
                    tr("Show in Its Folder"),
                    "",
                    Command::Reveal(entry.path.clone()),
                )
                .item(
                    "square-plus",
                    tr("Show in Its Folder, in a New Tab"),
                    "",
                    Command::RevealInNewTab(entry.path.clone()),
                );
        }
        if entry.is_dir() {
            m = m.item(
                "columns-2",
                tr("Open on the Other Side"),
                "",
                Command::OpenInOtherPane(entry.path.clone()),
            );
            let pinned = self.settings.is_pinned_place(&entry.path);
            m = m.item(
                if pinned { "pin-off" } else { "pin" },
                if pinned {
                    tr("Unpin from Sidebar")
                } else {
                    tr("Pin to Sidebar")
                },
                "",
                Command::TogglePinnedPlace(entry.path.clone()),
            );
        }
        m = m.item("clipboard-list", tr("Copy Path"), "Ctrl+Shift+C", Command::CopyPath);
        if single && (entry.is_symlink || ferret_core::shortcut::is_shortcut(&entry.path)) {
            m = m.item(
                "corner-up-right",
                tr("Go to Where It Points"),
                "",
                Command::FollowLink(entry.path.clone()),
            );
        }
        if self.current_dir().is_some() {
            use ferret_core::links::Kind;
            m = m
                .item("link", tr("Create Link"), "", Command::MakeLink(Kind::Symbolic))
                .item_if(
                    !entry.is_dir(),
                    "link-2",
                    tr("Create Hard Link"),
                    "",
                    Command::MakeLink(Kind::Hard),
                )
                .item("file-plus", tr("Use as a Template"), "", Command::UseAsTemplate);
        }
        let chosen = self.tab().selected_paths();
        m = if ferret_core::hidden::by_user(&entry.path) {
            m.item("eye", tr("Stop Hiding"), "", Command::SetHidden(chosen, false))
        } else {
            // What the system hides already is hidden.
            m.item_if(
                !entry.hidden,
                "eye-off",
                tr("Hide in Ferret"),
                "",
                Command::SetHidden(chosen, true),
            )
        };
        if ferret_core::cloud::CAN_ASK
            && let Some(state) = entry.cloud
        {
            use ferret_core::cloud::State;
            m = m
                .item_if(
                    state != State::Kept,
                    "pin",
                    tr("Always Keep on This Computer"),
                    "",
                    Command::KeepFromCloud(true),
                )
                .item_if(
                    state != State::Online || entry.is_dir(),
                    "cloud",
                    tr("Free Up Space"),
                    "",
                    Command::KeepFromCloud(false),
                );
        }
        for phone in &self.phones.list {
            let label = trf!("Send to {name}", name = phone.name);
            m = m.item("smartphone", label, "", Command::SendToPhone(phone.id.clone()));
        }
        m = m.separator();
        if !entry.is_dir() && ferret_core::archive::detect(&entry.path).is_some() {
            m = m
                .item("package-open", tr("Extract Here"), "", Command::ExtractHere)
                .item("folder-output", tr("Extract To…"), "", Command::ExtractTo)
                .item("shield-check", tr("Test Archive"), "", Command::TestArchive);
        }
        m = m.item("package", tr("Compress…"), "", Command::CompressTo).item_if(
            self.can_convert(),
            "repeat",
            tr("Convert to…"),
            "",
            Command::ConvertTo,
        );
        if !entry.is_dir() && ferret_core::image_ops::editable(&entry.path) {
            m = m
                .separator()
                .item(
                    "rotate-cw",
                    tr("Rotate Right"),
                    "",
                    Command::ImageOp(ImageOp::RotateRight),
                )
                .item(
                    "rotate-ccw",
                    tr("Rotate Left"),
                    "",
                    Command::ImageOp(ImageOp::RotateLeft),
                )
                .item(
                    "arrow-left-right",
                    tr("Flip Horizontally"),
                    "",
                    Command::ImageOp(ImageOp::FlipHorizontal),
                )
                .item("scaling", tr("Resize…"), "", Command::ResizeImages)
                .item(
                    "eraser",
                    tr("Strip Metadata"),
                    "",
                    Command::ImageOp(ImageOp::StripMetadata),
                );
        }
        if !actions.is_empty() {
            m = m.separator();
            for (plugin, action, title) in actions {
                let icon = self.plugin_icon(&plugin, &action);
                m = m.item(icon, title, "", Command::RunPluginAction { plugin, action });
            }
        }
        m.separator()
            .item("trash-2", tr("Move to Trash"), "Delete", Command::Trash)
            .item(
                "x",
                tr("Delete Permanently…"),
                "Shift+Delete",
                Command::DeletePermanently,
            )
            .danger()
            .separator()
            .item("shield", tr("Permissions and Dates…"), "", Command::Attributes)
            .item("info", tr("Details…"), "Alt+Enter", Command::Details)
            .item(
                "chart-pie",
                tr("Analyze Disk Usage"),
                "",
                Command::AnalyzeUsage(Some(if entry.is_dir() {
                    entry.path.clone()
                } else {
                    entry.path.parent().map(Path::to_path_buf).unwrap_or_default()
                })),
            )
    }

    pub(super) fn item_menu(&mut self, response: &egui::Response, entry: &Entry, commands: &mut Vec<Command>) {
        let menu_id = egui::Popup::default_response_id(response);
        let keyboard = self.context_target.as_ref() == Some(&entry.path);
        if keyboard {
            egui::Popup::open_id(&response.ctx, menu_id);
            self.context_target = None;
        }
        let touch = response
            .ctx
            .data(|d| d.get_temp::<bool>(egui::Id::unique("ferret-touch")))
            .unwrap_or(false);
        if touch && long_press(response) {
            egui::Popup::open_id(&response.ctx, menu_id);
        }
        if !response.secondary_clicked() && !keyboard && !egui::Popup::is_id_open(&response.ctx, menu_id) {
            return;
        }
        if response.secondary_clicked() || keyboard {
            // Another opening: asked again.
            self.other_programs = None;
        }
        self.ask_other_programs(&response.ctx, entry);
        let menu = self
            .item_menu_def(entry)
            .arranged(&self.settings.menu_layout, &self.settings.menu_pins)
            .pinned_first(&self.settings.menu_pins);
        let menu = self.with_other_programs(menu);
        let plugins = &self.plugins;
        let name_of = |id: &str| {
            let plugin = plugins.iter().find(|p| p.manifest.id == id);
            plugin.map_or_else(|| id.to_owned(), |p| p.manifest.name.clone())
        };
        let (icons, search) = (&mut self.icons, &mut self.menu_search);
        // Its rows close it, but the one that shows the rest.
        egui::Popup::context_menu(response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| commands.extend(menu.show_search(ui, icons, search, &name_of)));
    }

    pub(crate) fn has_own_order(&self) -> bool {
        self.current_dir()
            .is_some_and(|d| self.settings.folder_sorts.contains_key(&*d.to_string_lossy()))
    }

    /// The ways to group the files, with the one in use marked.
    pub(crate) fn group_items(&self, mut menu: Menu) -> Menu {
        use ferret_core::group::GroupBy;
        for by in GroupBy::ALL {
            let icon = match by {
                GroupBy::None => "list",
                GroupBy::Kind => "shapes",
                GroupBy::Date => "calendar",
                GroupBy::Letter => "a-large-small",
                GroupBy::Size => "scale",
            };
            menu = menu.toggle(
                icon,
                by.label(),
                "",
                self.settings.group_for(self.tab().location.place().as_deref()) == by,
                Command::GroupBy(by),
            );
        }
        menu
    }

    pub fn background_menu_def(&self) -> Menu {
        let hidden = self.settings.show_hidden;
        let cut = self.clipboard.as_ref().is_some_and(|clip| clip.cut);
        let mut m = Menu::new()
            .item("folder-plus", tr("New Folder…"), "Ctrl+Shift+N", Command::NewFolder)
            .item("file-plus", tr("New File…"), "Ctrl+Alt+N", Command::NewFile);
        m = self
            .template_items(m)
            .item(
                "terminal",
                tr("Open in Terminal"),
                "Shift+F4",
                Command::OpenInTerminal(None),
            )
            .separator()
            .item(
                "clipboard-paste",
                if cut { tr("Move here") } else { tr("Paste") },
                "Ctrl+V",
                Command::Paste,
            )
            .enabled(self.clipboard.is_some())
            .item_if(
                self.clipboard.is_some() && self.current_dir().is_some(),
                "link",
                tr("Paste as Link"),
                "",
                Command::PasteLink,
            )
            .item("list-checks", tr("Select All"), "Ctrl+A", Command::SelectAll)
            .separator()
            .item(
                "layout-list",
                tr("Apply This View to All Subfolders"),
                "",
                Command::ApplyViewToSubfolders,
            )
            .toggle(
                "arrow-up-down",
                tr("Keep Own Order and Columns Here"),
                "",
                self.has_own_order(),
                Command::ToggleFolderSort,
            )
            .item_if(
                self.current_dir().is_some_and(|d| self.settings.has_profile(&d)),
                "eraser",
                tr("Forget This Folder's View and Order"),
                "",
                Command::ForgetFolder,
            )
            .toggle("eye", tr("Show Hidden Files"), "Ctrl+H", hidden, Command::ToggleHidden)
            .item("refresh-cw", tr("Refresh"), "Ctrl+R", Command::Refresh);
        let actions = self.plugin_actions_background();
        if !actions.is_empty() {
            m = m.separator();
            for (plugin, action, title) in actions {
                let icon = self.plugin_icon(&plugin, &action);
                m = m.item(icon, title, "", Command::RunPluginAction { plugin, action });
            }
        }
        if let Some(dir) = self.tab().location.dir() {
            let dir = dir.to_path_buf();
            let pinned = self.settings.is_pinned_place(&dir);
            let starred = self.settings.is_favorite(&dir);
            m = m
                .separator()
                .item(
                    if pinned { "pin-off" } else { "pin" },
                    if pinned {
                        tr("Unpin Folder from Sidebar")
                    } else {
                        tr("Pin Folder to Sidebar")
                    },
                    "",
                    Command::TogglePinnedPlace(dir.clone()),
                )
                .item(
                    if starred { "star-off" } else { "star" },
                    if starred {
                        tr("Remove Folder from Starred")
                    } else {
                        tr("Add Folder to Starred")
                    },
                    "",
                    Command::ToggleFavorite(dir),
                );
        }
        m.separator()
            .item("info", tr("Folder Details…"), "Alt+Enter", Command::Details)
            .item(
                "chart-pie",
                tr("Analyze Disk Usage"),
                "Ctrl+Shift+U",
                Command::AnalyzeUsage(None),
            )
    }

    pub(super) fn background_menu(&mut self, response: &egui::Response, commands: &mut Vec<Command>) {
        let menu = match self.tab().location {
            Location::Dir(_) => self.background_menu_def(),
            Location::Server(..) => self.server_background_menu(),
            _ => return,
        };
        let mut menu = menu.pinned_first(&self.settings.menu_pins);
        let menu_id = egui::Popup::default_response_id(response);
        if response.secondary_clicked() {
            // Another opening: asked again.
            self.other_programs = None;
        }
        if response.secondary_clicked() || egui::Popup::is_id_open(&response.ctx, menu_id) {
            self.ask_other_programs_here(&response.ctx);
            menu = self.with_other_programs(menu);
        }
        let plugins = &self.plugins;
        let name_of = |id: &str| {
            let plugin = plugins.iter().find(|p| p.manifest.id == id);
            plugin.map_or_else(|| id.to_owned(), |p| p.manifest.name.clone())
        };
        let (icons, search) = (&mut self.icons, &mut self.menu_search);
        response.context_menu(|ui| commands.extend(menu.show_search(ui, icons, search, &name_of)));
    }
}

/// A held, nearly still primary press. Touch mode opens the item menu from it.
fn long_press(response: &egui::Response) -> bool {
    if response.dragged() || !response.hovered() {
        return false;
    }
    response.ctx.input(|input| {
        input.pointer.primary_down()
            && input
                .pointer
                .press_start_time()
                .is_some_and(|start| input.time - start >= 0.5)
            && input.pointer.velocity().length() < 40.0
    })
}
