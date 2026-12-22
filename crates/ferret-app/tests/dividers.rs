//! Lines between areas are seen in every theme, without shouting.
#![allow(clippy::unwrap_used)]
use crisol::egui::Color32;
use ferret_core::theme_file::contrast_ratio;

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

#[test]
fn dividers_are_visible_in_every_theme() {
    for id in crisol::ThemeId::ALL {
        let t = crisol::theme::Theme::for_id(id);
        for (name, behind) in [("surface", t.surface), ("background", t.background)] {
            let ratio = contrast_ratio(rgb(t.border), rgb(behind));
            println!("{id:?} {name} {ratio:.2}");
            assert!((1.15..6.0).contains(&ratio), "{id:?} on {name}: {ratio:.2}");
        }
    }
}
