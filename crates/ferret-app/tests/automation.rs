//! Plugin API 2 (consent, toolbar, batch, widgets) and automation rules in the app.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::rules::{Condition, Rule, RuleAction};

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait(h: &mut Harness<'_, App>, what: &str, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..600 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn app(dir: &Path, cfg: &Path, wgpu: bool) -> Harness<'static, App> {
    let (dir, cfg) = (dir.to_path_buf(), cfg.to_path_buf());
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

/// The Python template, copied in and enabled.
fn install_template(h: &mut Harness<'_, App>, root: &Path) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/templates/python");
    let dir = root.join("plugins/my-python-plugin");
    fs::create_dir_all(&dir).unwrap();
    for f in ["plugin.toml", "main.py"] {
        fs::copy(src.join(f), dir.join(f)).unwrap();
    }
    let p = ferret_plugins::Plugin::load(&dir).unwrap();
    let app = h.state_mut();
    app.plugins = vec![p];
    app.settings.enabled_plugins = vec!["my-python-plugin".into()];
    app.apply_plugin_policies();
}

fn has_python() -> bool {
    std::process::Command::new("python3")
        .arg("-V")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn plugin_asks_first_then_runs_as_batch_with_widget() {
    if !has_python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    fs::create_dir_all(&work).unwrap();
    for n in ["a", "b", "c"] {
        fs::write(work.join(format!("{n}.txt")), n).unwrap();
    }
    let mut h = app(&work, &tmp.path().join("cfg"), false);
    install_template(&mut h, tmp.path());
    settle(&mut h);
    let ctx = h.ctx.clone();
    // Its action is a toolbar button.
    assert_eq!(h.state().plugin_toolbar_buttons()[0].3, "Make an Upper-Case Copy");
    // Three files selected; the first run asks before anything happens.
    for n in ["a", "b", "c"] {
        h.state_mut().tab_mut().selected.insert(work.join(format!("{n}.txt")));
    }
    let run = Command::RunPluginAction {
        plugin: "my-python-plugin".into(),
        action: "shout".into(),
    };
    h.state_mut().handle(&ctx, run.clone());
    settle(&mut h);
    assert!(h.query_by_label("Permission needed").is_some());
    assert!(h.query_by_label_contains("My Python Plugin asks to").is_some());
    assert!(
        h.query_by_label_contains("Change files in the folder you run it on")
            .is_some()
    );
    assert!(!work.join("a.upper.txt").exists());
    h.get_by_label("Allow").click();
    // Batch: one call per file, with progress, then a summary.
    wait(&mut h, "the batch", |a| {
        a.batch.is_none() && work.join("c.upper.txt").exists()
    });
    for n in ["a", "b", "c"] {
        assert_eq!(
            fs::read_to_string(work.join(format!("{n}.upper.txt"))).unwrap(),
            n.to_uppercase()
        );
    }
    assert_eq!(h.state().settings.plugin_grants["my-python-plugin"], ["write"]);
    // Not asked again.
    fs::remove_file(work.join("a.upper.txt")).unwrap();
    h.state_mut().tab_mut().selected.clear();
    h.state_mut().tab_mut().selected.insert(work.join("a.txt"));
    h.state_mut().handle(&ctx, run);
    wait(&mut h, "the second run", |_| work.join("a.upper.txt").exists());
    assert!(h.state().plugin_consent.is_none());
    // Revoked (as from Settings): confined again, the action fails.
    if ferret_plugins::sandbox::available() {
        h.state_mut().set_plugin_grants("my-python-plugin", &[]);
        assert!(h.state().plugins[0].policy.sandbox);
        assert!(h.state().plugins[0].policy.granted.is_empty());
    }
    // The widget shows in My PC.
    h.state_mut().navigate(Location::MyPc);
    wait(&mut h, "the widget", |a| !a.widgets.results.is_empty());
    settle(&mut h);
    assert!(h.query_by_label("WIDGETS").is_some());
    assert!(h.query_by_label("Today").is_some());
}

fn aged(path: &Path) {
    let f = fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
}

#[test]
fn rules_preview_run_and_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let downloads = tmp.path().join("Downloads");
    fs::create_dir_all(&downloads).unwrap();
    for f in ["photo.jpg", "notes.pdf", "tune.mp3"] {
        fs::write(downloads.join(f), f).unwrap();
        aged(&downloads.join(f));
    }
    let cfg = tmp.path().join("cfg");
    let mut h = app(&downloads, &cfg, false);
    h.state_mut().settings.rules = vec![Rule {
        name: "Pictures and PDFs".into(),
        folder: downloads.clone(),
        watch: false,
        conditions: vec![Condition::Extension(vec!["jpg".into(), "pdf".into()])],
        action: RuleAction::OrganizeByType,
        ..Rule::default()
    }];
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::AutomationRules);
    settle(&mut h);
    assert!(h.query_by_label("Automation Rules").is_some());
    assert!(h.query_by_label_contains("When a file is .jpg, .pdf in").is_some());
    // Dry run: what would happen, nothing moved.
    h.get_by_label("Preview").click();
    wait(&mut h, "the preview", |a| a.automation.preview.is_some());
    settle(&mut h);
    assert!(h.query_by_label("Would handle 2 items:").is_some());
    assert!(downloads.join("photo.jpg").exists());
    // Run now.
    h.get_by_label("Run now").click();
    wait(&mut h, "the run", |_| downloads.join("Pictures/photo.jpg").exists());
    assert!(downloads.join("Documents/notes.pdf").exists());
    assert!(downloads.join("tune.mp3").exists(), "not matched");
    // The log lists it, survives a restart, and undoes.
    wait(&mut h, "the log", |a| a.automation.log.len() == 2);
    assert!(cfg.join("rules-log.json").is_file());
    h.state_mut().automation.tab = ferret_app::automation_ui::AutoTab::Log;
    settle(&mut h);
    assert!(h.query_by_label_contains("Moved photo.jpg to").is_some());
    h.get_all_by_label("Undo").next().unwrap().click();
    wait(&mut h, "the undo", |a| a.automation.log.iter().any(|e| e.undone));
    let back: Vec<PathBuf> = ["photo.jpg", "notes.pdf"].iter().map(|f| downloads.join(f)).collect();
    assert_eq!(
        back.iter().filter(|p| p.exists()).count(),
        1,
        "the newest step was undone"
    );
}

/// `SHOT_OUT=/dir cargo test --test automation -- --ignored automation_screens`
#[test]
#[ignore]
fn automation_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let downloads = tmp.path().join("Downloads");
    fs::create_dir_all(&downloads).unwrap();
    for f in ["holiday.jpg", "invoice.pdf", "setup.zip", "song.mp3"] {
        fs::write(downloads.join(f), f).unwrap();
        aged(&downloads.join(f));
    }
    let mut h = app(&downloads, &tmp.path().join("cfg"), true);
    if has_python() {
        install_template(&mut h, tmp.path());
    }
    h.state_mut().settings.rules = vec![
        Rule {
            name: "Tidy Downloads by type".into(),
            folder: downloads.clone(),
            watch: true,
            enabled: false,
            ..Rule::default()
        },
        Rule {
            name: "Old installers to trash".into(),
            folder: downloads.clone(),
            conditions: vec![
                Condition::Extension(vec!["zip".into(), "iso".into()]),
                Condition::OlderThanDays(30),
            ],
            action: RuleAction::Trash,
            ..Rule::default()
        },
    ];
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::AutomationRules);
    settle(&mut h);
    h.get_by_label("Preview").click();
    wait(&mut h, "the preview", |a| a.automation.preview.is_some());
    settle(&mut h);
    h.render().unwrap().save(out.join("automation-rules.png")).unwrap();
    h.state_mut().automation.open = false;
    if has_python() {
        h.state_mut().tab_mut().selected.insert(downloads.join("holiday.jpg"));
        h.state_mut().handle(
            &ctx,
            Command::RunPluginAction {
                plugin: "my-python-plugin".into(),
                action: "shout".into(),
            },
        );
        settle(&mut h);
        h.render().unwrap().save(out.join("plugin-consent.png")).unwrap();
        h.state_mut().plugin_consent = None;
        h.state_mut().navigate(Location::MyPc);
        wait(&mut h, "the widget", |a| !a.widgets.results.is_empty());
        settle(&mut h);
        h.render().unwrap().save(out.join("plugin-widget.png")).unwrap();
    }
}
