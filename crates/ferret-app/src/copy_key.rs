//! Ctrl+C and Ctrl+X copy either the text selected in the previewer or the files, and not both:
//! egui copies the text after everything else, over the files. It also copies a whole label when
//! it was only clicked, and nothing is seen selected.
use std::path::PathBuf;

use crisol::egui::text_selection::LabelSelectionState;
use crisol::egui::{Context, Key, Plugin, PointerButton, Ui};

#[derive(Default)]
pub struct CopyKey {
    /// Text was really selected, and not only clicked.
    selected: bool,
    /// The file whose text may be selected.
    shown: Option<PathBuf>,
}

impl Plugin for CopyKey {
    fn debug_name(&self) -> &'static str {
        "CopyKey"
    }

    fn on_begin_pass(&mut self, ui: &mut Ui) {
        ui.input(|i| {
            let (pointer, primary) = (&i.pointer, PointerButton::Primary);
            if pointer.any_pressed() && !i.modifiers.shift {
                self.selected = false;
            }
            let arrows = [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
            ];
            self.selected |= (pointer.primary_down() && pointer.is_decidedly_dragging())
                || pointer.button_double_clicked(primary)
                || pointer.button_triple_clicked(primary)
                || (i.modifiers.shift && (pointer.any_pressed() || arrows.iter().any(|k| i.key_pressed(*k))))
                || (i.modifiers.command && i.key_pressed(Key::A));
        });
    }
}

/// Whether the key is for selected text. If not, egui will not copy any.
pub fn is_for_text(ctx: &Context) -> bool {
    let really = ctx.with_plugin(|k: &mut CopyKey| k.selected) == Some(true);
    ctx.with_plugin(|s: &mut LabelSelectionState| {
        if !really {
            s.clear_selection();
        }
        s.has_selection()
    }) == Some(true)
}

/// The text of a file is no longer selected when another one is shown.
pub fn shown(ctx: &Context, file: Option<PathBuf>) {
    let other = ctx.with_plugin(|k: &mut CopyKey| {
        let other = k.shown != file;
        k.shown = file;
        other
    });
    if other == Some(true) {
        ctx.with_plugin(|s: &mut LabelSelectionState| s.clear_selection());
    }
}
