//! Human-readable sizes, speeds, durations and dates.
use crate::i18n::tr;
use crate::trf;
use std::time::{Duration, SystemTime};

/// `1536` → `1.5 KB` (decimal units, as GNOME Files and the mockups).
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let name = UNITS.get(unit).copied().unwrap_or("B");
    if value >= 100.0 {
        format!("{value:.0} {name}")
    } else {
        format!("{value:.1} {name}")
    }
}

pub fn speed(bytes_per_sec: f64) -> String {
    format!("{}/s", size(bytes_per_sec.max(0.0) as u64))
}

/// `00:05`, `1:02:03`.
pub fn duration(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn items(n: u64) -> String {
    if n == 1 {
        tr("1 item").into()
    } else {
        trf!("{n} items", n = n)
    }
}

/// A folder's size column: "12 items / 3.4 MB", the size once it is known.
pub fn folder(items: Option<u64>, bytes: Option<u64>) -> String {
    match (items, bytes) {
        (Some(n), Some(b)) => format!("{} / {}", self::items(n), size(b)),
        (Some(n), None) => self::items(n),
        (None, Some(b)) => size(b),
        (None, None) => String::new(),
    }
}

/// A share of a whole as a percentage with sensible precision: "42 %", "3.1 %", "< 0.1 %".
pub fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "0 %".into();
    }
    let p = part as f64 * 100.0 / whole as f64;
    if part > 0 && p < 0.1 {
        "< 0.1 %".into()
    } else if p < 10.0 {
        format!("{p:.1} %")
    } else {
        format!("{p:.0} %")
    }
}

fn zoned(time: SystemTime) -> Option<jiff::ZonedDateTime> {
    let ts = jiff::Timestamp::try_from(time).ok()?;
    Some(ts.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

/// "Today, 13:01", "Yesterday, 20:32", "3 days ago", "2 weeks ago", "Last month", "5 months ago", "2023-04-01".
pub fn relative(time: SystemTime, now: SystemTime) -> String {
    let (Some(t), Some(n)) = (zoned(time), zoned(now)) else {
        return String::new();
    };
    let days = (n.date() - t.date()).get_days();
    let days = i64::from(days.max(0));
    match days {
        0 => trf!("Today, {strftime}", strftime = t.strftime("%H:%M")),
        1 => trf!("Yesterday, {strftime}", strftime = t.strftime("%H:%M")),
        2..=6 => trf!("{days} days ago", days = days),
        7..=13 => tr("Last week").into(),
        14..=29 => trf!("{x} weeks ago", x = days / 7),
        30..=59 => tr("Last month").into(),
        60..=364 => trf!("{x} months ago", x = days / 30),
        _ => t.strftime("%Y-%m-%d").to_string(),
    }
}

/// Absolute local time `2026-12-12 13:01:04`.
pub fn absolute(time: SystemTime) -> String {
    zoned(time)
        .map(|t| t.strftime("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// `0o100644` → `-rw-r--r--`.
pub fn mode_string(mode: u32, is_dir: bool, is_link: bool) -> String {
    let mut s = String::with_capacity(10);
    s.push(if is_link {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    });
    for shift in [6u32, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_percentages() {
        assert_eq!(folder(Some(12), Some(3_400_000)), "12 items / 3.4 MB");
        assert_eq!(folder(Some(1), None), "1 item");
        assert_eq!(folder(None, Some(512)), "512 B");
        assert_eq!(folder(None, None), "");
        assert_eq!(percent(1, 2), "50 %");
        assert_eq!(percent(31, 1000), "3.1 %");
        assert_eq!(percent(1, 100_000), "< 0.1 %");
        assert_eq!(percent(0, 10), "0.0 %");
        assert_eq!(percent(5, 0), "0 %");
    }

    #[test]
    fn sizes() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(48_200), "48.2 KB");
        assert_eq!(size(1_380_000_000), "1.4 GB");
        assert_eq!(size(250_000), "250 KB");
    }

    #[test]
    fn modes() {
        assert_eq!(mode_string(0o644, false, false), "-rw-r--r--");
        assert_eq!(mode_string(0o755, true, false), "drwxr-xr-x");
    }

    #[test]
    fn durations() {
        assert_eq!(duration(Duration::from_secs(5)), "00:05");
        assert_eq!(duration(Duration::from_secs(3723)), "1:02:03");
    }

    #[test]
    fn relative_days() {
        let now = SystemTime::now();
        assert!(relative(now, now).starts_with("Today"));
        let old = now - Duration::from_secs(86_400 * 3);
        assert_eq!(relative(old, now), "3 days ago");
    }
}
