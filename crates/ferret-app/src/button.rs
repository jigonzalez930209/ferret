//! Drop-in button wrapper over `crisol`'s button with visible hover and active colors.
//!
//! `crisol-ui-kit` passes an explicit `.fill(fill)` to `egui::Button` for solid and
//! secondary variants, which overrides egui's built-in hover/active fill states.
use crisol::components::{Button as CrisolButton, ButtonVariant, Component, Size};
use crisol::egui::{Color32, CornerRadius, Response, RichText, Role, Sense, Stroke, Ui, Vec2, WidgetInfo};

/// A text button with the same builder API as [`crisol::components::Button`],
/// adding subtle hover and press color feedback across all variants.
#[derive(Clone, Copy, Debug)]
pub struct Button<'a> {
    label: &'a str,
    variant: ButtonVariant,
    size: Size,
    enabled: bool,
    selected: bool,
    width: Option<f32>,
    tooltip: Option<&'a str>,
    fill: Option<Color32>,
    text_color: Option<Color32>,
    stroke: Option<Stroke>,
    radius: Option<u8>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            variant: ButtonVariant::Primary,
            size: Size::Md,
            enabled: true,
            selected: false,
            width: None,
            tooltip: None,
            fill: None,
            text_color: None,
            stroke: None,
            radius: None,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn tooltip(mut self, tooltip: &'a str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    pub fn fill(mut self, fill: Color32) -> Self {
        self.fill = Some(fill);
        self
    }

    pub fn text_color(mut self, color: Color32) -> Self {
        self.text_color = Some(color);
        self
    }

    pub fn stroke(mut self, stroke: Stroke) -> Self {
        self.stroke = Some(stroke);
        self
    }

    pub fn radius(mut self, radius: u8) -> Self {
        self.radius = Some(radius);
        self
    }

    pub fn label(&self) -> &'a str {
        self.label
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let delegate = self.variant == ButtonVariant::Link
            || (self.variant == ButtonVariant::Ghost && !self.selected && self.fill.is_none());
        if delegate {
            let mut inner = CrisolButton::new(self.label)
                .variant(self.variant)
                .size(self.size)
                .enabled(self.enabled)
                .selected(self.selected);
            if let Some(width) = self.width {
                inner = inner.width(width);
            }
            if let Some(tooltip) = self.tooltip {
                inner = inner.tooltip(tooltip);
            }
            if let Some(fill) = self.fill {
                inner = inner.fill(fill);
            }
            if let Some(text_color) = self.text_color {
                inner = inner.text_color(text_color);
            }
            if let Some(stroke) = self.stroke {
                inner = inner.stroke(stroke);
            }
            if let Some(radius) = self.radius {
                inner = inner.radius(radius);
            }
            return inner.show(ui);
        }

        let visuals = ui.visuals().clone();
        let (base_fill, base_stroke, base_text_color) = match self.variant {
            ButtonVariant::Primary => (visuals.selection.bg_fill, Stroke::NONE, visuals.selection.stroke.color),
            ButtonVariant::Secondary => (
                visuals.widgets.inactive.weak_bg_fill,
                Stroke::new(1.0, visuals.widgets.inactive.bg_stroke.color),
                visuals.text_color(),
            ),
            ButtonVariant::Outline => (
                Color32::TRANSPARENT,
                Stroke::new(1.0, visuals.widgets.inactive.bg_stroke.color),
                visuals.text_color(),
            ),
            ButtonVariant::Ghost => (Color32::TRANSPARENT, Stroke::NONE, visuals.text_color()),
            ButtonVariant::Destructive => {
                let fill = visuals.error_fg_color;
                (fill, Stroke::NONE, crisol::theme::readable_on(fill, visuals.panel_fill))
            }
            ButtonVariant::Link => (Color32::TRANSPARENT, Stroke::NONE, visuals.hyperlink_color),
            _ => (visuals.selection.bg_fill, Stroke::NONE, visuals.selection.stroke.color),
        };
        let (base_fill, base_text_color) = if self.selected {
            (visuals.selection.bg_fill, visuals.selection.stroke.color)
        } else {
            (base_fill, base_text_color)
        };
        let style = crisol::style::get(ui.ctx());
        let base_fill = self.fill.unwrap_or(base_fill);
        let text_color = self.text_color.unwrap_or(base_text_color);
        let border = if self.variant == ButtonVariant::Outline {
            style.border_width.max(1.0)
        } else {
            style.border_width
        };
        let stroke = self.stroke.unwrap_or(if base_stroke.width > 0.0 {
            Stroke::new(border, base_stroke.color)
        } else {
            base_stroke
        });
        let radius = self.radius.map_or_else(|| style.control(), CornerRadius::same);
        let width = self.width.unwrap_or_else(|| self.size.min_width());
        let padding = style.size_padding(self.size);
        let height = style.size_height(self.size);
        let text_width = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), style.font(self.size.text()), text_color)
            .size()
            .x;
        let size = Vec2::new(
            (text_width + 2.0 * (padding.x + stroke.width)).ceil().max(width),
            height,
        );
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let hovered = self.enabled && ui.rect_contains_pointer(rect);
        let pressed = hovered && ui.input(|i| i.pointer.primary_down());

        let fill = if hovered {
            if !self.selected
                && self.fill.is_none()
                && matches!(self.variant, ButtonVariant::Secondary | ButtonVariant::Outline)
            {
                if pressed {
                    visuals.widgets.active.weak_bg_fill
                } else {
                    visuals.widgets.hovered.weak_bg_fill
                }
            } else {
                let target = if visuals.dark_mode {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                };
                let t = if pressed { 0.18 } else { 0.10 };
                base_fill.lerp_to_gamma(target, t)
            }
        } else {
            base_fill
        };

        let rich = RichText::new(self.label).size(style.text(self.size)).color(text_color);
        let button = crisol::egui::Button::new(rich)
            .wrap_mode(crisol::egui::TextWrapMode::Extend)
            .stroke(stroke)
            .corner_radius(radius)
            .min_size(Vec2::new(width, height))
            .fill(fill);
        let previous = ui.spacing().button_padding;
        ui.spacing_mut().button_padding = padding;
        let enabled = self.enabled;
        let mut response = ui.put(rect, |ui: &mut Ui| ui.add_enabled(enabled, button));
        ui.spacing_mut().button_padding = previous;
        if self.selected {
            response.widget_info(|| WidgetInfo::selected(Role::Button, self.enabled, true, self.label));
        }
        if let Some(tooltip) = self.tooltip {
            response = response.on_hover_text(tooltip);
        }
        response
    }
}
