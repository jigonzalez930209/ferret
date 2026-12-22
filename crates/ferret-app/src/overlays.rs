//! Modal prompts, copy windows, dialogs and toasts.
use crate::button::Button;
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
        commands.extend(self.ui_automation(&ctx));
        commands.extend(self.ui_command_palette(&ctx));
        self.ui_prompt(&ctx);
        self.ui_batch_rename(&ctx);
        self.ui_confirm_delete(&ctx);
        self.ui_plugin_output(&ctx);
        self.ui_update_dialog(&ctx);
        self.ui_undo_history(&ctx);
        self.ui_help(&ctx);
        self.ui_attributes(&ctx);
        self.paint_fade(&ctx);
        self.ui_icon_picker(&ctx);
        self.ui_sync(&ctx);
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

    fn ui_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        let t = crisol::theme::current(ctx);
        let mut check_updates = false;
        Dialog::new("ferret-about", tr("About Ferret"), &mut open)
            .width(400.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Ferret")
                        .size(crate::fonts::size(ui.ctx(), 18.0))
                        .strong(),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(trf!("Version v{x}", x = env!("CARGO_PKG_VERSION")))
                        .font(crate::fonts::monospace(ui.ctx(), 12.5))
                        .color(t.text_muted),
                );
                ui.add_space(8.0);
                ui.label(tr(
                    "A fast, native file explorer for Linux, Windows and macOS, written in Rust.",
                ));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.hyperlink_to(tr("Documentation"), "https://jigonzalez930209.github.io/ferret/");
                    ui.label("·");
                    ui.hyperlink_to(tr("GitHub Repository"), "https://github.com/jigonzalez930209/ferret");
                });
                ui.add_space(10.0);
                if Button::new(tr("Check for Updates…"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    check_updates = true;
                }
            });
        if check_updates {
            self.about_open = false;
            self.check_for_updates();
        } else if !open {
            self.about_open = false;
        }
    }

    fn ui_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.prompt else { return };
        let (title, label, confirm, description) = match prompt.kind {
            PromptKind::NewFolder => (tr("New Folder"), tr("Name"), tr("Create"), ""),
            PromptKind::NewFile => (tr("New File"), tr("Name"), tr("Create"), ""),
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
            PromptKind::ConvertImages => (
                tr("Convert Images"),
                tr("Format: png, jpg, webp, bmp, tiff or gif"),
                tr("Convert"),
                tr("Saved next to the originals, which are kept."),
            ),
        };
        let error = prompt.error.clone();
        let action = NameDialog::new(title, label, &mut prompt.text)
            .description(description)
            .confirm(confirm)
            .error(error.as_deref())
            .show(ctx);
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

    fn ui_plugin_output(&mut self, ctx: &egui::Context) {
        let Some((name, text)) = &self.plugin_output else {
            return;
        };
        let mut open = true;
        let title = name.clone();
        let text = text.clone();
        Dialog::new("ferret-plugin-output", &title, &mut open)
            .width(560.0)
            .show(ctx, |ui| {
                egui::ScrollArea::both().max_height(400.0).show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&text).font(crate::fonts::monospace(ui.ctx(), 12.0)))
                            .selectable(true),
                    );
                });
                ui.horizontal(|ui| {
                    if Button::new(tr("Copy"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked()
                    {
                        ui.ctx().copy_text(text.clone());
                    }
                });
            });
        if !open {
            self.plugin_output = None;
        }
    }

    fn ui_command_palette(&mut self, ctx: &egui::Context) -> Vec<Command> {
        use crisol::egui::{Key, Sense};
        use crisol::theme;
        use ferret_core::settings::ViewMode;

        if !self.palette_open {
            return Vec::new();
        }
        let entries: Vec<(&str, &str, Command)> = vec![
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
            (tr("Convert Images…"), "", Command::ConvertImages),
            (tr("View as Columns"), "Ctrl+3", Command::SetView(ViewMode::Columns)),
            (tr("View Disk Usage Map"), "Ctrl+4", Command::SetView(ViewMode::Map)),
            (
                tr("Analyze Disk Usage in New Tab"),
                "Ctrl+Shift+U",
                Command::AnalyzeUsage(None),
            ),
            (tr("Toggle Previewer"), "Space", Command::TogglePreview),
            (
                tr("Expand Preview in Lightbox"),
                "Shift+Space",
                Command::TogglePreviewLightbox,
            ),
            (tr("Toggle Sidebar"), "F9", Command::ToggleSidebar),
            (tr("Split into Two Folders"), "F3", Command::ToggleSplit),
            (tr("Use the Other Folder"), "F8", Command::FocusOtherPane),
            (tr("Toggle Hidden Files"), "Ctrl+H", Command::ToggleHidden),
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
            (tr("Export Settings…"), "", Command::ExportSettings),
            (tr("Import Settings…"), "", Command::ImportSettings),
            (tr("Swap the Two Folders"), "", Command::SwapPanes),
            (
                tr("Synchronize the Two Folders' Navigation"),
                "",
                Command::ToggleSyncPanes,
            ),
            (tr("Update Other Side…"), "", Command::SyncToOther),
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
        // Show the keys the user actually has, not the defaults.
        let overrides = self.settings.keybindings.clone();
        let table = crate::commands::bindings();
        let entries: Vec<(&str, String, Command)> = entries
            .into_iter()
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
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.label(RichText::new(tr("No matching commands.")).color(t.text_muted));
                        return;
                    }
                    for (idx, (label, shortcut, cmd)) in filtered.iter().enumerate() {
                        let selected = idx == self.palette_selected;
                        let row_w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 28.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, *label));
                        if selected {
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
