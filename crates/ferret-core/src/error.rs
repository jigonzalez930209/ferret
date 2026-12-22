use crate::i18n::tr;
use crate::trf;
use std::path::PathBuf;

/// Errors from file-system operations, always carrying the path involved.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {}", friendly_io(source))]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    Invalid(String),
    #[error("{}", trf!("cannot move to trash: {e}", e = _0))]
    Trash(String),
    #[error("{}", tr("cancelled"))]
    Cancelled,
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A plain-language reason for an I/O failure, without raw OS error codes.
pub fn friendly_io(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    let msg = match e.kind() {
        K::PermissionDenied => tr("Access denied"),
        K::NotFound => tr("Not found: the file or folder does not exist"),
        K::AlreadyExists => tr("An item with that name already exists"),
        K::DirectoryNotEmpty => tr("The folder is not empty"),
        K::StorageFull => tr("The disk is full"),
        K::ReadOnlyFilesystem => tr("The disk is read-only"),
        K::TimedOut => tr("The operation timed out"),
        K::InvalidInput | K::InvalidData => tr("Invalid name or data"),
        K::NotADirectory => tr("That is not a folder"),
        K::IsADirectory => tr("That is a folder"),
        _ => match e.raw_os_error() {
            Some(32) => tr("The file is in use by another program"),
            Some(5) => tr("Access denied"),
            Some(2 | 3) => tr("Not found: the file or folder does not exist"),
            _ => return strip_os_code(&e.to_string()),
        },
    };
    msg.to_owned()
}

fn strip_os_code(s: &str) -> String {
    match s.rfind(" (os error") {
        Some(i) => s[..i].to_owned(),
        None => s.to_owned(),
    }
}
