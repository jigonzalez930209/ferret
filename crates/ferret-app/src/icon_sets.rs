//! Two more families of icons for the files, drawn for Ferret: Neon, of light over dark
//! glass, and Classic, of cardboard folders and sheets of paper. Each icon is a small SVG made
//! of a body and a mark, so both know the same kinds.
use std::path::Path;

use crisol::{Icons, egui};
use ferret_core::i18n::tr;
pub use ferret_core::settings::IconSet;

/// A mark, in a box of 12 by 12. `C` is its color.
struct Mark {
    id: &'static str,
    svg: &'static str,
    /// Bright, for Neon, and dark, for Classic.
    colors: [&'static str; 2],
    /// Extensions, for files, or names, for folders.
    of: &'static [&'static str],
}

const fn mark(id: &'static str, colors: [&'static str; 2], of: &'static [&'static str], svg: &'static str) -> Mark {
    Mark { id, svg, colors, of }
}

const FILES: [Mark; 20] = [
    mark(
        "image",
        ["#34f5c5", "#1f9d6b"],
        &[
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "tif", "tiff", "heic", "avif", "psd", "xcf",
            "raw", "cr2", "nef", "dng", "kra", "ora",
        ],
        r#"<path fill="C" d="M0 11 4 4.6 6.6 8 8.4 6 12 11z"/><circle fill="C" cx="9.3" cy="2.6" r="1.7"/>"#,
    ),
    mark(
        "video",
        ["#ff5ea8", "#c2387a"],
        &[
            "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "mpg", "mpeg", "3gp",
        ],
        r#"<path fill="C" d="M2.4.8 11.4 6 2.4 11.2z"/>"#,
    ),
    mark(
        "audio",
        ["#ffb13d", "#d9730d"],
        &["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "wma", "aiff", "mid"],
        r#"<path fill="C" d="M4 1.6 11.4 0v8.4H9.9V3.1L5.5 4.1v5.7H4z"/><circle fill="C" cx="3.5" cy="9.9" r="2"/><circle fill="C" cx="9.4" cy="8.5" r="2"/>"#,
    ),
    mark(
        "archive",
        ["#ffd84d", "#a3782a"],
        &["zip", "tar", "gz", "xz", "zst", "bz2", "7z", "rar", "tgz", "cbz", "cbr"],
        r#"<path fill="C" d="M4 0h2v2H4zM6 2h2v2H6zM4 4h2v2H4zM6 6h2v2H6zM3.4 8.4h5.2V12H3.4z"/>"#,
    ),
    mark(
        "code",
        ["#4ddcff", "#2563b8"],
        &[
            "rs", "py", "js", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php",
            "swift", "lua", "sh", "bash", "ps1", "bat", "sql", "vue", "dart", "zig", "r",
        ],
        r#"<path fill="none" stroke="C" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M3.6 2.4 1 6l2.6 3.6M8.4 2.4 11 6 8.4 9.6"/>"#,
    ),
    mark(
        "web",
        ["#5b9dff", "#2b6fd6"],
        &["html", "htm", "css", "scss", "url", "webloc"],
        r#"<g fill="none" stroke="C" stroke-width="1.4"><circle cx="6" cy="6" r="5.1"/><ellipse cx="6" cy="6" rx="2.2" ry="5.1"/><path d="M.9 6h10.2"/></g>"#,
    ),
    mark(
        "data",
        ["#b58cff", "#7043b8"],
        &[
            "json", "toml", "yaml", "yml", "xml", "ini", "conf", "cfg", "env", "lock",
        ],
        r#"<path fill="none" stroke="C" stroke-width="1.6" stroke-linecap="round" d="M4 1C1.6 1 3.4 5 1.2 6 3.4 7 1.6 11 4 11M8 1c2.4 0 .6 4 2.8 5C8.600 7 10.400 11 8 11"/>"#,
    ),
    mark(
        "sheet",
        ["#4dff88", "#1e7a45"],
        &["xlsx", "xls", "ods", "csv", "tsv"],
        r#"<path fill="none" stroke="C" stroke-width="1.5" d="M1 1.4h10v9.200H1zM1 4.700h10M1 7.700h10M4.700 1.400v9.200"/>"#,
    ),
    mark(
        "slides",
        ["#ff8a4d", "#c4481c"],
        &["pptx", "ppt", "odp", "key"],
        r#"<path fill="C" d="M5.200 1.400V6.800H10.600A5.400 5.400 0 1 1 5.200 1.400z"/><path fill="C" d="M7 0a5 5 0 0 1 5 5H7z"/>"#,
    ),
    mark(
        "document",
        ["#6fb1ff", "#2a5cab"],
        &["docx", "doc", "odt", "rtf", "pages"],
        r#"<path fill="none" stroke="C" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M.9 2 3.400 10 6 3.400 8.600 10 11.100 2"/>"#,
    ),
    mark(
        "pdf",
        ["#ff5f5f", "#c22525"],
        &["pdf", "ps", "eps"],
        r#"<path fill="none" stroke="C" stroke-width="1.5" stroke-linejoin="round" d="M1.200 10.800C3.500 9.500 6.300 4.200 6 1.200 5 .6 4.700 2.600 6 5c1.200 2.200 3.800 3.800 5 3.200.6-1.200-5.600-1.400-9.800 2.600z"/>"#,
    ),
    mark(
        "text",
        ["#c3d0e6", "#6b7688"],
        &["txt", "md", "markdown", "log", "srt", "tex", "readme"],
        r#"<path fill="none" stroke="C" stroke-width="1.500" stroke-linecap="round" d="M1.200 1.800h9.600M1.200 4.600h9.600M1.200 7.400h9.600M1.200 10.200h5.600"/>"#,
    ),
    mark(
        "font",
        ["#ff9df0", "#9b3c8c"],
        &["ttf", "otf", "woff", "woff2"],
        r#"<path fill="none" stroke="C" stroke-width="1.800" stroke-linecap="round" stroke-linejoin="round" d="M1.400 11 6 1l4.600 10M3.100 7.600h5.800"/>"#,
    ),
    mark(
        "app",
        ["#7df9ff", "#3c6e8f"],
        &["exe", "appimage", "app", "com", "jar", "apk", "desktop"],
        r#"<path fill="C" fill-rule="evenodd" d="M1.200.8h9.600c.6 0 1.200.6 1.200 1.200v8c0 .6-.6 1.200-1.200 1.200H1.200C.6 11.200 0 10.600 0 10V2C0 1.400.6.8 1.200.8zM1.500 4.200v5.500h9V4.200z"/>"#,
    ),
    mark(
        "package",
        ["#ffcf70", "#9a6a2f"],
        &["deb", "rpm", "msi", "flatpak", "snap", "pkg", "whl", "crate"],
        r#"<path fill="none" stroke="C" stroke-width="1.500" stroke-linejoin="round" d="M6 .8 11.200 3.400v5.300L6 11.300.8 8.700V3.400zM.8 3.400 6 6l5.200-2.600M6 6v5.300"/>"#,
    ),
    mark(
        "disk",
        ["#a8c7ff", "#5c6b85"],
        &["iso", "img", "dmg", "vhd", "vhdx", "vdi", "qcow2", "vmdk"],
        r#"<path fill="C" fill-rule="evenodd" d="M6 .3a5.700 5.700 0 1 0 0 11.400A5.700 5.700 0 0 0 6 .3zm0 3.700a2 2 0 1 1 0 4 2 2 0 0 1 0-4z"/>"#,
    ),
    mark(
        "book",
        ["#ffd6a5", "#8a4b2a"],
        &["epub", "mobi", "azw3", "djvu"],
        r#"<path fill="none" stroke="C" stroke-width="1.500" stroke-linejoin="round" d="M6 2.600C4.600 1.400 2.600 1.200.8 1.400v8.200C2.600 9.400 4.600 9.600 6 10.800c1.400-1.200 3.400-1.400 5.200-1.200V1.400C9.400 1.200 7.400 1.400 6 2.600zM6 2.600v8.200"/>"#,
    ),
    mark(
        "model",
        ["#8dffda", "#2e8577"],
        &[
            "stl", "obj", "glb", "gltf", "step", "stp", "3mf", "blend", "fbx", "dxf", "dwg",
        ],
        r#"<path fill="C" d="M6 0 11.400 3 6 6 .6 3z"/><path fill="C" opacity=".7" d="M.4 4.200 5.400 7v5L.4 9.200z"/><path fill="C" opacity=".45" d="M11.600 4.200 6.600 7v5l5-2.800z"/>"#,
    ),
    mark(
        "database",
        ["#7fa8ff", "#48559c"],
        &["db", "sqlite", "sqlite3", "redb", "parquet", "mdb"],
        r#"<g fill="none" stroke="C" stroke-width="1.500"><ellipse cx="6" cy="2.500" rx="4.800" ry="1.800"/><path d="M1.200 2.500v7c0 1 2.100 1.800 4.800 1.800s4.800-.8 4.800-1.800v-7M1.200 6c0 1 2.100 1.800 4.800 1.800S10.800 7 10.800 6"/></g>"#,
    ),
    mark(
        "secret",
        ["#ffe66d", "#a88414"],
        &["pem", "crt", "cer", "p12", "gpg", "asc", "age", "pub", "kdbx"],
        r#"<circle fill="none" stroke="C" stroke-width="1.700" cx="3.700" cy="8.300" r="2.700"/><path fill="none" stroke="C" stroke-width="1.700" stroke-linecap="round" d="M5.700 6.300 11 1M8.600 3.400l2 2"/>"#,
    ),
];

const FOLDERS: [Mark; 9] = [
    mark(
        "downloads",
        ["#7dffb0", "#7a5410"],
        &["downloads", "descargas"],
        r#"<path fill="none" stroke="C" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M6 1v7M2.600 5 6 8.400 9.400 5M1.500 11.200h9"/>"#,
    ),
    mark(
        "documents",
        ["#9fd0ff", "#7a5410"],
        &["documents", "documentos", "docs"],
        FILES[11].svg,
    ),
    mark(
        "pictures",
        ["#34f5c5", "#7a5410"],
        &["pictures", "imagenes", "imágenes", "images", "photos", "fotos", "img"],
        FILES[0].svg,
    ),
    mark(
        "music",
        ["#ffb13d", "#7a5410"],
        &["music", "música", "musica", "audio"],
        FILES[2].svg,
    ),
    mark(
        "videos",
        ["#ff5ea8", "#7a5410"],
        &["videos", "vídeos", "movies"],
        FILES[1].svg,
    ),
    mark(
        "desktop",
        ["#7df9ff", "#7a5410"],
        &["desktop", "escritorio"],
        FILES[13].svg,
    ),
    mark(
        "code",
        ["#4ddcff", "#7a5410"],
        &["src", "code", "github", "projects", "proyectos"],
        FILES[4].svg,
    ),
    mark(
        "config",
        ["#c7b6ff", "#7a5410"],
        &["config", ".config", "settings", "etc"],
        r#"<path fill="none" stroke="C" stroke-width="1.800" stroke-linecap="round" d="M1 3h10M1 9h10"/><circle fill="C" cx="4" cy="3" r="2"/><circle fill="C" cx="8" cy="9" r="2"/>"#,
    ),
    mark(
        "share",
        ["#a0ffd0", "#7a5410"],
        &["public", "público", "publico", "shared"],
        r#"<circle fill="C" cx="4" cy="3.400" r="2.300"/><circle fill="C" cx="9" cy="4.400" r="1.700"/><path fill="C" d="M0 11.500c0-5 8-5 8 0zM9 11.500c.2-1.800-.3-3-1-4 2-.8 4 .7 4 4z"/>"#,
    ),
];

/// As the palette and the settings call them.
pub(crate) fn names() -> Vec<(IconSet, &'static str)> {
    let mut all = vec![
        (IconSet::Material, tr("Icons: Material")),
        (IconSet::Neon, tr("Icons: Neon")),
        (IconSet::Classic, tr("Icons: Classic")),
    ];
    if crate::system_icons::CAN {
        all.push((IconSet::System, tr("Icons: Those of the System")));
    }
    all
}

impl crate::app::App {
    /// The families, each with some of its icons. The one pressed, if any.
    pub(crate) fn icon_family(&mut self, ui: &mut egui::Ui) -> Option<IconSet> {
        const SAMPLES: [(&str, bool); 6] = [
            ("folder", true),
            ("music", true),
            ("a.jpg", false),
            ("a.pdf", false),
            ("a.zip", false),
            ("a.rs", false),
        ];
        let light = !self.is_dark();
        let label = tr("Family of icons");
        ui.label(label);
        let mut chosen = None;
        let row = ui.horizontal_wrapped(|ui| {
            for (set, name) in names() {
                let on = self.settings.icon_set == set && !self.settings.plain_icons;
                let (rect, r) = ui.allocate_exact_size(egui::vec2(176.0, 62.0), egui::Sense::click());
                crate::filter_menu::paint_choice(ui, rect, &r, on, 8.0);
                for (i, (sample, folder)) in SAMPLES.iter().enumerate() {
                    let icon = icon_in(&mut self.icons, ui.ctx(), set, Path::new(sample), *folder, light, 22.0);
                    let at = egui::pos2(rect.left() + 23.0 + 26.0 * i as f32, rect.top() + 21.0);
                    if let Some(icon) = icon {
                        let at = egui::Rect::from_center_size(at, egui::vec2(22.0, 22.0));
                        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                        ui.painter().image(icon.id(), at, whole, egui::Color32::WHITE);
                    }
                }
                let t = crisol::theme::current(ui.ctx());
                let font = crate::fonts::proportional(ui.ctx(), 12.0);
                let ink = if on { t.text } else { t.text_muted };
                let at = egui::pos2(rect.center().x, rect.bottom() - 6.0);
                ui.painter().text(at, egui::Align2::CENTER_BOTTOM, name, font, ink);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                if r.clicked() {
                    chosen = Some(set);
                }
            }
        });
        crate::preferences::spotlight(ui, &row.response, label);
        chosen
    }
}

/// The icon of a path in a family.
pub(crate) fn icon_in(
    icons: &mut Icons,
    ctx: &egui::Context,
    set: IconSet,
    path: &Path,
    folder: bool,
    light: bool,
    size: f32,
) -> Option<egui::TextureHandle> {
    if set == IconSet::System
        && let Some(icon) = crate::system_icons::icon(ctx, path, folder, size)
    {
        return Some(icon);
    }
    if !matches!(set, IconSet::Material | IconSet::System) {
        return icons.texture_sized(ctx, &icon_of(set, path, folder), size);
    }
    let id = if folder {
        let name = path.file_name().unwrap_or(path.as_os_str());
        icons.material.folder_icon(&name.to_string_lossy(), false, false, light)
    } else {
        icons.material.file_icon(path, light)
    };
    icons.material.texture_sized(ctx, &id, light, size)
}

fn prefix(set: IconSet) -> &'static str {
    match set {
        IconSet::Classic => "classic",
        _ => "neon",
    }
}

