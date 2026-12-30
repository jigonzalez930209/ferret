//! The icons of the desktop, on Linux: which picture its theme has for each kind of file.
//! It is the way of freedesktop.org: the kinds come from `globs2`, and the pictures from the
//! folders of the theme and of those it inherits.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One folder of a theme, and the sizes its pictures are for.
struct Folder {
    path: PathBuf,
    size: u32,
    scalable: bool,
}

pub struct Theme {
    folders: Vec<Vec<Folder>>,
    /// The kind by the end of the name, or by all of it.
    kinds: HashMap<String, String>,
    /// The icon of a kind that has no other.
    general: HashMap<String, String>,
    home: Vec<(PathBuf, &'static str)>,
}

fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let system = if system.is_empty() {
        "/usr/local/share:/usr/share"
    } else {
        &system
    };
    let shared = system.split(':').filter(|s| !s.is_empty()).map(PathBuf::from);
    dirs::data_dir().into_iter().chain(shared).collect()
}

/// The theme that the desktop has chosen.
pub fn chosen() -> Option<String> {
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_uppercase().contains("KDE"));
    if kde {
        let text = std::fs::read_to_string(dirs::config_dir()?.join("kdeglobals")).unwrap_or_default();
        let name = sections(&text)
            .remove("Icons")
            .and_then(|mut keys| keys.remove("Theme"));
        return Some(name.unwrap_or_else(|| "breeze".into()));
    }
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let name = text.trim().trim_matches('\'');
    (!name.is_empty()).then(|| name.to_owned())
}

/// A file of `[Section]` and `Key=value`.
fn sections(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut now = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            now = name.to_owned();
        } else if let Some((key, value)) = line.split_once('=') {
            let section = out.entry(now.clone()).or_default();
            section.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    out
}

impl Theme {
    pub fn load() -> Self {
        let data = data_dirs();
        let mut roots: Vec<PathBuf> = dirs::home_dir().map(|h| h.join(".icons")).into_iter().collect();
        roots.extend(data.iter().map(|d| d.join("icons")));
        let name = chosen().unwrap_or_else(|| "Adwaita".into());
        let mut theme = Self::read(&roots, &data, &name);
        theme.home = [
            (dirs::home_dir(), "user-home"),
            (dirs::desktop_dir(), "user-desktop"),
            (dirs::document_dir(), "folder-documents"),
            (dirs::download_dir(), "folder-download"),
            (dirs::audio_dir(), "folder-music"),
            (dirs::picture_dir(), "folder-pictures"),
            (dirs::video_dir(), "folder-videos"),
            (dirs::template_dir(), "folder-templates"),
            (dirs::public_dir(), "folder-publicshare"),
        ]
        .into_iter()
        .filter_map(|(path, icon)| Some((path?, icon)))
        .collect();
        theme
    }

    fn read(roots: &[PathBuf], data: &[PathBuf], name: &str) -> Self {
        let mut folders = Vec::new();
        let mut names = vec![name.to_owned()];
        // Each theme once, and `Adwaita` and `hicolor` last: all of them have those.
        let mut next = 0;
        while let Some(name) = names.get(next).cloned() {
            next += 1;
            let of: Vec<PathBuf> = roots.iter().map(|r| r.join(&name)).filter(|p| p.is_dir()).collect();
            let index = of
                .iter()
                .find_map(|p| std::fs::read_to_string(p.join("index.theme")).ok());
            let mut index = sections(&index.unwrap_or_default());
            let own = index.remove("Icon Theme").unwrap_or_default();
            let list = |key: &str| -> Vec<String> {
                let all = own.get(key).map(String::as_str).unwrap_or_default();
                all.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            };
            let mut here = Vec::new();
            for sub in list("Directories").iter().chain(&list("ScaledDirectories")) {
                let Some(keys) = index.get(sub) else { continue };
                let number = |key: &str| keys.get(key).and_then(|v| v.parse::<u32>().ok());
                for root in &of {
                    here.push(Folder {
                        path: root.join(sub),
                        size: number("Size").unwrap_or(48) * number("Scale").unwrap_or(1),
                        scalable: keys.get("Type").is_some_and(|t| t == "Scalable"),
                    });
                }
            }
            folders.push(here);
            let mut parents = list("Inherits");
            if next == names.len() && parents.is_empty() {
                parents = vec!["Adwaita".into(), "hicolor".into()];
            }
            for parent in parents {
                if !names.contains(&parent) && names.len() < 12 {
                    names.push(parent);
                }
            }
        }
        let mut kinds: HashMap<String, (u32, String)> = HashMap::new();
        let mut general = HashMap::new();
        for dir in data.iter().map(|d| d.join("mime")) {
            for line in std::fs::read_to_string(dir.join("globs2")).unwrap_or_default().lines() {
                let mut parts = line.splitn(3, ':');
                let (Some(weight), Some(kind), Some(glob)) = (parts.next(), parts.next(), parts.next()) else {
                    continue;
                };
                let Ok(weight) = weight.parse::<u32>() else { continue };
                // `*.tar.gz` is kept as `.tar.gz`, and `makefile` as it is.
                let end = glob.strip_prefix('*').unwrap_or(glob).to_lowercase();
                if end.contains(['*', '[', '?', ':']) {
                    continue;
                }
                let known = kinds.get(&end).is_some_and(|(w, _)| *w >= weight);
                if !known {
                    kinds.insert(end, (weight, kind.to_owned()));
                }
            }
            for file in ["generic-icons", "icons"] {
                for line in std::fs::read_to_string(dir.join(file)).unwrap_or_default().lines() {
                    if let Some((kind, icon)) = line.split_once(':') {
                        general.entry(kind.to_owned()).or_insert_with(|| icon.to_owned());
                    }
                }
            }
        }
        Self {
            folders,
            kinds: kinds.into_iter().map(|(end, (_, kind))| (end, kind)).collect(),
            general,
            home: Vec::new(),
        }
    }

