//! A folder of a cloud that is not there, made as OneDrive makes its own (Cloud Files of
//! Windows): its files are known and not on this computer. For the trials of the CI.
//!
//!     cargo run -p ferret-confine --example fake_cloud -- make <folder>
//!     cargo run -p ferret-confine --example fake_cloud -- remove <folder>

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let done = match args.as_slice() {
        [what, folder] if what == "make" => cloud::make(folder.as_ref()),
        [what, folder] if what == "remove" => cloud::remove(folder.as_ref()),
        _ => Err("make <folder> or remove <folder>".to_owned()),
    };
    match done {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod cloud {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Storage::CloudFilters::{
        CF_CREATE_FLAG_NONE, CF_HARDLINK_POLICY_NONE, CF_HYDRATION_POLICY, CF_HYDRATION_POLICY_FULL,
        CF_HYDRATION_POLICY_MODIFIER_NONE, CF_INSYNC_POLICY_NONE, CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC,
        CF_PLACEHOLDER_CREATE_INFO, CF_PLACEHOLDER_MANAGEMENT_POLICY_DEFAULT, CF_POPULATION_POLICY,
        CF_POPULATION_POLICY_ALWAYS_FULL, CF_POPULATION_POLICY_MODIFIER_NONE, CF_REGISTER_FLAG_NONE, CF_SYNC_POLICIES,
        CF_SYNC_REGISTRATION, CfCreatePlaceholders, CfRegisterSyncRoot, CfUnregisterSyncRoot,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;

    fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain(Some(0)).collect()
    }

    fn check(what: &str, result: i32) -> Result<(), String> {
        if result < 0 {
            return Err(format!("{what}: {result:#010x}"));
        }
        Ok(())
    }

    fn size_of_u32<T>() -> u32 {
        u32::try_from(size_of::<T>()).unwrap_or(0)
    }

    pub fn make(folder: &Path) -> Result<(), String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let root = wide(folder);
        let (name, version) = (wide("Ferret trial"), wide("1"));
        let registration = CF_SYNC_REGISTRATION {
            StructSize: size_of_u32::<CF_SYNC_REGISTRATION>(),
            ProviderName: name.as_ptr(),
            ProviderVersion: version.as_ptr(),
            ..Default::default()
        };
        let policies = CF_SYNC_POLICIES {
            StructSize: size_of_u32::<CF_SYNC_POLICIES>(),
            Hydration: CF_HYDRATION_POLICY {
                Primary: CF_HYDRATION_POLICY_FULL,
                Modifier: CF_HYDRATION_POLICY_MODIFIER_NONE,
            },
            Population: CF_POPULATION_POLICY {
                Primary: CF_POPULATION_POLICY_ALWAYS_FULL,
                Modifier: CF_POPULATION_POLICY_MODIFIER_NONE,
            },
            InSync: CF_INSYNC_POLICY_NONE,
            HardLink: CF_HARDLINK_POLICY_NONE,
            PlaceholderManagement: CF_PLACEHOLDER_MANAGEMENT_POLICY_DEFAULT,
        };
        // SAFETY: the names end in zero and everything lives over the call.
        check("register", unsafe {
            CfRegisterSyncRoot(
                root.as_ptr(),
                &raw const registration,
                &raw const policies,
                CF_REGISTER_FLAG_NONE,
            )
        })?;
        for file in ["online.txt", "report.txt"] {
            let file_name = wide(file);
            let mut info = CF_PLACEHOLDER_CREATE_INFO {
                RelativeFileName: file_name.as_ptr(),
                FileIdentity: file_name.as_ptr().cast(),
                FileIdentityLength: u32::try_from(file_name.len() * 2).unwrap_or(0),
                Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC,
                ..Default::default()
            };
            info.FsMetadata.BasicInfo.FileAttributes = FILE_ATTRIBUTE_NORMAL;
            info.FsMetadata.FileSize = 1000;
            let mut made = 0;
            // SAFETY: one description, whose names live over the call.
            check(file, unsafe {
                CfCreatePlaceholders(root.as_ptr(), &raw mut info, 1, CF_CREATE_FLAG_NONE, &raw mut made)
            })?;
        }
        Ok(())
    }

    pub fn remove(folder: &Path) -> Result<(), String> {
        let root = wide(folder);
        // SAFETY: the name ends in zero.
        check("unregister", unsafe { CfUnregisterSyncRoot(root.as_ptr()) })?;
        std::fs::remove_dir_all(folder).map_err(|e| e.to_string())
    }
}
