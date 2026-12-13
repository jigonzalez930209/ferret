//! Discovers plugins and calls them like the app does: a context action on files and a
//! previewer.
//!
//! `cargo run -p ferret-examples --example plugins -- README.md`
use std::path::PathBuf;
use std::time::Duration;

use ferret_examples::arg_path;

fn main() {
    let file = arg_path(1, "README.md");
    // Plugins run inside their own folder: pass absolute paths.
    let file = file.canonicalize().unwrap_or(file);
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../plugins"));
    let (plugins, errors) = ferret_plugins::discover(&[root]);
    for e in errors {
        eprintln!("broken plugin: {e}");
    }
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("");
    for p in &plugins {
        let m = &p.manifest;
        println!("== {} {} ({})", m.name, m.version, p.dir.display());
        for a in &m.actions {
            match p.run_action(&a.id, std::slice::from_ref(&file), Duration::from_secs(10)) {
                Ok(r) => println!(
                    "{}: {}\n{}",
                    a.title,
                    r.message.unwrap_or_default(),
                    r.text.unwrap_or_default()
                ),
                Err(e) => println!("{}: {e}", a.title),
            }
        }
        if p.previews(ext) {
            match p.render_preview(&file, false, Duration::from_secs(10)) {
                Ok(r) => println!("{}", r.text.unwrap_or_default()),
                Err(e) => println!("preview: {e}"),
            }
        }
    }
}
