//! Listing primitives: natural order, sort and the in-folder filter.
use criterion::{Criterion, criterion_group, criterion_main};
use ferret_core::entry::{Entry, EntryKind, SortDir, SortKey, filter_entries, sort_entries};
use std::hint::black_box;
use std::path::PathBuf;

fn entry(name: &str) -> Entry {
    Entry {
        name: name.to_owned(),
        path: PathBuf::from(name),
        kind: EntryKind::File,
        is_symlink: false,
        size: 1,
        items: None,
        total: None,
        modified: None,
        hidden: false,
        cloud: None,
    }
}

fn names(n: usize) -> Vec<Entry> {
    (0..n).rev().map(|i| entry(&format!("file{i:06}"))).collect()
}

fn sort_10k(c: &mut Criterion) {
    c.bench_function("sort 10k names", |b| {
        let source = names(10_000);
        b.iter(|| {
            let mut entries = source.clone();
            sort_entries(&mut entries, SortKey::Name, SortDir::Asc);
            black_box(entries.len());
        });
    });
}

fn filter_10k(c: &mut Criterion) {
    let entries = names(10_000);
    c.bench_function("filter 10k names", |b| {
        b.iter(|| black_box(filter_entries(&entries, "file0001").len()));
    });
}

criterion_group!(listing, sort_10k, filter_10k);
criterion_main!(listing);
