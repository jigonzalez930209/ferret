//! What depends on the system stays behind its door: a file of this list, with the same
//! functions on every system. The rest of Ferret asks the door, and not which system it is.
//! What each door does on each system is in `docs/develop/systems.md`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const DOORS: &[&str] = &[
    // The seven that a new system needs first.
    "ferret-core/src/trash.rs",
    "ferret-core/src/devices.rs",
    "ferret-core/src/drive_tools.rs",
    "ferret-core/src/network_drives.rs",
    "ferret-core/src/places.rs",
    "ferret-app/src/system_icons.rs",
    "ferret-core/src/default_manager.rs",
    "ferret-app/src/dnd.rs",
    "ferret-app/src/file_clipboard.rs",
    "ferret-plugins/src/sandbox.rs",
    "ferret-app/src/updater.rs",
    // Files: what the disk and its names are like.
    "ferret-core/src/platform.rs",
    "ferret-core/src/ops.rs",
    "ferret-core/src/links.rs",
    "ferret-core/src/hidden.rs",
    "ferret-core/src/entry.rs",
    "ferret-core/src/archive.rs",
    "ferret-core/src/attributes.rs",
    "ferret-core/src/watch.rs",
    "ferret-core/src/live.rs",
    "ferret-core/src/cloud.rs",
    "ferret-core/src/dupes.rs",
    "ferret-copy/src/engine.rs",
    "ferret-copy/src/many.rs",
    // What the system offers.
    "ferret-core/src/admin.rs",
    "ferret-core/src/desktop.rs",
    "ferret-core/src/firewall.rs",
    "ferret-core/src/media.rs",
    "ferret-core/src/net_client.rs",
    "ferret-core/src/os_servers.rs",
    "ferret-core/src/phones.rs",
    "ferret-core/src/remote.rs",
    "ferret-core/src/secrets.rs",
    "ferret-core/src/shell_menu.rs",
    "ferret-core/src/terminals.rs",
    "ferret-app/src/terminal/session.rs",
    "ferret-app/src/fonts/system.rs",
    // The programs: how each one starts, and how the plugins are called.
    "ferret-app/src/main.rs",
    "ferret-app/src/renderer.rs",
    "ferret-plugins/src/runner.rs",
    "ferret-plugins/src/session.rs",
    "ferret-plugins/src/lib.rs",
    "ferret-core/src/lib.rs",
];

fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Whether a line asks which system this is. `unix` alone is how Rust gives the ids and the
/// permissions, and it is the same on Linux and macOS.
fn asks(line: &str) -> bool {
    let code = line.trim_start();
    !code.starts_with("//")
        && (code.contains("cfg(") || code.contains("cfg!(") || code.contains("cfg_attr("))
        && (code.contains("windows") || code.contains("target_os"))
}

#[test]
fn only_the_doors_know_the_system() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (mut strangers, mut used) = (Vec::new(), BTreeSet::new());
    for name in ["ferret-core", "ferret-copy", "ferret-plugins", "ferret-app"] {
        let mut files = Vec::new();
        sources(&crates.join(name).join("src"), &mut files);
        for file in files {
            let short = file.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&file).unwrap();
            // The tests of a file may be of one system.
            let code = text.split("#[cfg(test)]").next().unwrap_or_default();
            let Some(line) = code.lines().position(asks) else {
                continue;
            };
            if DOORS.contains(&short.as_str()) {
                used.insert(short);
            } else {
                strangers.push(format!("{short}:{}", line + 1));
            }
        }
    }
    assert!(
        strangers.is_empty(),
        "these ask which system it is; put it behind a door of tests/doors.rs: {strangers:#?}"
    );
    let idle: Vec<_> = DOORS.iter().filter(|d| !used.contains(**d)).collect();
    assert!(idle.is_empty(), "these are not doors any more: {idle:?}");
}
