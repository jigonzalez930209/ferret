//! What a terminal program reads for each key.
use alacritty_terminal::term::TermMode;
use crisol::egui::{Key, Modifiers};

/// The bytes of a key that is not text. None for what arrives as text.
pub fn bytes_of(key: Key, mods: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    let extra = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    let alt = |bytes: &[u8]| {
        let mut out = if mods.alt { vec![0x1b] } else { Vec::new() };
        out.extend_from_slice(bytes);
        out
    };
    // Arrows, Home and End: of one kind or another as the program asks.
    let cursor = |letter: char| {
        if extra > 1 {
            format!("\x1b[1;{extra}{letter}")
        } else if mode.contains(TermMode::APP_CURSOR) {
            format!("\x1bO{letter}")
        } else {
            format!("\x1b[{letter}")
        }
        .into_bytes()
    };
    let tilde = |number: u8| {
        if extra > 1 {
            format!("\x1b[{number};{extra}~")
        } else {
            format!("\x1b[{number}~")
        }
        .into_bytes()
    };
    let function = |letter: char| {
        if extra > 1 {
            format!("\x1b[1;{extra}{letter}")
        } else {
            format!("\x1bO{letter}")
        }
        .into_bytes()
    };
    Some(match key {
        Key::Enter => alt(b"\r"),
        Key::Backspace => alt(if mods.ctrl { b"\x08" } else { b"\x7f" }),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => alt(b"\t"),
        Key::Escape => alt(b"\x1b"),
        Key::Space if mods.ctrl => alt(b"\0"),
        Key::ArrowUp => cursor('A'),
        Key::ArrowDown => cursor('B'),
        Key::ArrowRight => cursor('C'),
        Key::ArrowLeft => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => function('P'),
        Key::F2 => function('Q'),
        Key::F3 => function('R'),
        Key::F4 => function('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        // With Ctrl a letter is its control character; with Alt alone it comes after Esc.
        other => {
            let name = other.name();
            let &[letter] = name.as_bytes() else {
                return match other {
                    Key::OpenBracket if mods.ctrl => Some(alt(b"\x1b")),
                    Key::Backslash if mods.ctrl => Some(alt(b"\x1c")),
                    Key::CloseBracket if mods.ctrl => Some(alt(b"\x1d")),
                    _ => None,
                };
            };
            if !letter.is_ascii_uppercase() || !mods.ctrl {
                return None;
            }
            alt(&[letter - b'A' + 1])
        }
    })
}

/// A path as one word of the shell. None for one with control characters: a terminal reads
/// those as keys before the shell sees any quote, and what follows them could run.
pub fn quoted(path: &str, windows: bool) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:,@%=".contains(c) || (windows && c == '\\');
    if path.chars().any(char::is_control) {
        None
    } else if !path.is_empty() && path.chars().all(plain) {
        Some(path.to_owned())
    } else if windows {
        Some(format!("'{}'", path.replace('\'', "''")))
    } else {
        Some(format!("'{}'", path.replace('\'', "'\\''")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_as_programs_read_them() {
        let of = |key, mods| bytes_of(key, mods, TermMode::empty());
        assert_eq!(of(Key::C, Modifiers::CTRL), Some(vec![3]));
        assert_eq!(of(Key::C, Modifiers::NONE), None, "it comes as text");
        assert_eq!(of(Key::ArrowUp, Modifiers::NONE), Some(b"\x1b[A".to_vec()));
        assert_eq!(of(Key::ArrowLeft, Modifiers::CTRL), Some(b"\x1b[1;5D".to_vec()));
        assert_eq!(
            bytes_of(Key::Home, Modifiers::NONE, TermMode::APP_CURSOR),
            Some(b"\x1bOH".to_vec())
        );
        assert_eq!(of(Key::Delete, Modifiers::NONE), Some(b"\x1b[3~".to_vec()));
        assert_eq!(of(Key::F5, Modifiers::NONE), Some(b"\x1b[15~".to_vec()));
        assert_eq!(of(Key::Backspace, Modifiers::ALT), Some(b"\x1b\x7f".to_vec()));
    }

    #[test]
    fn a_path_is_one_word() {
        let word = |path, windows| quoted(path, windows).unwrap_or_default();
        assert_eq!(word("/tmp/a.txt", false), "/tmp/a.txt");
        assert_eq!(word("/tmp/it's here", false), "'/tmp/it'\\''s here'");
        assert_eq!(word("C:\\My Files\\it's", true), "'C:\\My Files\\it''s'");
        assert_eq!(word("a;rm -rf ~", false), "'a;rm -rf ~'");
        assert_eq!(quoted("a\u{3}rm -rf ~\r", false), None);
        assert_eq!(quoted("a\nb", true), None);
    }
}
