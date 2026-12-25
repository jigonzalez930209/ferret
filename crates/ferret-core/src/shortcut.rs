//! Where a Windows shortcut (`.lnk`) goes. Only what is needed for that is read from it:
//! the format is in Microsoft's [MS-SHLLINK].
use std::io::Read;
use std::path::{Path, PathBuf};

/// Shortcuts are of a few KB; what is after this is icons and the like.
const LIMIT: u64 = 256 * 1024;

pub fn is_shortcut(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// The file, folder or program the shortcut opens, when it says it as a path.
pub fn target(path: &Path) -> Option<PathBuf> {
    if !is_shortcut(path) {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(LIMIT).read_to_end(&mut bytes).ok()?;
    parse(&bytes).map(PathBuf::from)
}

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(four.try_into().ok()?) as usize)
}

/// Text up to its zero, a byte a letter.
fn narrow(bytes: &[u8], at: usize) -> Option<String> {
    let text = bytes.get(at..)?.iter().take_while(|b| **b != 0);
    Some(text.map(|b| *b as char).collect())
}

/// Text up to its zero, two bytes a letter.
fn wide(bytes: &[u8], at: usize) -> Option<String> {
    let units = bytes
        .get(at..)?
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]));
    let units: Vec<u16> = units.take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

fn parse(bytes: &[u8]) -> Option<String> {
    const HEADER: usize = 0x4c;
    if number(bytes, 0)? != HEADER {
        return None;
    }
    let flags = number(bytes, 0x14)?;
    if flags & 2 == 0 {
        return None;
    }
    let mut at = HEADER;
    if flags & 1 != 0 {
        let list = bytes.get(at..at + 2)?;
        at += 2 + usize::from(u16::from_le_bytes([list[0], list[1]]));
    }
    let info = bytes.get(at..)?;
    let info = info.get(..number(info, 0)?)?;
    let (header, kinds) = (number(info, 4)?, number(info, 8)?);
    // The texts with every letter are there only when the plain ones cannot have them.
    let text = |plain: usize, full: usize| match number(info, full).filter(|o| header >= 0x24 && *o != 0) {
        Some(o) => wide(info, o),
        None => match number(info, plain)? {
            0 => Some(String::new()),
            o => narrow(info, o),
        },
    };
    let rest = text(24, 32).unwrap_or_default();
    let found = if kinds & 1 != 0 {
        text(16, 28)? + &rest
    } else if kinds & 2 != 0 {
        let share = info.get(number(info, 20)?..)?;
        let share = narrow(share, number(share, 8)?)?;
        if rest.is_empty() {
            share
        } else {
            format!("{share}\\{rest}")
        }
    } else {
        return None;
    };
    (!found.is_empty()).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(info: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 0x4c];
        out[0] = 0x4c;
        out[0x14] = 3;
        out.extend([4, 0, 9, 9, 9, 9]);
        out.extend(((info.len() + 4) as u32).to_le_bytes());
        out.extend(info);
        out
    }

    fn numbers(all: &[u32]) -> Vec<u8> {
        all.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    #[test]
    fn reads_where_it_goes() {
        let mut plain = numbers(&[0x1c, 1, 0, 0x1c, 0, 0x1c + 16]);
        plain.extend(b"C:\\Users\\me\\a.txt\0");
        let end = plain.len() as u32 + 4;
        plain[20..24].copy_from_slice(&(end - 1).to_le_bytes());
        assert_eq!(parse(&shortcut(&plain)).as_deref(), Some("C:\\Users\\me\\a.txt"));

        let mut full = numbers(&[0x24, 1, 0, 0, 0, 0, 0x24, 0]);
        full.extend("D:\\Guía\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(parse(&shortcut(&full)).as_deref(), Some("D:\\Guía"));
    }

    #[test]
    fn what_is_not_a_shortcut_is_nothing() {
        assert_eq!(parse(b""), None);
        assert_eq!(parse(&[0x4c, 0, 0, 0]), None);
        let whole = shortcut(&numbers(&[0x1c, 1, 0, 9999, 0, 9999]));
        for cut in 0..whole.len() {
            assert_eq!(parse(&whole[..cut]), None);
        }
        assert_eq!(target(Path::new("/nowhere/a.lnk")), None);
    }
}
