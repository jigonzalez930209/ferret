//! Helpers shared by the examples.
use std::path::PathBuf;

/// The first command-line argument as a path, or `default`.
pub fn arg_path(n: usize, default: &str) -> PathBuf {
    std::env::args_os()
        .nth(n)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

/// Prints an error and exits with status 1.
pub fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("error: {message}");
    std::process::exit(1)
}
