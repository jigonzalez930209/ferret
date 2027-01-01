//! The official Git plugin in the real app, in its sandbox: marks, graph, details,
//! branches and commits. Run by `scripts/test-official-plugins.sh`; with
//! `FERRET_SHOTS=folder` it also saves pictures.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Program;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::plugin_v3::Pending;
use ferret_plugins::{Permission, PreviewBlock};

const ID: &str = "official-git";

fn git(dir: &Path, args: &[&str]) -> String {
    // A minute between commits, all in the past: with the same time, Git may show them in
    // any order, also the one the test makes later.
    static MINUTE: AtomicU32 = AtomicU32::new(0);
    let date = format!("2026-01-01T10:{:02}:00Z", MINUTE.fetch_add(1, Ordering::Relaxed) % 60);
    let out = Program::new("git")
        .args(args)
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .current_dir(dir)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {err}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(dir: &Path, file: &str, text: &str, message: &str) {
    fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
    fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", message]);
}

/// A repository with branches, merges, a tag, a remote and pending changes.
fn repository(root: &Path) -> PathBuf {
    let dir = root.join("demo-app");
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test Author"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&dir, &["config", key, value]);
    }
    commit(&dir, "src/main.rs", "fn main() {}\n", "feat: first version");
    commit(&dir, "README.md", "# Demo\n", "docs: readme");
    git(&dir, &["tag", "v1.0.0"]);
    git(&dir, &["switch", "-q", "-c", "feature/ui"]);
    commit(&dir, "src/panel.rs", "// panel\n", "feat(ui): new panel");
    git(&dir, &["switch", "-q", "main"]);
    commit(&dir, "src/data.rs", "// data\n", "feat: data");
    git(&dir, &["switch", "-q", "-c", "fix/login", "HEAD~1"]);
    commit(&dir, "src/login.rs", "// login\n", "fix: login with spaces");
    git(&dir, &["switch", "-q", "main"]);
    git(&dir, &["merge", "-q", "--no-edit", "feature/ui"]);
    git(root, &["clone", "-q", "--bare", "demo-app", "server.git"]);
    git(&dir, &["remote", "add", "origin", "../server.git"]);
    git(&dir, &["fetch", "-q"]);
    git(&dir, &["branch", "-q", "--set-upstream-to=origin/main"]);
    commit(&dir, "src/data.rs", "// more data\n", "feat: more data");
    fs::write(dir.join("README.md"), "# Demo app\n").unwrap();
    fs::write(dir.join("notes.txt"), "new\n").unwrap();
    dir
}

