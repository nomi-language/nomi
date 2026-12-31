//! Where each editor reads its files, and what is there of Nomi's support.
//! This command builds on Unix only, so the places are Unix's.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nomi_host::words;
use nomi_project::files::joined;

/// The file that an install writes its version into.
pub const MARKER: &str = "nomi-version";

/// What an editor's directory holds of Nomi's support.
pub enum Holds {
    Nothing,
    /// What this version of `nomi` wrote.
    Version(String),
    /// Something that `nomi` did not write, and what it is.
    Other(String),
}

pub struct Found {
    /// The directory that is shown for the editor.
    pub dir: PathBuf,
    pub holds: Result<Holds, String>,
}

/// What the marker in `dir` says.
pub fn marker(dir: &Path) -> Result<Holds, String> {
    let text = read_if_there(&dir.join(MARKER))?;
    Ok(match text.trim() {
        "" => Holds::Nothing,
        version => Holds::Version(version.to_string()),
    })
}

/// The text of the file at `path`, or nothing when it is not there.
pub fn read_if_there(path: &Path) -> Result<String, String> {
    match std::fs::read(path) {
        Ok(text) => Ok(String::from_utf8_lossy(&text).into_owned()),
        Err(why) if why.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(why) => Err(format!("open {}: {}", path.display(), words(&why))),
    }
}

/// Whether something is at `path`, also a link to nothing.
pub fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn set(name: &str) -> Option<PathBuf> {
    let value = std::env::var_os(name).filter(|x| !x.is_empty());
    value.map(PathBuf::from)
}

fn home() -> Result<PathBuf, String> {
    set("HOME").ok_or("$HOME is not defined".to_string())
}

/// `path` below the directory that `variable` names, and else below
/// `otherwise` of the home directory.
fn under(variable: &str, otherwise: &str, path: &str) -> Result<PathBuf, String> {
    let dir = match set(variable) {
        Some(dir) => dir,
        None => joined(&home()?, otherwise),
    };
    Ok(joined(&dir, path))
}

pub fn helix() -> Result<PathBuf, String> {
    under("XDG_CONFIG_HOME", ".config", "helix")
}

/// The directory of the package that Neovim loads when it starts.
pub fn nvim() -> Result<PathBuf, String> {
    let package = "nvim/site/pack/nomi/start/nomi";
    under("XDG_DATA_HOME", ".local/share", package)
}

/// Where Zed has the extension of this name.
pub fn zed() -> Result<PathBuf, String> {
    let installed = "extensions/installed/nomi";
    if cfg!(target_os = "macos") {
        let data = joined(&home()?, "Library/Application Support/Zed");
        return Ok(data.join(installed));
    }
    let variable = match set("FLATPAK_XDG_DATA_HOME") {
        Some(_) => "FLATPAK_XDG_DATA_HOME",
        None => "XDG_DATA_HOME",
    };
    under(variable, ".local/share", &format!("zed/{installed}"))
}
