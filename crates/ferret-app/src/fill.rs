//! The form of a document, filled in over its pages (`fill`, API 4). The plugin says where
//! each field is, and saves a copy with what is written.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crisol::components::prelude::*;
use crisol::egui::{self, Align2, Color32, Key, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_plugins::{Fill, FillField, FillKind, Form, FormValue};

use crate::button::Button;

/// The paper of a field, and its ink: a page is white with any theme.
const PAPER: Color32 = Color32::from_rgb(232, 240, 254);
const INK: Color32 = Color32::from_rgb(20, 24, 32);

/// What is written in each field, by its id.
pub type Written = BTreeMap<String, String>;

pub struct Filling {
    fill: Arc<Fill>,
    /// Only what is not as the document has it.
    pub written: Written,
    /// The field that is being written in has the keys.
    writing: bool,
    /// The first field with something missing, to go to it.
    missing: bool,
}

impl Filling {
    pub fn new(fill: Arc<Fill>, written: Written) -> Self {
        let mut filling = Self {
            fill,
            written: Written::new(),
            writing: false,
            missing: false,
        };
        for (id, value) in written {
            filling.write(&id, value);
        }
        filling
    }

    /// The same document, read again.
    pub(crate) fn go_on_from(&mut self, before: Self) {
        for (id, value) in before.written {
            self.write(&id, value);
        }
        self.missing = before.missing;
    }

    /// How many fields there are; one that is seen in several places is only one.
    pub fn len(&self) -> usize {
        let ids: BTreeSet<&str> = self.fill.fields.iter().map(|f| f.id.as_str()).collect();
        ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fill.fields.is_empty()
    }

    /// The first page with something to fill in, from 0.
    pub(crate) fn first_page(&self) -> usize {
        let pages = self.fill.fields.iter().map(|f| f.page as usize);
        pages.min().unwrap_or(1).saturating_sub(1)
    }

    pub(crate) fn is_writing(&self) -> bool {
        self.writing
    }

    /// What is sent to the plugin, and to which of its actions.
    pub(crate) fn answer(&self) -> (String, Form) {
        let value = |(id, v): (&String, &String)| (id.clone(), FormValue::Text(v.clone()));
        (self.fill.action.clone(), Form(self.written.iter().map(value).collect()))
    }

    fn write(&mut self, id: &str, value: String) {
        match self.fill.fields.iter().find(|f| f.id == id) {
            Some(field) if field.value != value => self.written.insert(id.to_owned(), value),
            _ => self.written.remove(id),
        };
    }

    /// The fields that cannot be left empty and are.
    fn empty(&self) -> usize {
        let value = |f: &FillField| self.written.get(&f.id).unwrap_or(&f.value).trim().is_empty();
        let empty = self.fill.fields.iter().filter(|f| f.required && value(f));
        empty.map(|f| f.id.as_str()).collect::<BTreeSet<_>>().len()
    }

    /// What can be done, from the right of a bar. True to save it.
    pub(crate) fn bar(&mut self, ui: &mut egui::Ui, icons: &mut crisol::Icons) -> bool {
        let changed = !self.written.is_empty();
        let save = Button::new(tr("Save a copy")).size(Size::Sm);
        let mut save = ui.add_enabled_ui(changed, |ui| save.show(ui)).inner;
        let empty = self.empty();
        if empty > 0 {
            save = save.on_hover_text(trf!("Fields that have to be filled in: {n}", n = empty));
        }
        let back = IconButton::new("undo-2", tr("Forget what I have written"));
        if ui.add_enabled_ui(changed, |ui| back.show(ui, icons).clicked()).inner {
            self.written.clear();
        }
        // The first time, it is saved anyway only after showing what is missing.
        let clicked = save.clicked();
        if clicked && empty > 0 && !self.missing {
            self.missing = true;
            return false;
        }
        clicked
    }

    /// The fields of the pages on screen. `pages` says where each one is.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, pages: &[(usize, Rect)]) {
        self.writing = egui::Popup::is_any_open(ui.ctx());
        let fill = self.fill.clone();
        for (page, rect) in pages {
            let here = fill.fields.iter().enumerate();
            for (i, field) in here.filter(|(_, f)| f.page as usize == page + 1) {
                let [x, y, w, h] = field.area;
                let min = rect.min + vec2(x * rect.width(), y * rect.height());
                let place = Rect::from_min_size(min, vec2(w * rect.width(), h * rect.height()));
                if ui.is_rect_visible(place) {
                    ui.push_id(("fill", i), |ui| self.field(ui, field, place, rect.height()));
                }
            }
        }
    }

    fn field(&mut self, ui: &mut egui::Ui, field: &FillField, place: Rect, page: f32) {
        let written = self.written.contains_key(&field.id);
        let value = self.written.get(&field.id).unwrap_or(&field.value).clone();
        let lacks = self.missing && field.required && value.trim().is_empty();
        let new = match field.kind {
            FillKind::Text => self.text(ui, field, place, page, &value),
            FillKind::Select => select(ui, field, place, page, &value, written),
            FillKind::Checkbox | FillKind::Radio => mark(ui, field, place, &value, written),
        };
        if lacks {
            let line = Stroke::new(1.5, crisol::theme::current(ui.ctx()).danger);
            ui.painter().rect_stroke(place, 0, line, StrokeKind::Outside);
        }
        if let Some(new) = new {
            self.write(&field.id, new);
        }
    }

    fn text(&mut self, ui: &mut egui::Ui, field: &FillField, place: Rect, page: f32, value: &str) -> Option<String> {
        let id = ui.scope_id().with("text");
        let focused = ui.memory(|m| m.has_focus(id));
        let written = self.written.contains_key(&field.id);
        // What the document has is seen as it was drawn, until it is touched.
        let over = focused || written;
        back(ui, place, over, focused);
        let mut text = value.to_owned();
        let size = letters(field, place, page);
        let edge = vec2(place.height().min(place.width()) * 0.08, 0.0).min(vec2(4.0, 0.0));
        let edit = if field.multiline {
            egui::TextEdit::multiline(&mut text).desired_rows(1)
        } else {
            egui::TextEdit::singleline(&mut text).align(Align2::LEFT_CENTER)
        };
        let mut edit = edit
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(crate::fonts::proportional(ui.ctx(), size))
            .text_color(if over { INK } else { Color32::TRANSPARENT })
            .desired_width(place.width() - edge.x * 2.0)
            .min_size(place.size() - edge * 2.0);
        if field.longest > 0 {
            edit = edit.char_limit(field.longest as usize);
        }
        let room = egui::UiBuilder::new().max_rect(place.shrink2(edge));
        let resp = ui
            .scope_builder(room, |ui| {
                ui.shrink_clip_rect(place);
                ui.add(edit)
            })
            .inner;
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &field.label));
        if resp.gained_focus() {
            ui.scroll_to_rect(place, None);
        }
        self.writing |= resp.has_focus();
        tip(&resp, field);
        resp.changed().then_some(text)
    }
}

