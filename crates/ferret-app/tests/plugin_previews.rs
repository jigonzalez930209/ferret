//! How the previewer uses plugins: which one is called for a file or a folder, search
//! inside what it answers, temporary frames, and the hint when none is enabled.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::preview::Body;
use ferret_core::preview::Preview;
use ferret_plugins::{Permission, Plugin, PreviewBlock};

/// Answers with a long list, and with a picture for `.pic` files.
const SCRIPT: &str = r#"
import json, os, sys, tempfile, struct, zlib
path = json.loads(sys.stdin.readline())["params"]["path"]
out = {"blocks": [{"type": "heading", "level": 1, "text": "Seen " + os.path.basename(path)}]}
for i in range(200):
    out["blocks"].append({"type": "item", "ordered": False, "index": None, "checked": None,
                          "depth": i % 3, "spans": [{"text": "entry %d." % i}]})
if path.endswith(".pic"):
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"\0" * 14)) + chunk(b"IEND", b"")
    d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
    os.makedirs(d, exist_ok=True)
    frame = os.path.join(d, "previews-test-%d.png" % os.getpid())
    open(frame, "wb").write(png)
    out["blocks"][0]["text"] = frame
    out["frames"] = [{"path": frame, "width": 2, "height": 2}]
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

fn settle(h: &mut Harness<'_, App>) {
    let steps = |h: &mut Harness<'_, App>| {
        for _ in 0..50 {
            h.step();
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    steps(h);
    // Starting Python can take seconds on a busy computer. The app gives it 10.
    let start = std::time::Instant::now();
    while h.state().preview.loading() && start.elapsed() < Duration::from_secs(15) {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
    if start.elapsed() > Duration::from_millis(8) {
        steps(h);
    }
}

fn add_plugin(h: &mut Harness<'_, App>, root: &Path, id: &str, name: &str, extra: &str) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        format!(
            "api = 2\nid = \"{id}\"\nname = \"{name}\"\nversion = \"1.0.0\"\ndescription = \"x\"\n\
             command = [\"python3\", \"main.py\"]\n{extra}"
        ),
    )
    .unwrap();
    let app = h.state_mut();
    app.plugins.push(Plugin::load(&dir).unwrap());
    app.settings.enabled_plugins.push(id.to_owned());
}

fn setup() -> (tempfile::TempDir, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root: PathBuf = tmp.path().join("files");
    fs::create_dir_all(root.join("project")).unwrap();
    fs::write(root.join("project/inside.txt"), "x").unwrap();
    fs::write(root.join("Dockerfile"), "FROM scratch\n").unwrap();
    fs::write(root.join("a.pic"), "x").unwrap();
    fs::write(root.join("report.pdf"), b"%PDF\0\0\0").unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    // Whatever is installed on this computer must not answer instead.
    h.state_mut().plugins.clear();
    settle(&mut h);
    (tmp, h)
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_label(name).next().unwrap().click();
    settle(h);
}

/// The heading the plugin answered with, when the preview came from one.
fn heading(h: &Harness<'_, App>) -> Option<String> {
    match h.state().preview.loaded.as_ref()?.body.as_ref().ok()? {
        Body::Plugin { blocks, .. } => match blocks.first()? {
            PreviewBlock::Heading { text, .. } => Some(text.clone()),
            _ => None,
        },
        Body::Core(_) => None,
    }
}

#[test]
fn files_without_extension_and_search_inside() {
    let (tmp, mut h) = setup();
    let previewer = "[[previewers]]\nextensions = [\"dockerfile\"]\n";
    add_plugin(&mut h, tmp.path(), "docker", "Docker", previewer);
    select(&mut h, "Dockerfile");
    assert_eq!(heading(&h).as_deref(), Some("Seen Dockerfile"));

    // Going to a match far below brings it into view.
    let shown = |h: &Harness<'_, App>| {
        let rect = h.get_by_label("entry 150.").rect();
        rect.top() > 0.0 && rect.bottom() < 900.0
    };
    assert!(!shown(&h));
    h.state_mut().preview_tools.search = Some("ENTRY 150.".into());
    settle(&mut h);
    assert!(h.query_by_label("1/1").is_some(), "one match counted");
    assert!(shown(&h), "the match is scrolled into view");
    // Every match is counted, also with nothing around it.
    h.state_mut().preview_tools.search = Some("entry".into());
    settle(&mut h);
    assert!(h.query_by_label("1/200").is_some());
}

