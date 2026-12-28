//! Plugin API 3: the second manifest, texts and targets in a request, repositories,
//! marks and graphs.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferret_plugins::{
    BadgeKind, MarkKind, Permission, Plugin, PluginError, PreviewBlock, Side, repository_of, sandbox,
};

const T: Duration = Duration::from_secs(20);

const SCRIPT: &str = r#"
import json, os, sys, time
req = json.loads(sys.stdin.readline())
p = req["params"]
out = {}
if req["method"] == "folder/marks":
    out["marks"] = {"a": {"text": "MODIFIED", "kind": "warning", "tip": "Modified"}, "b": {"text": "x", "kind": "newer"}}
elif req["method"] == "graph/detail":
    out["blocks"] = [{"type": "heading", "level": 1, "text": p["target"]}]
elif p["action"] in ("write", "save", "here"):
    try:
        open(os.path.join(p["input"], "made"), "w").close()
        out["message"] = "wrote"
    except OSError as e:
        out["message"] = "denied"
elif p["action"] == "work":
    for i in range(6):
        print(json.dumps({"method": "progress", "params": {"done": i / 4, "text": "part %d" % i}}), flush=True)
        time.sleep(0.2)
    sys.stderr.write("x" * 300000)
    out["message"] = os.environ.get("FERRET_PLUGIN_DATA", "none")
    with open(os.path.join(out["message"], "kept"), "w") as f:
        f.write("1")
elif p["action"] == "propose":
    out["changes"] = [{"from": a, "to": b} for a, b in json.loads(p["input"])]
    out["blocks"] = [{"type": "choices", "items": [{"id": "1", "title": "One\u0007", "action": "see"}]}]
elif p["action"] == "see":
    out["message"] = str(os.path.exists(p["paths"][0]))
else:
    out["message"] = json.dumps([p.get("target"), p.get("input"), p["ferret"]["language"]])
    out["actions"] = ["write"]
    out["blocks"] = [{"type": "graph", "headers": ["Hash"], "rows": [
        {"id": "1", "text": "one\u0007", "lane": 60000, "top": [[0, 60000, 1], [0, 1, 1]],
         "badges": [{"id": "x", "text": "main", "kind": "current"}, {"text": "?", "kind": "newer"}]}]}]
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

const ACTIONS: &str = r#"
[[actions]]
id = "echo"
title = "Echo"
titles = { es = "Eco" }
input = "Name"
confirm = "Sure?"
timeout_secs = 100000
when = "badge"
badges = ["branch"]

[[actions]]
id = "write"
title = "Write"
when = "any"
repository = "inside"

[[actions]]
id = "see"
title = "See"
extensions = ["compose.yml", "txt"]
beside = ["compose.yml", "../x"]
selected = 2

[[actions]]
id = "save"
title = "Save"
when = "any"

[[actions]]
id = "work"
title = "Work"

[[actions]]
id = "propose"
title = "Propose"
when = "any"

[[actions]]
id = "here"
title = "Here"
when = "background"
"#;

fn plugin(root: &Path) -> Plugin {
    let dir = root.join("plugin");
    fs::create_dir_all(&dir).unwrap();
    let head =
        "id = \"p\"\nname = \"P\"\nversion = \"1\"\ncommand = [\"python3\", \"main.py\"]\npermissions = [\"write\"]\n";
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.toml"), format!("api = 2\n{head}")).unwrap();
    fs::write(
        dir.join("plugin.api3.toml"),
        format!("api = 3\nmarks = true\nrequires = [\"graph\", \"marks\"]\n{head}{ACTIONS}"),
    )
    .unwrap();
    Plugin::load(&dir).unwrap()
}

/// Outside the temporary folder, which is private in the sandbox.
fn work() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

#[test]
fn the_newer_manifest_is_the_one_used() {
    let tmp = work();
    let p = plugin(tmp.path());
    assert!(p.manifest.marks);
    let echo = &p.manifest.actions[0];
    assert_eq!((echo.title_in("es"), echo.title_in("en")), ("Eco", "Echo"));
    assert_eq!(echo.input_in("es"), Some("Name"));
    assert_eq!(echo.badges, [BadgeKind::Branch]);
    // Nobody waits for a day.
    assert_eq!(echo.timeout(), Duration::from_secs(600));
    assert_eq!(p.manifest.actions[1].repository, Some(Side::Inside));
}

