//! Everything written by people or by other programs that Ferret reads as text.
#![no_main]
use std::path::Path;

use ferret_core::{archive, attributes, devices, query, remote, theme_file};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = query::Query::parse(text);
    let _ = theme_file::parse("x", text);
    let _ = theme_file::parse_hex(text);
    let _ = attributes::parse_time(text);
    let _ = remote::Profile::parse(text).map(|p| p.uri());
    let _ = remote::parse_avahi(text);
    let _ = remote::parse_mount_name(Path::new(text));
    let _ = devices::parse_smart(text);
    let _ = devices::parse_lsblk_json(text, "/dev/sda");
    let _ = devices::parse_gio_volumes(text);
    // Whatever the name in an archive, it stays inside the folder.
    if let Some(path) = archive::sanitize(text) {
        assert!(path.components().all(|c| matches!(c, std::path::Component::Normal(_))));
    }
});
