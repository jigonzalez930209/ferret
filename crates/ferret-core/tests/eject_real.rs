//! Real eject against a mounted device. Run with `EJECT_MOUNT=/run/media/...`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::PathBuf;

#[test]
#[ignore = "needs a real mounted device"]
fn ejects_a_mounted_device() {
    let mount = PathBuf::from(std::env::var("EJECT_MOUNT").unwrap());
    let vols = ferret_core::places::volumes();
    let v = vols.iter().find(|v| v.mount == mount).expect("listed in volumes");
    println!(
        "listed: {} fs={} removable={} kind={:?}",
        v.label, v.fs_type, v.is_removable, v.kind
    );
    ferret_core::platform::eject(&mount).expect("eject");
    assert!(
        !ferret_core::places::volumes().iter().any(|v| v.mount == mount),
        "gone after eject"
    );
    println!("ejected OK");
}
