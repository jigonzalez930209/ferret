//! Servers through KDE. It needs its services: `FERRET_TEST_KIO` is an address that they can
//! open without a password.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::Path;
use std::time::Duration;

use ferret_core::remote::{self, Protocol};
use ferret_core::{devices, kio};

#[test]
fn folders_of_kio_are_servers() {
    let m = kio::parse_folder(Path::new("/run/user/1000/kio-fuse-AbC/sftp/ana@example.com")).unwrap();
    assert_eq!(
        (m.protocol, m.title().as_str()),
        (Some(Protocol::Sftp), "ana@example.com")
    );
    let m = kio::parse_folder(Path::new("/x/kio-fuse-AbC/webdavs/nas")).unwrap();
    assert_eq!((m.protocol, m.uri().as_str()), (Some(Protocol::WebDavs), "davs://nas/"));
    assert!(kio::parse_folder(Path::new("/x/kio-fuse-AbC/mtp/Pixel")).is_none());
}

#[test]
#[ignore = "needs KDE: FERRET_TEST_KIO"]
fn kde_opens_a_server() {
    let uri = std::env::var("FERRET_TEST_KIO").unwrap();
    assert!(kio::in_use() && remote::available() && !remote::can_disconnect());
    let folder = remote::mount(&uri, None, Duration::from_secs(20)).unwrap();
    println!("{uri} is {}", folder.display());
    let text = std::fs::read_to_string(folder.join("kiwi ñ.txt")).unwrap();
    assert_eq!(text, "green");
    std::fs::write(folder.join("new.txt"), "from Ferret").unwrap();
    let servers = remote::mounted();
    println!("{servers:?}");
    assert_eq!(servers.len(), 1);
    assert!(folder.starts_with(&servers[0].path));
    println!("{:?}", devices::gvfs_devices());
    let wrong = remote::mount("sftp://nobody.invalid/", None, Duration::from_secs(20));
    println!("{wrong:?}");
    assert!(wrong.is_err());
}
