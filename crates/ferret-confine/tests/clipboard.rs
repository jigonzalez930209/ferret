//! The clipboard of Windows, for real.
#![cfg(windows)]
#![allow(clippy::unwrap_used)]
use std::path::PathBuf;

use ferret_confine::clipboard;

#[test]
fn files_go_to_the_clipboard_and_come_back() {
    let paths = vec![PathBuf::from(r"C:\Users\ñ\a b.txt"), PathBuf::from(r"C:\Windows")];
    for cut in [true, false] {
        clipboard::write(&paths, cut).unwrap();
        assert_eq!(clipboard::read(), Some((paths.clone(), cut)));
    }
    // PowerShell reads them as the Explorer does.
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-STA",
            "-Command",
            "(Get-Clipboard -Format FileDropList).Count",
        ])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "2");
}
