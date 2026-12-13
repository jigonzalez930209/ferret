//! Modal prompts, copy windows, dialogs and toasts.
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use ferret_core::format;

use crate::app::{App, PromptKind};
use crate::commands::Command;

impl App {
    pub fn ui_overlays(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let ctx = ui.ctx().clone();
        self.ui_copies(&ctx);
        self.ui_details(&ctx);
        self.ui_settings(&ctx);
        self.ui_prompt(&ctx);
        self.ui_confirm_delete(&ctx);
        self.ui_plugin_output(&ctx);
        self.ui_update_dialog(&ctx);
        let _ = self.toasts.show(&ctx, &mut self.icons);
        if let Some(path) = self.anim.paint_overlays(&ctx, self.theme.reduced_motion()) {
            commands.push(Command::OpenInNewWindow(path));
        }
        commands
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
}
