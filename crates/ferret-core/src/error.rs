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
    #[error("cannot move to trash: {0}")]
    Trash(String),
    #[error("cancelled")]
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
        K::PermissionDenied => "Access denied",
        K::NotFound => "Not found: the file or folder does not exist",
        K::AlreadyExists => "An item with that name already exists",
        K::DirectoryNotEmpty => "The folder is not empty",
        K::StorageFull => "The disk is full",
        K::ReadOnlyFilesystem => "The disk is read-only",
        K::TimedOut => "The operation timed out",
        K::InvalidInput | K::InvalidData => "Invalid name or data",
        K::NotADirectory => "That is not a folder",
        K::IsADirectory => "That is a folder",
        _ => match e.raw_os_error() {
            Some(32) => "The file is in use by another program",
            Some(5) => "Access denied",
            Some(2 | 3) => "Not found: the file or folder does not exist",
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
