//! Connect to Server and Network Locations in the real app.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::remote::{Profile, Protocol};

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..1500 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out");
}

fn app(tmp: &std::path::Path, wgpu: bool) -> Harness<'static, App> {
    let dir = tmp.to_path_buf();
    let cfg = tmp.join("cfg");
    let mut b = Harness::builder();
    b = b.with_size(egui::vec2(1300.0, 860.0));
    if wgpu {
        b = b.wgpu();
    }
    b.build_eframe(move |cc| {
        let mut app = App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg));
        // No network scans from tests.
        app.settings.discover_servers = false;
        app
    })
}

#[test]
fn connect_dialog_reads_addresses_and_explains_failures() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path(), false);
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::ConnectServer(None));
    settle(&mut h);
    assert!(h.query_by_label("Connect to Server").is_some());
    // A pasted address fills the fields.
    let d = h.state_mut().remote.dialog.as_mut().unwrap();
    d.address = "ssh://ana@files.example.com:2200/srv".into();
    d.profile = Profile::parse(&d.address).unwrap();
    settle(&mut h);
    let d = h.state().remote.dialog.as_ref().unwrap();
    assert_eq!(
        (
            d.profile.protocol,
            d.profile.host.as_str(),
            d.profile.port,
            d.profile.user.as_str()
        ),
        (Protocol::Sftp, "files.example.com", 2200, "ana")
    );
    if !ferret_core::remote::available() {
        return;
    }
    // A server that does not exist: the dialog stays, with an error that says why,
    // and nothing is saved.
    h.state_mut().settings.remote_timeout_secs = 8;
    let d = h.state_mut().remote.dialog.as_mut().unwrap();
    d.profile = Profile {
        protocol: Protocol::Sftp,
        host: "no-such-host.invalid".into(),
        ..Profile::default()
    };
    d.address = d.profile.uri();
    settle(&mut h);
    h.get_by_label("Connect").click();
    wait(&mut h, |a| a.remote.dialog.as_ref().is_some_and(|d| d.error.is_some()));
    settle(&mut h);
    let e = h.state().remote.dialog.as_ref().unwrap().error.clone().unwrap();
    assert!(!e.is_empty());
    assert!(h.query_by_label(&e).is_some(), "the error is shown: {e}");
    assert!(h.state().settings.remote_profiles.is_empty());
}

#[test]
fn network_locations_in_my_pc() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path(), false);
    h.state_mut().settings.remote_profiles = vec![Profile {
        name: "Home NAS".into(),
        protocol: Protocol::Smb,
        host: "nas.local".into(),
        path: "photos".into(),
        ..Profile::default()
    }];
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Go(ferret_app::tab::Location::MyPc));
    settle(&mut h);
    assert!(h.query_by_label("NETWORK LOCATIONS").is_some());
    assert!(h.query_by_label("Home NAS").is_some());
    assert!(h.query_by_label("smb://nas.local/photos").is_some());
    // Edit opens the dialog on it; Remove forgets it.
    h.get_all_by_label("Edit").last().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().remote.dialog.as_ref().unwrap().editing, Some(0));
    h.state_mut().remote.dialog = None;
    settle(&mut h);
    h.get_all_by_label("Remove").last().unwrap().click();
    settle(&mut h);
    assert!(h.state().settings.remote_profiles.is_empty());
    // The empty state explains itself: how to add a server, or (without GVFS, as on
    // Windows and macOS) what is missing.
    assert!(
        h.query_by_label_contains("No servers yet").is_some()
            || h.query_by_label_contains("needs GVFS").is_some()
            || !h.state().remote.mounted.is_empty()
    );
}

/// `SHOT_OUT=/dir cargo test --test remote -- --ignored remote_screens`
#[test]
#[ignore]
fn remote_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path(), true);
    h.state_mut().settings.remote_profiles = vec![
        Profile {
            name: "Home NAS".into(),
            protocol: Protocol::Smb,
            host: "nas.local".into(),
            path: "photos".into(),
            ..Profile::default()
        },
        Profile {
            protocol: Protocol::Sftp,
            host: "build.example.com".into(),
            user: "ana".into(),
            ..Profile::default()
        },
    ];
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Go(ferret_app::tab::Location::MyPc));
    settle(&mut h);
    h.render().unwrap().save(out.join("remote-mypc.png")).unwrap();
    h.state_mut().handle(&ctx, Command::ConnectServer(Some(1)));
    settle(&mut h);
    h.render().unwrap().save(out.join("remote-dialog.png")).unwrap();
}
