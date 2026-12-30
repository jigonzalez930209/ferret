//! Ferret plugins.
//!
//! A plugin is a folder holding `plugin.toml` ([`Manifest`]) and a program. For every
//! call Ferret starts the program (working directory = the plugin folder), writes one
//! JSON-RPC 2.0 request line to its stdin and reads one response line from stdout.
//! Calls run on worker threads with a timeout; a plugin that hangs is killed. Output is
//! capped and shown as plain text. Plugins are off until the user enables them.
//!
//! API 2 adds capability negotiation (`requires` in the manifest, `params.ferret` in
//! every request), permissions, toolbar and batch actions, My PC widgets and the
//! [`sandbox`]. API 3 adds text asked before an action, actions for Git repositories,
//! marks on the files of a folder and results with blocks. API 4 adds programs that stay
//! ready between requests ([`sessions`]), documents read page by page and controls in the
//! header of a preview, forms, tables of any size and [`Listener`]s. API 5 adds columns, small
//! pictures, the text of files for the search, conversions and places. Older plugins keep working.
mod api5;
mod form;
mod listener;
mod manifest;
mod protocol;
mod runner;
pub mod sandbox;
#[cfg(target_os = "linux")]
mod seccomp;
mod session;

pub use api5::{Column, Converter, FILES_AT_ONCE, PlaceChange, PlaceItem, PluginPlace, Scratch, Value};
pub use form::{Field, FieldError, FieldKind, FieldStart, Form, FormValue, MAX_FIELD_TEXT, Number};
pub use listener::{Event, Happened, Listener, Listening, Ports};
pub use manifest::{
    API_VERSION, Action, CAPABILITIES, MANIFESTS, MIN_API_VERSION, Manifest, Permission, Place, PluginError, Previewer,
    Side, When, Widget, repository_of,
};
pub use protocol::{
    BadgeKind, Cell, Change, Choice, Control, ControlKind, ControlOption, Fill, FillField, FillKind, FillOption,
    GraphBadge, GraphRow, GridColumn, GridData, GridFilter, GridQuery, GridSort, ImageFrame, MAX_OPTION_TEXT,
    MAX_RESPONSE, Mark, MarkKind, OptionValue, Options, OutlineItem, Overlay, Part, PreviewBlock, Progress, Response,
    Scale, StyledSpan, TextBox,
};
pub use runner::{MAX_PAGES, Plugin, discover};
pub use session::sessions;

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::manifest::MAX_HELP_BYTES;
    use crate::protocol::validate_frames;
    use crate::runner::is_safe_env_var;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn plugins_only_get_harmless_variables() {
        let safe = |k: &str| is_safe_env_var(std::ffi::OsStr::new(k));
        assert!(safe("PATH") && safe("LC_ALL") && safe("PROGRAMDATA"));
        assert!(!safe("GITHUB_TOKEN") && !safe("AWS_SECRET_ACCESS_KEY") && !safe("LD_PRELOAD"));
        // As Windows writes them.
        assert_eq!(safe("ProgramFiles") && safe("SystemRoot"), cfg!(windows));
    }

    #[cfg(unix)]
    fn write_plugin(root: &Path, id: &str, script: &str) -> PathBuf {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("plugin.toml"),
            format!(
                "id = \"{id}\"\nname = \"T\"\nversion = \"1\"\napi = 1\ncommand = [\"sh\", \"main.sh\"]\n\
                 [[actions]]\nid = \"go\"\ntitle = \"Go\"\nwhen = \"any\"\n[[previewers]]\nextensions = [\"csv\"]\n"
            ),
        )
        .unwrap();
        fs::write(dir.join("main.sh"), script).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn help_in_the_language_asked() {
        let root = tempfile::tempdir().unwrap();
        let dir = write_plugin(root.path(), "helped", "");
        let plugin = Plugin::load(&dir).unwrap();
        assert_eq!(plugin.help("en"), None);
        fs::write(dir.join("help.md"), "# Help\r\n").unwrap();
        fs::write(dir.join("help.es.md"), "# Ayuda\n").unwrap();
        assert_eq!(plugin.help("en").as_deref(), Some("# Help\n"));
        assert_eq!(plugin.help("es").as_deref(), Some("# Ayuda\n"));
        assert_eq!(plugin.help("../x").as_deref(), Some("# Help\n"));
        fs::remove_file(dir.join("help.es.md")).unwrap();
        fs::write(root.path().join("secret"), "x").unwrap();
        std::os::unix::fs::symlink(root.path().join("secret"), dir.join("help.es.md")).unwrap();
        assert_eq!(plugin.help("es").as_deref(), Some("# Help\n"));
        fs::write(dir.join("help.md"), vec![b'a'; MAX_HELP_BYTES as usize + 1]).unwrap();
        assert_eq!(plugin.help("en"), None);
    }

    #[cfg(unix)]
    #[test]
    fn discover_and_call() {
        let root = tempfile::tempdir().unwrap();
        write_plugin(
            root.path(),
            "echo",
            "read line\nprintf '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"message\":\"ok\",\"refresh\":true}}\\n'\n",
        );
        write_plugin(root.path(), "slow", "sleep 5\n");
        write_plugin(
            root.path(),
            "err",
            "read line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":1,\"message\":\"boom\"}}'\n",
        );
        fs::create_dir_all(root.path().join("bad")).unwrap();
        fs::write(root.path().join("bad/plugin.toml"), "id = 1").unwrap();
        let (plugins, errors) = discover(&[root.path().to_path_buf()]);
        assert_eq!(plugins.len(), 3);
        assert_eq!(errors.len(), 1);
        let get = |id: &str| plugins.iter().find(|p| p.manifest.id == id).unwrap();
        assert!(get("echo").previews("CSV"));
        let r = get("echo")
            .run_action("go", &[PathBuf::from("/tmp")], Duration::from_secs(5))
            .unwrap();
        assert_eq!(r.message.as_deref(), Some("ok"));
        assert!(r.refresh);
        assert!(matches!(
            get("slow").run_action("go", &[], Duration::from_millis(300)),
            Err(PluginError::Timeout(_))
        ));
        assert!(
            matches!(get("err").run_action("go", &[], Duration::from_secs(5)), Err(PluginError::Remote(m)) if m == "boom")
        );
    }

    #[test]
    fn bundled_examples_work() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let (plugins, errors) = discover(&[root]);
        assert!(errors.is_empty(), "{errors:?}");
        let has_python = ["python3", "python"]
            .iter()
            .any(|p| Command::new(p).arg("--version").output().is_ok());
        if !has_python {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let txt = dir.path().join("a.txt");
        fs::write(&txt, "one two\nthree\n").unwrap();
        let wc = plugins.iter().find(|p| p.manifest.id == "word-count").unwrap();
        let r = wc
            .run_action("count", std::slice::from_ref(&txt), Duration::from_secs(10))
            .unwrap();
        assert!(r.text.unwrap().contains("3 words"));
        let csv = dir.path().join("t.csv");
        fs::write(&csv, "name,qty\napple,3\nkiwi,12\n").unwrap();
        let cp = plugins.iter().find(|p| p.manifest.id == "csv-preview").unwrap();
        let r = cp.render_preview(&csv, false, Duration::from_secs(10)).unwrap();
        let text = r.text.unwrap();
        assert!(text.contains("name  | qty"), "{text}");
        assert!(text.contains("kiwi  | 12"), "{text}");
    }

    #[test]
    fn validates_image_frames_and_deserializes_blocks() {
        let plugin_dir = tempfile::tempdir().unwrap();
        let inside = plugin_dir.path().join("frame.png");
        fs::write(&inside, b"pngdata").unwrap();
        let temp_file = tempfile::NamedTempFile::new().unwrap();
        fs::write(temp_file.path(), b"tempdata").unwrap();

        let kept = validate_frames(
            vec![
                ImageFrame {
                    path: inside,
                    delay_ms: 0,
                    width: 10,
                    height: 10,
                    label: Some("Page 1\x07".into()),
                    ..Default::default()
                },
                ImageFrame {
                    path: temp_file.path().to_path_buf(),
                    delay_ms: 80,
                    width: 20,
                    height: 20,
                    label: None,
                    ..Default::default()
                },
                ImageFrame {
                    path: PathBuf::from("/etc/passwd"),
                    delay_ms: 0,
                    width: 0,
                    height: 0,
                    label: None,
                    ..Default::default()
                },
            ],
            plugin_dir.path(),
        );
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].label.as_deref(), Some("Page 1"));

        let json = r##"{
            "blocks": [
                {"type": "heading", "level": 1, "text": "Title"},
                {"type": "code", "language": "rust", "lines": [[{"text": "fn", "color": "#ff7b72", "bold": true}]]},
                {"type": "rule"}
            ],
            "total_pages": 3
        }"##;
        let parsed: Response = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.total_pages, Some(3));
    }

    #[cfg(unix)]
    #[test]
    fn sanitizes_env_and_response() {
        let root = tempfile::tempdir().unwrap();
        write_plugin(
            root.path(),
            "envcheck",
            "read line\nprintf '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"message\":\"ok\\u0007\",\"text\":\"%s\"}}\\n' \"${FERRET_TEST_SECRET:-clean}\"\n",
        );
        let (plugins, errors) = discover(&[root.path().to_path_buf()]);
        assert!(errors.is_empty());
        let p = &plugins[0];
        let r = p.run_action("go", &[], Duration::from_secs(5)).unwrap();
        assert_eq!(r.message.as_deref(), Some("ok"));
        assert_eq!(r.text.as_deref(), Some("clean"));
    }

    #[cfg(unix)]
    #[test]
    fn spawns_bare_executable_from_plugin_dir() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("bare");
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("local-bin");
        fs::write(
            &exe,
            "#!/bin/sh\nread line\nprintf '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"text\":\"from-local-bin\"}}\\n'\n",
        )
        .unwrap();
        let mut perms = fs::metadata(&exe).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exe, perms).unwrap();
        fs::write(
            dir.join("plugin.toml"),
            "api = 1\nid = \"bare\"\nname = \"Bare\"\nversion = \"0.1.0\"\ncommand = [\"local-bin\"]\n[[previewers]]\nextensions = [\"txt\"]\n",
        )
        .unwrap();

        let plugin = Plugin::load(&dir).unwrap();
        let sample = root.path().join("a.txt");
        fs::write(&sample, "hello").unwrap();
        let resp = plugin.render_preview(&sample, false, Duration::from_secs(5)).unwrap();
        assert_eq!(resp.text.as_deref(), Some("from-local-bin"));
    }
}
