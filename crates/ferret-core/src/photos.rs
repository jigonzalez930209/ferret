//! The photos view: when each picture was taken, its shape, and how they fill the rows
//! without cutting any.
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::i18n::tr;
use crate::trf;

/// The headings of the photos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Year,
    #[default]
    Month,
    Day,
}

/// What the view needs of a picture or a video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Photo {
    /// Year, month, day and second of the day, when it was taken or else changed.
    pub taken: (i16, i8, i8, u32),
    /// Its width by its height.
    pub ratio: f32,
}

/// Reads the date of the camera and the size, without the picture.
pub fn read(path: &Path, modified: Option<SystemTime>) -> Photo {
    let fields = std::fs::File::open(path)
        .ok()
        .filter(|_| crate::query::media_kind(path) == Some("image"))
        .and_then(|file| {
            exif::Reader::new()
                .read_from_container(&mut std::io::BufReader::new(file))
                .ok()
        });
    let field = |tag| fields.as_ref().and_then(|f| f.get_field(tag, exif::In::PRIMARY));
    let taken = field(exif::Tag::DateTimeOriginal).and_then(|f| parse_date(&f.display_value().to_string()));
    // On its side: the sizes are of the picture before it is turned.
    let turned = field(exif::Tag::Orientation)
        .and_then(|f| f.value.get_uint(0))
        .is_some_and(|o| (5..=8).contains(&o));
    let ratio = match crate::media::measures(path).size {
        Some((w, h)) if w > 0 && h > 0 => {
            let ratio = w as f32 / h as f32;
            if turned { 1.0 / ratio } else { ratio }
        }
        _ if crate::media::is_video(path) => 16.0 / 9.0,
        _ => 1.0,
    };
    Photo {
        taken: taken.unwrap_or_else(|| date_of(modified)),
        // One that is a line does not take the whole row, nor disappears.
        ratio: ratio.clamp(0.4, 3.0),
    }
}

/// Several at once, each with the time it was changed.
pub fn read_all(files: &[(PathBuf, Option<SystemTime>)]) -> Vec<(PathBuf, Option<SystemTime>, Photo)> {
    let one = |(path, stamp): &(PathBuf, Option<SystemTime>)| (path.clone(), *stamp, read(path, *stamp));
    files.par_iter().map(one).collect()
}

/// `2024-05-01 10:20:30`, as the camera wrote it.
fn parse_date(text: &str) -> Option<(i16, i8, i8, u32)> {
    let mut parts = text.trim_matches('"').split(['-', ':', ' ', 'T']);
    let mut next = || parts.next()?.parse::<u32>().ok();
    let (year, month, day) = (next()?, next()?, next()?);
    if !(1800..3000).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let second = next().unwrap_or(0) * 3600 + next().unwrap_or(0) * 60 + next().unwrap_or(0);
    Some((year as i16, month as i8, day as i8, second))
}

fn date_of(time: Option<SystemTime>) -> (i16, i8, i8, u32) {
    let zoned = time
        .and_then(|t| jiff::Timestamp::try_from(t).ok())
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()));
    zoned.map_or((0, 1, 1, 0), |z| {
        let second = z.hour() as u32 * 3600 + z.minute() as u32 * 60 + z.second() as u32;
        (z.year(), z.month(), z.day(), second)
    })
}

/// The heading of a date.
pub fn heading(taken: (i16, i8, i8, u32), period: Period) -> String {
    let (year, month, day, _) = taken;
    if year == 0 {
        return tr("Without a date").to_owned();
    }
    let name = match month {
        1 => tr("January"),
        2 => tr("February"),
        3 => tr("March"),
        4 => tr("April"),
        5 => tr("May"),
        6 => tr("June"),
        7 => tr("July"),
        8 => tr("August"),
        9 => tr("September"),
        10 => tr("October"),
        11 => tr("November"),
        _ => tr("December"),
    };
    match period {
        Period::Year => year.to_string(),
        Period::Month => trf!("{month} {year}", month = name, year = year.to_string()),
        Period::Day => trf!(
            "{month} {day}, {year}",
            month = name,
            day = day.to_string(),
            year = year.to_string()
        ),
    }
}

/// A row of photos: the first one, how many, and how tall they are to fill the width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub first: usize,
    pub count: usize,
    pub height: f32,
}

/// Fills rows of `width` with pictures of about `height`, whole and side by side. The last
/// row is not stretched.
pub fn rows(ratios: &[f32], width: f32, height: f32, gap: f32) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut first, mut sum) = (0, 0.0f32);
    for (i, ratio) in ratios.iter().enumerate() {
        let count = i - first + 1;
        sum += ratio;
        let room = width - gap * (count - 1) as f32;
        let fits = room / sum;
        if fits > height {
            continue;
        }
        // With this one the row is lower than asked: without it, taller. The nearest wins.
        let before = sum - ratio;
        let without = (room + gap) / before;
        if count > 1 && without - height < height - fits {
            rows.push(Row {
                first,
                count: count - 1,
                height: without,
            });
            (first, sum) = (i, *ratio);
            if width / sum <= height {
                rows.push(Row {
                    first,
                    count: 1,
                    height: width / sum,
                });
                (first, sum) = (i + 1, 0.0);
            }
        } else {
            rows.push(Row {
                first,
                count,
                height: fits,
            });
            (first, sum) = (i + 1, 0.0);
        }
    }
    if first < ratios.len() {
        rows.push(Row {
            first,
            count: ratios.len() - first,
            height,
        });
    }
    rows
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_full_and_have_every_photo() {
        let shapes = [1.5, 0.67, 1.0, 1.78, 0.4, 3.0, 1.33];
        for n in [0, 1, 2, 7, 60] {
            let ratios: Vec<f32> = (0..n).map(|i| shapes[(i * 5 + i / 3) % shapes.len()]).collect();
            for width in [300.0, 900.0, 1700.0] {
                let rows = rows(&ratios, width, 180.0, 4.0);
                let mut next = 0;
                for (i, row) in rows.iter().enumerate() {
                    assert_eq!(row.first, next);
                    next += row.count;
                    let sum: f32 = ratios[row.first..next].iter().sum();
                    let filled = sum * row.height + 4.0 * (row.count - 1) as f32;
                    if i + 1 < rows.len() {
                        assert!((filled - width).abs() < 1.0, "{filled} of {width}");
                    } else {
                        assert!(filled < width + 1.0, "{filled} of {width}");
                    }
                    assert!(row.height > 60.0 && row.height < 700.0, "{row:?}");
                }
                assert_eq!(next, n);
            }
        }
    }

    #[test]
    fn dates_of_cameras() {
        assert_eq!(parse_date("2024-05-01 10:20:30"), Some((2024, 5, 1, 37_230)));
        assert_eq!(parse_date("2024:05:01"), Some((2024, 5, 1, 0)));
        assert_eq!(parse_date("0000:00:00 00:00:00"), None);
        assert_eq!(parse_date(""), None);
        assert_eq!(heading((2024, 5, 1, 0), Period::Month), "May 2024");
        assert_eq!(heading((2024, 5, 1, 0), Period::Day), "May 1, 2024");
        assert_eq!(heading((2024, 5, 1, 0), Period::Year), "2024");
    }

    #[test]
    fn the_shape_is_read_without_the_picture() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a.png");
        image::RgbImage::new(300, 200).save(&path).unwrap();
        let photo = read(&path, Some(SystemTime::now()));
        assert!((photo.ratio - 1.5).abs() < 0.01);
        assert!(photo.taken.0 >= 2024);
    }
}
