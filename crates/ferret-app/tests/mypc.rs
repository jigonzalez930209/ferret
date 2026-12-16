//! End-to-end tests for the "My PC" workspace and device details treemap.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::app::WorkbenchApp;
use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::tab::Location;
use ferret_core::places::Volume;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn make_app(dir: PathBuf, config: PathBuf) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)))
}

#[test]
fn mypc_workspace_device_selection_treemap_and_open() {
    let tmp = tempfile::tempdir().unwrap();
    let mount = tmp.path().join("drive_a");
    let sub_a = mount.join("Projects");
    let sub_b = mount.join("Media");
    fs::create_dir_all(&sub_a).unwrap();
    fs::create_dir_all(&sub_b).unwrap();
    fs::write(sub_a.join("code.rs"), vec![b'x'; 2048]).unwrap();
    fs::write(sub_b.join("clip.bin"), vec![b'y'; 4096]).unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut h = make_app(tmp.path().to_path_buf(), config);
    settle(&mut h);

    h.state_mut().volumes = vec![Volume {
        label: "Test Drive".to_owned(),
        mount: mount.clone(),
        fs_type: "ext4".to_owned(),
        total: 100_000,
        free: 40_000,
        is_removable: false,
        kind: ferret_core::places::DriveKind::Ssd,
        ..Default::default()
    }];
    h.state_mut().settings.show_preview = false;
    h.state_mut().navigate(Location::MyPc);
    settle(&mut h);

    assert_eq!(h.state().tab().location, Location::MyPc);
    assert_eq!(h.state().tab().location.label(), "My PC");
    assert!(!h.state().right_panel_visible());

    // Selecting a device shows the Details panel and measures its subfolders for the treemap.
    h.state_mut().selected_device = Some(mount.clone());
    h.state_mut().sizes.measure(&mount, 1, false);
    settle(&mut h);

    assert!(h.state().right_panel_visible());
    let subs = h.state().sizes.subfolders(&mount);
    assert!(subs.iter().any(|(p, t)| p == &sub_a && t.bytes >= 2048));
    assert!(subs.iter().any(|(p, t)| p == &sub_b && t.bytes >= 4096));

    // Opening the device transitions to normal folder view and clears selected_device.
    h.state_mut().navigate(Location::Dir(mount.clone()));
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(mount));
    assert!(h.state().selected_device.is_none());
}