#[test]
fn folders_and_a_revoked_permission() {
    let (tmp, mut h) = setup();
    let previewer = "permissions = [\"exec\"]\n[[previewers]]\ndirectories = true\n";
    add_plugin(&mut h, tmp.path(), "folders", "Folders", previewer);
    select(&mut h, "project");
    assert_eq!(heading(&h).as_deref(), Some("Seen project"));

    // Without its permission it is not started, and the folder shows its contents.
    h.state_mut().set_plugin_grants("folders", &[]);
    h.state_mut().preview.clear_cache();
    select(&mut h, "Dockerfile");
    select(&mut h, "project");
    assert!(matches!(
        h.state().preview.loaded.as_ref().map(|l| &l.body),
        Some(Ok(Body::Core(Preview::Folder { items: 1, .. })))
    ));
    h.state_mut().set_plugin_grants("folders", &[Permission::Exec]);
    h.state_mut().preview.clear_cache();
    select(&mut h, "Dockerfile");
    select(&mut h, "project");
    assert_eq!(heading(&h).as_deref(), Some("Seen project"));
}

#[test]
fn frames_are_removed_once_read() {
    let (tmp, mut h) = setup();
    let previewer = "[[previewers]]\nextensions = [\"pic\"]\n";
    add_plugin(&mut h, tmp.path(), "pic", "Pic", previewer);
    select(&mut h, "a.pic");
    let frame = heading(&h).expect("the plugin answered");
    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Plugin { frames, .. })) => assert_eq!(frames.len(), 1),
        _ => panic!("no plugin preview"),
    }
    assert!(!Path::new(&frame).exists(), "{frame} was left behind");
}

#[test]
fn hint_to_install_then_to_enable() {
    let (tmp, mut h) = setup();
    select(&mut h, "report.pdf");
    assert!(h.query_by_label_contains("Install PDF").is_some());
    let previewer = "[[previewers]]\nextensions = [\"pdf\"]\n";
    add_plugin(&mut h, tmp.path(), "official-pdf", "PDF", previewer);
    h.state_mut().settings.enabled_plugins.clear();
    settle(&mut h);
    assert!(h.query_by_label_contains("Turn on PDF").is_some());
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        let picture = h.render().unwrap();
        picture.save(Path::new(&out).join(format!("{name}.png"))).unwrap();
    }
}

/// Answers with its own name, or with nothing for folders that are not repositories.
const NAMED: &str = r#"
import json, os, sys
path = json.loads(sys.stdin.readline())["params"]["path"]
me = os.path.basename(os.getcwd())
quiet = me == "git" and not os.path.exists(os.path.join(path, ".git"))
blocks = [] if quiet else [{"type": "heading", "level": 1, "text": "From " + me}]
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"blocks": blocks}}))
"#;