    /// The names under which a theme may have the icon of a file, the best first.
    fn names(&self, path: &Path, folder: bool) -> Vec<String> {
        if folder {
            let own = self.home.iter().find(|(p, _)| p == path);
            let own = own.map(|(_, icon)| (*icon).to_owned());
            return own.into_iter().chain(["folder".to_owned()]).collect();
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        // The longest end that is known: `.tar.gz` before `.gz`.
        let ends = name.match_indices('.').filter_map(|(at, _)| name.get(at..));
        let kind = std::iter::once(name.as_str())
            .chain(ends)
            .find_map(|end| self.kinds.get(end));
        let mut out = Vec::new();
        if let Some(kind) = kind {
            out.push(kind.replace('/', "-"));
            out.extend(self.general.get(kind).cloned());
            if let Some((group, _)) = kind.split_once('/') {
                out.push(format!("{group}-x-generic"));
            }
        }
        out.extend(["text-x-generic", "unknown"].map(String::from));
        out
    }

    /// The picture for a file, to be shown at `size` pixels.
    pub fn picture(&self, path: &Path, folder: bool, size: u32) -> Option<PathBuf> {
        let names = self.names(path, folder);
        // A theme that has the general one goes before the exact one of another theme.
        self.folders
            .iter()
            .find_map(|theme| names.iter().find_map(|name| best(theme, name, size)))
    }
}

fn best(theme: &[Folder], name: &str, size: u32) -> Option<PathBuf> {
    // One that has to be made smaller is better than one that has to be made larger.
    let far = |f: &Folder| match f.size {
        _ if f.scalable => 1,
        s if s >= size => (s - size) * 2,
        s => (size - s) * 20 + 1000,
    };
    let mut order: Vec<&Folder> = theme.iter().collect();
    order.sort_by_key(|f| far(f));
    order.into_iter().find_map(|f| {
        ["svg", "png"]
            .iter()
            .map(|end| f.path.join(format!("{name}.{end}")))
            .find(|p| p.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn put(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_theme_gives_the_nearest_picture() {
        let tmp = tempfile::tempdir().unwrap();
        let (icons, data) = (tmp.path().join("icons"), tmp.path().to_path_buf());
        let index = |inherits: &str| {
            format!(
                "[Icon Theme]\nInherits={inherits}\nDirectories=16/m,64/m,any/m\n[16/m]\nSize=16\n\
                 [64/m]\nSize=32\nScale=2\n[any/m]\nSize=48\nType=Scalable\n"
            )
        };
        put(icons.join("Mine/index.theme"), &index("Other"));
        put(icons.join("Other/index.theme"), &index("Mine"));
        for f in [
            "Mine/16/m/text-x-generic.png",
            "Mine/64/m/text-x-generic.png",
            "Mine/64/m/folder.png",
            "Mine/any/m/package-x-generic.svg",
            "Other/16/m/application-pdf.png",
            "Other/16/m/unknown.png",
        ] {
            put(icons.join(f), "");
        }
        put(
            data.join("mime/globs2"),
            "50:text/plain:*.txt\n50:application/gzip:*.gz\n50:application/x-tgz:*.tar.gz\n\
             50:text/x-makefile:makefile\n10:text/old:*.txt\nbad\n",
        );
        put(data.join("mime/generic-icons"), "application/x-tgz:package-x-generic\n");
        let theme = Theme::read(std::slice::from_ref(&icons), &[data], "Mine");
        let found = |name: &str, size| {
            let path = theme.picture(Path::new(name), false, size).unwrap();
            path.strip_prefix(&icons).unwrap().to_string_lossy().into_owned()
        };
        assert_eq!(found("a.TXT", 16), "Mine/16/m/text-x-generic.png");
        assert_eq!(found("a.txt", 24), "Mine/64/m/text-x-generic.png");
        assert_eq!(found("Makefile", 16), "Mine/16/m/text-x-generic.png");
        assert_eq!(found("a.b.tar.gz", 200), "Mine/any/m/package-x-generic.svg");
        let folder = theme.picture(Path::new("/x"), true, 16);
        assert_eq!(folder, Some(icons.join("Mine/64/m/folder.png")));
    }
}
