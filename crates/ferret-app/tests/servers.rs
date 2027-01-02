//! A server that Ferret opens itself, in the real app: from the dialog to the files.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Run, Stdio};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::app::Clip;
use ferret_app::commands::Command;
use ferret_app::dnd::{DropAction, action_accepts};
use ferret_app::tab::Location;
use ferret_core::remote::Profile;

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait(h: &mut Harness<'_, App>, what: &str, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..600 {
        if done(h.state()) {
            h.step();
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out: {what}");
}

fn names(a: &App) -> Vec<String> {
    let mut names: Vec<String> = a.tab().shown().iter().map(|e| e.name.clone()).collect();
    names.sort();
    names
}

/// An FTP server of the user who runs the tests, on a port of its own.
fn ftp(dir: &Path) -> Option<(Running, u16)> {
    if !Path::new("/usr/sbin/vsftpd").is_file() {
        return None;
    }
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let config = dir.join("vsftpd.conf");
    let text = format!(
        "listen=YES\nlisten_address=127.0.0.1\nlisten_port={port}\nbackground=NO\nrun_as_launching_user=YES\n\
         anonymous_enable=YES\nlocal_enable=NO\nno_anon_password=YES\nanon_root={d}\nwrite_enable=YES\n\
         anon_upload_enable=YES\nanon_mkdir_write_enable=YES\nanon_other_write_enable=YES\nanon_umask=022\n\
         anon_world_readable_only=NO\nallow_writeable_chroot=YES\nseccomp_sandbox=NO\none_process_model=YES\n\
         connect_from_port_20=NO\nvsftpd_log_file={d}/log\nsecure_chroot_dir={d}\n",
        d = dir.display()
    );
    fs::write(&config, text).unwrap();
    let mut cmd = Run::new("/usr/sbin/vsftpd");
    cmd.arg(&config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let running = Running(cmd.spawn().unwrap());
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some((running, port));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the server did not start");
}

#[test]
fn a_server_is_used_like_a_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let there = tmp.path().join("there");
    let here = tmp.path().join("here");
    fs::create_dir_all(there.join("music/old")).unwrap();
    fs::write(there.join("music/song.txt"), "la la la").unwrap();
    fs::write(there.join("music/.hidden"), "").unwrap();
    fs::create_dir(&here).unwrap();
    fs::write(here.join("mine.txt"), "from here").unwrap();
    let Some((server, port)) = ftp(tmp.path()) else { return };

    let (dir, cfg) = (here.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1300.0, 860.0))
        .build_eframe(move |cc| {
            let mut app = App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg));
            app.settings.discover_servers = false;
            app.settings.show_preview = true;
            app.remote.always_own = true;
            app
        });
    let ctx = h.ctx.clone();
    wait(&mut h, "own folder", |a| names(a) == ["mine.txt"]);

    // From the dialog.
    h.state_mut().handle(&ctx, Command::ConnectServer(None));
    let folder = there.join("music").to_str().unwrap().to_owned();
    let d = h.state_mut().remote.dialog.as_mut().unwrap();
    d.profile = Profile::parse(&format!("ftp://127.0.0.1:{port}{folder}")).unwrap();
    d.profile.name = "Mine".into();
    d.address = d.profile.uri();
    h.step();
    h.step();
    assert!(h.query_by_label_contains("without protection").is_some());
    h.get_by_label("Connect").click();
    wait(&mut h, "connected", |a| names(a) == ["old", "song.txt"]);
    assert!(h.state().remote.dialog.is_none());
    assert_eq!(h.state().settings.remote_profiles.len(), 1);
    let base = format!("ftp://127.0.0.1:{port}");
    let inner = folder.trim_start_matches('/').to_owned();
    let place = Location::Server(base.clone(), inner.clone());
    assert_eq!(h.state().tab().location, place);
    assert_eq!(place.label(), "music");
    let at = |name: &str| PathBuf::from(format!("{base}/{inner}/{name}"));

    // Into a folder and back, as the rows and the toolbar do it.
    h.state_mut().handle(&ctx, Command::Go(Location::Dir(at("old"))));
    wait(&mut h, "old", |a| {
        a.tab().location.label() == "old" && a.tab().loading.is_none()
    });
    assert!(names(h.state()).is_empty());
    h.state_mut().handle(&ctx, Command::Up);
    wait(&mut h, "up", |a| names(a).len() == 2 && a.tab().loading.is_none());
    assert_eq!(h.state().tab().location, place);
    assert_eq!(h.state().tab().selected_paths(), [at("old")]);

    // The filter works on what is listed.
    h.state_mut().tab_mut().filter = "son".into();
    h.state_mut().tab_mut().refilter();
    assert_eq!(h.state().tab().visible.len(), 1);
    h.state_mut().tab_mut().filter.clear();
    h.state_mut().tab_mut().refilter();

    // Paste sends, twice without replacing.
    let clip = Clip {
        paths: vec![here.join("mine.txt")],
        cut: false,
    };
    for n in 3..=4 {
        h.state_mut().clipboard = Some(clip.clone());
        h.state_mut().handle(&ctx, Command::Paste);
        wait(&mut h, "sent", |a| names(a).len() == n && a.archives.jobs.is_empty());
    }
    assert_eq!(
        fs::read_to_string(there.join("music/mine (2).txt")).unwrap(),
        "from here"
    );

    // New folder and another name.
    h.state_mut().handle(&ctx, Command::NewFolder);
    h.state_mut().prompt.as_mut().unwrap().text = "new".into();
    h.state_mut().submit_prompt();
    wait(&mut h, "new folder", |a| names(a).contains(&"new".to_owned()));
    assert_eq!(h.state().tab().selected_paths(), [at("new")]);
    h.state_mut().handle(&ctx, Command::Rename);
    h.state_mut().tab_mut().rename.as_mut().unwrap().text = "newer".into();
    h.state_mut().commit_rename();
    wait(&mut h, "renamed", |a| names(a).contains(&"newer".to_owned()));
    assert!(there.join("music/newer").is_dir());

    // The preview reads a copy.
    h.state_mut().tab_mut().selected = [at("song.txt")].into();
    wait(&mut h, "preview", |a| a.preview.loaded.is_some());
    assert!(h.query_by_label_contains("la la la").is_some());

    // Dropped on a folder of this computer, it is copied.
    let into = DropAction::MoveInto(here.clone());
    assert!(action_accepts(&into, &[at("song.txt")]));
    assert!(action_accepts(
        &DropAction::MoveInto(at("old")),
        &[here.join("mine.txt")]
    ));
    assert!(!action_accepts(&DropAction::MoveInto(at("old")), &[at("song.txt")]));
    assert!(!action_accepts(&DropAction::Trash, &[at("song.txt")]));
    h.state_mut().execute_drop(ferret_app::dnd::CompletedDrop {
        paths: vec![at("song.txt"), at("old")],
        action: into,
        copy: false,
    });
    wait(&mut h, "brought", |a| a.archives.jobs.is_empty());
    assert_eq!(fs::read_to_string(here.join("song.txt")).unwrap(), "la la la");
    assert!(here.join("old").is_dir() && there.join("music/song.txt").is_file());

    // What cannot be done there says so and does nothing.
    for no in [Command::Cut, Command::CompressTo, Command::ToggleFavorite(at("old"))] {
        h.state_mut().handle(&ctx, no);
    }
    assert!(h.state().settings.favorites.is_empty());

    // The menu of a file does not offer what only works here.
    let entry = h
        .state()
        .tab()
        .shown()
        .iter()
        .find(|e| e.name == "song.txt")
        .cloned()
        .unwrap();
    let menu = format!("{:?}", h.state().item_menu_def(&entry).entries);
    assert!(menu.contains("Copy Address") && !menu.contains("Trash"), "{menu}");

    // No trash: Delete asks first.
    h.state_mut().tab_mut().selected = [at("newer"), at("mine.txt")].into();
    h.state_mut().handle(&ctx, Command::Trash);
    let asked = h.state_mut().confirm_delete.take().unwrap();
    assert_eq!(asked.len(), 2);
    assert!(there.join("music/newer").is_dir());
    h.state_mut().delete_permanently(asked);
    wait(&mut h, "deleted", |a| names(a) == ["mine (2).txt", "old", "song.txt"]);

    // Disconnecting sends its tabs away, and going back offers to connect again.
    h.state_mut().handle(&ctx, Command::DisconnectServer(base));
    assert!(h.state().tab().location.server().is_none());
    h.state_mut().handle(&ctx, Command::Go(place.clone()));
    wait(&mut h, "lost", |a| a.tab().error.is_some());
    h.step();
    h.get_by_label("Connect Again").click();
    wait(&mut h, "again", |a| names(a).len() == 3);
    drop(server);
}