#[test]
fn the_user_chooses_what_shows_each_kind() {
    let (tmp, mut h) = setup();
    let files = tmp.path().join("files");
    fs::create_dir_all(files.join("code/.git")).unwrap();
    fs::write(files.join("code/main.rs"), "x").unwrap();
    fs::write(files.join("one.csv"), "a,b\n").unwrap();
    fs::write(files.join("two.csv"), "c,d\n").unwrap();
    let both = "[[previewers]]\nextensions = [\"csv\", \"tsv\"]\n";
    let folders = "[[previewers]]\ndirectories = true\n";
    for (id, name, extra) in [
        ("git", "Git View", folders),
        ("tables", "Tables", both),
        ("sheets", "Sheets", both),
    ] {
        add_plugin(&mut h, tmp.path(), id, name, extra);
        fs::write(tmp.path().join(id).join("main.py"), NAMED).unwrap();
    }
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, ferret_app::commands::Command::Refresh);
    settle(&mut h);
    let choose = |h: &mut Harness<'_, App>, from: &str, to: &str| {
        h.get_by_label(&format!("Shown with {from}")).click();
        settle(h);
        h.get_by_label(to).click();
        settle(h);
    };
    let contents = |h: &Harness<'_, App>| {
        let loaded = h.state().preview.loaded.as_ref().unwrap();
        matches!(&loaded.body, Ok(Body::Core(Preview::Folder { .. })))
    };

    // A repository: its history, or the files in it.
    select(&mut h, "code");
    assert_eq!(heading(&h).as_deref(), Some("From git"));
    h.get_by_label("Shown with Git View").click();
    settle(&mut h);
    shot(&mut h, "viewers-menu");
    h.get_by_label("Ferret's own preview").click();
    settle(&mut h);
    assert!(contents(&h));
    choose(&mut h, "Ferret's own preview", "Git View");
    assert_eq!(heading(&h).as_deref(), Some("From git"));

    // A folder it has nothing to say about offers no choice, until another plugin does.
    select(&mut h, "project");
    assert!(contents(&h) && h.query_by_label_contains("Shown with").is_none());
    add_plugin(&mut h, tmp.path(), "sizes", "Sizes", folders);
    fs::write(tmp.path().join("sizes/main.py"), NAMED).unwrap();
    select(&mut h, "one.csv");
    h.state_mut().preview.clear_cache();
    select(&mut h, "project");
    assert_eq!(heading(&h).as_deref(), Some("From sizes"), "the next one is asked");

    // Chosen with one file, kept for all of its kind and for the next time.
    select(&mut h, "one.csv");
    assert_eq!(heading(&h).as_deref(), Some("From tables"));
    choose(&mut h, "Tables", "Sheets");
    assert_eq!(heading(&h).as_deref(), Some("From sheets"));
    select(&mut h, "two.csv");
    assert_eq!(heading(&h).as_deref(), Some("From sheets"));
    let kept = fs::read_to_string(tmp.path().join("cfg/settings.toml")).unwrap();
    assert!(kept.contains("csv = \"sheets\""), "{kept}");

    // Settings has the same choices.
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = ferret_app::app::SettingsPage::Plugins;
    settle(&mut h);
    assert!(h.query_by_label_contains("What shows each kind").is_some());
    h.get_by_label_contains("What shows each kind").scroll_to_me();
    settle(&mut h);
    shot(&mut h, "viewers-settings");
    h.state_mut().settings_open = false;

    // Switched off, the chosen one gives way to the other.
    h.state_mut().settings.enabled_plugins.retain(|id| id != "sheets");
    h.state_mut().preview.clear_cache();
    select(&mut h, "one.csv");
    assert_eq!(heading(&h).as_deref(), Some("From tables"));
}

/// The first time it cannot answer, as Git while another program holds its lock.
const FAILS_ONCE: &str = r#"
import json, os, sys
sys.stdin.readline()
if not os.path.exists("tried"):
    open("tried", "w").close()
    print(json.dumps({"jsonrpc": "2.0", "id": 1, "error": {"code": 1, "message": "locked"}}))
else:
    marks = {"a.pic": {"text": "M", "kind": "warning"}}
    print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"marks": marks}}))
"#;

/// A plugin that only knows some files of a kind leaves the others for the next one.
#[test]
fn a_file_goes_to_the_next_plugin_when_one_has_nothing() {
    let (tmp, mut h) = setup();
    let root = tmp.path().join("files");
    fs::write(root.join("a.xml"), "<bill/>").unwrap();
    fs::write(root.join("b.xml"), "<other/>").unwrap();
    fs::write(root.join("c.xml"), "<broken/>").unwrap();
    let plugins = tmp.path().join("choosy");
    let extra = "[[previewers]]\nextensions = [\"xml\"]\n";
    add_plugin(&mut h, &plugins, "bills", "Bills", extra);
    // It only knows one of them, fails with another, and says it knows how to be asked.
    let script = r#"
import json, sys
params = json.loads(sys.stdin.readline())["params"]
assert "next-previewer" in params["ferret"]["capabilities"]
text = open(params["path"]).read()
out = {"jsonrpc": "2.0", "id": 1, "result": {}}
if "bill" in text:
    out["result"]["blocks"] = [{"type": "heading", "level": 1, "text": "A bill"}]
if "broken" in text:
    out = {"jsonrpc": "2.0", "id": 1, "error": {"code": 1, "message": "damaged"}}
print(json.dumps(out))
"#;
    fs::write(plugins.join("bills/main.py"), script).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, ferret_app::commands::Command::Refresh);
    settle(&mut h);
    // Alone, what it does not know is shown by Ferret.
    select(&mut h, "b.xml");
    let loaded = h.state().preview.loaded.as_ref().unwrap();
    assert!(matches!(loaded.body, Ok(Body::Core(Preview::Text { .. }))));
    add_plugin(&mut h, &plugins, "code", "Code", extra);
    select(&mut h, "a.xml");
    assert_eq!(heading(&h).as_deref(), Some("A bill"));
    h.state_mut().preview.clear_cache();
    select(&mut h, "b.xml");
    assert_eq!(heading(&h).as_deref(), Some("Seen b.xml"));
    // A failure is told, and it is that of the plugin that failed.
    select(&mut h, "c.xml");
    let loaded = h.state().preview.loaded.as_ref().unwrap();
    assert!(loaded.body.as_ref().err().unwrap().contains("damaged"));
    assert_eq!(loaded.asked, "bills");
}

