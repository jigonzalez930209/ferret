//! RAR archives, to see them, test them and take files out. Ferret does not write them.
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, SystemTime};

use rars::{Archive, ArchiveMember, ArchiveReadOptions, ArchiveReader, ErrorKind};

use super::{ArchiveEntry, ArchiveError, Result, Sink, sanitize, to_slash};
use crate::i18n::tr;

/// Of one file of a solid archive, which has to be held in memory.
const MOST_SOLID: u64 = 1 << 30;

fn error(e: rars::Error) -> ArchiveError {
    match e.kind() {
        ErrorKind::PasswordRequired => ArchiveError::PasswordRequired,
        ErrorKind::BadPassword => ArchiveError::WrongPassword,
        ErrorKind::Io => ArchiveError::Io(io::Error::other(e.to_string())),
        _ => ArchiveError::Corrupt(e.to_string()),
    }
}

fn options(password: Option<&str>) -> ArchiveReadOptions<'_> {
    ArchiveReadOptions::with_optional_password(password.map(str::as_bytes))
}

fn open(path: &Path, password: Option<&str>) -> Result<Archive> {
    ArchiveReader::read_path_with_options(path, options(password)).map_err(error)
}

/// What goes wrong while reading comes wrapped as a failure of the disk: a wrong password
/// is often only seen there.
fn lift(e: ArchiveError) -> ArchiveError {
    let ArchiveError::Io(e) = e else { return e };
    match e.get_ref().and_then(|inner| inner.downcast_ref::<rars::Error>()) {
        Some(inner) => error(inner.clone()),
        None => ArchiveError::Io(e),
    }
}

/// The name with `/`, as old archives made on Windows write it the other way.
fn name(member: &ArchiveMember) -> String {
    member.meta.name_lossy().replace('\\', "/")
}

pub(super) fn list(path: &Path, password: Option<&str>) -> Result<Vec<ArchiveEntry>> {
    let archive = open(path, password)?;
    let entries = archive.members().filter_map(|m| {
        let path = to_slash(&sanitize(&name(&m))?);
        let seconds = m.meta.modification_time().map(|t| t.unix_seconds());
        Some(ArchiveEntry {
            path,
            is_dir: m.meta.is_directory,
            size: m.meta.unpacked_size,
            compressed: Some(m.meta.packed_size),
            modified: seconds
                .and_then(|s| u64::try_from(s).ok())
                .map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s)),
            encrypted: m.meta.is_encrypted,
        })
    });
    Ok(entries.collect())
}

type Take<'a> = dyn FnMut(&ArchiveMember, Option<&mut dyn Read>) -> Result<()> + 'a;

/// Hands each file that is wanted to `take`, with its bytes, in the order of the archive.
/// Folders and links go to it without them.
fn each(
    path: &Path,
    password: Option<&str>,
    wanted: &dyn Fn(&ArchiveMember) -> bool,
    take: &mut Take<'_>,
) -> Result<()> {
    let archive = open(path, password)?;
    let members: Vec<ArchiveMember> = archive.members().collect();
    if members.iter().any(|m| m.meta.is_split_before || m.meta.is_split_after) {
        let why = tr("RAR archives split in several parts cannot be opened yet");
        return Err(ArchiveError::Corrupt(why.to_string()));
    }
    let solid = members.iter().any(ArchiveMember::is_solid);
    let has_bytes = |m: &ArchiveMember| !m.meta.is_directory && !m.meta.is_redirection;
    let mut files = Vec::new();
    for (i, member) in members.iter().enumerate().filter(|(_, m)| wanted(m)) {
        if !has_bytes(member) {
            take(member, None)?;
        } else if member.meta.is_encrypted && password.is_none() {
            return Err(ArchiveError::PasswordRequired);
        } else {
            files.push(i);
        }
    }
    if !solid {
        for i in files {
            let Some(member) = members.get(i) else { continue };
            let mut data = archive.open_member(i, options(password)).map_err(error)?;
            take(member, Some(&mut data)).map_err(lift)?;
        }
        return Ok(());
    }
    // In a solid archive each file needs those before it: all in one pass.
    let limits = options(password).with_max_member_output_bytes(MOST_SOLID);
    for item in archive.read_members_iter(&files, limits).map_err(error)? {
        let (i, data) = item.map_err(error)?;
        if let Some(member) = members.get(i) {
            take(member, Some(&mut data.as_slice()))?;
        }
    }
    Ok(())
}

