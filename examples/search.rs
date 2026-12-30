//! Recursive name search streamed in batches, as the filter box does on Enter.
//!
//! `cargo run -p ferret-examples --example search -- ~/github main.rs`
use ferret_core::search::{Request, SearchMsg, search};
use ferret_core::worker::{noop_waker, spawn};
use ferret_examples::arg_path;

fn main() {
    let root = arg_path(1, ".");
    let query = std::env::args().nth(2).unwrap_or_else(|| "readme".into());
    let job = spawn("search", noop_waker(), move |out, cancel| {
        let request = Request {
            root: &root,
            query: &query,
            show_hidden: false,
            gitignore: false,
            limit: 500,
            label_of: std::sync::Arc::new(|_| None),
        };
        search(&request, out, cancel)
    });
    let mut found = 0;
    for msg in job.rx.iter() {
        match msg {
            SearchMsg::Lines(lines) => {
                for (path, line) in lines {
                    println!("{}:{}: {}", path.display(), line.number, line.text);
                }
            }
            SearchMsg::Found(batch) => {
                found += batch.len();
                for e in batch {
                    println!("{}", e.path.display());
                }
            }
            SearchMsg::Progress(folders) => eprintln!("… {folders} folders"),
            SearchMsg::Similar => eprintln!("nothing has that name; like it:"),
            SearchMsg::Done => break,
        }
    }
    eprintln!("{found} matches");
}
