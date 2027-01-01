//! What is not the same on each system that `nomi` runs on: where a user's
//! files are and what links to a directory. The rest of the command is written
//! once over these.
//!
//! Where each editor has its files is beside this, in `editor/places.rs`.

use std::path::PathBuf;

use nomi_cache::set;

/// Makes the second path a link to the directory that the first one is.
#[cfg(unix)]
pub use std::os::unix::fs::symlink as link_directory;
#[cfg(windows)]
pub use std::os::windows::fs::symlink_dir as link_directory;

/// Whether every user may make a link. Windows asks for a privilege.
pub const ANYONE_LINKS: bool = cfg!(unix);

/// The home directory of the user. Windows has it in `USERPROFILE`, and a shell
/// of Unix there in `HOME`.
pub fn home() -> Option<PathBuf> {
    let set = ["HOME", "USERPROFILE"].into_iter().find_map(set);
    set.map(PathBuf::from)
}
