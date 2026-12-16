//! The batch rename engine: a stack of rules turns old names into new ones, with
//! collision and invalid-name detection, before anything touches the disk.
//!
//! Tokens in a *template*: `{name}` (stem), `{ext}` (without the dot), `{n}` / `{n:03}`
//! (counter), `{mtime:YYYY-MM-DD}` (any mix of `YYYY MM DD hh mm ss`), `{parent}`.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use regex::Regex;

/// Letter case transforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseMode {
    Keep,
    Lower,
    Upper,
    Title,
    Snake,
    Kebab,
    Camel,
}

/// One input file.
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
}

/// The rules, applied in this order: template, find/replace, case, cleanup.
#[derive(Clone, Debug)]
pub struct Rules {
    /// Output template; `{name}.{ext}` keeps names as they are.
    pub template: String,
    /// Replace `find` with `replace` in the result (empty `find` does nothing).
    pub find: String,
    pub replace: String,
    /// Treat `find` as a regular expression (`$1` style groups in `replace`).
    pub regex: bool,
    pub case: CaseMode,
    /// Trim and collapse runs of spaces.
    pub tidy_spaces: bool,
    /// Strip accents (`é` → `e`).
    pub strip_accents: bool,
    pub counter_start: u64,
    pub counter_step: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            template: "{name}.{ext}".into(),
            find: String::new(),
            replace: String::new(),
            regex: false,
            case: CaseMode::Keep,
            tidy_spaces: false,
            strip_accents: false,
            counter_start: 1,
            counter_step: 1,
        }
    }
}

/// What will happen to one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub from: PathBuf,
    pub new_name: String,
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Empty,
    InvalidChars,
    /// Windows reserved device name (`CON`, `NUL`, …).
    Reserved,
    /// Two files would get this name.
    Duplicate,
    /// A file that is not part of the batch already has this name.
    Exists,
    BadPattern(String),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Self::Empty => "name is empty".into(),
            Self::InvalidChars => "contains / or other invalid characters".into(),
            Self::Reserved => "reserved name".into(),
            Self::Duplicate => "same name as another file in the batch".into(),
            Self::Exists => "a file with this name already exists".into(),
            Self::BadPattern(e) => format!("invalid pattern: {e}"),
        }
    }
}

const RESERVED: [&str; 8] = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "LPT1", "LPT2"];

/// Plans the renames. `existing` are the names already in the folder (used to detect
/// clashes with files outside the batch).
pub fn plan(items: &[Item], rules: &Rules, existing: &BTreeSet<String>) -> Vec<Plan> {
    let pattern = if rules.regex && !rules.find.is_empty() {
        Some(Regex::new(&rules.find).map_err(|e| e.to_string()))
    } else {
        None
    };
    let batch: BTreeSet<String> = items
        .iter()
        .filter_map(|i| i.path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let mut plans: Vec<Plan> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let n = rules.counter_start + rules.counter_step * i as u64;
            let mut name = expand(&rules.template, item, n);
            let mut problem = None;
            if !rules.find.is_empty() {
                match &pattern {
                    Some(Ok(re)) => name = re.replace_all(&name, rules.replace.as_str()).into_owned(),
                    Some(Err(e)) => problem = Some(Problem::BadPattern(e.clone())),
                    None => name = name.replace(&rules.find, &rules.replace),
                }
            }
            if rules.strip_accents {
                name = name.chars().map(strip_accent).collect();
            }
            name = apply_case(&name, rules.case);
            if rules.tidy_spaces {
                name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            Plan {
                from: item.path.clone(),
                new_name: name,
                problem,
            }
        })
        .collect();

    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for p in &plans {
        *seen.entry(p.new_name.to_lowercase()).or_default() += 1;
    }
    for p in &mut plans {
        if p.problem.is_some() {
            continue;
        }
        let old = p
            .from
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        p.problem = validate(&p.new_name).or_else(|| {
            if seen.get(&p.new_name.to_lowercase()).copied().unwrap_or(0) > 1 {
                Some(Problem::Duplicate)
            } else if p.new_name != old && existing.contains(&p.new_name) && !batch.contains(&p.new_name) {
                Some(Problem::Exists)
            } else {
                None
            }
        });
    }
    plans
}

