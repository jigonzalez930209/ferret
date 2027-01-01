//! Confines a program on Windows before it runs its first instruction.
//!
//! It is started stopped, put in a job (a memory limit, whether it may start others, and all
//! of them end with Ferret), left without privileges but the one everybody has, and with low integrity, so that it cannot
//! change the files of the user, and only then it goes on. On other systems only what is said between processes is left.

pub mod menu_wire;

#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod drives;
#[cfg(windows)]
pub mod shell_menu;

#[cfg(windows)]
mod jail;
#[cfg(windows)]
pub use jail::*;
