//! What a screen reader is told of the window.
#![allow(dead_code)]
use std::collections::BTreeSet;

use crisol::egui::{self, Role, accesskit::Action};
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;
use ferret_app::App;

/// Those of a screen without a name, by what they are and where.
pub fn nameless(h: &Harness<'_, App>, screen: &str, found: &mut BTreeSet<String>) {
    let named = |text: Option<String>| text.is_some_and(|t| t.chars().any(char::is_alphanumeric));
    let mut seen = 0;
    for node in h.root().children_recursive() {
        let n = node.accesskit_node();
        let data = n.data();
        let bars = matches!(n.role(), Role::ScrollBar | Role::Window);
        if !data.supports_action(Action::Focus) || n.is_hidden() || bars {
            continue;
        }
        seen += 1;
        // The bar of the window, of crisol, has its own way.
        let title = n.role() == Role::Unknown && node.rect().top() < 4.0;
        // What a label says is its value.
        if title || (n.role() == Role::Label && named(n.value())) {
            continue;
        }
        if !named(n.label()) && !named(data.placeholder().map(str::to_owned)) {
            let r = node.rect();
            found.insert(format!(
                "{screen}: {:?} {:?} at {:.0},{:.0} of {:.0}x{:.0}",
                n.role(),
                n.label().or(n.value()),
                r.left(),
                r.top(),
                r.width(),
                r.height()
            ));
        }
    }
    assert!(seen > 3, "{screen}: nothing to reach");
}

/// What a screen reader has in focus.
pub fn told(h: &Harness<'_, App>) -> String {
    let all: Vec<_> = h.root().children_recursive().collect();
    let on = all.iter().find(|n| n.accesskit_node().is_focused());
    let node = on.map(|n| n.accesskit_node());
    node.and_then(|n| n.label().or(n.value())).unwrap_or_default()
}

/// The names of all that Tab goes through, until it is back at one it has been in.
pub fn with_tab(h: &mut Harness<'_, App>) -> Vec<String> {
    let mut names = Vec::new();
    let mut been = BTreeSet::new();
    for _ in 0..400 {
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
        let id = h.ctx.memory(egui::Memory::focused);
        if let Some(id) = id
            && !been.insert(id.value())
        {
            break;
        }
        names.push(told(h));
    }
    names
}