fn validate(name: &str) -> Option<Problem> {
    if name.trim().is_empty() || name == "." || name == ".." {
        return Some(Problem::Empty);
    }
    if name
        .chars()
        .any(|c| matches!(c, '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Some(Problem::InvalidChars);
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        return Some(Problem::Reserved);
    }
    None
}

/// True when every plan can be applied.
pub fn all_ok(plans: &[Plan]) -> bool {
    plans.iter().all(|p| p.problem.is_none())
}

/// The renames that actually change something, ordered so that swaps and chains
/// (`a→b`, `b→c`) never overwrite a file: each is `(from, to)`; names that are still
/// occupied by a file to be renamed go through a temporary name first.
pub fn steps(plans: &[Plan]) -> Vec<(PathBuf, PathBuf)> {
    let changing: Vec<&Plan> = plans
        .iter()
        .filter(|p| {
            p.from
                .file_name()
                .is_some_and(|n| n.to_string_lossy() != p.new_name.as_str())
        })
        .collect();
    let sources: BTreeSet<PathBuf> = changing.iter().map(|p| p.from.clone()).collect();
    let mut first = Vec::new();
    let mut second = Vec::new();
    for (i, p) in changing.iter().enumerate() {
        let dir = p.from.parent().unwrap_or(Path::new(""));
        let target = dir.join(&p.new_name);
        // A case-only rename or a target held by another file of the batch: two phases.
        let clash = sources.contains(&target)
            || p.from
                .file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == p.new_name.to_lowercase());
        if clash {
            let tmp = dir.join(format!(".ferret-rename-{i}.tmp"));
            first.push((p.from.clone(), tmp.clone()));
            second.push((tmp, target));
        } else {
            first.push((p.from.clone(), target));
        }
    }
    first.extend(second);
    first
}

/// Runs [`steps`] on disk. If one fails, the ones already done are undone, so a batch
/// is all-or-nothing.
pub fn apply(steps: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
    let mut done: Vec<&(PathBuf, PathBuf)> = Vec::new();
    for step in steps {
        if step.1.exists() && !crate::platform::same_file(&step.0, &step.1) {
            undo_done(&done);
            return Err(std::io::Error::other(format!(
                "\"{}\" already exists",
                step.1.display()
            )));
        }
        if let Err(e) = std::fs::rename(&step.0, &step.1) {
            undo_done(&done);
            return Err(e);
        }
        done.push(step);
    }
    Ok(())
}

fn undo_done(done: &[&(PathBuf, PathBuf)]) {
    for (from, to) in done.iter().rev() {
        let _ = std::fs::rename(to, from);
    }
}

/// The plans that reverse `applied` (`(original, final)` pairs).
pub fn reverse(applied: &[(PathBuf, PathBuf)]) -> Vec<Plan> {
    applied
        .iter()
        .map(|(orig, fin)| Plan {
            from: fin.clone(),
            new_name: orig
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            problem: None,
        })
        .collect()
}

