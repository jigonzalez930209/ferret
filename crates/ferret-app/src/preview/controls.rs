//! What the user can choose in the header of a plugin's preview (`controls`, API 4).
use std::collections::BTreeMap;

use crisol::components::prelude::*;
use crisol::egui;
use ferret_plugins::{Control, ControlKind, MAX_OPTION_TEXT, OptionValue, Options};

/// What was chosen in the controls of a plugin, for the item shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub plugin: String,
    pub values: Options,
}

/// How wide a list and a text field are, when there is room.
const CHOICE: f32 = 180.0;
const FIELD: f32 = 160.0;

/// What a control takes, with its label and the space after it.
fn width_of(ui: &egui::Ui, control: &Control, language: &str, size: f32) -> f32 {
    let text = |text: &str, size: f32| {
        let font = crate::fonts::proportional(ui.ctx(), size);
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER);
        galley.size().x + ui.spacing().item_spacing.x
    };
    let label = control.label_in(language);
    match control.kind {
        ControlKind::Choice => text(label, size) + CHOICE,
        ControlKind::Toggle => text(label, 14.0) + 36.0,
        ControlKind::Text => FIELD,
        ControlKind::Chips => {
            let padding = ui.spacing().button_padding.x * 2.0;
            let chips = control
                .options
                .iter()
                .map(|o| text(o.label_in(language), 14.0) + padding);
            text(label, size) + chips.sum::<f32>()
        }
    }
}

/// The controls in rows as wide as `room`: none is broken in two while it fits in one.
fn rows(controls: &[Control], room: f32, width: impl Fn(&Control) -> f32) -> Vec<Vec<&Control>> {
    const APART: f32 = 8.0;
    let mut rows: Vec<Vec<&Control>> = Vec::new();
    let mut used = f32::INFINITY;
    for control in controls {
        let width = width(control) + APART;
        match rows.last_mut() {
            Some(row) if used + width <= room => row.push(control),
            _ => {
                rows.push(vec![control]);
                used = 0.0;
            }
        }
        used += width;
    }
    rows
}

/// The controls. The answer is the one that has changed and its new value. `drafts`
/// has the texts that are being written.
pub(super) fn show(
    ui: &mut egui::Ui,
    controls: &[Control],
    values: &Options,
    drafts: &mut BTreeMap<String, String>,
) -> Option<(String, OptionValue)> {
    let language = ferret_core::i18n::current().code();
    let mut changed = None;
    let size = crate::fonts::size(ui.ctx(), 12.0);
    let name = |ui: &mut egui::Ui, control: &Control| {
        ui.label(egui::RichText::new(control.label_in(language)).size(size).weak());
    };
    let room = ui.available_width();
    let mut draw = |ui: &mut egui::Ui, row: &[&Control]| {
        for control in row {
            let value = control.value_in(values);
            let new = ui
                .push_id(&control.id, |ui| match (control.kind, &value) {
                    (ControlKind::Choice, OptionValue::Text(id)) => {
                        let mut at = control.options.iter().position(|o| o.id == *id).unwrap_or(0);
                        let options = control.options.iter().map(|o| o.label_in(language).to_owned());
                        let options: Vec<(usize, String)> = options.enumerate().collect();
                        name(ui, control);
                        let width = ui.available_width().clamp(80.0, CHOICE);
                        let picked = Select::new(control.label_in(language), &mut at, &options)
                            .width(width)
                            .show(ui);
                        let option = control.options.get(at).filter(|_| picked)?;
                        Some(OptionValue::Text(option.id.clone()))
                    }
                    (ControlKind::Toggle, OptionValue::Flag(on)) => {
                        let mut on = *on;
                        let pressed = Checkbox::new(&mut on).label(control.label_in(language)).show(ui);
                        pressed.then_some(OptionValue::Flag(on))
                    }
                    (ControlKind::Chips, OptionValue::Many(ids)) => {
                        name(ui, control);
                        let mut new = None;
                        for option in &control.options {
                            let on = ids.contains(&option.id);
                            if ui.selectable_label(on, option.label_in(language)).clicked() {
                                // In the order they are declared, whatever the one of the clicks.
                                let has = |id: &String| ids.contains(id) != (*id == option.id);
                                let all = control.options.iter().map(|o| o.id.clone()).filter(has);
                                new = Some(OptionValue::Many(all.collect()));
                            }
                        }
                        new
                    }
                    (ControlKind::Text, OptionValue::Text(text)) => {
                        let draft = drafts.entry(control.id.clone()).or_insert_with(|| text.clone());
                        let field = crate::fonts::field(draft)
                            .hint_text(control.label_in(language))
                            .char_limit(MAX_OPTION_TEXT)
                            .desired_width(ui.available_width().clamp(60.0, FIELD));
                        let field = ui.add(field);
                        let label = control.label_in(language);
                        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
                        // On Enter or on leaving it, not with every letter.
                        (field.lost_focus() && *draft != *text).then(|| OptionValue::Text(draft.clone()))
                    }
                    _ => None,
                })
                .inner;
            if let Some(new) = new {
                changed = Some((control.id.clone(), new));
            }
        }
    };
    for row in rows(controls, room, |c| width_of(ui, c, language, size)) {
        // Many chips are wider than the panel, and go on below.
        ui.horizontal_wrapped(|ui| draw(ui, &row));
    }
    ui.add_space(4.0);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_goes_whole_to_the_next_row() {
        let control = |id: &str| Control {
            id: id.into(),
            kind: ControlKind::Toggle,
            label: id.into(),
            labels: BTreeMap::new(),
            options: Vec::new(),
            value: None,
        };
        let all = ["aaaa", "bb", "cccccc", "d"].map(control);
        let ids = |room: f32| -> Vec<usize> {
            let rows = rows(&all, room, |c| c.id.len() as f32 * 10.0);
            rows.iter().map(Vec::len).collect()
        };
        assert_eq!(ids(1000.0), [4]);
        assert_eq!(ids(90.0), [2, 2]);
        // One that does not fit anywhere has a row for itself.
        assert_eq!(ids(30.0), [1, 1, 1, 1]);
        assert!(rows(&[], 100.0, |_| 0.0).is_empty());
    }
}
