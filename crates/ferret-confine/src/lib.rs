//! Confines a program on Windows before it runs its first instruction.
//!
//! It is started stopped, put in a job (a memory limit, whether it may start others, and all
//! of them end with Ferret), left without privileges but the one everybody has, and with low integrity, so that it cannot
//! change the files of the user, and only then it goes on. On other systems this crate is empty.
#![cfg(windows)]

pub mod clipboard;
pub mod drives;

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, LUID, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, AdjustTokenPrivileges, CreateWellKnownSid, GetSecurityDescriptorSacl, GetTokenInformation,
    LABEL_SECURITY_INFORMATION, LookupPrivilegeValueW, PSECURITY_DESCRIPTOR, SE_CHANGE_NOTIFY_NAME,
    SE_PRIVILEGE_REMOVED, SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_PRIVILEGES,
    TOKEN_MANDATORY_LABEL, TOKEN_PRIVILEGES, TOKEN_QUERY, TokenIntegrityLevel, TokenPrivileges, WinLowLabelSid,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, DETACHED_PROCESS, OpenProcessToken, OpenThread, ResumeThread,
    THREAD_SUSPEND_RESUME,
};

/// What a program may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Memory of all its processes, in bytes (0: no limit).
    pub memory: u64,
    /// It may start other programs.
    pub others: bool,
    /// It may change the files of the user, and not only those of the folders made
    /// [`writable`].
    pub write: bool,
}

/// The job a program is in. The program ends when this is dropped.
#[derive(Debug)]
pub struct Job(#[allow(dead_code)] OwnedHandle);

/// Starts `command` within `limits`. If they cannot be put in place, it does not run.
pub fn spawn(command: &mut Command, limits: Limits) -> io::Result<(Child, Job)> {
    // The console of a program without a window is another process, which would be one too
    // many: the one that must be alone has no console.
    let console = if limits.others {
        CREATE_NO_WINDOW
    } else {
        DETACHED_PROCESS
    };
    let mut child = command.creation_flags(CREATE_SUSPENDED | console).spawn()?;
    match confine(&child, limits) {
        Ok(job) => Ok((child, job)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(io::Error::new(e.kind(), format!("cannot confine it: {e}")))
        }
    }
}

fn confine(child: &Child, limits: Limits) -> io::Result<Job> {
    let process: HANDLE = child.as_raw_handle();
    let job = job(limits)?;
    // SAFETY: both handles are open: `job` and `child` are alive.
    check(unsafe { AssignProcessToJobObject(job.as_raw_handle(), process) })?;
    lower(process, limits.write)?;
    resume(child.id())?;
    Ok(Job(job))
}

fn job(limits: Limits) -> io::Result<OwnedHandle> {
    // SAFETY: no name and no attributes are allowed values.
    let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let basic = &mut info.BasicLimitInformation;
    basic.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    if !limits.others {
        basic.LimitFlags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        basic.ActiveProcessLimit = 1;
    }
    if limits.memory > 0 {
        basic.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
        info.JobMemoryLimit = usize::try_from(limits.memory).unwrap_or(usize::MAX);
    }
    let screen = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    // SAFETY: each class goes with a pointer to its own structure, and the size of it.
    unsafe {
        check(SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        ))?;
        check(SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicUIRestrictions,
            (&raw const screen).cast(),
            size_of_val(&screen) as u32,
        ))?;
    }
    Ok(job)
}