fn expand(template: &str, item: &Item, n: u64) -> String {
    let file = item
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => (file[..i].to_owned(), file[i + 1..].to_owned()),
        _ => (file.clone(), String::new()),
    };
    let parent = item
        .path
        .parent()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let token = &after[..close];
        let (key, arg) = token.split_once(':').map_or((token, ""), |(k, a)| (k, a));
        match key {
            "name" => out.push_str(&stem),
            "ext" => out.push_str(&ext),
            "parent" => out.push_str(&parent),
            "n" => {
                let width = arg
                    .trim_start_matches('0')
                    .parse::<usize>()
                    .unwrap_or(0)
                    .max(arg.len().min(1) * arg.len());
                out.push_str(&format!("{n:0width$}"));
            }
            "mtime" => out.push_str(&format_date(
                item.modified,
                if arg.is_empty() { "YYYY-MM-DD" } else { arg },
            )),
            _ => {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    // `{name}.{ext}` of a file without extension must not end in a dot.
    if ext.is_empty() && template.ends_with(".{ext}") {
        out.pop();
    }
    out
}

fn format_date(time: Option<SystemTime>, pattern: &str) -> String {
    let secs = time
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    pattern
        .replace("YYYY", &format!("{y:04}"))
        .replace("MM", &format!("{m:02}"))
        .replace("DD", &format!("{d:02}"))
        .replace("hh", &format!("{:02}", rem / 3600))
        .replace("mm", &format!("{:02}", rem % 3600 / 60))
        .replace("ss", &format!("{:02}", rem % 60))
}

/// Days since 1970-01-01 → (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn strip_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'A',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'O',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        'ñ' => 'n',
        'Ñ' => 'N',
        'ç' => 'c',
        'Ç' => 'C',
        other => other,
    }
}

