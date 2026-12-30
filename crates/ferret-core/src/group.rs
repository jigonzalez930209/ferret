//! Files under headings: by kind, by date, by first letter or by size.
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::entry::Entry;
use crate::i18n::tr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    #[default]
    None,
    Kind,
    Date,
    Letter,
    Size,
}

impl GroupBy {
    pub const ALL: [Self; 5] = [Self::None, Self::Kind, Self::Date, Self::Letter, Self::Size];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => tr("Do Not Group"),
            Self::Kind => tr("Group by Kind"),
            Self::Date => tr("Group by Date"),
            Self::Letter => tr("Group by First Letter"),
            Self::Size => tr("Group by Size"),
        }
    }
}

/// A heading and the files below it, that go together in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub label: String,
    pub start: usize,
    pub count: usize,
}

/// Puts the files of each group together, in the order they came, and tells the groups.
pub fn arrange(entries: &[Entry], visible: &mut [usize], by: GroupBy, now: SystemTime) -> Vec<Group> {
    if by == GroupBy::None || visible.is_empty() {
        return Vec::new();
    }
    let today = days_of(now);
    let mut placed: Vec<(u32, usize)> = visible
        .iter()
        .map(|&i| (entries.get(i).map_or(u32::MAX, |e| place(e, by, today)), i))
        .collect();
    placed.sort_by_key(|(place, _)| *place);
    let mut groups: Vec<Group> = Vec::new();
    let mut last = None;
    for (row, (place, i)) in placed.into_iter().enumerate() {
        if let Some(slot) = visible.get_mut(row) {
            *slot = i;
        }
        if last != Some(place) {
            last = Some(place);
            groups.push(Group {
                label: name(place, by),
                start: row,
                count: 0,
            });
        }
        if let Some(group) = groups.last_mut() {
            group.count += 1;
        }
    }
    groups
}

const KINDS: [&str; 7] = ["folder", "image", "video", "audio", "document", "code", "archive"];
const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

/// The day of a time, counted from the year 1, where the user is.
fn days_of(time: SystemTime) -> Option<i64> {
    let date = jiff::Timestamp::try_from(time)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    let first = jiff::civil::date(1, 1, 1);
    Some(i64::from((date - first).get_days()))
}

fn place(entry: &Entry, by: GroupBy, today: Option<i64>) -> u32 {
    match by {
        GroupBy::None => 0,
        GroupBy::Kind => KINDS
            .iter()
            .position(|kind| crate::query::kind_matches(kind, entry))
            .unwrap_or(KINDS.len()) as u32,
        GroupBy::Date => match (today, entry.modified.and_then(days_of)) {
            (Some(today), Some(day)) => match today - day {
                ..=0 => 0,
                1 => 1,
                2..=6 => 2,
                7..=29 => 3,
                30..=364 => 4,
                _ => 5,
            },
            _ => 6,
        },
        GroupBy::Letter => {
            let first = entry.name.chars().next().unwrap_or(' ');
            // An accent does not make another letter.
            match crate::rename::strip_accent(first).to_uppercase().next() {
                Some(c) if c.is_alphabetic() => c as u32,
                _ => 0,
            }
        }
        GroupBy::Size if entry.is_dir() => 0,
        GroupBy::Size => match entry.size {
            0 => 6,
            s if s < 100 * KIB => 5,
            s if s < MIB => 4,
            s if s < 100 * MIB => 3,
            s if s < 1024 * MIB => 2,
            _ => 1,
        },
    }
}

fn name(place: u32, by: GroupBy) -> String {
    let of = |names: &[&str]| names.get(place as usize).copied().unwrap_or_default().to_owned();
    match by {
        GroupBy::None => String::new(),
        GroupBy::Kind => of(&[
            tr("Folders"),
            tr("Pictures"),
            tr("Videos"),
            tr("Sound"),
            tr("Documents"),
            tr("Code"),
            tr("Archives"),
            tr("Other files"),
        ]),
        GroupBy::Date => of(&[
            tr("Today"),
            tr("Yesterday"),
            tr("This week"),
            tr("This month"),
            tr("This year"),
            tr("Older"),
            tr("Without a date"),
        ]),
        GroupBy::Letter => match char::from_u32(place).filter(|_| place > 0) {
            Some(c) => c.to_string(),
            None => "0–9 #".to_owned(),
        },
        GroupBy::Size => of(&[
            tr("Folders"),
            tr("More than 1 GB"),
            tr("100 MB to 1 GB"),
            tr("1 to 100 MB"),
            tr("100 KB to 1 MB"),
            tr("Less than 100 KB"),
            tr("Empty files"),
        ]),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn listing() -> (tempfile::TempDir, Vec<Entry>) {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["beta.jpg", "alpha.txt", "7.zip", "árbol.jpg", "zeta.png"] {
            std::fs::write(tmp.path().join(name), "x").unwrap();
        }
        std::fs::create_dir(tmp.path().join("carpeta")).unwrap();
        let mut entries = crate::entry::list_dir(tmp.path(), false).unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        (tmp, entries)
    }

    fn named(entries: &[Entry], by: GroupBy, now: SystemTime) -> Vec<(String, Vec<String>)> {
        let mut visible: Vec<usize> = (0..entries.len()).collect();
        let groups = arrange(entries, &mut visible, by, now);
        assert_eq!(groups.iter().map(|g| g.count).sum::<usize>(), entries.len());
        groups
            .into_iter()
            .map(|g| {
                let rows = &visible[g.start..g.start + g.count];
                (g.label, rows.iter().map(|i| entries[*i].name.clone()).collect())
            })
            .collect()
    }

    #[test]
    fn by_kind_and_by_letter() {
        let (_tmp, entries) = listing();
        let now = SystemTime::now();
        let kinds = named(&entries, GroupBy::Kind, now);
        let labels: Vec<&str> = kinds.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["Folders", "Pictures", "Documents", "Archives"]);
        // In each one, the order they had.
        assert_eq!(kinds[1].1, ["beta.jpg", "zeta.png", "árbol.jpg"]);
        let letters = named(&entries, GroupBy::Letter, now);
        let labels: Vec<&str> = letters.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["0–9 #", "A", "B", "C", "Z"]);
        assert_eq!(letters[1].1, ["alpha.txt", "árbol.jpg"]);
    }

    #[test]
    fn by_date_as_time_goes_by() {
        let (_tmp, entries) = listing();
        let day = Duration::from_secs(24 * 3600);
        for (days, label) in [
            (0, "Today"),
            (1, "Yesterday"),
            (4, "This week"),
            (20, "This month"),
            (90, "This year"),
            (900, "Older"),
        ] {
            let groups = named(&entries, GroupBy::Date, SystemTime::now() + day * days);
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].0, label);
        }
        assert!(named_none(&entries).is_empty());
    }

    fn named_none(entries: &[Entry]) -> Vec<Group> {
        let mut visible: Vec<usize> = (0..entries.len()).collect();
        arrange(entries, &mut visible, GroupBy::None, SystemTime::now())
    }
}
