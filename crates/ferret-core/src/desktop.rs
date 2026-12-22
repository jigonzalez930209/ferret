//! The accent color the desktop uses, and the light / dark schedule.
use std::process::Command;

/// The user's accent color in the system settings, if there is one. Runs a system tool:
/// call it from a worker.
pub fn accent() -> Option<[u8; 3]> {
    if cfg!(windows) {
        let text = output(
            "reg",
            &["query", r"HKCU\Software\Microsoft\Windows\DWM", "/v", "AccentColor"],
        )?;
        parse_windows(&text)
    } else if cfg!(target_os = "macos") {
        // The key is missing while the accent is the default blue.
        let text = output("defaults", &["read", "-g", "AppleAccentColor"]).unwrap_or_else(|| "4".into());
        parse_macos(&text)
    } else {
        let portal = |method: &str| {
            output(
                "gdbus",
                &[
                    "call",
                    "--session",
                    "--timeout=3",
                    "--dest=org.freedesktop.portal.Desktop",
                    "--object-path=/org/freedesktop/portal/desktop",
                    &format!("--method=org.freedesktop.portal.Settings.{method}"),
                    "org.freedesktop.appearance",
                    "accent-color",
                ],
            )
        };
        portal("ReadOne")
            .or_else(|| portal("Read"))
            .and_then(|t| parse_portal(&t))
    }
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args);
    crate::platform::hide_console(&mut command);
    let out = command.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `(<(0.2, 0.5, 0.9)>,)`; anything outside 0–1 means "no accent".
fn parse_portal(text: &str) -> Option<[u8; 3]> {
    let numbers: Vec<f64> = text
        .split(|c: char| !(c.is_ascii_digit() || ".-e".contains(c)))
        .filter_map(|p| p.parse().ok())
        .collect();
    let [r, g, b] = numbers.as_slice() else { return None };
    let all = [*r, *g, *b];
    all.iter()
        .all(|v| (0.0..=1.0).contains(v))
        .then(|| all.map(|v| (v * 255.0).round() as u8))
}

/// `AccentColor    REG_DWORD    0xffd47800`: alpha, blue, green, red.
fn parse_windows(text: &str) -> Option<[u8; 3]> {
    let hex = text.split_whitespace().find_map(|w| w.strip_prefix("0x"))?;
    let [_, b, g, r] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn parse_macos(text: &str) -> Option<[u8; 3]> {
    Some(match text.trim() {
        "-1" => [0x8c, 0x8c, 0x8c],
        "0" => [0xe0, 0x38, 0x3e],
        "1" => [0xf7, 0x82, 0x1b],
        "2" => [0xff, 0xc6, 0x00],
        "3" => [0x62, 0xba, 0x46],
        "4" => [0x00, 0x7a, 0xff],
        "5" => [0x95, 0x3d, 0x96],
        "6" => [0xf7, 0x4f, 0x9e],
        _ => return None,
    })
}

/// "07:30" as minutes of the day.
pub fn parse_clock(text: &str) -> Option<u16> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Whether it is dark time at `now`, given when each part of the day starts.
pub fn is_dark_time(now: u16, light_from: u16, dark_from: u16) -> bool {
    if light_from <= dark_from {
        now < light_from || now >= dark_from
    } else {
        now >= dark_from && now < light_from
    }
}

/// Minutes of the day, local time.
pub fn minutes_now() -> u16 {
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    u16::from(now.hour().unsigned_abs()) * 60 + u16::from(now.minute().unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_of_each_system() {
        assert_eq!(parse_portal("(<(0.0, 0.5, 1.0)>,)"), Some([0, 128, 255]));
        assert_eq!(parse_portal("(<(-1.0, -1.0, -1.0)>,)"), None);
        assert_eq!(parse_portal("Error: 404"), None);
        assert_eq!(
            parse_windows("    AccentColor    REG_DWORD    0xffd47800\r\n"),
            Some([0x00, 0x78, 0xd4])
        );
        assert_eq!(parse_macos("0\n"), Some([0xe0, 0x38, 0x3e]));
    }

    #[test]
    fn schedule_also_across_midnight() {
        let at = |t| parse_clock(t).unwrap();
        assert!(is_dark_time(at("23:00"), at("07:00"), at("20:00")));
        assert!(is_dark_time(at("06:59"), at("07:00"), at("20:00")));
        assert!(!is_dark_time(at("07:00"), at("07:00"), at("20:00")));
        // Someone who works at night: dark from 02:00 to 14:00.
        assert!(is_dark_time(at("03:00"), at("14:00"), at("02:00")));
        assert!(!is_dark_time(at("23:00"), at("14:00"), at("02:00")));
        assert!(parse_clock("24:00").is_none() && parse_clock("7").is_none());
        assert!(minutes_now() < 1440);
    }
}
