//! Modal prompts, copy windows, dialogs and toasts.
use crate::cleanup_ui::CleanupTab;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::image_ops::ImageOp;
use ferret_core::trf;

use crate::app::{App, PromptKind};
use crate::commands::Command;

impl App {
    pub fn ui_overlays(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let ctx = ui.ctx().clone();
        self.ui_copies(&ctx);
        self.ui_archive_jobs(&ctx);
        self.ui_image_jobs(&ctx);
        self.ui_compress(&ctx);
        self.ui_diff(&ctx);
        self.ui_details(&ctx);
        self.ui_settings(&ctx);
        commands.extend(self.ui_preview_lightbox(&ctx));
        commands.extend(self.ui_cleanup(&ctx));
        self.ui_connect(&ctx);
        commands.extend(self.ui_plugin_consent(&ctx));
        self.ui_batch(&ctx);
        self.ui_plugin_working(&ctx);
        commands.extend(self.ui_automation(&ctx));
        commands.extend(self.ui_command_palette(&ctx));
        commands.extend(self.ui_goto(&ctx));
        self.ui_prompt(&ctx);
        self.ui_batch_rename(&ctx);
        self.ui_confirm_delete(&ctx);
        commands.extend(self.ui_dropped(&ctx));
        commands.extend(self.ui_convert_menu(&ctx));
        commands.extend(self.ui_plugin_windows(&ctx));
        self.ui_plugin_ask(&ctx);
        self.ui_plugin_form(&ctx);
        commands.extend(self.ui_listener_asks(&ctx));
        self.ui_update_dialog(&ctx);
        self.ui_undo_history(&ctx);
        self.ui_help(&ctx);
        self.ui_attributes(&ctx);
        self.ui_drive_tool(&ctx);
        self.paint_fade(&ctx);
        self.ui_icon_picker(&ctx);
        self.ui_sync(&ctx);
        self.ui_pairs(&ctx);
        self.ui_about(&ctx);
        for event in self.toasts.show(&ctx, &mut self.icons) {
            match event {
                crisol::components::ToastEvent::Action(id) => {
                    if let Some(i) = self.toast_actions.iter().position(|(t, _)| *t == id) {
                        commands.push(self.toast_actions.remove(i).1);
                    }
                }
                crisol::components::ToastEvent::Closed(id) | crisol::components::ToastEvent::Expired(id) => {
                    self.toast_actions.retain(|(t, _)| *t != id)
                }
                _ => {}
            }
        }
        if let Some(path) = self.anim.paint_overlays(&ctx, self.theme.reduced_motion()) {
            commands.push(Command::OpenInNewWindow(path));
        }
        commands
    }

