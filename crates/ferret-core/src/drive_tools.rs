//! Another name for a USB stick or a card, and formatting it. Only for drives that can be
//! taken out: that is looked at here, and again just before touching it. It is the system
//! who does it: UDisks on Linux, and its own window on Windows.
use crate::i18n::tr;
use crate::trf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileSystem {
    #[default]
    ExFat,
    Fat32,
    Ntfs,
    Ext4,
}

impl FileSystem {
    pub const ALL: [Self; 4] = [Self::ExFat, Self::Fat32, Self::Ntfs, Self::Ext4];

    /// As the system calls it.
    pub fn id(self) -> &'static str {
        match self {
            Self::ExFat => "exfat",
            Self::Fat32 => "vfat",
            Self::Ntfs => "ntfs",
            Self::Ext4 => "ext4",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ExFat => "exFAT",
            Self::Fat32 => "FAT32",
            Self::Ntfs => "NTFS",
            Self::Ext4 => "ext4",
        }
    }

    /// What it is good for.
    pub fn about(self) -> &'static str {
        match self {
            Self::ExFat => tr("For Windows, macOS, Linux, cameras and televisions. The usual choice."),
            Self::Fat32 => tr("For old devices. No file can be larger than 4 GB."),
            Self::Ntfs => tr("For Windows."),
            Self::Ext4 => tr("Only for Linux, with its permissions."),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.to_ascii_lowercase().as_str() {
            "fat32" | "fat" | "fat16" | "msdos" => Some(Self::Fat32),
            "ntfs3" => Some(Self::Ntfs),
            id => Self::ALL.into_iter().find(|f| f.id() == id),
        }
    }

    /// The longest name, in what it counts.
    fn longest(self) -> usize {
        match self {
            Self::ExFat | Self::Fat32 => 11,
            Self::Ntfs => 32,
            Self::Ext4 => 16,
        }
    }

    /// Why a drive like this cannot have this name.
    pub fn name_problem(self, label: &str) -> Option<String> {
        let length = match self {
            Self::Ext4 => label.len(),
            _ => label.encode_utf16().count(),
        };
        if length > self.longest() {
            return Some(trf!(
                "At most {n} characters with {fs}",
                n = self.longest(),
                fs = self.name()
            ));
        }
        let odd = |c: char| c.is_control() || r#"*?/\|,;:+=[]<>."#.contains(c) || c == '"';
        let plain = |c: char| c.is_ascii();
        match self {
            Self::Fat32 if !label.chars().all(plain) => Some(tr("Without accents nor symbols with FAT32").into()),
            Self::Ext4 => label
                .chars()
                .any(char::is_control)
                .then(|| tr("That name is not valid").into()),
            _ if label.chars().any(odd) => Some(tr("Without any of these: * ? / \\ | , ; : + = [ ] < > . \"").into()),
            _ => None,
        }
    }
}

/// A drive that can be renamed and formatted, as the user saw it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// `/dev/sdb1`, or `E:\`.
    pub device: String,
    /// Its maker and model.
    pub model: String,
    pub serial: String,
    pub label: String,
    pub uuid: String,
    /// What it has now, as the system calls it.
    pub fs_type: String,
    pub size: u64,
}

/// Which drives can be asked for at all, before looking at them well.
pub fn offered(volume: &crate::places::Volume) -> bool {
    cfg!(any(target_os = "linux", windows))
        && volume.is_removable
        && volume.kind == crate::places::DriveKind::Usb
        && volume.device.is_some() | cfg!(windows)
}

/// The system formats with its own window, which asks for everything.
pub const OWN_WINDOW: bool = cfg!(windows);

#[cfg(target_os = "linux")]
pub use linux::{can_format, format, rename, target};
#[cfg(windows)]
pub use windows::{can_format, format, rename, target};

/// Where Ferret does not do it.
#[cfg(not(any(target_os = "linux", windows)))]
mod other {
    use super::{FileSystem, Target};
    use crate::places::Volume;

