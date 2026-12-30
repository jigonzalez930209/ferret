//! Cleanup suggestions, leftovers and the trash, in a private trash folder.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;

use ferret_core::cleanup;
use ferret_core::worker::Cancel;

fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![3u8; bytes]).unwrap();
}

#[test]
fn suggestions_leftovers_and_trash() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path().join("projects");
    write(&r.join("rusty/Cargo.toml"), 10);
    write(&r.join("rusty/target/debug/app"), 50_000);
    write(&r.join("web/node_modules/left-pad/index.js"), 20_000);
    write(&r.join("web/node_modules/left-pad/node_modules/x.js"), 5_000);
    write(&r.join("py/__pycache__/m.pyc"), 3_000);
    // A folder named target without Cargo.toml is somebody's data: left alone.
    write(&r.join("photos/target/me.jpg"), 99_000);
    let s = cleanup::suggestions(&r, false, &Cancel::new());
    let found: Vec<(String, u64)> = s
        .iter()
        .map(|x| {
            (
                x.path
                    .strip_prefix(&r)
                    .unwrap()
                    .display()
                    .to_string()
                    .replace('\\', "/"),
                x.bytes,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("rusty/target".to_owned(), 50_000),
            ("web/node_modules".to_owned(), 25_000),
            ("py/__pycache__".to_owned(), 3_000)
        ]
    );

    // Empty folders (outermost only) and broken links.
    fs::create_dir_all(r.join("empty/inner/deeper")).unwrap();
    fs::create_dir_all(r.join("rusty/also-empty")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(r.join("gone.txt"), r.join("dangling")).unwrap();
    let left = cleanup::leftovers(&r, false, &Cancel::new());
    assert_eq!(left.empty_dirs, [r.join("empty"), r.join("rusty/also-empty")]);
    #[cfg(unix)]
    assert_eq!(left.broken_links, [r.join("dangling")]);

    // The trash part runs in a child process whose trash is inside the temporary
    // folder, so the user's own trash is never touched.
    if !ferret_core::trash::CAN_LIST {
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "trash_in_a_private_folder", "--nocapture"])
        .env("XDG_DATA_HOME", tmp.path().join("data"))
        .env("FERRET_TRASH_TEST", &r)
        .status()
        .unwrap();
    assert!(status.success());
}

/// Run by the test above with a private `XDG_DATA_HOME`; does nothing otherwise.
#[test]
#[ignore]
fn trash_in_a_private_folder() {
    let Some(r) = std::env::var_os("FERRET_TRASH_TEST").map(std::path::PathBuf::from) else {
        return;
    };
    assert!(std::env::var_os("XDG_DATA_HOME").is_some());
    let victim = r.join("py/__pycache__");
    let bytes = cleanup::bytes_of(std::slice::from_ref(&victim), &Cancel::new());
    assert_eq!(bytes, 3_000);
    ferret_core::trash::put(std::slice::from_ref(&victim)).unwrap();
    assert!(!victim.exists());
    let items = ferret_core::trash::list().unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    // Windows may give the folder in its short 8.3 form (RUNNER~1): compare resolved.
    let resolved = |p: &std::path::Path| {
        p.parent()
            .map(|d| d.canonicalize().unwrap())
            .unwrap()
            .join(p.file_name().unwrap())
    };
    assert_eq!(resolved(&items[0].original), resolved(&victim));
    ferret_core::trash::restore(&items).unwrap();
    assert!(victim.join("m.pyc").is_file(), "restored with its content");
    ferret_core::trash::put(std::slice::from_ref(&victim)).unwrap();
    let items = ferret_core::trash::list().unwrap();
    let now = items[0].deleted;
    assert!(ferret_core::trash::older_than(&items, 30, now).is_empty());
    assert_eq!(ferret_core::trash::older_than(&items, 30, now + 31 * 86_400).len(), 1);
    ferret_core::trash::purge(&items).unwrap();
    assert!(ferret_core::trash::list().unwrap().is_empty());
}
