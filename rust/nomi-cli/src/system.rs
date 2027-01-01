//! What is not the same on each system that `nomi` runs on: where a user's
//! files are, which file a command is, and what links to a directory. The rest
//! of the command is written once over these.
//!
//! Where each editor has its files is beside this, in `editor/places.rs`.

use std::path::{Path, PathBuf};

use nomi_cache::set;
use nomi_compile::command::on_path;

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

/// The file on PATH that the command `name` is.
pub fn command(name: &str) -> Option<PathBuf> {
    let mut files = files_of(name).into_iter();
    let found = files.find_map(|x| on_path(Path::new(&x)));
    found.filter(|x| x.is_absolute())
}

#[cfg(unix)]
fn files_of(name: &str) -> Vec<String> {
    vec![name.to_string()]
}

/// Windows runs a file by the end of its name, and `PATHEXT` has the ends of
/// those that it runs. A name with no end is no command: beside `code.cmd` there
/// is a `code` for the shells of Unix.
#[cfg(windows)]
fn files_of(name: &str) -> Vec<String> {
    let ends = std::env::var("PATHEXT").unwrap_or_default().to_lowercase();
    let mut ends: Vec<&str> = ends.split(';').filter(|x| x.starts_with('.')).collect();
    if ends.is_empty() {
        ends = vec![".com", ".exe", ".bat", ".cmd"];
    }
    let whole = Path::new(name).extension().map(|_| name.to_string());
    let more = ends.into_iter().map(|x| format!("{name}{x}"));
    whole.into_iter().chain(more).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_a_file_that_windows_runs() {
        let files = files_of("code");
        assert!(files.contains(&"code.cmd".to_string()), "{files:?}");
        assert!(!files.contains(&"code".to_string()), "{files:?}");
        assert_eq!(files_of("cl.exe")[0], "cl.exe");
    }
}
