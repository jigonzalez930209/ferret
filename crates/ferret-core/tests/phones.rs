//! Against a KDE Connect, or one that pretends to be: started by hand, on a bus of its own.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use ferret_core::phones;

#[test]
#[ignore = "needs a KDE Connect that pretends, on its own bus: FERRET_FAKE_PHONE is its folder"]
fn a_phone_is_listed_opened_and_sent_files() {
    let root = std::path::PathBuf::from(std::env::var("FERRET_FAKE_PHONE").unwrap());
    let found = phones::list();
    assert_eq!(found.len(), 1, "{found:?}");
    let phone = &found[0];
    assert_eq!(phones::mount(&phone.id).unwrap(), root.join("mnt/storage/emulated/0"));
    phones::send(&phone.id, &["/a b.txt".into(), "/ñ".into()]).unwrap();
    let sent = std::fs::read_to_string(root.join("sent")).unwrap();
    assert_eq!(sent, "file:///a%20b.txt\nfile:///%C3%B1");
    assert!(phones::mount("nobody").is_err());
}
