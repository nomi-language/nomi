//! VS Code, whose own command `code` installs and removes its extensions. This
//! command holds none to install, and leaves the extension that is there to
//! VS Code.

use std::path::Path;
use std::process::Command;

use nomi_compile::command::build::on_path;

use super::plan::{Plan, Planned};

/// The extension, as `code` lists it.
const EXTENSION: &str = "nomi-language.nomi";

pub const STATUS: &str =
    "this nomi carries no extension; `make install-vscode` in a clone installs it";

const HOLDS_NONE: &str =
    "this nomi carries no VS Code extension: only a release build does, since the extension is \
     built with Node.\nFrom a clone of the repository, `make install-vscode` builds and installs \
     it.";

pub fn install(_: &mut Plan) -> Planned {
    Err(HOLDS_NONE.to_string())
}

pub fn uninstall(_: &mut Plan) -> Planned {
    Err(format!(
        "nomi editor uninstall vscode: this command removes no VS Code extension; `code \
         --uninstall-extension {EXTENSION}` does"
    ))
}

/// Whether `code` lists the extension.
pub fn is_listed() -> bool {
    let code = on_path(Path::new("code")).filter(|x| x.is_absolute());
    let listed = code.and_then(|x| Command::new(x).arg("--list-extensions").output().ok());
    let listed = listed.filter(|x| x.status.success());
    let text = listed.map_or(Vec::new(), |x| x.stdout);
    let text = String::from_utf8_lossy(&text);
    let mut names = text.split_whitespace();
    names.any(|x| x.eq_ignore_ascii_case(EXTENSION))
}