#[test]
fn marks_are_asked_again_soon_after_a_failure() {
    let (tmp, mut h) = setup();
    let files = tmp.path().join("files");
    fs::create_dir_all(files.join(".git")).unwrap();
    add_plugin(&mut h, tmp.path(), "state", "State", "marks = true\n");
    let dir = tmp.path().join("state");
    fs::write(dir.join("main.py"), FAILS_ONCE).unwrap();
    // The folder is known already from before the plugin was there.
    let ctx = h.ctx.clone();
    for to in [files.join("project"), files.clone()] {
        let to = ferret_app::tab::Location::Dir(to);
        h.state_mut().handle(&ctx, ferret_app::commands::Command::Go(to));
        settle(&mut h);
    }
    let theme = crisol::theme::current(&ctx);
    let start = std::time::Instant::now();
    while h.state().file_mark(&files.join("a.pic"), &theme).is_none() {
        assert!(start.elapsed() < Duration::from_secs(6), "never asked again");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(dir.join("tried").exists());
}

#[test]
fn what_plugins_may_do_is_in_a_table_and_can_be_taken_away() {
    let (tmp, mut h) = setup();
    let asks = "permissions = [\"write\", \"exec\"]\n[[actions]]\nid = \"a\"\ntitle = \"A\"\n";
    add_plugin(&mut h, tmp.path(), "tool", "Tool", asks);
    add_plugin(&mut h, tmp.path(), "other", "Other", asks);
    add_plugin(&mut h, tmp.path(), "viewer", "Viewer", "");
    h.state_mut()
        .set_plugin_grants("tool", &[Permission::Write, Permission::Exec]);
    // Nobody has answered for the other: it may run programs for its previews.
    let policy = |h: &Harness<'_, App>, id: &str| {
        let plugin = h.state().plugins.iter().find(|p| p.manifest.id == id).unwrap();
        plugin.policy.clone()
    };
    assert!(policy(&h, "other").exec && !policy(&h, "tool").exec && !policy(&h, "viewer").exec);

    h.state_mut().settings_open = true;
    h.state_mut().settings_page = ferret_app::app::SettingsPage::Plugins;
    settle(&mut h);
    h.get_by_label("Permissions").click();
    settle(&mut h);
    assert_eq!(h.query_all_by_label("Allowed").count(), 2);
    assert_eq!(h.query_all_by_label("Will ask").count(), 2);
    assert_eq!(h.query_all_by_label("—").count(), 5);
    shot(&mut h, "plugin-permissions");

    // One of them.
    h.get_all_by_label("Allowed").next().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().settings.plugin_grants["tool"], ["exec"]);
    // All of those chosen.
    h.get_by_label("All that ask for something").click();
    settle(&mut h);
    h.get_by_label("Take all away (2)").click();
    settle(&mut h);
    for id in ["tool", "other"] {
        assert!(h.state().settings.plugin_grants[id].is_empty(), "{id}");
        let now = policy(&h, id);
        assert!(!now.exec && now.granted.is_empty(), "{id}");
    }
    assert!(!h.state().settings.plugin_grants.contains_key("viewer"));
    // And given back to all of them at once.
    h.get_by_label("All that ask for something").click();
    settle(&mut h);
    h.get_by_label("Allow all (2)").click();
    settle(&mut h);
    for id in ["tool", "other"] {
        assert_eq!(h.state().settings.plugin_grants[id], ["write", "exec"], "{id}");
    }

    // The memory of one of them only.
    h.state_mut().settings.plugin_memory.insert("viewer".into(), 256);
    h.state_mut().apply_plugin_policies();
    assert_eq!(
        (policy(&h, "viewer").memory_mb, policy(&h, "tool").memory_mb),
        (256, 4096)
    );
}

