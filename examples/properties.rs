//! The details dialog without the dialog: metadata, live recursive size, checksums.
//!
//! `cargo run -p ferret-examples --example properties -- Cargo.toml`
use ferret_core::format;
use ferret_core::props::{HashAlgo, hash_file, properties, walk_size};
use ferret_core::worker::{Cancel, noop_waker, spawn};
use ferret_examples::{arg_path, fail};

fn main() {
    let path = arg_path(1, ".");
    let p = properties(&path).unwrap_or_else(|e| fail(e));
    println!("name       {}", p.name);
    println!("type       {}", p.mime);
    println!(
        "perms      {} ({:04o})",
        format::mode_string(p.mode, p.is_dir, p.is_symlink),
        p.mode
    );
    if let Some(m) = p.modified {
        println!("modified   {}", format::absolute(m));
    }
    if let Some(t) = &p.link_target {
        println!("link to    {}", t.display());
    }
    if p.is_dir {
        let root = path.clone();
        let job = spawn("size", noop_waker(), move |out, cancel| walk_size(&[root], out, cancel));
        for s in job.rx.iter() {
            eprint!(
                "\rsize       {} · {} files · {} folders   ",
                format::size(s.bytes),
                s.files,
                s.dirs
            );
            if s.done {
                eprintln!();
                break;
            }
        }
    } else {
        println!("size       {} ({} bytes)", format::size(p.size), p.size);
        let cancel = Cancel::new();
        for algo in [HashAlgo::Sha256, HashAlgo::Blake3] {
            match hash_file(&path, algo, &cancel, |_| {}) {
                Ok(hex) => println!("{:<10} {hex}", algo.label()),
                Err(e) => println!("{:<10} {e}", algo.label()),
            }
        }
    }
}