/// The name in `Icons` of the icon of a file or a folder.
pub fn icon_of(set: IconSet, path: &Path, folder: bool) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let set = prefix(set);
    if folder {
        let found = FOLDERS.iter().find(|m| m.of.contains(&name.as_str()));
        return format!("{set}-folder-{}", found.map_or("plain", |m| m.id));
    }
    let ext = Path::new(&name).extension().map(|e| e.to_string_lossy().into_owned());
    let found = ext.and_then(|ext| FILES.iter().find(|m| m.of.contains(&ext.as_str())));
    format!("{set}-file-{}", found.map_or("plain", |m| m.id))
}

pub fn register(icons: &mut Icons) {
    for set in [IconSet::Neon, IconSet::Classic] {
        let name = prefix(set);
        icons.register(&format!("{name}-file-plain"), file(set, None));
        icons.register(&format!("{name}-folder-plain"), folder(set, None));
        for m in &FILES {
            icons.register(&format!("{name}-file-{}", m.id), file(set, Some(m)));
        }
        for m in &FOLDERS {
            icons.register(&format!("{name}-folder-{}", m.id), folder(set, Some(m)));
        }
    }
}

fn svg(inside: &str) -> Vec<u8> {
    let head = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">"#;
    format!("{head}{inside}</svg>").into_bytes()
}

