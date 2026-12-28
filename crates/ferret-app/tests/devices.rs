//! Eject 2.0, device details, plug-in notices and phones in the real app.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::drive_ui::Task;
use ferret_app::tab::Location;
use ferret_core::drive_tools::{FileSystem, Target};
use ferret_core::places::{DriveKind, Volume};

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn app(tmp: &Path, wgpu: bool) -> Harness<'static, App> {
    let dir = tmp.to_path_buf();
    let cfg = tmp.join("cfg");
    let mut b = Harness::builder().with_size(egui::vec2(1300.0, 860.0));
    if wgpu {
        b = b.wgpu();
    }
    b.build_eframe(move |cc| {
        let mut app = App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg));
        app.settings.discover_servers = false;
        app
    })
}

fn usb(mount: &Path) -> Volume {
    Volume {
        label: "KINGSTON".into(),
        mount: mount.to_path_buf(),
        fs_type: "vfat".into(),
        total: 32_000_000_000,
        free: 20_000_000_000,
        is_removable: true,
        kind: DriveKind::Usb,
        device: Some("/dev/sdz1".into()),
        unmounted: false,
    }
}

#[test]
fn eject_moves_tabs_off_the_drive() {
    let tmp = tempfile::tempdir().unwrap();
    let mount = tmp.path().join("usb");
    fs::create_dir_all(mount.join("Photos")).unwrap();
    let mut h = app(tmp.path(), false);
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().navigate(Location::Dir(mount.join("Photos")));
    h.state_mut().handle(&ctx, Command::NewTab);
    h.state_mut().navigate(Location::Dir(tmp.path().to_path_buf()));
    settle(&mut h);
    h.state_mut().handle(&ctx, Command::Eject(mount.clone()));
    settle(&mut h);
    let locations: Vec<Location> = h.state().tabs.iter().map(|t| t.location.clone()).collect();
    assert_eq!(locations, [Location::MyPc, Location::Dir(tmp.path().to_path_buf())]);
    assert_eq!(h.state().last_eject.as_deref(), Some(mount.as_path()));
}

#[test]
fn plugging_a_drive_offers_to_open_it() {
    let tmp = tempfile::tempdir().unwrap();
    let mount = tmp.path().join("KINGSTON");
    fs::create_dir_all(&mount).unwrap();
    fs::write(mount.join("song.mp3"), b"x").unwrap();
    let mut h = app(tmp.path(), false);
    settle(&mut h);
    let root = Volume {
        label: "System".into(),
        mount: PathBuf::from("/"),
        kind: DriveKind::Nvme,
        ..Default::default()
    };
    h.state_mut()
        .announce_plugged(std::slice::from_ref(&root), &[root.clone(), usb(&mount)]);
    settle(&mut h);
    assert!(h.query_by_label("KINGSTON is ready").is_some());
    h.get_by_label("Open").click();
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(mount));
    // Turned off in Settings: no notice.
    h.state_mut().settings.notify_devices = false;
    let other = usb(&tmp.path().join("OTHER"));
    h.state_mut()
        .announce_plugged(std::slice::from_ref(&root), &[root.clone(), other]);
    settle(&mut h);
    assert!(h.query_by_label_contains("OTHER").is_none());
}

#[test]
fn details_of_a_real_drive() {
    let Some(vol) = ferret_core::places::volumes()
        .into_iter()
        .find(|v| v.mount == Path::new("/") && v.device.is_some())
    else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path(), false);
    settle(&mut h);
    h.state_mut().volumes = vec![vol.clone()];
    h.state_mut().navigate(Location::MyPc);
    h.state_mut().selected_device = Some(vol.mount.clone());
    for _ in 0..200 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        if h.state().device_info.is_some() {
            break;
        }
    }
    settle(&mut h);
    let (_, info, _) = h.state().device_info.clone().unwrap();
    assert!(!info.options.is_empty());
    assert!(h.query_by_label("Options").is_some());
    assert!(h.query_by_label("Read & write").is_some() || h.query_by_label("Read-only").is_some());
    assert!(h.query_by_label(&info.options).is_some());
}