#[test]
fn an_action_says_where_it_is_offered() {
    let tmp = work();
    let p = plugin(tmp.path());
    let see = &p.manifest.actions[2];
    assert_eq!(see.selected, Some(2));
    for (name, taken) in [
        ("compose.yml", true),
        ("Compose.YML", true),
        ("a.txt", true),
        ("other.yml", false),
        ("compose.yml.bak", false),
        ("txt", false),
    ] {
        assert_eq!(see.takes(name), taken, "{name}");
    }
    let folder = tmp.path().join("project");
    fs::create_dir(&folder).unwrap();
    // A name with a path is not looked for.
    fs::write(tmp.path().join("x"), "").unwrap();
    assert!(!see.fits_in(&folder));
    fs::write(folder.join("compose.yml"), "").unwrap();
    assert!(see.fits_in(&folder));
    assert!(p.manifest.actions[0].fits_in(tmp.path()));
}

#[test]
fn what_is_made_with_a_chosen_folder_goes_next_to_it() {
    if !sandbox::available() {
        return;
    }
    let tmp = work();
    let mut p = plugin(tmp.path());
    p.policy.sandbox = true;
    p.policy.granted.insert(Permission::Write);
    let folder = tmp.path().join("in/chosen");
    fs::create_dir_all(&folder).unwrap();
    let write = |action: &str, to: &Path| {
        let r = p.run_action_with(
            action,
            std::slice::from_ref(&folder),
            None,
            Some(&to.to_string_lossy()),
            T,
        );
        r.unwrap().message.unwrap()
    };
    assert_eq!(write("save", folder.parent().unwrap()), "wrote");
    assert_eq!(write("save", tmp.path()), "denied");
    // The folder that is open was not chosen: nothing goes out of it.
    assert_eq!(write("here", &folder), "wrote");
    assert_eq!(write("here", folder.parent().unwrap()), "denied");
}

#[test]
fn it_tells_how_far_it_is_and_can_be_stopped() {
    let tmp = work();
    let mut p = plugin(tmp.path());
    p.policy.sandbox = sandbox::available();
    let data = tmp.path().join("data/p");
    p.data = Some(data.clone());
    let paths = [tmp.path().to_path_buf()];
    // It works for longer than it may be silent.
    let silence = Duration::from_millis(900);
    let mut told = Vec::new();
    let r = p
        .run_action_watched("work", &paths, None, None, silence, &mut |progress| {
            told.extend(progress);
            true
        })
        .unwrap();
    assert_eq!(r.message.as_deref(), Some(&*data.to_string_lossy()));
    assert!(data.join("kept").is_file());
    let done: Vec<_> = told.iter().map(|t| t.done.unwrap()).collect();
    assert_eq!(done, [0.0, 0.25, 0.5, 0.75, 1.0, 1.0]);
    assert_eq!(told[1].text, "part 1");

    let stopped = p.run_action_watched("work", &paths, None, None, T, &mut |progress| progress.is_none());
    assert!(matches!(stopped, Err(PluginError::Cancelled)), "{stopped:?}");
}

#[test]
fn it_only_proposes_changes_about_what_it_was_asked() {
    let tmp = work();
    let p = plugin(tmp.path());
    let folder = tmp.path().join("folder");
    fs::create_dir_all(folder.join("sub")).unwrap();
    for f in ["a.txt", "b.txt", "sub/c.txt"] {
        fs::write(folder.join(f), "").unwrap();
    }
    fs::write(tmp.path().join("outside.txt"), "").unwrap();
    std::os::unix::fs::symlink(tmp.path(), folder.join("link")).unwrap();
    let ask = |paths: &[PathBuf], pairs: &[(&str, &str)]| {
        let full: Vec<_> = pairs
            .iter()
            .map(|(a, b)| (tmp.path().join(a), tmp.path().join(b)))
            .collect();
        let input = serde_json::to_string(&full).unwrap();
        let r = p.run_action_with("propose", paths, None, Some(&input), T).unwrap();
        let PreviewBlock::Choices { items } = &r.blocks[0] else {
            panic!("no choices");
        };
        assert_eq!(items[0].title, "One");
        r.changes.len()
    };
    let whole = [folder.clone()];
    assert_eq!(
        ask(
            &whole,
            &[
                ("folder/a.txt", "folder/Notes/a.txt"),
                ("folder/sub/c.txt", "folder/c.txt")
            ]
        ),
        2
    );
    for bad in [
        ("folder/a.txt", "a.txt"),
        ("folder/a.txt", "folder/../a.txt"),
        ("folder/a.txt", "folder/link/a.txt"),
        ("folder/a.txt", "folder/a.txt"),
        ("folder/a.txt", "folder/a?.txt"),
        ("folder/none", "folder/some"),
        ("folder/sub", "folder/sub/sub"),
        ("outside.txt", "folder/outside.txt"),
    ] {
        assert_eq!(ask(&whole, &[bad]), 0, "{bad:?}");
    }
    // Two to the same place: only the first.
    assert_eq!(
        ask(&whole, &[("folder/a.txt", "folder/x"), ("folder/b.txt", "folder/x")]),
        1
    );
    // A chosen file only changes its name.
    let one = [folder.join("a.txt")];
    assert_eq!(ask(&one, &[("folder/a.txt", "folder/letter.txt")]), 1);
    assert_eq!(
        ask(
            &one,
            &[("folder/a.txt", "folder/sub/letter.txt"), ("folder/b.txt", "folder/z")]
        ),
        0
    );
}

