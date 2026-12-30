//! RAR archives, to see them, test them and take files out. Ferret does not write them.
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use rars::volume_name::{self, VolumeNaming};
use rars::{Archive, ArchiveMember, ArchiveReadOptions, ArchiveReader, ErrorKind, VolumeMembers};

use super::{ArchiveEntry, ArchiveError, Result, Sink, sanitize, to_slash};
use crate::i18n::tr;

/// Of one file of a solid archive, which has to be held in memory.
const MOST_SOLID: u64 = 1 << 30;
/// Parts of one split archive.
const MOST_PARTS: usize = 10_000;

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

/// The files of an archive: one, or all those it was split into, in order.
struct Set {
    volumes: Vec<Archive>,
    /// Whole files: those cut between two parts are one.
    members: Vec<ArchiveMember>,
}

fn missing() -> ArchiveError {
    let why = tr("A part of this RAR archive is missing: all of them have to be in the same folder");
    ArchiveError::Corrupt(why.to_string())
}

/// The names of the parts of the set that `path` is one of, the first one first.
fn parts(path: &Path) -> Vec<PathBuf> {
    let Some(named) = volume_name::parse(path) else {
        return vec![path.to_path_buf()];
    };
    let (naming, width) = (named.naming, named.width);
    let first = match (naming, named.index) {
        (VolumeNaming::Part, Some(i)) if i > 0 => volume_name::part_style(path, 0, width),
        (VolumeNaming::Old, Some(i)) if i > 0 => Some(path.with_extension("rar")),
        _ => None,
    }
    .unwrap_or_else(|| path.to_path_buf());
    let next = |i| match naming {
        VolumeNaming::Part => volume_name::part_style(&first, i, width),
        _ => volume_name::old_style(&first, i),
    };
    let rest = (1..MOST_PARTS).map_while(|i| next(i).filter(|p| p.is_file()));
    std::iter::once(first.clone()).chain(rest).collect()
}

fn set(path: &Path, password: Option<&str>) -> Result<Set> {
    let asked = open(path, password)?;
    let split = |m: ArchiveMember| m.meta.is_split_before || m.meta.is_split_after;
    if !asked.is_volume() && !asked.members().any(split) {
        let members = asked.members().collect();
        return Ok(Set {
            volumes: vec![asked],
            members,
        });
    }
    let mut volumes = Vec::new();
    let mut whole = VolumeMembers::new();
    for part in parts(path) {
        if !part.is_file() {
            return Err(missing());
        }
        let volume = open(&part, password)?;
        whole.push(&volume).map_err(|_| missing())?;
        volumes.push(volume);
    }
    let members = whole.finish().map_err(|_| missing())?;
    Ok(Set { volumes, members })
}

