//! Lists a folder like the list view: folders first, natural order, sizes and dates.
//!
//! `cargo run -p ferret-examples --example list -- ~/Downloads [filter]`
use std::time::SystemTime;

use ferret_core::entry::{SortDir, SortKey, filter_entries, list_dir, sort_entries};
use ferret_core::format;
use ferret_examples::{arg_path, fail};

fn main() {
    let dir = arg_path(1, ".");
    let filter = std::env::args().nth(2).unwrap_or_default();
    let mut entries = list_dir(&dir, false).unwrap_or_else(|e| fail(e));
    sort_entries(&mut entries, SortKey::Name, SortDir::Asc);
    let now = SystemTime::now();
    for i in filter_entries(&entries, &filter) {
        let Some(e) = entries.get(i) else { continue };
        let size = if e.is_dir() {
            e.items.map(format::items).unwrap_or_default()
        } else {
            format::size(e.size)
        };
        let date = e.modified.map(|m| format::relative(m, now)).unwrap_or_default();
        let mark = if e.is_dir() { "/" } else { "" };
        println!("{:<40} {:>12}  {}", format!("{}{mark}", e.name), size, date);
    }
}
