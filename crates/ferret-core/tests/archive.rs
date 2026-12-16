//! Archives: round trips, hostile archives, passwords and integrity.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use ferret_core::archive::{self, ArchiveError, CompressOptions, Format, Limits};
use ferret_core::worker::Cancel;

fn tree(root: &Path) -> PathBuf {
    let src = root.join("project");
    fs::create_dir_all(src.join("docs/deep")).unwrap();
    fs::create_dir_all(src.join("node_modules/x")).unwrap();
    fs::write(src.join("readme.md"), "# hi").unwrap();
    fs::write(src.join("docs/guide.txt"), "guide ".repeat(1000)).unwrap();
    fs::write(src.join("docs/deep/data.bin"), vec![9u8; 300_000]).unwrap();
    fs::write(src.join("debug.log"), "noise").unwrap();
    fs::write(src.join("node_modules/x/i.js"), "x").unwrap();
    src
}

#[test]
fn round_trip_every_writable_format() {
    for format in Format::WRITABLE {
        let tmp = tempfile::tempdir().unwrap();
        let src = tree(tmp.path());
        let out = tmp.path().join(format!("p.{}", format.extension()));
        let opts = CompressOptions {
            format,
            level: 6,
            exclude: vec!["*.log".into(), "node_modules".into()],
        };
        let mut last = (0, 0);
        let files = archive::compress(std::slice::from_ref(&src), &out, &opts, &Cancel::new(), &mut |d, t| {
            last = (d, t)
        })
        .unwrap();
        assert_eq!(files, 3, "{format:?}: excludes applied");
        assert_eq!(last.0, last.1, "{format:?}: progress reaches the total");
        assert_eq!(archive::detect(&out), Some(format));

        let entries = archive::list(&out, None).unwrap();
        let mut names: Vec<_> = entries.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "project/docs/deep/data.bin",
                "project/docs/guide.txt",
                "project/readme.md"
            ],
            "{format:?}"
        );
        let top = archive::children(&entries, "");
        assert_eq!(top.len(), 1);
        assert!(
            top[0].is_dir && top[0].size == 300_000 + 6000 + 4,
            "{format:?}: folder sizes add up"
        );
        let docs = archive::children(&entries, "project/docs");
        assert_eq!(
            docs.iter().map(|e| e.name().to_owned()).collect::<Vec<_>>(),
            ["deep", "guide.txt"]
        );

        let dest = tmp.path().join("out");
        let report = archive::extract(
            &out,
            &dest,
            None,
            None,
            Limits::default(),
            &Cancel::new(),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(report.files, 3);
        assert_eq!(
            fs::read(dest.join("project/docs/deep/data.bin")).unwrap().len(),
            300_000
        );
        // Only part of it.
        let part = tmp.path().join("part");
        let only = ["project/docs".to_owned()];
        archive::extract(
            &out,
            &part,
            Some(&only),
            None,
            Limits::default(),
            &Cancel::new(),
            &mut |_, _| {},
        )
        .unwrap();
        assert!(part.join("project/docs/guide.txt").exists() && !part.join("project/readme.md").exists());

        let t = archive::test(&out, None, &Cancel::new()).unwrap();
        assert_eq!((t.ok, t.bad.len()), (3, 0), "{format:?}");

        // Single top folder: "Extract Here" goes straight into the parent.
        assert_eq!(archive::extract_here_target(&out, &entries), tmp.path());
    }
}