#[test]
fn a_new_server_is_trusted_only_when_the_user_says_so() {
    let sshd = Path::new("/usr/sbin/sshd");
    if !sshd.is_file() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    fs::create_dir_all(dir.join("ssh")).unwrap();
    fs::create_dir_all(dir.join("files/photos")).unwrap();
    for key in ["host", "ssh/id_ed25519"] {
        let made = Run::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(dir.join(key))
            .status();
        assert!(made.unwrap().success());
    }
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let text = format!(
        "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host\nAuthorizedKeysFile {d}/ssh/id_ed25519.pub\n\
         StrictModes no\nUsePAM no\nPasswordAuthentication no\nPidFile none\nSubsystem sftp internal-sftp\n",
        d = dir.display()
    );
    fs::write(dir.join("config"), text).unwrap();
    let mut cmd = Run::new(sshd);
    cmd.arg("-D").arg("-f").arg(dir.join("config"));
    let _server = Running(cmd.stderr(Stdio::null()).spawn().unwrap());
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let (cfg, start, ssh) = (dir.join("cfg"), dir.clone(), dir.join("ssh"));
    let shots = std::env::var_os("FERRET_SHOTS").map(PathBuf::from);
    let mut b = Harness::builder().with_size(egui::vec2(1100.0, 720.0));
    if shots.is_some() {
        b = b.wgpu();
    }
    let mut h = b.build_eframe(move |cc| {
        let mut app = App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg));
        app.settings.discover_servers = false;
        app.remote.always_own = true;
        app.remote.ssh_folder = Some(ssh);
        app
    });
    let shot = |h: &mut Harness<'_, App>, name: &str| {
        if let Some(folder) = &shots {
            h.render().unwrap().save(folder.join(name)).unwrap();
        }
    };
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::ConnectServer(None));
    let who = Run::new("id").arg("-un").output().unwrap();
    let d = h.state_mut().remote.dialog.as_mut().unwrap();
    d.profile = Profile::parse(&format!("sftp://127.0.0.1:{port}/")).unwrap();
    d.profile.user = String::from_utf8(who.stdout).unwrap().trim().to_owned();
    d.profile.path = dir.join("files").to_str().unwrap().trim_start_matches('/').to_owned();
    d.address = d.profile.uri();
    h.step();
    h.step();
    h.get_by_label("Connect").click();
    wait(&mut h, "it asks", |a| {
        a.remote.dialog.as_ref().is_some_and(|d| d.unknown.is_some())
    });
    for _ in 0..20 {
        h.step();
    }
    assert!(!dir.join("ssh/known_hosts").exists());
    assert!(h.query_by_label_contains("SHA256:").is_some());
    shot(&mut h, "trust.png");
    h.get_by_label("Trust It and Connect").click();
    wait(&mut h, "inside", |a| names(a) == ["photos"]);
    assert!(dir.join("ssh/known_hosts").is_file());
    for _ in 0..20 {
        h.step();
    }
    shot(&mut h, "folder.png");
    let base = h.state().tab().location.server().unwrap().0.to_owned();
    h.state_mut().handle(&ctx, Command::Go(Location::MyPc));
    for _ in 0..20 {
        h.step();
    }
    assert!(h.query_all_by_label("Disconnect").next().is_some());
    shot(&mut h, "mypc.png");
    ferret_core::net_client::disconnect(&base);
}