/// The dialog with a drive that does not exist, as the system would describe it.
fn drive_tool(h: &mut Harness<'_, App>, task: Task, mount: &Path) {
    let ctx = h.ctx.clone();
    h.state_mut().volumes = vec![usb(mount)];
    h.state_mut()
        .handle(&ctx, Command::DriveTool(task, mount.to_path_buf()));
    let target = Target {
        device: "/dev/sdz1".into(),
        model: "Kingston DataTraveler".into(),
        label: "KINGSTON".into(),
        fs_type: "vfat".into(),
        size: 32_000_000_000,
        ..Target::default()
    };
    let tool = h.state_mut().drive_tool.as_mut().unwrap();
    tool.looked(target, vec![FileSystem::ExFat, FileSystem::Fat32]);
    settle(h);
}

#[test]
fn a_drive_is_formatted_only_after_writing_its_name() {
    let tmp = tempfile::tempdir().unwrap();
    let mount = tmp.path().join("usb");
    fs::create_dir_all(&mount).unwrap();
    let mut h = app(tmp.path(), false);
    settle(&mut h);
    drive_tool(&mut h, Task::Format, &mount);
    let ready = |h: &Harness<'_, App>| h.state().drive_tool.as_ref().unwrap().ready();
    assert!(h.query_by_label_contains("cannot be undone").is_some());
    // It stays as it was, unless another is chosen.
    #[cfg(not(windows))]
    assert_eq!(h.state().drive_tool.as_ref().unwrap().kind, FileSystem::Fat32);
    assert!(!ready(&h));
    h.state_mut().drive_tool.as_mut().unwrap().typed = "kingston".into();
    assert!(!ready(&h));
    h.state_mut().drive_tool.as_mut().unwrap().typed = "KINGSTON".into();
    assert!(ready(&h));
    h.state_mut().drive_tool.as_mut().unwrap().label = "a name too long".into();
    #[cfg(not(windows))]
    assert!(!ready(&h));
    settle(&mut h);
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert!(h.state().drive_tool.is_none());
}

#[test]
fn a_drive_gets_another_name() {
    let tmp = tempfile::tempdir().unwrap();
    let mount = tmp.path().join("usb");
    fs::create_dir_all(&mount).unwrap();
    let mut h = app(tmp.path(), false);
    settle(&mut h);
    drive_tool(&mut h, Task::Rename, &mount);
    let ready = |h: &Harness<'_, App>| h.state().drive_tool.as_ref().unwrap().ready();
    assert!(!ready(&h), "it has that name already");
    h.state_mut().drive_tool.as_mut().unwrap().label = "ñandú".into();
    assert!(!ready(&h), "FAT32 has no accents");
    h.state_mut().drive_tool.as_mut().unwrap().label = "FOTOS".into();
    assert!(ready(&h));
}

/// `SHOT_OUT=/dir cargo test --test devices -- --ignored format_screen`
#[test]
#[ignore]
fn format_screen() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let mount = tmp.path().join("usb");
    fs::create_dir_all(&mount).unwrap();
    let mut h = app(tmp.path(), true);
    settle(&mut h);
    drive_tool(&mut h, Task::Format, &mount);
    h.render().unwrap().save(out.join("format.png")).unwrap();
}

/// `SHOT_OUT=/dir cargo test --test devices -- --ignored devices_screens`
#[test]
#[ignore]
fn devices_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let Some(vol) = ferret_core::places::volumes()
        .into_iter()
        .find(|v| v.mount == Path::new("/"))
    else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path(), true);
    settle(&mut h);
    h.state_mut().volumes = vec![vol.clone(), usb(&tmp.path().join("usb"))];
    h.state_mut().remote.devices = vec![ferret_core::devices::GvfsDevice {
        name: "Pixel 7".into(),
        kind: ferret_core::devices::GvfsKind::Phone,
        path: None,
        uri: "mtp://Google_Pixel_7/".into(),
    }];
    h.state_mut().navigate(Location::MyPc);
    h.state_mut().selected_device = Some(vol.mount.clone());
    for _ in 0..200 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        if h.state().device_info.is_some() {
            break;
        }
    }
    // The list refresh would replace the sample phone.
    h.state_mut().remote.devices = vec![ferret_core::devices::GvfsDevice {
        name: "Pixel 7".into(),
        kind: ferret_core::devices::GvfsKind::Phone,
        path: None,
        uri: "mtp://Google_Pixel_7/".into(),
    }];
    settle(&mut h);
    h.render().unwrap().save(out.join("devices-mypc.png")).unwrap();
}