    fn ui_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.prompt else {
            self.prompt_shown = None;
            return;
        };
        let opens = self.prompt_shown.replace(prompt.kind) != Some(prompt.kind);
        if opens {
            // The dialog takes the keyboard only when nobody has it.
            ctx.memory_mut(|m| m.stop_text_input());
        }
        let (title, label, confirm, description) = match prompt.kind {
            PromptKind::NewFolder => (tr("New Folder"), tr("Name"), tr("Create"), ""),
            PromptKind::NewFile => (tr("New File"), tr("Name"), tr("Create"), ""),
            PromptKind::NewFromTemplate => (tr("New From a Template"), tr("Name"), tr("Create"), ""),
            PromptKind::CopyTo => (
                tr("Copy To"),
                tr("Destination folder"),
                tr("Copy"),
                tr("Copied with the Ferret copier."),
            ),
            PromptKind::MoveTo => (
                tr("Move To"),
                tr("Destination folder"),
                tr("Move"),
                tr("Moved with the Ferret copier."),
            ),
            PromptKind::ExtractTo => (
                tr("Extract To"),
                tr("Destination folder"),
                tr("Extract"),
                tr("Created if it does not exist."),
            ),
            PromptKind::ArchivePassword => (
                tr("Password Needed"),
                tr("Password"),
                tr("Unlock"),
                tr("This archive is encrypted. The password is kept until Ferret closes."),
            ),
            PromptKind::ResizeImages => (
                tr("Resize Images"),
                tr("Longest side in pixels"),
                tr("Resize"),
                tr("Saved as new files (name-1920px.jpg); smaller images keep their size."),
            ),
            PromptKind::SaveWorkspace => (
                tr("Save Layout"),
                tr("Name"),
                tr("Save"),
                tr("Keeps which panels are open and how wide they are."),
            ),
            PromptKind::SaveTabGroup => (
                tr("Save These Tabs"),
                tr("Name"),
                tr("Save"),
                tr("Keeps the open folders, to come back to them from the Command Palette."),
            ),
            PromptKind::ExportSettings => (
                tr("Export Settings"),
                tr("File"),
                tr("Export"),
                tr("Themes, shortcuts, layout and options. No folders, labels, servers or permissions."),
            ),
            PromptKind::ImportSettings => (
                tr("Import Settings"),
                tr("File"),
                tr("Import"),
                tr("Replaces your options; your folders, labels, servers and permissions stay."),
            ),
            PromptKind::ExportKeys => (
                tr("Export Shortcuts"),
                tr("File"),
                tr("Export"),
                tr("Only the shortcuts you changed."),
            ),
            PromptKind::ImportKeys => (
                tr("Import Shortcuts"),
                tr("File"),
                tr("Import"),
                tr("Replaces the shortcuts you changed."),
            ),
        };
        let error = prompt.error.clone();
        let action = NameDialog::new(title, label, &mut prompt.text)
            .description(description)
            .confirm(confirm)
            .error(error.as_deref())
            .show(ctx);
        // The field remembers the cursor of the last time, which was for another text.
        if opens && let Some(field) = ctx.memory(|m| m.focused()) {
            let end = match prompt.kind {
                PromptKind::NewFile | PromptKind::NewFromTemplate => {
                    prompt.text.rfind('.').unwrap_or(prompt.text.len())
                }
                _ => prompt.text.len(),
            };
            let end = prompt.text[..end].chars().count();
            let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
            let range = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end));
            state.cursor.set_char_range(Some(range));
            state.store(ctx, field);
        }
        match action {
            Some(PromptAction::Submit) => self.submit_prompt(),
            Some(_) => self.prompt = None,
            None => {}
        }
    }

    fn ui_confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(paths) = &self.confirm_delete else { return };
        let what = match paths.as_slice() {
            [one] => format!(
                "\"{}\"",
                one.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ),
            many => format::items(many.len() as u64),
        };
        let message = trf!(
            "{what} will be deleted permanently. This cannot be undone.",
            what = what
        );
        let action = ConfirmDialog::new(tr("Delete permanently?"), &message)
            .confirm(tr("Delete"))
            .cancel(tr("Cancel"))
            .danger(true)
            .show(ctx);
        match action {
            Some(PromptAction::Submit) => {
                if let Some(paths) = self.confirm_delete.take() {
                    self.delete_permanently(paths);
                }
            }
            Some(_) => self.confirm_delete = None,
            None => {}
        }
    }

    fn ui_command_palette(&mut self, ctx: &egui::Context) -> Vec<Command> {
        use crisol::egui::{Key, Sense};
        use crisol::theme;
        use ferret_core::group::GroupBy;
        use ferret_core::settings::{PaneLayout, ViewMode};

        if !self.palette_open {
            return Vec::new();
        }
        let background = self.listener_commands();
        let mut entries: Vec<(&str, &str, Command)> = vec![
            (tr("Go Anywhere…"), "Ctrl+G", Command::GoAnywhere),
            (tr("New Tab"), "Ctrl+T", Command::NewTab),
            (tr("Duplicate Tab"), "Ctrl+Shift+D", Command::DuplicateTab),
            (tr("Reopen Closed Tab"), "Ctrl+Shift+T", Command::ReopenClosedTab),
            (tr("Next Tab"), "Ctrl+Tab", Command::NextTab),
            (tr("Previous Tab"), "Ctrl+Shift+Tab", Command::PrevTab),
            (tr("Close Tab"), "Ctrl+W", Command::CloseCurrentTab),
            (tr("Pin / Unpin Tab"), "Ctrl+P", Command::TogglePinTab),
            (tr("Close Other Tabs"), "", Command::CloseOtherTabs),
            (tr("Close Tabs to the Right"), "", Command::CloseTabsToRight),
            (tr("Move Tab Left"), "", Command::MoveTabLeft),
            (tr("Move Tab Right"), "", Command::MoveTabRight),
            (tr("Compare Folder with Next Tab"), "", Command::CompareWithNextTab),
            (tr("New Folder…"), "Ctrl+Shift+N", Command::NewFolder),
            (tr("New File…"), "Ctrl+Alt+N", Command::NewFile),
            (tr("Change the Right-Click Menu"), "", Command::ArrangeMenu),
            (tr("Folder of Templates"), "", Command::OpenTemplates),
            (tr("Use as a Template"), "", Command::UseAsTemplate),
            (
                tr("Create Link"),
                "",
                Command::MakeLink(ferret_core::links::Kind::Symbolic),
            ),
            (
                tr("Create Hard Link"),
                "",
                Command::MakeLink(ferret_core::links::Kind::Hard),
            ),
            (tr("Paste as Link"), "", Command::PasteLink),
            (tr("Cut"), "Ctrl+X", Command::Cut),
            (tr("Copy"), "Ctrl+C", Command::Copy),
            (tr("Paste"), "Ctrl+V", Command::Paste),
            (tr("Copy to…"), "F5", Command::CopyTo),
            (tr("Move to…"), "F6", Command::MoveTo),
            (tr("Rename"), "F2", Command::Rename),
            (tr("Move to Trash"), "Delete", Command::Trash),
            (tr("Delete Permanently…"), "Shift+Delete", Command::DeletePermanently),
            (tr("Select All"), "Ctrl+A", Command::SelectAll),
            (tr("Copy Path"), "Ctrl+Shift+C", Command::CopyPath),
            (tr("View as List"), "Ctrl+1", Command::SetView(ViewMode::List)),
            (tr("View as Grid"), "Ctrl+2", Command::SetView(ViewMode::Grid)),
            (tr("Toggle Gallery (Large Thumbnails)"), "", Command::ToggleGallery),
            (
                tr("Usage Report (Largest, Old Files, Changes)"),
                "",
                Command::UsageReport,
            ),
            (
                tr("Connect to Server… (SFTP, SMB, WebDAV, FTP)"),
                "",
                Command::ConnectServer(None),
            ),
            (
                tr("Automation Rules… (organize Downloads, auto-extract)"),
                "",
                Command::AutomationRules,
            ),
            (
                tr("Find Duplicate Files…"),
                "",
                Command::Cleanup(CleanupTab::Duplicates),
            ),
            (tr("Find Similar Pictures…"), "", Command::Cleanup(CleanupTab::Similar)),
            (
                tr("Clean Up Build Files & Caches…"),
                "",
                Command::Cleanup(CleanupTab::Suggestions),
            ),
            (
                tr("Find Empty Folders & Broken Links…"),
                "",
                Command::Cleanup(CleanupTab::Leftovers),
            ),
            (tr("Manage Trash…"), "", Command::Cleanup(CleanupTab::Trash)),
            (tr("Rotate Images Right"), "", Command::ImageOp(ImageOp::RotateRight)),
            (tr("Rotate Images Left"), "", Command::ImageOp(ImageOp::RotateLeft)),
            (
                tr("Flip Images Horizontally"),
                "",
                Command::ImageOp(ImageOp::FlipHorizontal),
            ),
            (
                tr("Flip Images Vertically"),
                "",
                Command::ImageOp(ImageOp::FlipVertical),
            ),
            (tr("Strip Image Metadata"), "", Command::ImageOp(ImageOp::StripMetadata)),
            (tr("Resize Images…"), "", Command::ResizeImages),
            (tr("Convert to…"), "", Command::ConvertTo),
            (tr("View as Columns"), "Ctrl+3", Command::SetView(ViewMode::Columns)),
            (tr("View as Photos"), "Ctrl+5", Command::SetView(ViewMode::Photos)),
            (tr("View Disk Usage Map"), "Ctrl+4", Command::SetView(ViewMode::Map)),
            (
                tr("Analyze Disk Usage in New Tab"),
                "Ctrl+Shift+U",
                Command::AnalyzeUsage(None),
            ),
            (tr("Do Not Group"), "", Command::GroupBy(GroupBy::None)),
            (tr("Group by Kind"), "", Command::GroupBy(GroupBy::Kind)),
            (tr("Group by Date"), "", Command::GroupBy(GroupBy::Date)),
            (tr("Group by First Letter"), "", Command::GroupBy(GroupBy::Letter)),
            (tr("Group by Size"), "", Command::GroupBy(GroupBy::Size)),
            (tr("Toggle Previewer"), "Space", Command::TogglePreview),
            (
                tr("Expand Preview in Lightbox"),
                "Shift+Space",
                Command::TogglePreviewLightbox,
            ),
            (tr("Open or Close the Drawer"), "Ctrl+Alt+B", Command::ToggleDrawer),
            (tr("Add to the Drawer"), "Ctrl+Shift+B", Command::AddToDrawer),
            (tr("Copy the Drawer Here"), "", Command::DrawerCopyHere),
            (tr("Move the Drawer Here"), "", Command::DrawerMoveHere),
            (tr("Empty the Drawer"), "", Command::ClearDrawer),
            (tr("Toggle Sidebar"), "F9", Command::ToggleSidebar),
            (tr("Show or hide the terminal"), "F4", Command::ToggleTerminal),
            (tr("Split into Two Folders"), "F3", Command::ToggleSplit),
            (tr("Use the Other Folder"), "F8", Command::FocusOtherPane),
            (tr("Add Another Folder"), "Shift+F3", Command::AddPane),
            (tr("Close This Side"), "Ctrl+F3", Command::ClosePane(None)),
            (
                tr("Folders in Two Columns"),
                "",
                Command::SetPaneLayout(PaneLayout::Auto),
            ),
            (
                tr("Folders in a Row of Columns"),
                "",
                Command::SetPaneLayout(PaneLayout::Columns),
            ),
            (
                tr("Folders One Above the Other"),
                "",
                Command::SetPaneLayout(PaneLayout::Rows),
            ),
            (tr("Tabs in the Sidebar"), "", Command::ToggleVerticalTabs),
            (tr("Toggle Hidden Files"), "Ctrl+H", Command::ToggleHidden),
            (
                tr("Folder Tree in the Sidebar"),
                "",
                Command::ToggleSidebarSection("tree"),
            ),
            (tr("Hide the Selection in Ferret"), "", Command::HideSelection),
            (tr("Search in Folder"), "Ctrl+F", Command::Find),
            (tr("Edit Path"), "Ctrl+L", Command::EditPath),
            (tr("Refresh"), "Ctrl+R", Command::Refresh),
            (tr("Plugin Marketplace…"), "", Command::OpenMarketplace),
            (tr("Settings…"), "Ctrl+,", Command::Settings),
            (tr("Check for Updates…"), "", Command::CheckUpdates),
            (tr("About Ferret…"), "", Command::About),
            (tr("Zoom In"), "Ctrl++", Command::ZoomIn),
            (tr("Zoom Out"), "Ctrl+-", Command::ZoomOut),
            (
                tr("Save Filter as Smart Collection"),
                "",
                Command::SaveFilterAsCollection,
            ),
            (tr("Label: Red"), "", Command::SetLabel(Some("red".into()))),
            (tr("Label: Orange"), "", Command::SetLabel(Some("orange".into()))),
            (tr("Label: Yellow"), "", Command::SetLabel(Some("yellow".into()))),
            (tr("Label: Green"), "", Command::SetLabel(Some("green".into()))),
            (tr("Label: Blue"), "", Command::SetLabel(Some("blue".into()))),
            (tr("Label: Purple"), "", Command::SetLabel(Some("purple".into()))),
            (tr("Label: Gray"), "", Command::SetLabel(Some("gray".into()))),
            (tr("Clear Label"), "", Command::SetLabel(None)),
            (tr("Batch Rename Selection…"), "F2", Command::BatchRename),
            (tr("Undo"), "Ctrl+Z", Command::Undo),
            (tr("Redo"), "Ctrl+Shift+Z", Command::Redo),
            (tr("Undo History…"), "", Command::UndoHistory),
            (tr("Permissions and Dates…"), "", Command::Attributes),
            (tr("Keyboard Shortcuts…"), "?", Command::CheatSheet),
            (tr("Guide…"), "", Command::Guide),
            (tr("What's New…"), "", Command::WhatsNew),
            (tr("Welcome Tour…"), "", Command::Welcome),
            (tr("Send Feedback…"), "", Command::Feedback),
            (tr("Diagnostic Report…"), "", Command::Diagnostics),
            (tr("Customize Toolbar…"), "", Command::CustomizeToolbar),
            (tr("Save Layout…"), "", Command::SaveWorkspace),
            (tr("Save These Tabs…"), "", Command::SaveTabGroup),
            (tr("Export Settings…"), "", Command::ExportSettings),
            (tr("Import Settings…"), "", Command::ImportSettings),
            (tr("Swap the Two Folders"), "", Command::SwapPanes),
            (
                tr("Synchronize the Two Folders' Navigation"),
                "",
                Command::ToggleSyncPanes,
            ),
            (tr("Update Other Side…"), "", Command::SyncToOther),
            (tr("Synchronized Folders…"), "", Command::SyncPairs),
            (tr("Keep Own Order for This Folder"), "", Command::ToggleFolderSort),
            (tr("Forget This Folder's View and Order"), "", Command::ForgetFolder),
            (tr("Clear Recent Files and Frequent Folders"), "", Command::ClearHistory),
            (tr("Reset Zoom"), "Ctrl+0", Command::ZoomReset),
            (
                tr("Apply This View to All Subfolders"),
                "",
                Command::ApplyViewToSubfolders,
            ),
            (tr("Extract Here"), "", Command::ExtractHere),
            (tr("Extract To…"), "", Command::ExtractTo),
            (tr("Compress…"), "", Command::CompressTo),
            (tr("Test Archive"), "", Command::TestArchive),
            (tr("Compare Two Files"), "Alt+D", Command::CompareFiles),
        ];
        let groups: Vec<(String, Command)> = self
            .settings
            .tab_groups
            .iter()
            .map(|g| {
                (
                    trf!("Tabs: {name}", name = g.name),
                    Command::OpenTabGroup(Box::new(g.clone())),
                )
            })
            .collect();
        if ferret_core::default_manager::CAN {
            entries.push((tr("Open Folders with Ferret"), "", Command::MakeDefaultManager));
            entries.push((tr("Give Folders Back to the System"), "", Command::GiveBackFolders));
        }
        if ferret_core::default_manager::CAN_TAKE_FILE_WINDOW {
            entries.push((tr("Open and Save Files with Ferret"), "", Command::TakeFileWindow(true)));
            entries.push((tr("Give Open and Save Back"), "", Command::TakeFileWindow(false)));
        }
        for (set, name) in crate::icon_sets::names() {
            entries.push((name, "", Command::UseIcons(set)));
        }
        entries.extend(groups.iter().map(|(label, c)| (label.as_str(), "", c.clone())));
        entries.extend(background.iter().map(|(label, c)| (label.as_str(), "", c.clone())));
        let tools = self.settings.cleanup_tools;
        let offered = |c: &Command| tools || !matches!(c, Command::Cleanup(tab) if *tab != CleanupTab::Trash);
        // Show the keys the user actually has, not the defaults.
        let overrides = self.settings.keybindings.clone();
        let table = crate::commands::bindings();
        let entries: Vec<(&str, String, Command)> = entries
            .into_iter()
            .filter(|(_, _, c)| offered(c))
            .map(|(label, default, cmd)| {
                let keys = table
                    .iter()
                    .find(|b| !b.alias && b.command == cmd)
                    .map(|b| {
                        let (m, k) = crate::commands::effective(b, &overrides);
                        crate::commands::format_shortcut(m, k)
                    })
                    .unwrap_or_else(|| default.to_owned());
                (label, keys, cmd)
            })
            .collect();

        let q = self.palette_query.trim().to_ascii_lowercase();
        let filtered: Vec<_> = entries
            .into_iter()
            .filter(|(label, shortcut, _)| {
                q.is_empty() || label.to_ascii_lowercase().contains(&q) || shortcut.to_ascii_lowercase().contains(&q)
            })
            .collect();
        if !filtered.is_empty() && self.palette_selected >= filtered.len() {
            self.palette_selected = filtered.len() - 1;
        }

        let mut out = Vec::new();
        let mut open = true;
        let t = theme::current(ctx);
        Dialog::new("ferret-command-palette", tr("Command Palette"), &mut open)
            .close(tr("Close"))
            .width(460.0)
            .show(ctx, |ui| {
                let edit = ui.add(
                    crate::fonts::field(&mut self.palette_query)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Type a command or shortcut…")),
                );
                edit.request_focus();
                if ui.input(|i| i.key_pressed(Key::ArrowDown)) && !filtered.is_empty() {
                    self.palette_selected = (self.palette_selected + 1) % filtered.len();
                }
                if ui.input(|i| i.key_pressed(Key::ArrowUp)) && !filtered.is_empty() {
                    self.palette_selected = if self.palette_selected == 0 {
                        filtered.len() - 1
                    } else {
                        self.palette_selected - 1
                    };
                }
                if ui.input(|i| i.key_pressed(Key::Enter))
                    && let Some((_, _, cmd)) = filtered.get(self.palette_selected)
                {
                    out.push(cmd.clone());
                    self.palette_open = false;
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.palette_open = false;
                }
                ui.add_space(6.0);
                let height = crate::sheet::room(ctx, 300.0);
                let list = egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height);
                // As tall with few as with many.
                list.auto_shrink(false).show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.label(RichText::new(tr("No matching commands.")).color(t.text_muted));
                        return;
                    }
                    for (idx, (label, shortcut, cmd)) in filtered.iter().enumerate() {
                        let selected = idx == self.palette_selected;
                        let row_w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 28.0), Sense::click());
                        crate::views::tell_item(&resp, selected, label);
                        if selected {
                            // The field keeps the keyboard, and this is what is said.
                            ui.ctx().accesskit_node_builder(edit.id, |field| {
                                field.set_active_descendant(resp.id.accesskit_id());
                            });
                            ui.painter().rect_filled(rect, 4.0, t.selection);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, t.hover);
                        }
                        let text_pos = egui::pos2(rect.left() + 8.0, rect.center().y - 7.0);
                        ui.painter().text(
                            text_pos,
                            egui::Align2::LEFT_TOP,
                            *label,
                            crate::fonts::proportional(ui.ctx(), 13.0),
                            t.text,
                        );
                        if !shortcut.is_empty() {
                            let sc_pos = egui::pos2(rect.right() - 8.0, rect.center().y - 6.0);
                            ui.painter().text(
                                sc_pos,
                                egui::Align2::RIGHT_TOP,
                                shortcut.as_str(),
                                crate::fonts::monospace(ui.ctx(), 11.0),
                                t.text_muted,
                            );
                        }
                        if resp.clicked() {
                            out.push(cmd.clone());
                            self.palette_open = false;
                        }
                    }
                });
            });
        if !open {
            self.palette_open = false;
        }
        out
    }
}
