//! What the previewer loads for a file: highlighted code (as ANSI colors), Markdown
//! blocks, image size, hex dump or folder contents.
//!
//! `cargo run -p ferret-examples --example preview -- crates/ferret-core/src/lib.rs`
use ferret_core::preview::{Preview, load};
use ferret_core::worker::Cancel;
use ferret_examples::{arg_path, fail};

fn main() {
    let path = arg_path(1, "README.md");
    match load(&path, true, 256, &Cancel::new()).unwrap_or_else(|e| fail(e)) {
        Preview::Text {
            language,
            lines,
            truncated,
        } => {
            println!("-- {language} --");
            for line in lines.iter().take(60) {
                for s in line {
                    let [r, g, b] = s.color;
                    print!("\x1b[38;2;{r};{g};{b}m{}", s.text);
                }
                println!("\x1b[0m");
            }
            if truncated || lines.len() > 60 {
                println!("…");
            }
        }
        Preview::Markdown(blocks) => blocks.iter().for_each(|b| println!("{b:?}")),
        Preview::Image(img) => println!(
            "image {}×{} (thumbnail {}×{})",
            img.source_width, img.source_height, img.width, img.height
        ),
        Preview::Binary { head, .. } => println!("{head}"),
        Preview::Audio => println!("audio file"),
        Preview::Folder { items, entries } => {
            let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
            println!("{items} items: {}", names.join(", "));
        }
    }
}