#[test]
fn requests_carry_what_was_typed_and_where() {
    let tmp = work();
    let mut p = plugin(tmp.path());
    p.language = "es".into();
    let paths = [tmp.path().to_path_buf()];
    let r = p
        .run_action_with("echo", &paths, Some("refs/heads/x"), Some("año"), T)
        .unwrap();
    let said: Vec<String> = serde_json::from_str(&r.message.unwrap()).unwrap();
    assert_eq!(said, ["refs/heads/x", "año", "es"]);
    assert_eq!(r.actions, ["write"]);
    let PreviewBlock::Graph { rows, .. } = &r.blocks[0] else {
        panic!("no graph");
    };
    // Lanes out of reason and control characters do not reach the screen.
    assert_eq!((rows[0].text.as_str(), rows[0].top.len()), ("one", 1));
    assert!(rows[0].lane < 1000);
    let kinds: Vec<BadgeKind> = rows[0].badges.iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [BadgeKind::Current, BadgeKind::Other]);

    let marks = p.folder_marks(tmp.path(), T).unwrap();
    assert_eq!((marks["a"].text.as_str(), marks["a"].kind), ("MOD", MarkKind::Warning));
    assert_eq!(marks["b"].kind, MarkKind::Muted);
    let detail = p.graph_detail(tmp.path(), "abc", T).unwrap();
    assert!(matches!(&detail[0], PreviewBlock::Heading { text, .. } if text == "abc"));
}

#[test]
fn in_a_repository_the_whole_of_it_can_be_written() {
    if !sandbox::available() {
        return;
    }
    let tmp = work();
    let mut p = plugin(tmp.path());
    p.policy = sandbox::Policy {
        sandbox: true,
        granted: [Permission::Write].into(),
        memory_mb: 0,
        ..Default::default()
    };
    let repo = tmp.path().join("repo");
    let real = tmp.path().join("real");
    for d in [
        "repo/deep/er",
        "linked/sub",
        "real/worktrees/w",
        "real/objects",
        "other/objects",
    ] {
        fs::create_dir_all(tmp.path().join(d)).unwrap();
    }
    fs::create_dir(repo.join(".git")).unwrap();
    // A linked worktree: `.git` is a file that says where the rest is.
    fs::write(tmp.path().join("linked/.git"), "gitdir: ../real/worktrees/w\n").unwrap();
    fs::write(real.join("worktrees/w/HEAD"), "x").unwrap();
    fs::write(real.join("worktrees/w/commondir"), "../..\n").unwrap();
    assert_eq!(repository_of(&repo.join("deep/er")), Some(repo.as_path()));
    let write = |from: &str, to: &Path| {
        let paths: [PathBuf; 1] = [tmp.path().join(from)];
        let r = p.run_action_with("write", &paths, None, Some(&to.to_string_lossy()), T);
        r.unwrap().message.unwrap()
    };
    assert_eq!(write("repo/deep/er", &repo.join(".git")), "wrote");
    assert_eq!(write("linked/sub", &real), "wrote");
    assert_eq!(write("repo/deep/er", &real), "denied");
    assert_eq!(write("repo", tmp.path()), "denied");
    // A `.git` that names a folder that is not one opens nothing.
    fs::write(tmp.path().join("linked/.git"), "gitdir: ../other\n").unwrap();
    assert_eq!(write("linked/sub", &tmp.path().join("other")), "denied");
}

/// The temporary folder is an empty one, except for what the user has chosen.
#[test]
fn what_is_asked_about_can_be_seen_in_the_temporary_folder() {
    if !sandbox::available() {
        return;
    }
    let tmp = work();
    let mut p = plugin(tmp.path());
    p.policy.sandbox = true;
    let shown = tempfile::tempdir().unwrap();
    let r = p.run_action("see", &[shown.path().to_path_buf()], T).unwrap();
    assert_eq!(r.message.as_deref(), Some("True"));
}
