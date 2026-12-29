//! Shortcut cheat sheet, feedback, diagnostics and About dialogs.
use std::collections::BTreeMap;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Rect, RichText, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::settings::Typing;
use ferret_core::trf;

use crate::app::{App, SettingsPage};
use crate::button::Button;
use crate::commands::{self, Command};
use crate::diagrams::{self, Group, hue, stop};
use crate::sheet::{self, Sheet, choices, footer, note, scale, tile, tint};

use super::{feedback_url, two_lines};

/// A shortcut as text, and what it does.
type Keys<'a> = (String, &'a str);

impl App {
    /// The shortcuts in use now, with the user's own keys.
    pub(super) fn ui_cheat_sheet(&mut self, ctx: &egui::Context) {
        if !self.cheat_sheet_open {
            return;
        }
        let mut open = true;
        let mut customize = false;
        let overrides = self.settings.keybindings.clone();
        let kept = egui::Id::unique("ferret-cheat-sheet-state");
        let (mut query, mut held) = ctx
            .data(|d| d.get_temp::<(String, egui::Modifiers)>(kept))
            .unwrap_or((String::new(), egui::Modifiers::COMMAND));
        let frame = Sheet::new("ferret-cheat-sheet", "keyboard", tr("Keyboard Shortcuts"))
            .subtitle(tr("Each color is a group. Point at a key to see what it does."))
            .width(960.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            use egui::Modifiers as M;
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    crate::fonts::field(&mut query)
                        .hint_text(tr("Search a shortcut"))
                        .desired_width(240.0),
                );
                ui.add_space(8.0);
                let options = [
                    (M::NONE, tr("Alone")),
                    (M::COMMAND, "Ctrl"),
                    (M::COMMAND | M::SHIFT, "Ctrl + Shift"),
                    (M::ALT, "Alt"),
                    (M::SHIFT, "Shift"),
                ];
                if let Some(chosen) = choices(ui, Some(held), &options) {
                    held = chosen;
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(sheet::room(ui.ctx(), 560.0) - 40.0)
                .min_scrolled_height(sheet::room(ui.ctx(), 560.0) - 40.0)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 8.0);
                    if query.trim().is_empty() {
                        diagrams::keyboard(ui, held, &overrides);
                        ui.add_space(6.0);
                    }
                    app.shortcut_groups(ui, &query, &overrides);
                });
            footer(ui, |ui| {
                customize = Button::new(tr("Change Shortcuts…"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked();
            });
        });
        open &= !customize;
        ctx.data_mut(|d| {
            if open {
                d.insert_temp(kept, (query, held));
            } else {
                d.remove::<(String, egui::Modifiers)>(kept);
            }
        });
        if customize {
            self.settings_page = SettingsPage::Shortcuts;
            self.settings_open = true;
        }
        self.cheat_sheet_open = open;
    }

    /// A card for each group with its shortcuts, in as many columns as fit.
    fn shortcut_groups(&mut self, ui: &mut egui::Ui, query: &str, overrides: &BTreeMap<String, String>) {
        let t = theme::current(ui.ctx());
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let wanted = |keys: &str, name: &str| {
            let text = format!("{keys} {name}").to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let all = commands::bindings();
        let mut cards: Vec<(&str, &str, Color32, Vec<Keys<'_>>)> = Vec::new();
        for group in Group::ALL {
            let rows: Vec<_> = all
                .iter()
                .filter(|b| !b.alias && Group::of(b.id) == group)
                .map(|b| {
                    let (mods, key) = commands::effective(b, overrides);
                    (commands::format_shortcut(mods, key), b.label)
                })
                .filter(|(keys, name)| wanted(keys, name))
                .collect();
            cards.push((group.name(), group.icon(), group.color(&t), rows));
        }
        let typing = self.settings.typing;
        let chords: Vec<(String, &str)> = match typing {
            Typing::Shortcuts | Typing::Vim => crate::typing::sheet(typing == Typing::Vim),
            Typing::Select | Typing::Filter => Vec::new(),
        };
        let chords: Vec<_> = chords.into_iter().filter(|(k, n)| wanted(k, n)).collect();
        cards.push((tr("One key after the other"), "keyboard", t.text_muted, chords));
        cards.retain(|c| !c.3.is_empty());
        if cards.is_empty() {
            note(ui, tr("Nothing found"));
        }
        let columns = ((ui.available_width() / (290.0 * scale(ui.ctx()))) as usize).clamp(1, 3);
        // Each card goes to the shortest column.
        let mut sides: Vec<(usize, Vec<_>)> = (0..columns).map(|_| (0, Vec::new())).collect();
        for card in cards {
            if let Some(side) = sides.iter_mut().min_by_key(|s| s.0) {
                side.0 += card.3.len() + 3;
                side.1.push(card);
            }
        }
        ui.columns(columns, |cols| {
            for (ui, (_, cards)) in cols.iter_mut().zip(sides) {
                for (name, icon, color, rows) in cards {
                    self.shortcut_card(ui, name, icon, color, &rows);
                    ui.add_space(4.0);
                }
            }
        });
        let how = match typing {
            Typing::Select => tr("Typing a name selects it"),
            Typing::Filter => tr("Typing filters the folder"),
            Typing::Shortcuts | Typing::Vim => return,
        };
        note(ui, how);
    }

    fn shortcut_card(&mut self, ui: &mut egui::Ui, name: &str, icon: &str, color: Color32, rows: &[Keys<'_>]) {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        egui::Frame::new()
            .fill(t.background)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(crisol::style::get(ui.ctx()).container())
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(22.0 * s, 22.0 * s), Sense::hover());
                    tile(self, ui, rect, icon, color);
                    ui.label(RichText::new(name).color(t.text));
                });
                ui.add_space(2.0);
                for (keys, label) in rows {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            sheet::keycaps(ui, keys, t.text);
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let size = crate::fonts::size(ui.ctx(), 12.5);
                                ui.add(egui::Label::new(RichText::new(*label).size(size)).truncate());
                            });
                        });
                    });
                }
            });
    }

    pub(super) fn ui_feedback(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.feedback.take() else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let mut send = false;
        let frame = Sheet::new("ferret-feedback", "message-square", tr("Send Feedback"))
            .subtitle(tr("A problem, an idea or a question"))
            .color(hue(&t, 1))
            .width(620.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            diagrams::flow(
                app,
                ui,
                &[
                    stop("pencil", tr("Write it here"), tr("It stays on this computer")),
                    stop("globe", tr("Read it in the browser"), tr("As a GitHub issue")),
                    stop("send", tr("Publish it there"), tr("Everyone can read it")),
                ],
            );
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .hint_text(tr("What happened, or what would you like?"))
                    .desired_rows(7)
                    .desired_width(f32::INFINITY),
            );
            note(
                ui,
                tr(
                    "Opens a GitHub issue in your browser with this text and your version of Ferret and system. \
                     Nothing is sent until you publish it there, and issues are public.",
                ),
            );
            footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    send = Button::new(tr("Open in Browser"))
                        .enabled(!text.trim().is_empty())
                        .show(ui)
                        .clicked();
                });
            });
        });
        if send {
            self.open_page(&feedback_url(text.trim()));
        } else if open {
            self.feedback = Some(text);
        }
    }

    pub(super) fn ui_diagnostics(&mut self, ctx: &egui::Context) {
        let Some(mut report) = self.diagnostics.take() else {
            return;
        };
        let t = theme::current(ctx);
        let mut open = true;
        let (mut save, mut copy) = (false, false);
        let frame = Sheet::new("ferret-diagnostics", "stethoscope", tr("Diagnostic Report"))
            .subtitle(tr("Helps to find a problem"))
            .color(hue(&t, 2))
            .width(760.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            egui::Frame::new()
                .fill(tint(t.success, 0.14))
                .corner_radius(6)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        app.icons.paint(ui, "shield-check", rect.center(), 17.0, t.success);
                        let text = tr("It is not sent anywhere: read it, then save or copy it for an issue.");
                        ui.add(egui::Label::new(text).wrap());
                    });
                });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(sheet::room(ui.ctx(), 440.0) - 60.0)
                .show(ui, |ui| {
                    let field = ui.add(
                        egui::TextEdit::multiline(&mut report)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                    crate::states::name(ui, &field, tr("Diagnostic Report"));
                });
            footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = Button::new(tr("Save to Downloads")).show(ui).clicked();
                    copy = Button::new(tr("Copy"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked();
                });
            });
        });
        if copy {
            ctx.copy_text(report.clone());
            self.toasts.success(tr("Report copied"));
        }
        if save {
            let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            let path = dir.join(format!("ferret-report-{}.txt", crate::undo_ui::unix_now()));
            match std::fs::write(&path, &report) {
                Ok(()) => {
                    let id = self.toasts.add(
                        Toast::new(ToastKind::Success, trf!("Saved {path}", path = path.display()))
                            .action(tr("Show"))
                            .duration(8.0),
                    );
                    self.toast_actions.push((id, Command::Reveal(path)));
                }
                Err(e) => {
                    self.toasts
                        .error(trf!("Cannot save {path}: {e}", path = path.display(), e = e));
                }
            }
        }
        if open {
            self.diagnostics = Some(report);
        }
    }

    pub(crate) fn ui_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let t = theme::current(ctx);
        let mut open = true;
        let mut run = None;
        let version = trf!("Version v{x}", x = env!("CARGO_PKG_VERSION"));
        let frame = Sheet::new("ferret-about", "logo", tr("About Ferret"))
            .subtitle(&version)
            .width(460.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            ui.add(
                egui::Label::new(tr(
                    "A fast, native file explorer for Linux, Windows and macOS, written in Rust.",
                ))
                .wrap(),
            );
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (n, (icon, name, words)) in [
                ("book-open", tr("Guide"), tr("How everything works, inside Ferret")),
                ("sparkles", tr("What's new"), tr("What changed in the last versions")),
                ("globe", tr("Documentation"), "jigonzalez930209.github.io/ferret"),
                ("code", tr("GitHub Repository"), "github.com/jigonzalez930209/ferret"),
            ]
            .into_iter()
            .enumerate()
            {
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 46.0 * scale(ui.ctx())), Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
                if r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, 6.0, t.hover);
                }
                let side = 30.0 * scale(ui.ctx());
                let at = pos2(rect.left() + 6.0 + side / 2.0, rect.center().y);
                tile(app, ui, Rect::from_center_size(at, vec2(side, side)), icon, hue(&t, n));
                let left = at.x + side / 2.0 + 12.0;
                two_lines(ui, pos2(left, rect.top() + 6.0), rect.right() - left, name, words);
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    match n {
                        0 => run = Some(Command::Guide),
                        1 => run = Some(Command::WhatsNew),
                        _ => app.open_page(&format!("https://{words}")),
                    }
                }
            }
            footer(ui, |ui| {
                if Button::new(tr("Check for Updates…"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    run = Some(Command::CheckUpdates);
                }
            });
        });
        self.about_open = open && run.is_none();
        if let Some(command) = run {
            self.handle(ctx, command);
        }
    }
}