/// The mark in its place, as large as it is asked.
fn place(m: Option<&Mark>, color: usize, x: f32, y: f32, scale: f32) -> String {
    m.map_or_else(String::new, |m| {
        let drawn = m.svg.replace("\"C\"", &format!("\"{}\"", m.colors[color]));
        format!(r#"<g transform="translate({x} {y}) scale({scale})">{drawn}</g>"#)
    })
}

fn file(set: IconSet, m: Option<&Mark>) -> Vec<u8> {
    if set == IconSet::Classic {
        let mark = place(m, 1, 6.6, 9.0, 0.9);
        return svg(&format!(
            r##"<defs><linearGradient id="p" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#dfe5ee"/></linearGradient></defs>
<path fill="url(#p)" stroke="#76839a" stroke-width="1.1" stroke-linejoin="round" d="M4 1.600h10.800L20 6.800v15.600H4z"/>
<path fill="#b9c5d8" stroke="#76839a" stroke-width="1.1" stroke-linejoin="round" d="M14.800 1.600V6.800H20z"/>{mark}"##
        ));
    }
    let light = m.map_or("#8fa6c9", |m| m.colors[0]);
    let mark = place(m, 0, 6.0, 7.0, 1.0);
    // The edge twice: the wide one, faint, is its light.
    let body = "M7.500 1.700H17L21.300 6V18.500L17.500 22.300H7L2.700 18V6.500z";
    svg(&format!(
        r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1b2745"/><stop offset="1" stop-color="#090d1c"/></linearGradient>
<linearGradient id="e" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{light}"/><stop offset="1" stop-color="#6a5cff"/></linearGradient></defs>
<path fill="url(#g)" stroke="{light}" stroke-opacity=".28" stroke-width="3.200" stroke-linejoin="round" d="{body}"/>
<path fill="none" stroke="url(#e)" stroke-width="1.400" stroke-linejoin="round" d="{body}"/>{mark}"##
    ))
}

fn folder(set: IconSet, m: Option<&Mark>) -> Vec<u8> {
    if set == IconSet::Classic {
        let mark = place(m, 1, 8.0, 11.0, 0.66);
        return svg(&format!(
            r##"<defs><linearGradient id="f" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe9a3"/><stop offset="1" stop-color="#eebb45"/></linearGradient></defs>
<path fill="#d79d2b" stroke="#9c6d14" stroke-width="1" stroke-linejoin="round" d="M1.600 5c0-.8.5-1.400 1.300-1.400h5.800l2.200 2.500h9.900c.8 0 1.300.6 1.300 1.300V19H1.600z"/>
<path fill="#fffdf4" d="M3.600 7.200h16.800v4H3.600z"/>
<path fill="url(#f)" stroke="#9c6d14" stroke-width="1" stroke-linejoin="round" d="M1.600 9.200h20.800v10.300c0 .7-.5 1.200-1.200 1.200H2.800c-.7 0-1.200-.5-1.200-1.200z"/>
<path fill="none" stroke="#fff6d2" stroke-width=".9" d="M2.700 10.300h18.600"/>{mark}"##
        ));
    }
    let light = m.map_or("#4ddcff", |m| m.colors[0]);
    let mark = place(m, 0, 8.0, 9.6, 0.72);
    let body = "M2 5.200 3.700 3.500H9L11.200 6.200H20.300L22 7.900V17.500L19.200 20.500H3.700L2 18.800z";
    svg(&format!(
        r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1583b8"/><stop offset=".55" stop-color="#2b3fa8"/><stop offset="1" stop-color="#4a1f93"/></linearGradient>
<linearGradient id="e" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{light}"/><stop offset="1" stop-color="#c06bff"/></linearGradient></defs>
<path fill="url(#g)" stroke="{light}" stroke-opacity=".25" stroke-width="2.800" stroke-linejoin="round" d="{body}"/>
<path fill="none" stroke="url(#e)" stroke-width="1.300" stroke-linejoin="round" d="{body}"/>
<path fill="none" stroke="{light}" stroke-opacity=".75" stroke-width="1" d="M4.500 8.500h8"/>{mark}"##
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_can_be_drawn() {
        let mut icons = Icons::new();
        register(&mut icons);
        let ctx = egui::Context::default();
        for set in [IconSet::Neon, IconSet::Classic] {
            for (folder, marks) in [(false, &FILES[..]), (true, &FOLDERS[..])] {
                for m in marks {
                    let name = if folder {
                        m.of[0].to_owned()
                    } else {
                        format!("a.{}", m.of[0])
                    };
                    let id = icon_of(set, Path::new(&name), folder);
                    assert!(id.ends_with(m.id), "{name}: {id}");
                    assert!(icons.texture_sized(&ctx, &id, 32.0).is_some(), "{id}");
                }
                let plain = icon_of(set, Path::new("what is this"), folder);
                assert!(plain.ends_with("plain") && icons.texture_sized(&ctx, &plain, 18.0).is_some());
            }
        }
    }
}