/// Applies a case mode to the name part; the extension keeps its case except for
/// `Lower` / `Upper`.
fn apply_case(name: &str, mode: CaseMode) -> String {
    if mode == CaseMode::Keep {
        return name.to_owned();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let words = || {
        stem.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
    };
    let cap = |w: String| {
        let mut c = w.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    };
    match mode {
        CaseMode::Keep => name.to_owned(),
        CaseMode::Lower => name.to_lowercase(),
        CaseMode::Upper => name.to_uppercase(),
        CaseMode::Title => format!(
            "{}{ext}",
            stem.split(' ')
                .map(|w| cap(w.to_lowercase()))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        CaseMode::Snake => format!("{}{ext}", words().collect::<Vec<_>>().join("_")),
        CaseMode::Kebab => format!("{}{ext}", words().collect::<Vec<_>>().join("-")),
        CaseMode::Camel => {
            let mut it = words();
            let first = it.next().unwrap_or_default();
            format!("{first}{}{ext}", it.map(cap).collect::<String>())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn item(path: &str) -> Item {
        // 2024-03-05 13:04:09 UTC
        Item {
            path: PathBuf::from(path),
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_643_849)),
        }
    }

    fn names(plans: &[Plan]) -> Vec<&str> {
        plans.iter().map(|p| p.new_name.as_str()).collect()
    }

    #[test]
    fn tokens_counter_date_and_parent() {
        let items = [
            item("/x/photos/a.jpg"),
            item("/x/photos/b.jpg"),
            item("/x/photos/README"),
        ];
        let rules = Rules {
            template: "{parent}_{mtime:YYYY-MM-DD}_{n:03}.{ext}".into(),
            ..Rules::default()
        };
        let p = plan(&items, &rules, &BTreeSet::new());
        assert_eq!(
            names(&p),
            [
                "photos_2024-03-05_001.jpg",
                "photos_2024-03-05_002.jpg",
                "photos_2024-03-05_003"
            ]
        );
        assert!(all_ok(&p));
        let t = Rules {
            template: "{mtime:hh-mm-ss}".into(),
            ..Rules::default()
        };
        assert_eq!(plan(&items[..1], &t, &BTreeSet::new())[0].new_name, "13-04-09");
    }

    #[test]
    fn find_replace_plain_and_regex_and_cases() {
        let items = [item("/d/IMG 001 café.JPG")];
        let plain = Rules {
            find: "IMG ".into(),
            replace: "photo-".into(),
            ..Rules::default()
        };
        assert_eq!(plan(&items, &plain, &BTreeSet::new())[0].new_name, "photo-001 café.JPG");
        let re = Rules {
            find: r"(\d+)".into(),
            replace: "<$1>".into(),
            regex: true,
            ..Rules::default()
        };
        assert_eq!(plan(&items, &re, &BTreeSet::new())[0].new_name, "IMG <001> café.JPG");
        let snake = Rules {
            case: CaseMode::Snake,
            strip_accents: true,
            ..Rules::default()
        };
        assert_eq!(plan(&items, &snake, &BTreeSet::new())[0].new_name, "img_001_cafe.JPG");
        let camel = Rules {
            case: CaseMode::Camel,
            ..Rules::default()
        };
        assert_eq!(plan(&items, &camel, &BTreeSet::new())[0].new_name, "img001Café.JPG");
        let bad = Rules {
            find: "(".into(),
            regex: true,
            ..Rules::default()
        };
        assert!(matches!(
            plan(&items, &bad, &BTreeSet::new())[0].problem,
            Some(Problem::BadPattern(_))
        ));
    }

    #[test]
    fn detects_every_problem() {
        let items = [item("/d/a.txt"), item("/d/b.txt")];
        let same = Rules {
            template: "x.txt".into(),
            ..Rules::default()
        };
        assert!(
            plan(&items, &same, &BTreeSet::new())
                .iter()
                .all(|p| p.problem == Some(Problem::Duplicate))
        );
        let existing: BTreeSet<String> = ["z.txt".to_owned()].into();
        let clash = Rules {
            template: "z.txt".into(),
            ..Rules::default()
        };
        assert_eq!(plan(&items[..1], &clash, &existing)[0].problem, Some(Problem::Exists));
        let bad = Rules {
            template: "a:b".into(),
            ..Rules::default()
        };
        assert_eq!(
            plan(&items[..1], &bad, &BTreeSet::new())[0].problem,
            Some(Problem::InvalidChars)
        );
        let empty = Rules {
            template: String::new(),
            ..Rules::default()
        };
        assert_eq!(
            plan(&items[..1], &empty, &BTreeSet::new())[0].problem,
            Some(Problem::Empty)
        );
        let reserved = Rules {
            template: "NUL.txt".into(),
            ..Rules::default()
        };
        assert_eq!(
            plan(&items[..1], &reserved, &BTreeSet::new())[0].problem,
            Some(Problem::Reserved)
        );
    }

    #[test]
    fn apply_swaps_and_reverses_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&a, "A").unwrap();
        std::fs::write(&b, "B").unwrap();
        let swap = vec![
            Plan {
                from: a.clone(),
                new_name: "b".into(),
                problem: None,
            },
            Plan {
                from: b.clone(),
                new_name: "a".into(),
                problem: None,
            },
        ];
        apply(&steps(&swap)).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "A");
        // Undo: the pairs are (original, final).
        apply(&steps(&reverse(&[(a.clone(), b.clone()), (b.clone(), a.clone())]))).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "A");
        // A failing step rolls everything back.
        let c = dir.path().join("c");
        std::fs::write(&c, "C").unwrap();
        let bad = vec![(a.clone(), dir.path().join("a2")), (c.clone(), b.clone())];
        assert!(apply(&bad).is_err());
        assert!(a.exists() && !dir.path().join("a2").exists());
    }

    #[test]
    fn swaps_go_through_temporary_names() {
        let items = [item("/d/a"), item("/d/b")];
        let rules = Rules {
            template: "{n}".into(),
            counter_start: 1,
            ..Rules::default()
        };
        // a → "1", b → "2": no clash, direct.
        let direct = steps(&plan(&items, &rules, &BTreeSet::new()));
        assert_eq!(direct.len(), 2);
        // Swap a↔b via a manual plan.
        let swap = vec![
            Plan {
                from: "/d/a".into(),
                new_name: "b".into(),
                problem: None,
            },
            Plan {
                from: "/d/b".into(),
                new_name: "a".into(),
                problem: None,
            },
        ];
        let s = steps(&swap);
        assert_eq!(s.len(), 4, "each side goes through a temp name");
        assert!(s[0].1.to_string_lossy().contains(".ferret-rename-"));
    }
}
