//! Real mount of a plugged-in, unmounted device. Run with `MOUNT_DEVICE=/dev/sdX`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[test]
#[ignore = "needs a real plugged-in device"]
fn lists_mounts_and_unmounts_a_device() {
    let dev = std::env::var("MOUNT_DEVICE").unwrap();
    let v = ferret_core::places::volumes();
    let found = v
        .iter()
        .find(|v| v.mount.as_os_str() == dev.as_str())
        .expect("listed while unmounted");
    println!(
        "listed: {} ({}, {} bytes) unmounted={} kind={:?}",
        found.label, found.fs_type, found.total, found.unmounted, found.kind
    );
    let at = ferret_core::platform::mount_device(&dev).expect("mount");
    println!("mounted at {}", at.display());
    let after = ferret_core::places::volumes();
    let m = after.iter().find(|v| v.mount == at).expect("listed once mounted");
    println!(
        "now: {} removable={} kind={:?} free={}",
        m.label, m.is_removable, m.kind, m.free
    );
    assert!(
        !after.iter().any(|v| v.unmounted && v.mount.as_os_str() == dev.as_str()),
        "not listed twice"
    );
    assert!(std::fs::read_dir(&at).is_ok(), "readable");
    let out = std::process::Command::new("udisksctl")
        .args(["unmount", "-b", &dev])
        .output()
        .unwrap();
    assert!(out.status.success());
}
