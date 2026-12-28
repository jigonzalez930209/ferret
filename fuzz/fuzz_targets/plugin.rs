//! What a plugin says it is, and what it answers.
#![no_main]
use std::sync::OnceLock;

use ferret_plugins::Plugin;
use libfuzzer_sys::fuzz_target;

const START: &str = "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\napi = 4\ncommand = [\"a\"]\n";

fn load(dir: &std::path::Path, text: &str) -> Option<Plugin> {
    std::fs::write(dir.join("plugin.toml"), text).ok()?;
    Plugin::load(dir).ok()
}

fuzz_target!(|text: &str| {
    static HOME: OnceLock<(tempfile::TempDir, Plugin)> = OnceLock::new();
    let (dir, plugin) = HOME.get_or_init(|| {
        let dir = tempfile::tempdir().expect("a folder");
        let plugin = load(dir.path(), START).expect("a plugin");
        (dir, plugin)
    });
    for manifest in [text.to_owned(), format!("{START}{text}")] {
        if let Some(read) = load(dir.path(), &manifest) {
            let _ = (read.help("es"), read.previews("txt"));
        }
    }
    let _ = plugin.hear(text);
    let _ = plugin.hear(&format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{{text}}}}}"#));
});
