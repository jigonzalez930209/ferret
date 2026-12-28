//! The contents of a document: its headings, to go to each one (`outline`, API 4). When a
//! plugin gives the document in blocks, they are read from there.
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use ferret_core::i18n::tr;
use ferret_plugins::{OutlineItem, PreviewBlock};

/// With fewer headings, the whole document is seen at a glance.
const FEWEST: usize = 3;

/// The headings of some blocks. Their page is the place of the block.
pub(crate) fn of_blocks(blocks: &[PreviewBlock]) -> Vec<OutlineItem> {
    let headings = blocks.iter().enumerate().filter_map(|(i, block)| match block {
        PreviewBlock::Heading { level, text } => Some(OutlineItem {
            title: text.clone(),
            level: *level,
            page: i as u32,
        }),
        _ => None,
    });
    let headings: Vec<_> = headings.collect();
    if headings.len() < FEWEST {
        return Vec::new();
    }
    headings
}

/// A button with the list of headings. The answer is the page of the one chosen. `now` is
/// where the user is, when it is known.
pub(crate) fn menu(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    items: &[OutlineItem],
    now: Option<u32>,
) -> Option<u32> {
    if items.is_empty() {
        return None;
    }
    let button = IconButton::new("table-of-contents", tr("Contents")).show(ui, icons);
    let here = now.and_then(|now| items.iter().rposition(|i| i.page <= now));
    let first = items.iter().map(|i| i.level).min().unwrap_or(1);
    let mut chosen = None;
    egui::Popup::menu(&button).show(|ui| {
        let room = ui.ctx().content_rect();
        ui.set_max_width((room.width() * 0.5).clamp(220.0, 460.0));
        let height = (room.height() * 0.6).max(160.0);
        egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
            for (i, item) in items.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(f32::from((item.level - first).min(6)) * 14.0);
                    let text = RichText::new(&item.title);
                    let text = if item.level == first { text.strong() } else { text };
                    let entry = egui::Button::selectable(here == Some(i), text).truncate();
                    let entry = ui.add(entry);
                    if here == Some(i) && button.clicked() {
                        entry.scroll_to_me(Some(egui::Align::Center));
                    }
                    if entry.clicked() {
                        chosen = Some(item.page);
                    }
                });
            }
        });
    });
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_text_has_no_contents() {
        let heading = |level, text: &str| PreviewBlock::Heading {
            level,
            text: text.into(),
        };
        let mut blocks = vec![heading(1, "a"), PreviewBlock::Rule, heading(2, "b")];
        assert!(of_blocks(&blocks).is_empty());
        blocks.push(heading(3, "c"));
        let found = of_blocks(&blocks);
        assert_eq!(found.len(), 3);
        assert_eq!((found[1].title.as_str(), found[1].page), ("b", 2));
    }
}
