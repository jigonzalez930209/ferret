#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::{Path, PathBuf};

use ferret_core::devices::{self, GvfsKind, Holder};
use ferret_core::places::{DriveKind, Volume};

const LSBLK: &str = r#"{"blockdevices":[
 {"name":"sda","path":"/dev/sda","uuid":null,"label":null,"fstype":null,"ro":false,"type":"disk","model":"SanDisk Ultra  ","serial":"4C53","children":[
   {"name":"sda1","path":"/dev/sda1","uuid":"1234-ABCD","label":"PHOTOS","fstype":"vfat","ro":false,"type":"part","model":null,"serial":null}
 ]},
 {"name":"nvme0n1","path":"/dev/nvme0n1","uuid":null,"label":null,"fstype":null,"ro":false,"type":"disk","model":"CT500","serial":"24A","children":[
   {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","uuid":"aa-bb","label":null,"fstype":"crypto_LUKS","ro":false,"type":"part","model":null,"serial":null,"children":[
     {"name":"luks-1","path":"/dev/mapper/luks-1","uuid":"cc-dd","label":"root","fstype":"ext4","ro":false,"type":"crypt","model":null,"serial":null}
   ]}
 ]},
 {"name":"sr0","path":"/dev/sr0","uuid":"2024","label":"DISC","fstype":"iso9660","ro":true,"type":"rom","model":"DVD","serial":null}
]}"#;

#[test]
fn device_details_come_from_lsblk() {
    let usb = devices::parse_lsblk_json(LSBLK, "/dev/sda1").unwrap();
    assert_eq!(
        (usb.uuid.as_str(), usb.label.as_str(), usb.fs_type.as_str()),
        ("1234-ABCD", "PHOTOS", "vfat")
    );
    assert_eq!(
        (usb.model.as_str(), usb.serial.as_str()),
        ("SanDisk Ultra", "4C53"),
        "from its disk"
    );
    assert!(!usb.encrypted && !usb.read_only);
    let root = devices::parse_lsblk_json(LSBLK, "/dev/mapper/luks-1").unwrap();
    assert!(root.encrypted);
    assert_eq!(root.model, "CT500");
    assert!(devices::parse_lsblk_json(LSBLK, "/dev/sr0").unwrap().read_only);
    assert!(devices::parse_lsblk_json(LSBLK, "/dev/nope").is_none());
    let mounts = "/dev/sda1 /media/me/MY\\040USB vfat rw,nosuid,nodev,uid=1000 0 0\n/dev/sr0 /media/me/DISC iso9660 ro,nosuid 0 0\n";
    assert_eq!(
        devices::parse_mount_options(mounts, Path::new("/media/me/MY USB")).as_deref(),
        Some("rw,nosuid,nodev,uid=1000")
    );
    assert_eq!(devices::parse_mount_options(mounts, Path::new("/x")), None);
}

#[test]
fn real_details_of_the_root_drive() {
    if !Path::new("/proc/self/mounts").exists() {
        return;
    }
    let vol = ferret_core::places::volumes()
        .into_iter()
        .find(|v| v.mount == Path::new("/"));
    let Some(vol) = vol else { return };
    let info = devices::info(&vol);
    assert!(!info.options.is_empty(), "{info:?}");
    assert!(info.options.starts_with("rw") || info.options.starts_with("ro"));
}

#[test]
fn who_keeps_a_drive_busy() {
    assert_eq!(devices::parse_fuser(" 1234c 99 1234 5678rce"), [99, 1234, 5678]);
    let h = |n: &str| Holder { pid: 1, name: n.into() };
    assert_eq!(devices::describe_holders(&[]), "");
    assert_eq!(devices::describe_holders(&[h("bash")]), "Used by bash");
    assert_eq!(
        devices::describe_holders(&[h("firefox"), h("bash"), h("vlc"), h("cp")]),
        "Used by firefox, bash and 2 more"
    );
    // Real: this test process holds its own working folder's file system. (Linux's
    // fuser; the BSD one on macOS takes other options.)
    if cfg!(target_os = "linux") && ferret_core::media::has_tool("fuser") {
        let dir = tempfile::tempdir().unwrap();
        let _open = std::fs::File::create(dir.path().join("held")).unwrap();
        let holders = devices::holders(dir.path());
        assert!(holders.iter().any(|h| h.pid == std::process::id()), "{holders:?}");
    }
}

