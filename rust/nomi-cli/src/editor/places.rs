//! Where each editor reads its files on each system, and what is there of
//! Nomi's support.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nomi_host::{os, words};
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

/// Where an editor has its files for a user.
struct Place {
    /// The variables that name the directory that it is in. The first that is
    /// set does.
    variables: &'static [&'static str],
    /// The directory below the user's home that it is in when none is set. With
    /// None, one of them has to be.
    otherwise: Option<&'static str>,
    /// The path from there.
    path: &'static str,
}

/// What a variable is set to, if it is.
type Variables<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

impl Place {
    fn find(&self, set: Variables) -> Result<PathBuf, String> {
        if let Some(dir) = self.variables.iter().find_map(|x| set(x)) {
            return Ok(joined(&dir, self.path));
        }
        let Some(otherwise) = self.otherwise else {
            let last = self.variables.last().unwrap_or(&"");
            return Err(format!(
                "{last} is not set, so the editor's directory is unknown"
            ));
        };
        let home = set("HOME").ok_or("$HOME is not defined")?;
        Ok(joined(&joined(&home, otherwise), self.path))
    }

    fn here(&self) -> Result<PathBuf, String> {
        self.find(&|name| nomi_cache::set(name).map(PathBuf::from))
    }
}

/// Helix's configuration.
fn helix_on(system: &str) -> Place {
    let (variables, otherwise): (&[_], _) = match system {
        "windows" => (&["APPDATA"], None),
        _ => (&["XDG_CONFIG_HOME"], Some(".config")),
    };
    Place {
        variables,
        otherwise,
        path: "helix",
    }
}

/// The package that Neovim loads when it starts, in its data.
fn nvim_on(system: &str) -> Place {
    match system {
        "windows" => Place {
            variables: &["XDG_DATA_HOME", "LOCALAPPDATA"],
            otherwise: None,
            path: "nvim-data/site/pack/nomi/start/nomi",
        },
        _ => Place {
            variables: &["XDG_DATA_HOME"],
            otherwise: Some(".local/share"),
            path: "nvim/site/pack/nomi/start/nomi",
        },
    }
}

/// The extension of this name among those that Zed installed, in its data
/// (`paths::data_dir` of its source).
fn zed_on(system: &str) -> Place {
    match system {
        "darwin" => Place {
            variables: &[],
            otherwise: Some("Library/Application Support"),
            path: "Zed/extensions/installed/nomi",
        },
        "windows" => Place {
            variables: &["LOCALAPPDATA"],
            otherwise: None,
            path: "Zed/extensions/installed/nomi",
        },
        _ => Place {
            variables: &["FLATPAK_XDG_DATA_HOME", "XDG_DATA_HOME"],
            otherwise: Some(".local/share"),
            path: "zed/extensions/installed/nomi",
        },
    }
}

pub fn helix() -> Result<PathBuf, String> {
    helix_on(os()).here()
}

pub fn nvim() -> Result<PathBuf, String> {
    nvim_on(os()).here()
}

pub fn zed() -> Result<PathBuf, String> {
    zed_on(os()).here()
}

/// What Helix calls the parser that it builds.
pub const HELIX_PARSER: &str = if cfg!(windows) { "nomi.dll" } else { "nomi.so" };

#[cfg(test)]
mod tests {
    use super::*;

    /// The place of each editor on `system`, where these variables are set, with
    /// `/` between names on each.
    fn places(system: &str, variables: &[(&str, &str)]) -> [Result<String, String>; 3] {
        let set = |name: &str| {
            let found = variables.iter().find(|x| x.0 == name);
            found.map(|x| PathBuf::from(x.1))
        };
        [helix_on(system), nvim_on(system), zed_on(system)].map(|x| {
            let names = x.find(&set)?;
            Ok(names.display().to_string().replace('\\', "/"))
        })
    }

    #[test]
    fn each_system_has_its_places() {
        const HOME: (&str, &str) = ("HOME", "/h");
        const XDG: [(&str, &str); 2] = [("XDG_CONFIG_HOME", "/c"), ("XDG_DATA_HOME", "/d")];
        const APP: [(&str, &str); 2] = [("APPDATA", "/r"), ("LOCALAPPDATA", "/l")];
        const PACKAGE: &str = "site/pack/nomi/start/nomi";
        const EXTENSION: &str = "extensions/installed/nomi";
        let mac = "/h/Library/Application Support/Zed";
        for (system, set, helix, nvim, zed) in [
            (
                "linux",
                vec![HOME],
                "/h/.config/helix",
                "/h/.local/share/nvim",
                "/h/.local/share/zed",
            ),
            (
                "linux",
                [&[HOME], &XDG[..]].concat(),
                "/c/helix",
                "/d/nvim",
                "/d/zed",
            ),
            (
                "linux",
                vec![HOME, XDG[1], ("FLATPAK_XDG_DATA_HOME", "/f")],
                "/h/.config/helix",
                "/d/nvim",
                "/f/zed",
            ),
            (
                "darwin",
                vec![HOME],
                "/h/.config/helix",
                "/h/.local/share/nvim",
                mac,
            ),
            (
                "darwin",
                [&[HOME], &XDG[..]].concat(),
                "/c/helix",
                "/d/nvim",
                mac,
            ),
            (
                "windows",
                [&[HOME], &APP[..]].concat(),
                "/r/helix",
                "/l/nvim-data",
                "/l/Zed",
            ),
            (
                "windows",
                [&APP[..], &XDG[..]].concat(),
                "/r/helix",
                "/d/nvim-data",
                "/l/Zed",
            ),
        ] {
            let want = [
                helix.to_string(),
                format!("{nvim}/{PACKAGE}"),
                format!("{zed}/{EXTENSION}"),
            ];
            assert_eq!(places(system, &set), want.map(Ok), "{system} {set:?}");
        }
    }

    #[test]
    fn a_place_that_is_not_known_is_an_error() {
        let home = || Err("$HOME is not defined".to_string());
        assert_eq!(places("darwin", &[]), [home(), home(), home()]);
        let unset = ["APPDATA", "LOCALAPPDATA", "LOCALAPPDATA"];
        let unset = unset.map(|x| {
            Err(format!(
                "{x} is not set, so the editor's directory is unknown"
            ))
        });
        assert_eq!(places("windows", &[("HOME", "/h")]), unset);
    }
}