fn wait(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..1000 {
        h.step();
        if done(h.state()) {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let app = h.state();
    let shown: Vec<_> = app
        .plugin_windows
        .iter()
        .map(|w| (&w.call.action, rows_of(&w.blocks)))
        .collect();
    let labels: Vec<_> = h
        .query_all_by_label_contains("")
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    panic!(
        "waiting for {what}: asking {:?}, windows {shown:?}, on screen {labels:?}",
        app.plugin_ask
    );
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        h.run_steps(20);
        let file = Path::new(&out).join(format!("{name}.png"));
        h.render().unwrap().save(file).unwrap();
    }
}

fn run(h: &mut Harness<'_, App>, action: &str, dir: &Path, target: Option<(&str, &str)>) {
    let ctx = h.ctx.clone();
    let pending = Pending {
        target: target.map(|(id, name)| (id.to_owned(), name.to_owned())),
        ..Pending::new(ID, action, vec![dir.to_path_buf()])
    };
    h.state_mut().handle(&ctx, Command::RunPluginOn(Box::new(pending)));
    h.step();
}

/// The list is read in the background, and a busy computer takes its time.
fn wait_for(h: &mut Harness<'_, App>, label: &str) {
    for _ in 0..1000 {
        h.step();
        if h.query_all_by_label(label).next().is_some() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let shown: Vec<_> = h
        .query_all_by_label_contains("")
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    panic!("{label} is not in the window: {shown:?}");
}

/// The texts of the rows of a graph.
fn rows_of(blocks: &[PreviewBlock]) -> Vec<String> {
    let graph = blocks.iter().find_map(|b| match b {
        PreviewBlock::Graph { rows, .. } => Some(rows),
        _ => None,
    });
    graph.into_iter().flatten().map(|r| r.text.clone()).collect()
}

/// Those of the window in front.
fn rows(app: &App) -> Vec<String> {
    let blocks = app.plugin_windows.last().map(|w| w.blocks.as_slice());
    rows_of(blocks.unwrap_or_default())
}

#[test]
#[ignore = "needs the official plugins: scripts/test-official-plugins.sh"]
fn git_from_the_folder_to_the_commit() {
    let stage = PathBuf::from(std::env::var_os("FERRET_OFFICIAL_STAGE").expect("run scripts/test-official-plugins.sh"));
    // In the temporary folder, which a sandboxed plugin only sees when it is asked.
    let tmp = tempfile::tempdir().unwrap();
    let dir = repository(tmp.path());
    let cfg = tmp.path().join("cfg");
    let start = tmp.path().to_path_buf();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let (plugins, errors) = ferret_plugins::discover(std::slice::from_ref(&stage));
    assert!(errors.is_empty(), "{errors:?}");
    let app = h.state_mut();
    app.settings.enabled_plugins = vec![ID.to_owned()];
    app.plugins = plugins;
    app.settings.show_preview = true;
    app.settings.preview_width = 560;
    app.apply_plugin_policies();
    h.run_steps(20);

    // Selected from outside: the preview has the graph.
    wait_for(&mut h, "demo-app");
    h.get_all_by_label("demo-app").next().unwrap().click();
    wait(&mut h, "the preview", |a| {
        let body = a.preview.loaded.as_ref().map(|l| format!("{:?}", l.body.is_ok()));
        body.is_some()
    });
    wait_for(&mut h, "Uncommitted changes (2)");
    h.get_by_label("feat: more data [main]").click();
    wait(
        &mut h,
        "the details",
        |a| matches!(&a.preview.graph.detail, Some(Ok(blocks)) if !blocks.is_empty()),
    );
    shot(&mut h, "git-preview");

    // Inside: each file has its mark, and there is a button.
    let ctx = h.ctx.clone();
    let inside = ferret_app::tab::Location::Dir(dir.clone());
    h.state_mut().handle(&ctx, Command::Go(inside));
    let theme = crisol::theme::current(&ctx);
    wait(&mut h, "the marks", |a| {
        a.file_mark(&dir.join("README.md"), &theme).is_some()
    });
    let mark = |h: &Harness<'_, App>, name: &str| h.state().file_mark(&dir.join(name), &theme).map(|m| m.0);
    assert_eq!(mark(&h, "README.md").as_deref(), Some("M"));
    assert_eq!(mark(&h, "notes.txt").as_deref(), Some("U"));
    assert_eq!(mark(&h, "src"), None);
    shot(&mut h, "git-folder");

    // The first action asks for permission; then the window with the graph.
    h.get_by_label("Git: Branches and History").click();
    h.run_steps(5);
    h.get_by_label("Allow").click();
    wait(&mut h, "the graph", |a| !a.plugin_windows.is_empty());
    let granted = &h.state().settings.plugin_grants[ID];
    assert_eq!(granted.len(), Permission::ALL.len() - 1);
    assert_eq!(rows(h.state()).len(), 8);
    shot(&mut h, "git-graph");
    h.get_all_by_label("fix: login with spaces [fix/login, origin/fix/login]")
        .last()
        .unwrap()
        .click();
    wait(&mut h, "the details", |a| {
        a.plugin_windows.last().is_some_and(|w| w.graph.detail.is_some())
    });
    shot(&mut h, "git-graph-detail");
    h.get_all_by_label("fix: login with spaces [fix/login, origin/fix/login]")
        .last()
        .unwrap()
        .click_secondary();
    h.run_steps(5);
    h.get_by_label("Merge fix/login into the Current Branch");
    shot(&mut h, "git-graph-menu");
    h.get_by_label("New Branch Here…").click();
    h.run_steps(5);
    // Accepting a text needs the text.
    assert!(h.state().plugin_ask.is_some());
    shot(&mut h, "git-ask");
    h.state_mut().plugin_ask.as_mut().unwrap().1 = "fix/login-2".into();
    h.run_steps(3);
    h.get_by_label("Accept").click();
    wait(&mut h, "the new branch", |a| {
        a.plugin_windows
            .last()
            .is_some_and(|w| format!("{:?}", w.blocks).contains("fix/login-2"))
    });
    assert_eq!(git(&dir, &["branch", "--show-current"]), "fix/login-2");

    // Back to main, a commit with everything, and it is in the graph.
    run(&mut h, "switch", &dir, Some(("refs/heads/main", "main")));
    wait(&mut h, "main", |a| {
        a.plugin_windows
            .last()
            .is_some_and(|w| format!("{:?}", w.blocks).contains("main → origin/main"))
    });
    run(&mut h, "commit", &dir, None);
    h.state_mut().plugin_ask.as_mut().unwrap().1 = "docs: from Ferret".into();
    h.run_steps(3);
    h.get_by_label("Accept").click();
    wait(&mut h, "the commit", |a| {
        rows(a).first().is_some_and(|r| r == "docs: from Ferret")
    });
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    wait(&mut h, "the marks to go", |a| {
        a.file_mark(&dir.join("README.md"), &theme).is_none()
    });

    // A push to a folder outside the repository is not possible from the sandbox, and it
    // says so; the merge is only here.
    run(&mut h, "merge", &dir, Some(("refs/heads/fix/login", "fix/login")));
    wait(&mut h, "the merge", |a| {
        rows(a).first().is_some_and(|r| r == "Merge branch 'fix/login'")
    });
    shot(&mut h, "git-graph-merged");

    // What a commit changed, over the graph; closing it goes back.
    let id = git(&dir, &["rev-parse", "HEAD~1"]);
    run(&mut h, "show", &dir, Some((&id, "x")));
    wait(&mut h, "the changes", |a| a.plugin_windows.len() == 2);
    shot(&mut h, "git-diff");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert_eq!(h.state().plugin_windows.len(), 1);
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(h.state().plugin_windows.is_empty());

    // Outside a repository, the button is not there.
    let outside = ferret_app::tab::Location::Dir(tmp.path().to_path_buf());
    h.state_mut().handle(&ctx, Command::Go(outside));
    h.run_steps(30);
    assert!(h.query_by_label("Git: Branches and History").is_none());
    // Deep inside, with nothing selected, the repository and what can be done with it are at
    // hand, its history under its days.
    let ctx = h.ctx.clone();
    h.state_mut().plugin_windows.clear();
    let inside = ferret_app::tab::Location::Dir(dir.join("src"));
    h.state_mut().handle(&ctx, Command::Go(inside));
    wait(&mut h, "the repository from inside", |a| {
        a.preview.path.as_deref() == Some(dir.as_path()) && a.preview.loaded.is_some()
    });
    wait_for(&mut h, "Pull");
    h.get_by_label("Push");
    let days = h.get_all_by_label_contains(" January").count();
    assert!(days > 0, "no heading of a day");
    shot(&mut h, "git-inside");
}