/// The files at `wanted` of a split archive, as they are opened: what one thread writes, this
/// one reads, so that nothing of them is kept.
fn split_each(set: &Set, password: Option<&str>, wanted: &[usize], take: &mut Take<'_>) -> Result<()> {
    let places: HashMap<&[u8], usize> = wanted
        .iter()
        .filter_map(|&i| set.members.get(i).map(|m| (m.meta.name.as_slice(), i)))
        .collect();
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::scope(|scope| {
        let volumes = &set.volumes;
        let writer = scope.spawn(move || {
            rars::extract_volumes_to_with_options(volumes, options(password), |meta| {
                let Some(&i) = places.get(meta.name.as_slice()) else {
                    return Ok(Box::new(io::sink()) as Box<dyn Write>);
                };
                let (from, to) = io::pipe()?;
                tx.send((i, from))
                    .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
                Ok(Box::new(to))
            })
        });
        let mut taken = Ok(());
        for (i, mut data) in rx {
            let Some(member) = set.members.get(i) else { continue };
            taken = take(member, Some(&mut data)).and_then(|()| {
                io::copy(&mut data, &mut io::sink()).map_err(ArchiveError::Io)?;
                Ok(())
            });
            if taken.is_err() {
                // Leaving the loop closes the other end: the thread stops.
                break;
            }
        }
        let written = match writer.join() {
            Ok(written) => written.map_err(error),
            Err(_) => Err(ArchiveError::Corrupt(tr("This archive is damaged").to_string())),
        };
        // What stopped the reading says more than the pipe it closed.
        taken.and(written)
    })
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
    let entries = set(path, password)?.members.into_iter().filter_map(|m| {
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
    let set = set(path, password)?;
    let members = &set.members;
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
    if set.volumes.len() > 1 {
        return split_each(&set, password, &files, take);
    }
    let Some(archive) = set.volumes.first() else {
        return Ok(());
    };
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

    /// Bytes that do not get smaller, so that they need several parts.
    fn noise(n: usize, mut seed: u32) -> Vec<u8> {
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 24) as u8
        };
        (0..n).map(|_| next()).collect()
    }

    /// The parts of one archive of two files, named as `name` says for each.
    fn split(dir: &std::path::Path, name: impl Fn(usize) -> String, password: Option<&str>) -> Vec<std::path::PathBuf> {
        let mut builder = Builder::new(ArchiveVersion::Rar50)
            .password(password.map(|p| p.as_bytes().to_vec()))
            .volume_size(Some(1000));
        for (name, body) in [("docs/kiwi.bin", noise(2500, 7)), ("pear.bin", noise(900, 99))] {
            builder.add_bytes(name.into(), body, None, None).unwrap();
        }
        let parts = builder.build_volumes(None).unwrap();
        assert!(parts.len() > 2, "{}", parts.len());
        let write = |(i, bytes): (usize, Vec<u8>)| {
            let path = dir.join(name(i));
            fs::write(&path, bytes).unwrap();
            path
        };
        parts.into_iter().enumerate().map(write).collect()
    }

    fn whole(file: &std::path::Path, password: Option<&str>, out: &std::path::Path) {
        let go = Cancel::new();
        let mut names: Vec<_> = list(file, password)
            .unwrap()
            .into_iter()
            .filter(|e| !e.is_dir)
            .map(|e| (e.path, e.size))
            .collect();
        names.sort();
        assert_eq!(names, [("docs/kiwi.bin".into(), 2500), ("pear.bin".into(), 900)]);
        let report = test(file, password, &go).unwrap();
        assert_eq!((report.ok, report.bytes, report.bad.len()), (2, 3400, 0));
        let done = extract(file, out, None, password, Limits::default(), &go, &mut |_, _| {});
        assert_eq!(done.unwrap().files, 2);
        assert_eq!(fs::read(out.join("docs/kiwi.bin")).unwrap(), noise(2500, 7));
        assert_eq!(fs::read(out.join("pear.bin")).unwrap(), noise(900, 99));
        // Only the last one, whose parts are not the first.
        let only = ["pear.bin".to_string()];
        let out = out.with_extension("one");
        let done = extract(
            file,
            &out,
            Some(&only),
            password,
            Limits::default(),
            &go,
            &mut |_, _| {},
        );
        assert_eq!(done.unwrap().files, 1);
        assert!(!out.join("docs/kiwi.bin").exists());
    }

    #[test]
    fn a_split_one_is_read_from_any_of_its_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let parts = split(tmp.path(), |i| format!("fruit.part{}.rar", i + 1), None);
        for (n, part) in parts.iter().enumerate().take(2) {
            whole(part, None, &tmp.path().join(format!("out{n}")));
        }
        fs::remove_file(&parts[1]).unwrap();
        let said = format!("{}", list(&parts[0], None).unwrap_err());
        assert!(said.contains("missing"), "{said}");
    }

    #[test]
    fn a_split_one_of_the_old_names_and_with_a_password() {
        let tmp = tempfile::tempdir().unwrap();
        let old = |i: usize| match i {
            0 => "fruit.rar".into(),
            i => format!("fruit.r{:02}", i - 1),
        };
        let parts = split(tmp.path(), old, Some("secret"));
        whole(&parts[0], Some("secret"), &tmp.path().join("out"));
        let go = Cancel::new();
        let out = tmp.path().join("no");
        let try_with = |p| extract(&parts[0], &out, None, p, Limits::default(), &go, &mut |_, _| {});
        assert!(matches!(try_with(None), Err(ArchiveError::PasswordRequired)));
        assert!(matches!(try_with(Some("wrong")), Err(ArchiveError::WrongPassword)));
    }
}
