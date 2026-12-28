//! The form of an action (`[[actions.fields]]`, API 4): it is shown before the action runs,
//! and says what is wrong next to each field.
use std::collections::BTreeSet;

use crisol::components::prelude::*;
use crisol::egui::{self, Key, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_plugins::{Field, FieldError, FieldKind, Form, FormValue, MAX_FIELD_TEXT};

use crate::app::App;
use crate::button::Button;
use crate::fonts;
use crate::plugin_v3::Pending;

pub struct PluginForm {
    pending: Pending,
    /// What each field has, as it was typed.
    pub typed: Vec<String>,
    /// The passwords that can be read.
    shown: BTreeSet<usize>,
    /// It was sent with something wrong: what is wrong is said from then on.
    tried: bool,
    /// The field to write in.
    focus: Option<usize>,
}

impl PluginForm {
    pub fn new(pending: Pending, fields: &[Field]) -> Self {
        Self {
            pending,
            typed: fields.iter().map(Field::start).collect(),
            shown: BTreeSet::new(),
            tried: false,
            focus: fields.iter().position(is_written),
        }
    }
}

fn is_written(field: &Field) -> bool {
    !matches!(field.kind, FieldKind::Checkbox | FieldKind::Select)
}

fn explain(error: FieldError) -> String {
    match error {
        FieldError::Missing => tr("Fill this in").to_owned(),
        FieldError::NotANumber => tr("This is not a number").to_owned(),
        FieldError::NotWhole => tr("It has to be a whole number").to_owned(),
        FieldError::Under(min) => trf!("The least is {n}", n = min),
        FieldError::Over(max) => trf!("The most is {n}", n = max),
        FieldError::NotPages => tr("Write pages like 1-3, 5, 8-").to_owned(),
        FieldError::TooLong => trf!("At most {n} letters", n = MAX_FIELD_TEXT),
        FieldError::NotAnOption => tr("Choose one of the list").to_owned(),
    }
}

impl App {
    pub(crate) fn ui_plugin_form(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.plugin_form.take() else {
            return;
        };
        let pending = &form.pending;
        let plugin = self.enabled_plugins().find(|p| p.manifest.id == pending.plugin);
        let Some(plugin) = plugin.cloned() else { return };
        let Some(def) = plugin.manifest.actions.iter().find(|a| a.id == pending.action) else {
            return;
        };
        if def.fields.len() != form.typed.len() {
            return;
        }
        let language = &plugin.language;
        let name = pending.target.as_ref().map_or("", |(_, name)| name.as_str());
        let named = |s: &str| s.replace("{name}", name);
        let confirm = def.confirm_in(language).filter(|_| !pending.confirmed).map(named);
        let title = named(def.title_in(language));
        let files = pending.paths.len();
        let (mut open, mut send, mut cancel) = (true, false, false);
        let height = (ctx.content_rect().height() - 220.0).clamp(160.0, 560.0);
        Dialog::new("ferret-plugin-form", &title, &mut open)
            .close(tr("Close"))
            .show(ctx, |ui| {
                let t = theme::current(ui.ctx());
                let small = fonts::size(ui.ctx(), 11.5);
                ui.label(RichText::new(&plugin.manifest.name).size(small).color(t.text_muted));
                if def.batch && files > 1 {
                    let text = trf!("The same for each of the {n} selected", n = files);
                    ui.label(RichText::new(text).size(small).color(t.text_muted));
                }
                if let Some(confirm) = &confirm {
                    ui.label(confirm);
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (i, field) in def.fields.iter().enumerate() {
                            send |= ui_field(ui, i, field, language, &mut form, &t);
                            ui.add_space(8.0);
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let accept = if confirm.is_some() {
                        ButtonVariant::Destructive
                    } else {
                        ButtonVariant::Primary
                    };
                    send |= Button::new(tr("Accept")).variant(accept).show(ui).clicked();
                    let no = Button::new(tr("Cancel")).variant(ButtonVariant::Secondary);
                    cancel = no.show(ui).clicked();
                });
            });
        if cancel || !open {
            return;
        }
        if send {
            let read = |(field, typed): (&Field, &String)| (field.id.clone(), field.read(typed));
            let values: Vec<(String, Result<FormValue, FieldError>)> =
                def.fields.iter().zip(&form.typed).map(read).collect();
            let Some(wrong) = values.iter().position(|(_, v)| v.is_err()) else {
                let filled = values.into_iter().filter_map(|(id, v)| Some((id, v.ok()?)));
                self.start_plugin(Pending {
                    form: Some(Form(filled.collect())),
                    confirmed: true,
                    ..form.pending
                });
                return;
            };
            form.tried = true;
            form.focus = Some(wrong);
        }
        self.plugin_form = Some(form);
    }
}

/// Draws a field. True when Enter was pressed in it.
fn ui_field(
    ui: &mut egui::Ui,
    i: usize,
    field: &Field,
    language: &str,
    form: &mut PluginForm,
    t: &crisol::Theme,
) -> bool {
    let label = field.label_in(language);
    let small = fonts::size(ui.ctx(), 11.5);
    // Before it is drawn: it goes with the field, for screen readers.
    let wrong = field.read(&form.typed[i]).err().filter(|_| form.tried).map(explain);
    let tell = |ui: &egui::Ui, response: &egui::Response| match (&wrong, field.help_in(language)) {
        (Some(e), _) => crate::states::describe_error(ui, response, e.clone()),
        (None, Some(help)) => crate::states::describe(ui, response, help),
        _ => {}
    };
    let typed = &mut form.typed[i];
    let mut entered = false;
    if field.kind == FieldKind::Checkbox {
        let mut on = typed == "true";
        let check = ui.checkbox(&mut on, label);
        tell(ui, &check);
        if check.changed() {
            *typed = if on { "true" } else { "" }.to_owned();
        }
    } else {
        let optional = if field.required { "" } else { tr(" (optional)") };
        ui.label(format!("{label}{optional}"));
    }
    match field.kind {
        FieldKind::Checkbox => {}
        FieldKind::Select => {
            let name = |id: &str| {
                let option = field.options.iter().find(|o| o.id == id);
                option.map_or("", |o| o.label_in(language)).to_owned()
            };
            let list = egui::ComboBox::from_id_salt(("plugin-form", i))
                .width(ui.available_width().min(360.0))
                .selected_text(name(typed))
                .show_ui(ui, |ui| {
                    if !field.required {
                        ui.selectable_value(typed, String::new(), "—");
                    }
                    for option in &field.options {
                        ui.selectable_value(typed, option.id.clone(), option.label_in(language));
                    }
                });
            let shown = name(typed);
            list.response.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label);
                info.current_text_value = Some(shown.clone());
                info
            });
            tell(ui, &list.response);
        }
        FieldKind::Text | FieldKind::Password | FieldKind::Number | FieldKind::PageRange => {
            let hidden = field.kind == FieldKind::Password && !form.shown.contains(&i);
            let hint = match field.kind {
                FieldKind::PageRange if field.required => tr("For example: 1-3, 5, 8-"),
                FieldKind::PageRange => tr("All, or for example: 1-3, 5, 8-"),
                _ => "",
            };
            let short = field.kind == FieldKind::Number;
            let width = if short { 140.0 } else { ui.available_width() };
            let line = fonts::field(typed)
                .hint_text(hint)
                .password(hidden)
                .desired_width(width - 16.0);
            let line = ui.add(line);
            line.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
            tell(ui, &line);
            if form.focus == Some(i) {
                form.focus = None;
                line.request_focus();
                line.scroll_to_me(None);
            }
            entered = line.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if field.kind == FieldKind::Password {
                let mut readable = !hidden;
                if ui.checkbox(&mut readable, tr("Show the password")).changed() {
                    if readable {
                        form.shown.insert(i);
                    } else {
                        form.shown.remove(&i);
                    }
                }
            }
        }
    }
    if let Some(e) = &wrong {
        ui.label(RichText::new(e).size(small).color(t.danger));
    }
    if let Some(help) = field.help_in(language) {
        ui.label(RichText::new(help).size(small).color(t.text_muted));
    }
    entered
}