pub(super) fn extract(
    path: &Path,
    password: Option<&str>,
    wanted: &dyn Fn(&str) -> bool,
    sink: &mut Sink<'_>,
) -> Result<()> {
    let asked = |m: &ArchiveMember| sanitize(&name(m)).is_none_or(|p| wanted(&to_slash(&p)));
    each(path, password, &asked, &mut |member, data| {
        let raw = name(member);
        let Some(clean) = sanitize(&raw).map(|p| to_slash(&p)) else {
            sink.report.skipped.push(raw);
            return Ok(());
        };
        match data {
            Some(data) => sink.file(
                &clean,
                member.meta.unpacked_size,
                // In a solid archive the size of each one says nothing of its ratio.
                (!member.is_solid()).then_some(member.meta.packed_size),
                data,
            ),
            None if member.meta.is_directory => sink.dir(&clean),
            None => {
                // Links are never recreated.
                sink.report.skipped.push(raw);
                Ok(())
            }
        }
    })
}

/// Reads every file to its end, which checks what was stored of it.
pub(super) fn test(
    path: &Path,
    password: Option<&str>,
    check: &mut dyn FnMut(String, &mut dyn Read) -> Result<()>,
) -> Result<()> {
    each(path, password, &|_| true, &mut |member, data| match data {
        Some(data) => check(name(member), data),
        None => Ok(()),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rars::{ArchiveVersion, Builder};

    use crate::archive::{ArchiveError, Limits, extract, list, test};
    use crate::worker::Cancel;

    fn make(path: &std::path::Path, password: Option<&str>, solid: bool, headers: bool) {
        let mut builder = Builder::new(ArchiveVersion::Rar50)
            .solid(solid)
            .password(password.map(|p| p.as_bytes().to_vec()))
            .header_encryption(headers);
        for (name, body) in [("docs/kiwi.txt", "kiwi ".repeat(400)), ("pear.txt", "pear".into())] {
            builder.add_bytes(name.into(), body.into_bytes(), None, None).unwrap();
        }
        fs::write(path, builder.to_bytes().unwrap()).unwrap();
    }

    #[test]
    fn it_is_listed_tested_and_taken_out() {
        let tmp = tempfile::tempdir().unwrap();
        let go = Cancel::new();
        for solid in [false, true] {
            let file = tmp.path().join(format!("Frutas ñ {solid}.RAR"));
            make(&file, None, solid, false);
            let mut names: Vec<_> = list(&file, None).unwrap().into_iter().map(|e| e.path).collect();
            names.sort();
            assert_eq!(names, ["docs", "docs/kiwi.txt", "pear.txt"]);
            let report = test(&file, None, &go).unwrap();
            assert_eq!((report.ok, report.bytes, report.bad.len()), (2, 2004, 0));
            let out = tmp.path().join(format!("out {solid}"));
            // Only the second one: in a solid archive the first is read on the way.
            let only = ["pear.txt".to_string()];
            let done = extract(&file, &out, Some(&only), None, Limits::default(), &go, &mut |_, _| {});
            assert_eq!(done.unwrap().files, 1);
            assert_eq!(fs::read_to_string(out.join("pear.txt")).unwrap(), "pear");
            assert!(!out.join("docs").exists());
        }
    }

    #[test]
    fn a_password_is_asked_for_and_checked() {
        let tmp = tempfile::tempdir().unwrap();
        let go = Cancel::new();
        for headers in [false, true] {
            let file = tmp.path().join(format!("{headers}.rar"));
            make(&file, Some("secret"), false, headers);
            let out = tmp.path().join("out");
            let take = |pw| extract(&file, &out, None, pw, Limits::default(), &go, &mut |_, _| {});
            assert!(matches!(take(None), Err(ArchiveError::PasswordRequired)));
            let wrong = take(Some("wrong"));
            assert!(matches!(wrong, Err(ArchiveError::WrongPassword)), "{headers} {wrong:?}");
            assert_eq!(take(Some("secret")).unwrap().files, 2);
            assert_eq!(list(&file, None).is_err(), headers);
        }
    }

    #[test]
    fn a_damaged_one_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.rar");
        make(&file, None, false, false);
        let whole = fs::read(&file).unwrap();
        for end in [0, 5, 20, whole.len() / 2] {
            fs::write(&file, &whole[..end]).unwrap();
            let _ = test(&file, None, &Cancel::new());
        }
        fs::write(&file, b"not a rar at all").unwrap();
        assert!(list(&file, None).is_err());
    }
}