#[test]
fn many_top_level_items_get_their_own_folder() {
    let tmp = tempfile::tempdir().unwrap();
    for n in ["a", "b"] {
        fs::write(tmp.path().join(n), n).unwrap();
    }
    let out = tmp.path().join("loose.zip");
    archive::compress(
        &[tmp.path().join("a"), tmp.path().join("b")],
        &out,
        &CompressOptions::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    let entries = archive::list(&out, None).unwrap();
    assert_eq!(archive::extract_here_target(&out, &entries), tmp.path().join("loose"));
}

#[test]
fn zip_slip_and_absolute_names_never_escape() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("evil.zip");
    {
        let mut zip = zip::ZipWriter::new(fs::File::create(&out).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for name in ["../escaped.txt", "/abs.txt", "ok/../../up.txt", "good.txt"] {
            zip.start_file(name, o).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
    }
    let dest = tmp.path().join("inside/dest");
    let report = archive::extract(
        &out,
        &dest,
        None,
        None,
        Limits::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    assert!(dest.join("good.txt").exists());
    assert!(!tmp.path().join("inside/escaped.txt").exists() && !tmp.path().join("escaped.txt").exists());
    assert!(!Path::new("/abs.txt").exists() || fs::read("/abs.txt").map(|b| b != b"x").unwrap_or(true));
    assert!(!tmp.path().join("up.txt").exists() && !tmp.path().join("inside/up.txt").exists());
    assert_eq!(report.files, 1, "only the safe entry: {:?}", report.skipped);
}

#[test]
fn tar_links_and_dotdot_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("evil.tar");
    {
        let mut b = tar::Builder::new(fs::File::create(&out).unwrap());
        // A symlink pointing outside, then a file written "through" it.
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        b.append_link(&mut h, "link", "/tmp").unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_size(1);
        h.set_cksum();
        b.append_data(&mut h, "link/pwned", &b"x"[..]).unwrap();
        // A raw `../` name (the builder refuses it, so write the header by hand).
        let mut h = tar::Header::new_old();
        h.as_old_mut().name[..9].copy_from_slice(b"../up.txt");
        h.set_size(1);
        h.set_cksum();
        b.append(&h, &b"y"[..]).unwrap();
        b.finish().unwrap();
    }
    let dest = tmp.path().join("dest");
    let report = archive::extract(
        &out,
        &dest,
        None,
        None,
        Limits::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    assert!(
        !fs::symlink_metadata(dest.join("link")).is_ok_and(|m| m.file_type().is_symlink()),
        "no links created"
    );
    assert!(!Path::new("/tmp/pwned").exists());
    assert!(!tmp.path().join("up.txt").exists());
    assert!(report.skipped.iter().any(|s| s == "link"));
}

#[test]
fn bombs_stop_at_the_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let big = tmp.path().join("zeros");
    fs::write(&big, vec![0u8; 20 << 20]).unwrap();
    let out = tmp.path().join("bomb.zip");
    archive::compress(
        &[big],
        &out,
        &CompressOptions {
            level: 9,
            ..Default::default()
        },
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    // 20 MB of zeros squeeze ~1000×: refused by the ratio rule.
    let strict = Limits {
        max_ratio: 100,
        ..Limits::default()
    };
    let e = archive::extract(
        &out,
        &tmp.path().join("x"),
        None,
        None,
        strict,
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(e, ArchiveError::Limit(_)), "{e}");
    // And by the total budget, with the partial file removed.
    let small = Limits {
        max_total: 1 << 20,
        ..Limits::default()
    };
    let dest = tmp.path().join("y");
    let e = archive::extract(&out, &dest, None, None, small, &Cancel::new(), &mut |_, _| {}).unwrap_err();
    assert!(matches!(e, ArchiveError::Limit(_)), "{e}");
    assert!(!dest.join("zeros").exists());
}

#[test]
fn passwords() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("secret.zip");
    {
        let mut zip = zip::ZipWriter::new(fs::File::create(&out).unwrap());
        let o = zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "hunter2");
        zip.start_file("secret.txt", o).unwrap();
        zip.write_all(b"top secret").unwrap();
        zip.finish().unwrap();
    }
    let entries = archive::list(&out, None).unwrap();
    assert!(entries[0].encrypted, "listing works without the password");
    let dest = tmp.path().join("d");
    let none = archive::extract(
        &out,
        &dest,
        None,
        None,
        Limits::default(),
        &Cancel::new(),
        &mut |_, _| {},
    );
    assert!(matches!(none, Err(ArchiveError::PasswordRequired)));
    let wrong = archive::extract(
        &out,
        &dest,
        None,
        Some("nope"),
        Limits::default(),
        &Cancel::new(),
        &mut |_, _| {},
    );
    assert!(matches!(wrong, Err(ArchiveError::WrongPassword)), "{wrong:?}");
    archive::extract(
        &out,
        &dest,
        None,
        Some("hunter2"),
        Limits::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(fs::read_to_string(dest.join("secret.txt")).unwrap(), "top secret");
}

#[test]
fn corrupt_archive_is_reported_by_test() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tree(tmp.path());
    let out = tmp.path().join("p.zip");
    archive::compress(
        &[src],
        &out,
        &CompressOptions::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    let mut bytes = fs::read(&out).unwrap();
    // Flip bytes in the middle of the compressed data (the central directory stays intact).
    let mid = bytes.len() / 3;
    for b in &mut bytes[mid..mid + 64] {
        *b ^= 0x5a;
    }
    fs::write(&out, bytes).unwrap();
    let report = archive::test(&out, None, &Cancel::new()).unwrap();
    assert!(!report.bad.is_empty(), "damage found: {report:?}");
}

#[test]
fn materialize_extracts_one_entry_for_opening() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tree(tmp.path());
    let out = tmp.path().join("p.tar.gz");
    archive::compress(
        &[src],
        &out,
        &CompressOptions {
            format: Format::TarGz,
            ..Default::default()
        },
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    let file = archive::materialize(&out, "project/docs/guide.txt", None).unwrap();
    assert!(file.ends_with("project/docs/guide.txt"));
    assert_eq!(fs::read_to_string(&file).unwrap().len(), 6000);
    assert!(!file.parent().unwrap().join("deep").exists(), "only the one entry");
}