#[test]
fn the_page_of_plugins_fits_and_its_cards_keep_the_rest_folded() {
    let (tmp, mut h) = setup();
    let action = "[[actions]]\nid = \"a\"\ntitle = \"Make a Copy\"\nwhen = \"file\"\n";
    add_plugin(&mut h, tmp.path(), "tool", "Tool", action);
    add_plugin(&mut h, tmp.path(), "other", "Other", "");
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = ferret_app::app::SettingsPage::Plugins;
    settle(&mut h);
    let head = [
        "Installed (2)",
        "Permissions",
        "Marketplace",
        "New Plugin",
        "Rescan",
        "Open folder",
    ];
    let rects: Vec<_> = head.iter().map(|label| h.get_by_label(label).rect()).collect();
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            assert!(!a.shrink(1.0).intersects(*b), "{} and {}", head[i], head[j]);
        }
    }
    assert!(h.query_by_label_contains("Make a Copy").is_none(), "folded");
    // The search leaves only what is asked for, and its details unfold.
    assert_eq!(h.query_all_by_label("Details").count(), 2);
    h.state_mut().plugin_catalog.own_query = "tool".into();
    settle(&mut h);
    assert!(h.query_by_label("Other").is_none());
    h.get_by_label("Details").click();
    h.run_steps(20);
    assert!(h.query_by_label_contains("Make a Copy").is_some());
    shot(&mut h, "plugin-cards");
}

#[test]
fn a_permission_that_an_update_adds_is_asked() {
    let (tmp, mut h) = setup();
    let action = "[[actions]]\nid = \"a\"\ntitle = \"A\"\nwhen = \"file\"\n";
    let with = |asks: &str| format!("permissions = [{asks}]\n{action}");
    add_plugin(&mut h, tmp.path(), "tool", "Tool", &with("\"write\""));
    let file = tmp.path().join("files/a.pic");
    let run = |h: &mut Harness<'_, App>| {
        let ctx = h.ctx.clone();
        let pending = ferret_app::plugin_v3::Pending::new("tool", "a", vec![file.clone()]);
        let command = ferret_app::commands::Command::RunPluginOn(Box::new(pending));
        h.state_mut().handle(&ctx, command);
        settle(h);
    };
    run(&mut h);
    assert!(h.query_by_label("Before it runs, Tool asks to:").is_some());
    h.get_by_label("Allow").click();
    settle(&mut h);
    assert_eq!(h.state().settings.plugin_grants["tool"], ["write"]);
    run(&mut h);
    assert!(h.query_by_label("Don't allow").is_none(), "asked twice");

    // The next version also goes online: only that is asked, and a no takes nothing away.
    let updated = |h: &mut Harness<'_, App>, asks: &str| {
        h.state_mut().plugins.clear();
        add_plugin(h, tmp.path(), "tool", "Tool", &with(asks));
        h.state_mut().apply_plugin_policies();
    };
    updated(&mut h, "\"write\", \"network\"");
    run(&mut h);
    assert!(h.query_by_label("Since it was updated, Tool also asks to:").is_some());
    assert_eq!(h.query_all_by_label_contains("• ").count(), 1);
    shot(&mut h, "plugin-asks-again");
    h.get_by_label("Don't allow").click();
    settle(&mut h);
    assert_eq!(h.state().settings.plugin_grants["tool"], ["write"]);
    run(&mut h);
    assert!(h.query_by_label("Don't allow").is_none(), "asked again after a no");

    // Answers from before the questions were kept.
    h.state_mut().settings.plugin_asked.clear();
    let tool = |h: &Harness<'_, App>| h.state().plugins[0].clone();
    assert_eq!(h.state().not_asked(&tool(&h)), [Permission::Network]);
    h.state_mut().settings.plugin_grants.insert("tool".into(), Vec::new());
    assert!(!h.state().needs_consent(&tool(&h)), "it was a no to everything");
}
