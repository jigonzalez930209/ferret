//! Modal prompts, copy windows, dialogs and toasts.
use crate::button::Button;
use crate::cleanup_ui::CleanupTab;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use ferret_core::format;
use ferret_core::image_ops::ImageOp;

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
        Dialog::new("ferret-about", "About Ferret", &mut open)
            .width(400.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Ferret")
                        .size(crate::fonts::size(ui.ctx(), 18.0))
                        .strong(),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!("Version v{}", env!("CARGO_PKG_VERSION")))
                        .font(crate::fonts::monospace(ui.ctx(), 12.5))
                        .color(t.text_muted),
                );
                ui.add_space(8.0);
                ui.label("A fast, native file explorer for Linux, Windows and macOS, written in Rust.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.hyperlink_to("Documentation", "https://jigonzalez930209.github.io/ferret/");
                    ui.label("·");
                    ui.hyperlink_to("GitHub Repository", "https://github.com/jigonzalez930209/ferret");
                });
                ui.add_space(10.0);
                if Button::new("Check for Updates…")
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
            PromptKind::NewFolder => ("New Folder", "Name", "Create", ""),
            PromptKind::NewFile => ("New File", "Name", "Create", ""),
            PromptKind::CopyTo => (
                "Copy To",
                "Destination folder",
                "Copy",
                "Copied with the Ferret copier.",
            ),
            PromptKind::MoveTo => ("Move To", "Destination folder", "Move", "Moved with the Ferret copier."),
            PromptKind::ExtractTo => (
                "Extract To",
                "Destination folder",
                "Extract",
                "Created if it does not exist.",
            ),
            PromptKind::ArchivePassword => (
                "Password Needed",
                "Password",
                "Unlock",
                "This archive is encrypted. The password is kept until Ferret closes.",
            ),
            PromptKind::ResizeImages => (
                "Resize Images",
                "Longest side in pixels",
                "Resize",
                "Saved as new files (name-1920px.jpg); smaller images keep their size.",
            ),
            PromptKind::SaveWorkspace => (
                "Save Layout",
                "Name",
                "Save",
                "Keeps which panels are open and how wide they are.",
            ),
            PromptKind::ExportSettings => (
                "Export Settings",
                "File",
                "Export",
                "Themes, shortcuts, layout and options. No folders, labels, servers or permissions.",
            ),
            PromptKind::ImportSettings => (
                "Import Settings",
                "File",
                "Import",
                "Replaces your options; your folders, labels, servers and permissions stay.",
            ),
            PromptKind::ExportKeys => ("Export Shortcuts", "File", "Export", "Only the shortcuts you changed."),
            PromptKind::ImportKeys => (
                "Import Shortcuts",
                "File",
                "Import",
                "Replaces the shortcuts you changed.",
            ),
            PromptKind::ConvertImages => (
                "Convert Images",
                "Format: png, jpg, webp, bmp, tiff or gif",
                "Convert",
                "Saved next to the originals, which are kept.",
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
        let message = format!("{what} will be deleted permanently. This cannot be undone.");
        let action = ConfirmDialog::new("Delete permanently?", &message)
            .confirm("Delete")
            .cancel("Cancel")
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
                    if Button::new("Copy").variant(ButtonVariant::Secondary).show(ui).clicked() {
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
            ("New Tab", "Ctrl+T", Command::NewTab),
            ("Duplicate Tab", "Ctrl+Shift+D", Command::DuplicateTab),
            ("Reopen Closed Tab", "Ctrl+Shift+T", Command::ReopenClosedTab),
            ("Next Tab", "Ctrl+Tab", Command::NextTab),
            ("Previous Tab", "Ctrl+Shift+Tab", Command::PrevTab),
            ("Close Tab", "Ctrl+W", Command::CloseCurrentTab),
            ("Pin / Unpin Tab", "Ctrl+P", Command::TogglePinTab),
            ("Close Other Tabs", "", Command::CloseOtherTabs),
            ("Close Tabs to the Right", "", Command::CloseTabsToRight),
            ("Move Tab Left", "", Command::MoveTabLeft),
            ("Move Tab Right", "", Command::MoveTabRight),
            ("Compare Folder with Next Tab", "", Command::CompareWithNextTab),
            ("View as List", "Ctrl+1", Command::SetView(ViewMode::List)),
            ("View as Grid", "Ctrl+2", Command::SetView(ViewMode::Grid)),
            ("Toggle Gallery (Large Thumbnails)", "", Command::ToggleGallery),
            ("Usage Report (Largest, Old Files, Changes)", "", Command::UsageReport),
            (
                "Connect to Server… (SFTP, SMB, WebDAV, FTP)",
                "",
                Command::ConnectServer(None),
            ),
            (
                "Automation Rules… (organize Downloads, auto-extract)",
                "",
                Command::AutomationRules,
            ),
            ("Find Duplicate Files…", "", Command::Cleanup(CleanupTab::Duplicates)),
            ("Find Similar Pictures…", "", Command::Cleanup(CleanupTab::Similar)),
            (
                "Clean Up Build Files & Caches…",
                "",
                Command::Cleanup(CleanupTab::Suggestions),
            ),
            (
                "Find Empty Folders & Broken Links…",
                "",
                Command::Cleanup(CleanupTab::Leftovers),
            ),
            ("Manage Trash…", "", Command::Cleanup(CleanupTab::Trash)),
            ("Rotate Images Right", "", Command::ImageOp(ImageOp::RotateRight)),
            ("Rotate Images Left", "", Command::ImageOp(ImageOp::RotateLeft)),
            (
                "Flip Images Horizontally",
                "",
                Command::ImageOp(ImageOp::FlipHorizontal),
            ),
            ("Flip Images Vertically", "", Command::ImageOp(ImageOp::FlipVertical)),
            ("Strip Image Metadata", "", Command::ImageOp(ImageOp::StripMetadata)),
            ("Resize Images…", "", Command::ResizeImages),
            ("Convert Images…", "", Command::ConvertImages),
            ("View as Columns", "Ctrl+3", Command::SetView(ViewMode::Columns)),
            ("View Disk Usage Map", "Ctrl+4", Command::SetView(ViewMode::Map)),
            (
                "Analyze Disk Usage in New Tab",
                "Ctrl+Shift+U",
                Command::AnalyzeUsage(None),
            ),
            ("Toggle Previewer", "Space", Command::TogglePreview),
            (
                "Expand Preview in Lightbox",
                "Shift+Space",
                Command::TogglePreviewLightbox,
            ),
            ("Toggle Sidebar", "F9", Command::ToggleSidebar),
            ("Split into Two Folders", "F3", Command::ToggleSplit),
            ("Use the Other Folder", "F8", Command::FocusOtherPane),
            ("Toggle Hidden Files", "Ctrl+H", Command::ToggleHidden),
            ("Search in Folder", "Ctrl+F", Command::Find),
            ("Edit Path", "Ctrl+L", Command::EditPath),
            ("Refresh", "Ctrl+R", Command::Refresh),
            ("Plugin Marketplace…", "", Command::OpenMarketplace),
            ("Settings…", "Ctrl+,", Command::Settings),
            ("Check for Updates…", "", Command::CheckUpdates),
            ("About Ferret…", "", Command::About),
            ("Zoom In", "Ctrl++", Command::ZoomIn),
            ("Zoom Out", "Ctrl+-", Command::ZoomOut),
            ("Save Filter as Smart Collection", "", Command::SaveFilterAsCollection),
            ("Label: Red", "", Command::SetLabel(Some("red".into()))),
            ("Label: Orange", "", Command::SetLabel(Some("orange".into()))),
            ("Label: Yellow", "", Command::SetLabel(Some("yellow".into()))),
            ("Label: Green", "", Command::SetLabel(Some("green".into()))),
            ("Label: Blue", "", Command::SetLabel(Some("blue".into()))),
            ("Label: Purple", "", Command::SetLabel(Some("purple".into()))),
            ("Label: Gray", "", Command::SetLabel(Some("gray".into()))),
            ("Clear Label", "", Command::SetLabel(None)),
            ("Batch Rename Selection…", "F2", Command::BatchRename),
            ("Undo", "Ctrl+Z", Command::Undo),
            ("Redo", "Ctrl+Shift+Z", Command::Redo),
            ("Undo History…", "", Command::UndoHistory),
            ("Permissions and Dates…", "", Command::Attributes),
            ("Keyboard Shortcuts…", "?", Command::CheatSheet),
            ("Guide…", "", Command::Guide),
            ("What's New…", "", Command::WhatsNew),
            ("Welcome Tour…", "", Command::Welcome),
            ("Send Feedback…", "", Command::Feedback),
            ("Diagnostic Report…", "", Command::Diagnostics),
            ("Customize Toolbar…", "", Command::CustomizeToolbar),
            ("Save Layout…", "", Command::SaveWorkspace),
            ("Export Settings…", "", Command::ExportSettings),
            ("Import Settings…", "", Command::ImportSettings),
            ("Swap the Two Folders", "", Command::SwapPanes),
            ("Synchronize the Two Folders' Navigation", "", Command::ToggleSyncPanes),
            ("Update Other Side…", "", Command::SyncToOther),
            ("Keep Own Order for This Folder", "", Command::ToggleFolderSort),
            ("Forget This Folder's View and Order", "", Command::ForgetFolder),
            ("Clear Recent Files and Frequent Folders", "", Command::ClearHistory),
            ("Reset Zoom", "Ctrl+0", Command::ZoomReset),
            ("Apply This View to All Subfolders", "", Command::ApplyViewToSubfolders),
            ("Extract Here", "", Command::ExtractHere),
            ("Extract To…", "", Command::ExtractTo),
            ("Compress…", "", Command::CompressTo),
            ("Test Archive", "", Command::TestArchive),
            ("Compare Two Files", "Alt+D", Command::CompareFiles),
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
        Dialog::new("ferret-command-palette", "Command Palette", &mut open)
            .width(460.0)
            .show(ctx, |ui| {
                let edit = ui.add(
                    crate::fonts::field(&mut self.palette_query)
                        .desired_width(f32::INFINITY)
                        .hint_text("Type a command or shortcut…"),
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
                        ui.label(RichText::new("No matching commands.").color(t.text_muted));
                        return;
                    }
                    for (idx, (label, shortcut, cmd)) in filtered.iter().enumerate() {
                        let selected = idx == self.palette_selected;
                        let row_w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 28.0), Sense::click());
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
