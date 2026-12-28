//! The filter that keeps a plugin from starting other programs on Linux.
//!
//! Threads are allowed and new processes are not. bubblewrap puts it in place right before
//! the plugin, and what the plugin becomes keeps it.
use std::fs::File;
use std::io::{Seek, Write};

/// Of `linux/bpf_common.h`, `linux/seccomp.h` and `linux/audit.h`.
const LOAD: u16 = 0x20;
const JUMP_IF_EQUAL: u16 = 0x15;
const JUMP_IF_AT_LEAST: u16 = 0x35;
const JUMP_IF_ANY_BIT: u16 = 0x45;
const RETURN: u16 = 0x06;
const ALLOW: u32 = 0x7fff_0000;
const REFUSE: u32 = 0x0005_0000;
const EPERM: u32 = 1;
const ENOSYS: u32 = 38;
const CLONE_THREAD: u32 = 0x0001_0000;
/// Where a call says its number, its architecture and its first argument (little endian).
const NUMBER: u32 = 0;
const ARCHITECTURE: u32 = 4;
const FIRST: u32 = 16;

/// The architecture, and the numbers of clone, clone3, and fork and vfork where they exist.
#[cfg(target_arch = "x86_64")]
const CALLS: (u32, u32, u32, &[u32]) = (0xC000_003E, 56, 435, &[57, 58]);
#[cfg(target_arch = "aarch64")]
const CALLS: (u32, u32, u32, &[u32]) = (0xC000_00B7, 220, 435, &[]);
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const CALLS: (u32, u32, u32, &[u32]) = (0, 0, 0, &[]);

/// Whether there is a filter for this computer.
pub(crate) const KNOWN: bool = CALLS.0 != 0;

fn filter() -> Vec<u8> {
    let (architecture, clone, clone3, forks) = CALLS;
    let mut out = Vec::new();
    let mut add = |code: u16, yes: u8, no: u8, value: u32| {
        out.extend(code.to_ne_bytes());
        out.extend([yes, no]);
        out.extend(value.to_ne_bytes());
    };
    // Programs of another architecture have other numbers: nothing is allowed to them.
    add(LOAD, 0, 0, ARCHITECTURE);
    add(JUMP_IF_EQUAL, 1, 0, architecture);
    add(RETURN, 0, 0, REFUSE | EPERM);
    add(LOAD, 0, 0, NUMBER);
    // On x86-64, the numbers of x32 are the same with this bit.
    add(JUMP_IF_AT_LEAST, 0, 1, 0x4000_0000);
    add(RETURN, 0, 0, REFUSE | ENOSYS);
    for &fork in forks {
        add(JUMP_IF_EQUAL, 0, 1, fork);
        add(RETURN, 0, 0, REFUSE | EPERM);
    }
    // What clone3 is asked is out of reach. Without it, the C library uses clone.
    add(JUMP_IF_EQUAL, 0, 1, clone3);
    add(RETURN, 0, 0, REFUSE | ENOSYS);
    add(JUMP_IF_EQUAL, 1, 0, clone);
    add(RETURN, 0, 0, ALLOW);
    add(LOAD, 0, 0, FIRST);
    add(JUMP_IF_ANY_BIT, 0, 1, CLONE_THREAD);
    add(RETURN, 0, 0, ALLOW);
    add(RETURN, 0, 0, REFUSE | EPERM);
    out
}

/// The filter in a file of memory that the next program inherits. Each start needs its own:
/// who reads it leaves it at its end.
pub(crate) fn file() -> std::io::Result<File> {
    let mut file = File::from(rustix::fs::memfd_create(
        "ferret-plugin-filter",
        rustix::fs::MemfdFlags::empty(),
    )?);
    file.write_all(&filter())?;
    file.rewind()?;
    Ok(file)
}
