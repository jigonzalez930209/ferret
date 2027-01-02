//! For the study of the table of NTFS (`docs/project/ntfs-table.md`): times walking a drive
//! folder by folder, as Ferret does, against asking NTFS for its table. The second one needs
//! to be run as administrator.
//!
//!     cargo run --release -p ferret-confine --example ntfs_table -- C

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let Some(letter) = std::env::args().nth(1).and_then(|a| a.chars().next()) else {
        eprintln!("the letter of an NTFS drive");
        return std::process::ExitCode::FAILURE;
    };
    // The table before anything else, so that its first time is not helped by the walk. Then
    // both twice: the second time it is what Windows kept of the disk.
    let table = |pass: &str| match study::table(letter) {
        Ok((names, took)) => println!("table, {pass}: {names} names without sizes, {took:.1?}"),
        Err(e) => println!("table, {pass}: {e}"),
    };
    table("before any walk");
    for pass in ["first", "second"] {
        let (files, folders, bytes, denied, took) = study::walk(format!("{letter}:\\").as_ref());
        println!(
            "walk, {pass}: {files} files, {folders} folders, {bytes} bytes, {denied} folders not let in, {took:.1?}"
        );
    }
    table("after the walks");
    match study::size_of_table(letter) {
        Ok(bytes) => println!("the whole table, with sizes, is {bytes} bytes to be read and understood"),
        Err(e) => println!("size of the table: {e}"),
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod study {
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, HANDLE};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        FSCTL_ENUM_USN_DATA, FSCTL_GET_NTFS_VOLUME_DATA, MFT_ENUM_DATA_V0, NTFS_VOLUME_DATA_BUFFER,
    };

    pub fn walk(root: &Path) -> (u64, u64, u64, u64, Duration) {
        let since = Instant::now();
        let (mut files, mut folders, mut bytes, mut denied) = (0, 0, 0, 0);
        let mut left = vec![root.to_path_buf()];
        while let Some(folder) = left.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                denied += 1;
                continue;
            };
            for entry in entries.flatten() {
                // Links are not followed.
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_dir() {
                    folders += 1;
                    left.push(entry.path());
                } else {
                    files += 1;
                    bytes += meta.len();
                }
            }
        }
        (files, folders, bytes, denied, since.elapsed())
    }

    fn volume(letter: char) -> io::Result<File> {
        OpenOptions::new().read(true).open(format!("\\\\.\\{letter}:"))
    }

    /// One order to the volume: what is said, and how much of `out` was written.
    fn ask<I>(volume: &File, order: u32, input: Option<&I>, out: &mut [u64]) -> io::Result<usize> {
        let (from, length) = input.map_or((std::ptr::null(), 0), |i| {
            ((i as *const I).cast(), size_of::<I>() as u32)
        });
        let mut written = 0;
        // SAFETY: both buffers say their size and live over the call.
        let done = unsafe {
            DeviceIoControl(
                volume.as_raw_handle() as HANDLE,
                order,
                from,
                length,
                out.as_mut_ptr().cast(),
                size_of_val(out) as u32,
                &raw mut written,
                std::ptr::null_mut(),
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(written as usize)
    }

    pub fn table(letter: char) -> io::Result<(u64, Duration)> {
        let since = Instant::now();
        let volume = volume(letter)?;
        let mut from = MFT_ENUM_DATA_V0 {
            StartFileReferenceNumber: 0,
            LowUsn: 0,
            HighUsn: i64::MAX,
        };
        // 64 KiB, aligned for the records.
        let mut out = vec![0u64; 8 * 1024];
        let mut names = 0;
        loop {
            let written = match ask(&volume, FSCTL_ENUM_USN_DATA, Some(&from), &mut out) {
                Ok(written) => written,
                Err(e) if e.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) => break,
                Err(e) => return Err(e),
            };
            // First where to go on, then records that start with their own length.
            from.StartFileReferenceNumber = out[0];
            let mut at = 8;
            while at + 4 <= written {
                let length = (out[at / 8] >> ((at % 8) * 8)) as u32 as usize;
                if length == 0 {
                    break;
                }
                names += 1;
                at += length;
            }
        }
        Ok((names, since.elapsed()))
    }

    pub fn size_of_table(letter: char) -> io::Result<u64> {
        let volume = volume(letter)?;
        let mut out = vec![0u64; size_of::<NTFS_VOLUME_DATA_BUFFER>().div_ceil(8)];
        ask::<()>(&volume, FSCTL_GET_NTFS_VOLUME_DATA, None, &mut out)?;
        // SAFETY: the system filled it, and `out` is as long and as aligned as it needs.
        let data = unsafe { &*out.as_ptr().cast::<NTFS_VOLUME_DATA_BUFFER>() };
        Ok(data.MftValidDataLength.max(0) as u64)
    }
}