#[test]
fn reads_smart_health() {
    let json = r#"{"model_name":"CT500P3PSSD8","smart_status":{"passed":true},
      "temperature":{"current":41},"power_on_time":{"hours":4800},
      "nvme_smart_health_information_log":{"percentage_used":3}}"#;
    let h = devices::parse_smart(json).unwrap();
    assert!(h.passed);
    assert_eq!(h.summary(), "Healthy · 41 °C · 200 days in use · 3% worn");
    let bad = devices::parse_smart(r#"{"smart_status":{"passed":false}}"#).unwrap();
    assert_eq!(bad.summary(), "Failing: back it up now");
    // No permission: smartctl prints no status.
    assert!(devices::parse_smart(r#"{"smartctl":{"exit_status":2}}"#).is_none());
}

#[test]
fn phones_cameras_and_cloud_drives() {
    let p = devices::parse_gvfs_dir(Path::new("/run/user/1000/gvfs/mtp:host=Google_Pixel_7_2A1")).unwrap();
    assert_eq!(
        (p.name.as_str(), p.kind, p.uri.as_str()),
        ("Google Pixel 7 2A1", GvfsKind::Phone, "mtp://Google_Pixel_7_2A1/")
    );
    let c = devices::parse_gvfs_dir(Path::new("/x/gphoto2:host=Canon_EOS")).unwrap();
    assert_eq!(c.kind, GvfsKind::Camera);
    let g = devices::parse_gvfs_dir(Path::new("/x/google-drive:host=gmail.com,user=ana")).unwrap();
    assert_eq!((g.kind, g.name.as_str()), (GvfsKind::Cloud, "ana@gmail.com"));
    assert!(
        devices::parse_gvfs_dir(Path::new("/x/sftp:host=a")).is_none(),
        "servers are listed elsewhere"
    );
    let gio = "Drive(0): Pixel 7\n  Type: GProxyDrive\nVolume(0): Pixel 7\n  Type: GProxyVolume (GProxyVolumeMonitorMTP)\n  activation_root=mtp://Google_Pixel_7_2A1/\nVolume(1): USB\n  Type: GProxyVolume (GProxyVolumeMonitorUDisks2)\n";
    let v = devices::parse_gio_volumes(gio);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].name.as_str(), v[0].path.is_none()), ("Pixel 7", true));
}

fn vol(mount: &str, dev: &str, removable: bool) -> Volume {
    Volume {
        label: mount.into(),
        mount: PathBuf::from(mount),
        fs_type: "vfat".into(),
        total: 1,
        free: 0,
        is_removable: removable,
        kind: DriveKind::Usb,
        device: Some(dev.into()),
        unmounted: false,
    }
}

#[test]
fn notices_drives_just_plugged_in() {
    let before = vec![vol("/", "/dev/nvme0n1p2", false)];
    let now = vec![
        vol("/", "/dev/nvme0n1p2", false),
        vol("/media/me/USB", "/dev/sdb1", true),
        vol("/mnt/data", "/dev/sdc1", false),
    ];
    let new = devices::plugged_in(&before, &now);
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].mount, PathBuf::from("/media/me/USB"));
    // Being mounted after showing as unmounted is not a new plug.
    let mut unmounted = vol("/dev/sdb1", "/dev/sdb1", true);
    unmounted.unmounted = true;
    assert!(devices::plugged_in(&[unmounted], &now[1..2]).is_empty());
}