/// How high the letters are, in points of the screen.
fn letters(field: &FillField, place: Rect, page: f32) -> f32 {
    let size = if field.size > 0.0 {
        field.size * page
    } else {
        place.height() * 0.7
    };
    size.clamp(4.0, 200.0)
}

fn back(ui: &egui::Ui, place: Rect, over: bool, focused: bool) {
    let color = if over { PAPER } else { PAPER.gamma_multiply(0.45) };
    ui.painter().rect_filled(place, 0, color);
    if focused {
        let line = Stroke::new(1.5, crisol::theme::current(ui.ctx()).accent);
        ui.painter().rect_stroke(place, 0, line, StrokeKind::Outside);
    }
}

fn tip(resp: &egui::Response, field: &FillField) {
    if !field.label.is_empty() && !resp.has_focus() {
        resp.clone().on_hover_text(&field.label);
    }
}

fn pressed(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Space)))
}

fn select(ui: &mut egui::Ui, field: &FillField, place: Rect, page: f32, value: &str, written: bool) -> Option<String> {
    let resp = ui.interact(place, ui.scope_id().with("select"), Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let over = written || open;
    back(ui, place, over, open || resp.has_focus());
    let option = field.options.iter().find(|o| o.id == value);
    let shown = option.map_or(value, |o| o.label.as_str());
    let size = letters(field, place, page).min(place.height() * 0.8);
    let painter = ui.painter().with_clip_rect(place.intersect(ui.clip_rect()));
    if over {
        let at = place.left_center() + vec2(size * 0.2, 0.0);
        let font = crate::fonts::proportional(ui.ctx(), size);
        painter.text(at, Align2::LEFT_CENTER, shown, font, INK);
    }
    // It opens.
    let (c, s) = (
        pos2(place.right() - size * 0.6, place.center().y),
        (size * 0.22).min(5.0),
    );
    let points = vec![c + vec2(-s, -s * 0.5), c + vec2(0.0, s * 0.5), c + vec2(s, -s * 0.5)];
    painter.line(points, Stroke::new(1.5, INK.gamma_multiply(0.7)));
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &field.label);
        info.current_text_value = Some(shown.to_owned());
        info
    });
    tip(&resp, field);
    let mut chosen = None;
    egui::Popup::menu(&resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
            ui.set_min_width(place.width().clamp(120.0, 400.0));
            if !field.required && ui.selectable_label(value.is_empty(), "—").clicked() {
                chosen = Some(String::new());
            }
            for option in &field.options {
                if ui.selectable_label(option.id == value, &option.label).clicked() {
                    chosen = Some(option.id.clone());
                }
            }
        });
    });
    chosen
}