/// Takes its privileges away for good, except going through folders to one it may read, which
/// Windows gives to everybody and Git cannot do without; and, unless it may `write`, lowers its integrity.
fn lower(process: HANDLE, write: bool) -> io::Result<()> {
    let mut token: HANDLE = null_mut();
    let access = TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES | TOKEN_ADJUST_DEFAULT;
    // SAFETY: `process` is open and `token` is where the answer goes.
    check(unsafe { OpenProcessToken(process, access, &raw mut token) })?;
    let token = owned(token)?;
    let raw = token.as_raw_handle();
    let mut through = LUID::default();
    // SAFETY: the name is a constant that ends in zero, and `through` is where the answer goes.
    check(unsafe { LookupPrivilegeValueW(null(), SE_CHANGE_NOTIFY_NAME, &raw mut through) })?;
    let mut size = 0;
    // SAFETY: without a place for the answer, it only says how long that is.
    unsafe { GetTokenInformation(raw, TokenPrivileges, null_mut(), 0, &raw mut size) };
    // In words of 64 bits, for the alignment of the structure.
    let mut place = vec![0_u64; (size as usize).div_ceil(8).max(1)];
    // SAFETY: `place` has at least `size` bytes, and starts with a count followed by as many
    // privileges, which Windows has written.
    unsafe {
        check(GetTokenInformation(
            raw,
            TokenPrivileges,
            place.as_mut_ptr().cast(),
            size,
            &raw mut size,
        ))?;
        let all: *mut TOKEN_PRIVILEGES = place.as_mut_ptr().cast();
        let first = (&raw mut (*all).Privileges).cast::<windows_sys::Win32::Security::LUID_AND_ATTRIBUTES>();
        for i in 0..(*all).PrivilegeCount as usize {
            let one = &mut *first.add(i);
            if (one.Luid.LowPart, one.Luid.HighPart) != (through.LowPart, through.HighPart) {
                one.Attributes = SE_PRIVILEGE_REMOVED;
            }
        }
        check(AdjustTokenPrivileges(raw, 0, all, 0, null_mut(), null_mut()))?;
    }
    if write {
        return Ok(());
    }
    // Longer than any of these (`SECURITY_MAX_SID_SIZE` is 68).
    let mut sid = [0_u32; 17];
    let mut size = size_of_val(&sid) as u32;
    // SAFETY: `sid` has `size` bytes, and is alive while the token reads it.
    unsafe {
        check(CreateWellKnownSid(
            WinLowLabelSid,
            null_mut(),
            sid.as_mut_ptr().cast(),
            &raw mut size,
        ))?;
        const SE_GROUP_INTEGRITY: u32 = 0x20;
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: sid.as_mut_ptr().cast(),
                Attributes: SE_GROUP_INTEGRITY,
            },
        };
        check(SetTokenInformation(
            raw,
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size_of_val(&label) as u32 + size,
        ))
    }
}

/// Lets a program that was started stopped go on.
fn resume(process: u32) -> io::Result<()> {
    // SAFETY: it only takes numbers.
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if list == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let list = owned(list)?;
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    let mut resumed = false;
    // SAFETY: the list is open and `entry` says its size.
    let mut more = unsafe { Thread32First(list.as_raw_handle(), &raw mut entry) };
    while more != 0 {
        if entry.th32OwnerProcessID == process {
            // SAFETY: it only takes numbers; the handle is closed by its owner.
            let thread = owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) })?;
            // SAFETY: the thread is open.
            if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            resumed = true;
        }
        // SAFETY: as the first one.
        more = unsafe { Thread32Next(list.as_raw_handle(), &raw mut entry) };
    }
    if resumed {
        Ok(())
    } else {
        Err(io::Error::other("it has no thread"))
    }
}

/// Lets programs without permission to write change what is inside `folder`.
pub fn writable(folder: &Path) -> io::Result<()> {
    // Low integrity, also for what is made inside; what is lower cannot write.
    let text: Vec<u16> = "S:(ML;OICI;NW;;;LW)\0".encode_utf16().collect();
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: the texts end in zero. `descriptor` is freed once, after its last use, and the
    // list it has inside is not kept.
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor,
            null_mut(),
        ))?;
        let (mut present, mut default) = (0, 0);
        let mut list: *mut ACL = null_mut();
        let got = check(GetSecurityDescriptorSacl(
            descriptor,
            &raw mut present,
            &raw mut list,
            &raw mut default,
        ));
        let done = got.and_then(|()| {
            match SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                LABEL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                null(),
                list,
            ) {
                0 => Ok(()),
                code => Err(io::Error::from_raw_os_error(code as i32)),
            }
        });
        LocalFree(descriptor.cast::<c_void>());
        done
    }
}

fn check(answer: i32) -> io::Result<()> {
    if answer == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: it was just opened, and nobody else closes it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}
