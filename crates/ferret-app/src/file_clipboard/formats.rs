//! How the file managers of Linux write files on the clipboard.
use std::ffi::OsString;
use std::fmt::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::app::Clip;

/// GNOME Files, Nemo, Caja and Thunar.
const GNOME: &str = "x-special/gnome-copied-files";
/// Dolphin says apart that they were cut.
const KDE_CUT: &str = "application/x-kde-cutselection";
const LIST: &str = "text/uri-list";
/// For terminals and editors.
const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte) {
            out.push(char::from(*byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn path(uri: &[u8]) -> Option<PathBuf> {
    let rest = uri.strip_prefix(b"file://")?;
    let rest = rest.strip_prefix(b"localhost").unwrap_or(rest);
    let mut out = Vec::with_capacity(rest.len());
    let mut at = 0;
    while let Some(byte) = rest.get(at) {
        let code = rest.get(at + 1..at + 3).filter(|_| *byte == b'%');
        let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(*byte));
        at += if code.is_some() { 3 } else { 1 };
    }
    Some(PathBuf::from(OsString::from_vec(out))).filter(|p| p.is_absolute())
}

pub fn all(paths: &[PathBuf], cut: bool) -> Vec<(String, Vec<u8>)> {
    let uris: Vec<String> = paths.iter().map(|p| uri(p)).collect();
    let action = if cut { "cut" } else { "copy" };
    let names: Vec<_> = paths.iter().map(|p| p.to_string_lossy()).collect();
    let list: String = uris.iter().map(|u| format!("{u}\r\n")).collect();
    let mut out = vec![
        (GNOME.to_owned(), format!("{action}\n{}", uris.join("\n")).into_bytes()),
        (LIST.to_owned(), list.into_bytes()),
        (KDE_CUT.to_owned(), if cut { b"1".to_vec() } else { b"0".to_vec() }),
    ];
    let text = names.join("\n").into_bytes();
    out.extend(TEXT.map(|t| (t.to_owned(), text.clone())));
    out
}

/// The files of a clipboard, asked format by format.
pub fn read(ask: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Clip> {
    let gnome = ask(GNOME);
    let (raw, cut) = match gnome {
        Some(raw) => {
            let cut = raw.starts_with(b"cut");
            (raw, cut)
        }
        None => (ask(LIST)?, ask(KDE_CUT).is_some_and(|c| c.starts_with(b"1"))),
    };
    let lines = raw.split(|b| *b == b'\n' || *b == b'\r' || *b == 0);
    let paths: Vec<PathBuf> = lines.filter_map(path).collect();
    (!paths.is_empty()).then_some(Clip { paths, cut })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_and_come_back_in_each_format() {
        let odd = PathBuf::from(OsString::from_vec(b"/tmp/not utf8 \xff%41\n.txt".to_vec()));
        let paths = vec![PathBuf::from("/home/ñandú/a b#c.txt"), odd];
        for cut in [false, true] {
            let all = all(&paths, cut);
            for skip in ["", GNOME] {
                let ask = |f: &str| all.iter().find(|(m, _)| m == f && f != skip).map(|(_, b)| b.clone());
                let clip = read(ask).map(|c| (c.paths, c.cut));
                assert_eq!(clip, Some((paths.clone(), cut)));
            }
        }
        let only = |text: &'static str| move |f: &str| (f == LIST).then(|| text.as_bytes().to_vec());
        let clip = read(only("# files\r\nfile://localhost/a%20b\r\nhttps://x.org/c\r\n"));
        assert_eq!(clip.map(|c| c.paths), Some(vec![PathBuf::from("/a b")]));
        assert!(read(only("https://x.org/c\r\n")).is_none() && read(|_| None).is_none());
    }
}