/// A checkbox, or one of the buttons of which only one is on.
fn mark(ui: &mut egui::Ui, field: &FillField, place: Rect, value: &str, written: bool) -> Option<String> {
    let radio = field.kind == FillKind::Radio;
    let resp = ui.interact(place, ui.scope_id().with("mark"), Sense::click());
    let on = !value.is_empty() && value == field.option;
    let side = place.width().min(place.height());
    if radio {
        let color = if written { PAPER } else { PAPER.gamma_multiply(0.45) };
        ui.painter().circle_filled(place.center(), side / 2.0, color);
        if resp.has_focus() || written {
            let line = Stroke::new(1.0, INK.gamma_multiply(0.6));
            ui.painter().circle_stroke(place.center(), side / 2.0, line);
        }
    } else {
        back(ui, place, written, resp.has_focus());
        if written {
            let line = Stroke::new(1.0, INK.gamma_multiply(0.6));
            ui.painter().rect_stroke(place, 0, line, StrokeKind::Inside);
        }
    }
    if written && on {
        if radio {
            ui.painter().circle_filled(place.center(), side * 0.25, INK);
        } else {
            let c = place.center();
            let points = [(-0.25, 0.0), (-0.07, 0.2), (0.28, -0.24)];
            let points = points.map(|(x, y)| c + vec2(x, y) * side).to_vec();
            ui.painter().line(points, Stroke::new((side * 0.11).max(1.5), INK));
        }
    }
    let role = if radio {
        egui::Role::RadioButton
    } else {
        egui::Role::CheckBox
    };
    resp.widget_info(|| egui::WidgetInfo::selected(role, true, on, &field.label));
    tip(&resp, field);
    if !pressed(ui, &resp) {
        return None;
    }
    match (on, radio) {
        (true, true) => None,
        (true, false) => Some(String::new()),
        _ => Some(field.option.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changes_is_sent() {
        let field = |id: &str, value: &str| FillField {
            id: id.into(),
            value: value.into(),
            required: true,
            ..Default::default()
        };
        let fill = Fill {
            action: "fill".into(),
            fields: vec![field("a", "one"), field("b", ""), field("b", "")],
        };
        let before = [("a", "two"), ("gone", "x")].map(|(k, v)| (k.to_owned(), v.to_owned()));
        let mut filling = Filling::new(Arc::new(fill), before.into());
        // What was written in a field that is not there any more is forgotten.
        assert_eq!((filling.len(), filling.written.len(), filling.empty()), (2, 1, 1));
        filling.write("a", "one".into());
        assert!(filling.written.is_empty());
        filling.write("b", "x".into());
        assert_eq!(filling.empty(), 0);
        let (action, form) = filling.answer();
        assert_eq!(action, "fill");
        assert!(matches!(form.0.get("b"), Some(FormValue::Text(t)) if t == "x"));
    }
}