#[test]
fn saved_servers_stay_in_the_sidebar() {
    let tmp = tempfile::tempdir().unwrap();
    let there = tmp.path().join("there");
    let here = tmp.path().join("here");
    fs::create_dir_all(&there).unwrap();
    fs::create_dir(&here).unwrap();
    fs::write(there.join("song.txt"), "la").unwrap();
    fs::write(here.join("mine.txt"), "from here").unwrap();
    let Some((server, port)) = ftp(tmp.path()) else { return };
    let address = format!("ftp://127.0.0.1:{port}{}", there.display());
    let (dir, cfg) = (here.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1300.0, 860.0))
        .build_eframe(move |cc| {
            let mut app = App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg));
            app.settings.discover_servers = false;
            app.remote.always_own = true;
            let mut profile = Profile::parse(&address).unwrap();
            profile.name = "Music box".into();
            app.settings.remote_profiles.push(profile);
            app
        });
    wait(&mut h, "own folder", |a| names(a) == ["mine.txt"]);
    let row = |h: &Harness<'_, App>, state: &str| h.query_by_label(&format!("Music box, {state}")).is_some();
    assert!(row(&h, "Not connected: it connects when it is opened"));

    // The drives of the sidebar come a moment after the window, and push the servers down: the
    // row is pressed once it has stopped moving.
    let press = |h: &mut Harness<'_, App>| {
        let (mut last, mut still) = (None, 0);
        for _ in 0..600 {
            h.step();
            let now = h.get_by_label_contains("Music box, ").rect();
            still = if last == Some(now) { still + 1 } else { 0 };
            last = Some(now);
            if still == 40 {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        h.get_by_label_contains("Music box, ").click();
        h.step();
    };
    press(&mut h);
    wait(&mut h, "connected with one click", |a| names(a) == ["song.txt"]);
    h.step();
    assert!(row(&h, "Connected"));
    if let Ok(dir) = std::env::var("FERRET_SHOTS") {
        h.run_steps(10);
        h.render()
            .unwrap()
            .save(Path::new(&dir).join("servers-sidebar.png"))
            .unwrap();
    }

    // From another folder it is one click again, without connecting.
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Go(Location::Dir(here)));
    wait(&mut h, "back here", |a| names(a) == ["mine.txt"]);
    press(&mut h);
    assert!(h.state().remote.connecting.is_none());
    wait(&mut h, "there again", |a| names(a) == ["song.txt"]);

    // It is switched off. It is said, and nothing asks for passwords.
    let base = format!("ftp://127.0.0.1:{port}");
    h.state_mut().handle(&ctx, Command::DisconnectServer(base));
    wait(&mut h, "own home", |a| a.tab().location.server().is_none());
    drop(server);
    press(&mut h);
    wait(&mut h, "it is not there", |a| a.remote.connecting.is_none());
    h.run_steps(3);
    assert!(h.state().remote.dialog.is_none());
    assert!(row(&h, "It did not answer the last time"));
    assert!(h.query_by_label("Try Again").is_some());
    h.state_mut().settings.sidebar_sections.servers = false;
    h.run_steps(2);
    assert!(h.query_by_label_contains("Music box, ").is_none());
}
