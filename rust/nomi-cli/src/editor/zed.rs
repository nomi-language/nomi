//! Zed, whose extension is in the directory where Zed keeps the ones that it
//! installed. A part of it is built with cargo for a release, so this command
//! holds none to install. It removes one that a release wrote.

use std::path::Path;

use super::places::{self, is_there, marker, Found, Holds, MARKER};
use super::plan::{Plan, Planned};

pub const NOTHING: &str =
    "not installed; this nomi carries no extension, `make install-zed` in a clone installs it";

const HOLDS_NONE: &str =
    "this nomi carries no Zed extension: only a release build does, since the extension's \
     WebAssembly is built with cargo.\nFrom a clone of the repository, `make install-zed` builds \
     and installs it.";

/// Who put the extension there.
enum Owner {
    Nobody,
    Nomi,
    /// "install dev extension" in Zed, which makes a link to this.
    Developer(String),
    /// Zed's registry, or a person.
    Other,
}

fn owner(dir: &Path) -> Owner {
    match dir.symlink_metadata() {
        Err(_) => Owner::Nobody,
        Ok(x) if x.is_symlink() => {
            let to = std::fs::read_link(dir).unwrap_or_default();
            Owner::Developer(to.display().to_string())
        }
        Ok(_) if is_there(&dir.join(MARKER)) => Owner::Nomi,
        Ok(_) => Owner::Other,
    }
}

pub fn find() -> Result<Found, String> {
    let dir = places::zed()?;
    let holds = match owner(&dir) {
        Owner::Developer(to) => Ok(Holds::Other(format!("a dev extension, linked to {to}"))),
        Owner::Other => Ok(Holds::Other(
            "not installed by nomi editor install".to_string(),
        )),
        Owner::Nobody | Owner::Nomi => marker(&dir),
    };
    Ok(Found { dir, holds })
}

pub fn install(_: &mut Plan) -> Planned {
    Err(HOLDS_NONE.to_string())
}

pub fn uninstall(plan: &mut Plan) -> Planned {
    let dir = places::zed()?;
    let shown = dir.display();
    let instead = "Uninstall it on Zed's extensions page.";
    match owner(&dir) {
        Owner::Nobody => plan.nothing = format!("Zed has no Nomi extension in {shown}"),
        Owner::Nomi => {
            plan.remove(dir);
            plan.note = "Restart Zed to load the change.";
        }
        Owner::Developer(to) => {
            return Err(format!(
                "{shown} is a dev extension, a link to {to}, which nomi leaves alone.\n{instead}"
            ))
        }
        Owner::Other => {
            return Err(format!(
                "{shown} holds a Nomi extension nomi did not write, from Zed's registry or by \
                 hand, which nomi leaves alone.\n{instead}"
            ))
        }
    }
    Ok(())
}