    fn no<T>() -> Result<T, String> {
        Err(crate::i18n::tr("Use the disk tool of the system").into())
    }
    pub fn target(_: &Volume) -> Result<Target, String> {
        no()
    }
    pub fn can_format() -> Vec<FileSystem> {
        Vec::new()
    }
    pub fn rename(_: &Target, _: &str) -> Result<(), String> {
        no()
    }
    pub fn format(_: &Target, _: FileSystem, _: &str) -> Result<bool, String> {
        no()
    }
}
#[cfg(not(any(target_os = "linux", windows)))]
pub use other::{can_format, format, rename, target};

fn changed() -> String {
    tr("It is not the same drive as before. Nothing was done.").to_owned()
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    use super::{FileSystem, Target, changed};
    use crate::i18n::tr;
    use crate::places::Volume;

    fn look(root: &Path) -> Result<Target, String> {
        if !ferret_confine::drives::is_removable(root) {
            return Err(tr("Only USB sticks and cards can be changed here.").into());
        }
        let mut disks = sysinfo::Disks::new_with_refreshed_list().map_err(|e| e.to_string())?;
        let disk = disks.iter_mut().find(|d| d.mount_point() == root);
        let disk = disk.ok_or_else(|| tr("That drive is not there any more").to_owned())?;
        Ok(Target {
            device: root.to_string_lossy().into_owned(),
            label: disk.name().to_string_lossy().into_owned(),
            fs_type: disk.file_system().to_string_lossy().to_ascii_lowercase(),
            size: disk.total_space(),
            ..Target::default()
        })
    }

    pub fn target(volume: &Volume) -> Result<Target, String> {
        look(&volume.mount)
    }

    /// Its own window has them.
    pub fn can_format() -> Vec<FileSystem> {
        Vec::new()
    }

    pub fn rename(seen: &Target, label: &str) -> Result<(), String> {
        let root = Path::new(&seen.device);
        if look(root)? != *seen {
            return Err(changed());
        }
        ferret_confine::drives::set_label(root, label).map_err(|e| e.to_string())
    }

    /// Whether the user went on with it.
    pub fn format(seen: &Target, _: FileSystem, _: &str) -> Result<bool, String> {
        let root = Path::new(&seen.device);
        if look(root)? != *seen {
            return Err(changed());
        }
        ferret_confine::drives::format_window(root).map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::time::Duration;

    use zbus::{OwnedObjectPath, OwnedVariant, Variant};

    use super::{FileSystem, Target, changed};
    use crate::dbus::{At, Bus, Line, Objects, Options, Properties, Refused};
    use crate::i18n::tr;
    use crate::places::Volume;
    use crate::trf;

    const SERVICE: &str = "org.freedesktop.UDisks2";
    const BLOCK: &str = "org.freedesktop.UDisks2.Block";
    const FILES: &str = "org.freedesktop.UDisks2.Filesystem";
    const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
    const TABLE: &str = "org.freedesktop.UDisks2.PartitionTable";
    const SWAP: &str = "org.freedesktop.UDisks2.Swapspace";
    const MANAGER: &str = "org.freedesktop.UDisks2.Manager";
    const LONG: Duration = Duration::from_secs(900);

    fn at<'a>(path: &'a str, interface: &'a str) -> At<'a> {
        At {
            service: SERVICE,
            path,
            interface,
        }
    }

    fn get<T: TryFrom<OwnedVariant>>(of: &Properties, key: &str) -> Option<T> {
        T::try_from(of.get(key)?.try_clone().ok()?).ok()
    }

    fn text(of: &Properties, key: &str) -> String {
        get(of, key).unwrap_or_default()
    }

    /// Paths come as bytes that end in zero.
    fn path(bytes: &[u8]) -> String {
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    fn mounts(of: &Properties) -> Vec<String> {
        let points: Vec<Vec<u8>> = get(of, "MountPoints").unwrap_or_default();
        points.iter().map(|p| path(p)).collect()
    }

    fn said(e: Refused) -> String {
        if e.name.contains("NotAuthorized") {
            return tr("The system did not allow it").into();
        }
        if e.name.ends_with("DeviceBusy") {
            return tr("It is in use. Close what is open from it and try again.").into();
        }
        e.to_string()
    }

    /// A drive that can be changed: its object, where it is mounted and what it is.
    #[derive(Debug)]
    pub(super) struct Found {
        pub object: OwnedObjectPath,
        pub mounts: Vec<String>,
        pub target: Target,
    }

    /// Looks for `device`, and refuses all that is not a drive to take out.
    pub(super) fn find(objects: &Objects, device: &str) -> Result<Found, String> {
        let only = || tr("Only USB sticks and cards can be changed here.").to_owned();
        let named = |block: &Properties| get::<Vec<u8>>(block, "Device").is_some_and(|d| path(&d) == device);
        let mut all = objects.iter().filter_map(|(o, i)| Some((o, i, i.get(BLOCK)?)));
        let found = all.find(|(_, _, block)| named(block));
        let (object, interfaces, block) = found.ok_or_else(|| tr("That drive is not there any more").to_owned())?;
        // One of the computer, or a layer over others, which has no drive.
        let drive_path: OwnedObjectPath = get(block, "Drive").ok_or_else(only)?;
        let drive = objects.get(&drive_path).and_then(|i| i.get(DRIVE)).ok_or_else(only)?;
        let bus = text(drive, "ConnectionBus");
        let outside = matches!(bus.as_str(), "usb" | "sdio") || get(drive, "MediaRemovable") == Some(true);
        if get(block, "HintSystem") != Some(false) || !outside {
            return Err(only());
        }
        // The system can be running from a USB stick.
        for other in objects.values() {
            let same = other.get(BLOCK).and_then(|b| get::<OwnedObjectPath>(b, "Drive"));
            if same.as_ref() != Some(&drive_path) {
                continue;
            }
            let swap = other.get(SWAP).and_then(|s| get(s, "Active")) == Some(true);
            let points = other.get(FILES).map(mounts).unwrap_or_default();
            if swap || points.iter().any(|p| of_the_system(p)) {
                return Err(tr("This computer is running from that drive.").into());
            }
        }
        if get(block, "ReadOnly") == Some(true) {
            return Err(tr("That drive is protected against changes. Look for a small switch on it.").into());
        }
        if interfaces.contains_key(TABLE) {
            return Err(tr("That drive has several parts. Use the disk tool of the system.").into());
        }
        let model = format!("{} {}", text(drive, "Vendor"), text(drive, "Model"));
        Ok(Found {
            object: object.clone(),
            mounts: interfaces.get(FILES).map(mounts).unwrap_or_default(),
            target: Target {
                device: device.to_owned(),
                model: model.trim().to_owned(),
                serial: text(drive, "Serial"),
                label: text(block, "IdLabel"),
                uuid: text(block, "IdUUID"),
                fs_type: text(block, "IdType"),
                size: get(block, "Size").unwrap_or(0),
            },
        })
    }

    /// Drives to take out are mounted in the folders for them.
    fn of_the_system(mount: &str) -> bool {
        let mount = Path::new(mount);
        !["/media", "/run/media", "/mnt"].iter().any(|p| mount.starts_with(p))
    }

    fn look(line: &Line, device: &str) -> Result<Found, String> {
        let objects = line.objects(SERVICE, "/org/freedesktop/UDisks2").map_err(said)?;
        find(&objects, device)
    }

    pub fn target(volume: &Volume) -> Result<Target, String> {
        let line = Line::open(Bus::System).map_err(said)?;
        Ok(look(&line, volume.device.as_deref().unwrap_or_default())?.target)
    }

    /// Those that this computer has the tools for.
    pub fn can_format() -> Vec<FileSystem> {
        let Ok(line) = Line::open(Bus::System) else {
            return Vec::new();
        };
        let at = at("/org/freedesktop/UDisks2/Manager", MANAGER);
        let can = |f: &FileSystem| {
            let answer: Result<(bool, String), _> = line.call(at, "CanFormat", &(f.id(),), Duration::from_secs(5));
            answer.is_ok_and(|a| a.0)
        };
        FileSystem::ALL.into_iter().filter(can).collect()
    }

    /// The drive that the user saw, not mounted.
    fn take(line: &Line, seen: &Target) -> Result<Found, String> {
        let found = look(line, &seen.device)?;
        if found.target != *seen {
            return Err(changed());
        }
        if !found.mounts.is_empty() {
            unmount(line, &found.object)?;
        }
        Ok(found)
    }

    pub(super) fn unmount(line: &Line, object: &str) -> Result<(), String> {
        line.call::<_, ()>(
            at(object, FILES),
            "Unmount",
            &(Options::new(),),
            Duration::from_secs(120),
        )
        .map_err(said)
    }

    pub(super) fn rename_at(line: &Line, object: &str, label: &str) -> Result<(), String> {
        line.call::<_, ()>(
            at(object, FILES),
            "SetLabel",
            &(label, Options::new()),
            Duration::from_secs(120),
        )
        .map_err(said)
    }

    pub(super) fn format_at(line: &Line, object: &str, to: FileSystem, label: &str) -> Result<(), String> {
        let mut options = Options::from([("update-partition-type", Variant::from(true))]);
        if !label.is_empty() {
            options.insert("label", Variant::from(label));
        }
        if to == FileSystem::Ext4 {
            // If not, only the administrator could write in it.
            options.insert("take-ownership", Variant::from(true));
        }
        line.call::<_, ()>(at(object, BLOCK), "Format", &(to.id(), options), LONG)
            .map_err(said)
    }

    fn mount_again(seen: &Target) {
        if let Err(e) = crate::platform::mount_device(&seen.device) {
            log::warn!("{} was not mounted again: {e}", seen.device);
        }
    }

    pub fn rename(seen: &Target, label: &str) -> Result<(), String> {
        if let Some(why) = FileSystem::from_id(&seen.fs_type).and_then(|f| f.name_problem(label)) {
            return Err(why);
        }
        let line = Line::open(Bus::System).map_err(said)?;
        let found = take(&line, seen)?;
        let done = rename_at(&line, &found.object, label);
        if !found.mounts.is_empty() {
            mount_again(seen);
        }
        done
    }

    /// Deletes all that is in the drive.
    pub fn format(seen: &Target, to: FileSystem, label: &str) -> Result<bool, String> {
        if let Some(why) = to.name_problem(label) {
            return Err(why);
        }
        let line = Line::open(Bus::System).map_err(said)?;
        let found = take(&line, seen)?;
        let done = format_at(&line, &found.object, to, label);
        mount_again(seen);
        done.map_err(|e| trf!("The drive was not formatted: {e}", e = e))?;
        Ok(true)
    }

    #[cfg(test)]
    mod tests {
        #![allow(clippy::unwrap_used)]
        use std::collections::HashMap;

        use super::*;

        fn one(properties: Vec<(&str, Variant<'static>)>) -> Properties {
            let pairs = properties.into_iter();
            pairs
                .map(|(k, v)| (k.to_owned(), v.try_into_owned().unwrap()))
                .collect()
        }

        fn object(path: &str) -> OwnedObjectPath {
            OwnedObjectPath::try_from(path.to_owned()).unwrap()
        }

        /// A computer with a drive in `bus`, and what the test changes in it.
        fn computer(bus: &'static str, system: bool, mount: &str, more: &[&str]) -> Objects {
            let point = [mount.as_bytes(), b"\0"].concat();
            let block = one(vec![
                ("Device", Variant::from(b"/dev/sdx1\0".to_vec())),
                ("Drive", Variant::from(object("/d/kingston"))),
                ("HintSystem", Variant::from(system)),
                ("ReadOnly", Variant::from(false)),
                ("IdLabel", Variant::from("KIWI")),
                ("Size", Variant::from(32u64)),
            ]);
            let mut interfaces = HashMap::from([
                (BLOCK.to_owned(), block),
                (FILES.to_owned(), one(vec![("MountPoints", Variant::from(vec![point]))])),
            ]);
            for i in more {
                interfaces.insert((*i).to_owned(), one(vec![("Active", Variant::from(true))]));
            }
            let drive = one(vec![
                ("ConnectionBus", Variant::from(bus)),
                ("MediaRemovable", Variant::from(false)),
                ("Model", Variant::from("DataTraveler")),
                ("Vendor", Variant::from("Kingston")),
            ]);
            HashMap::from([
                (object("/b/sdx1"), interfaces),
                (object("/d/kingston"), HashMap::from([(DRIVE.to_owned(), drive)])),
            ])
        }

        #[test]
        fn only_what_can_be_taken_out_is_touched() {
            let stick = find(&computer("usb", false, "/run/media/ana/KIWI", &[]), "/dev/sdx1").unwrap();
            assert_eq!(stick.target.model, "Kingston DataTraveler");
            assert_eq!((stick.target.label.as_str(), stick.target.size), ("KIWI", 32));
            assert_eq!(stick.mounts, ["/run/media/ana/KIWI"]);
            for (why, objects) in [
                ("a disk inside", computer("", false, "/mnt/data", &[])),
                ("a disk of the system", computer("usb", true, "/mnt/data", &[])),
                ("the root in a USB disk", computer("usb", false, "/", &[])),
                ("the home in a USB disk", computer("usb", false, "/home", &[])),
                ("its memory is there", computer("usb", false, "/mnt/x", &[SWAP])),
                ("a whole disk with parts", computer("usb", false, "/mnt/x", &[TABLE])),
            ] {
                assert!(find(&objects, "/dev/sdx1").is_err(), "{why}");
            }
            let objects = computer("usb", false, "/mnt/x", &[]);
            assert!(find(&objects, "/dev/sda1").is_err());
            // A layer over others, as one that is encrypted, has no drive.
            let mut layer = computer("usb", false, "/mnt/x", &[]);
            layer.remove(&object("/d/kingston"));
            assert!(find(&layer, "/dev/sdx1").is_err());
        }

        /// With a file as a drive: `FERRET_TEST_LOOP=/dev/loop9`, made with `udisksctl loop-setup`.
        /// Everything in it is deleted.
        #[test]
        #[ignore = "formats the device of FERRET_TEST_LOOP"]
        fn the_system_formats_and_renames() {
            let device = std::env::var("FERRET_TEST_LOOP").unwrap();
            assert!(device.starts_with("/dev/loop"));
            let object = format!("/org/freedesktop/UDisks2/block_devices/{}", &device[5..]);
            let line = Line::open(Bus::System).unwrap();
            let label = || {
                let objects = line.objects(SERVICE, "/org/freedesktop/UDisks2").unwrap();
                let block = &objects[&super::tests::object(&object)][BLOCK];
                (text(block, "IdType"), text(block, "IdLabel"))
            };
            // A drive of this kind is never offered.
            let objects = line.objects(SERVICE, "/org/freedesktop/UDisks2").unwrap();
            assert!(find(&objects, &device).is_err());
            for to in can_format() {
                format_at(&line, &object, to, "KIWI").unwrap();
                assert_eq!(label(), (to.id().to_owned(), "KIWI".to_owned()));
                rename_at(&line, &object, "PERA").unwrap();
                assert_eq!(label().1, "PERA", "{to:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_each_kind_takes() {
        assert_eq!(FileSystem::ExFat.name_problem("Fotos ñ"), None);
        assert!(FileSystem::Fat32.name_problem("Fotos ñ").is_some());
        for fs in [FileSystem::ExFat, FileSystem::Fat32] {
            assert!(fs.name_problem("twelve chars").is_some() && fs.name_problem("a/b").is_some());
            assert_eq!(fs.name_problem("MY STICK"), None);
        }
        assert_eq!(FileSystem::Ext4.name_problem("a.b/c"), None);
        assert_eq!(FileSystem::from_id("VFAT"), Some(FileSystem::Fat32));
        assert_eq!(FileSystem::from_id("NTFS"), Some(FileSystem::Ntfs));
    }
}
