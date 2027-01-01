//! VS Code, whose own command `code` installs and removes its extensions. The
//! extension is built with Node for a release, so any other build holds none to
//! install.

use std::path::PathBuf;
use std::process::Command;

use nomi_cache::disk::Temporary;
use nomi_host::command_file;

use super::files::VSIX;
use super::plan::{command, failed, Plan, Planned};

/// The extension, as `code` lists it.
const EXTENSION: &str = "nomi-language.nomi";

pub fn status() -> String {
    match VSIX {
        None => "this nomi carries no extension; `make install-vscode` in a clone installs it"
            .to_string(),
        Some(_) => format!(
            "this nomi carries the extension; `code --list-extensions` lists {EXTENSION} once it \
             is installed"
        ),
    }
}

const NO_CODE: &str =
    "code is not on PATH. In VS Code, run \"Shell Command: Install 'code' command in PATH\",\nthen \
     run this again.";

const HOLDS_NONE: &str =
    "this nomi carries no VS Code extension: only a release build does, since the extension is \
     built with Node.\nFrom a clone of the repository, `make install-vscode` builds and installs \
     it.";

pub fn install(plan: &mut Plan) -> Planned {
    let vsix = VSIX.ok_or(HOLDS_NONE)?;
    install_with(plan, code().ok_or(NO_CODE)?, vsix);
    Ok(())
}

/// Has the command `code` install the extension `vsix`.
fn install_with(plan: &mut Plan, code: PathBuf, vsix: &'static [u8]) {
    let shown = "code --install-extension nomi.vsix --force, nomi.vsix being the extension this \
                 nomi carries, in a temporary directory";
    plan.run_as(shown.to_string(), move || {
        let made = Temporary::new(&std::env::temp_dir(), "nomi-vscode");
        let made = made.map_err(|x| failed("mkdir", &std::env::temp_dir(), &x))?;
        let file = made.path().join("nomi.vsix");
        std::fs::write(&file, vsix).map_err(|x| failed("open", &file, &x))?;
        let file = file.display().to_string();
        let args = ["--install-extension", &file, "--force"];
        command(&code, &args.map(String::from), None)
    });
}

pub fn uninstall(plan: &mut Plan) -> Planned {
    let code = code().ok_or(NO_CODE)?;
    let args = ["--uninstall-extension", EXTENSION];
    plan.run(code, args.map(String::from).to_vec());
    Ok(())
}

/// The command that is on PATH.
fn code() -> Option<PathBuf> {
    command_file("code")
}

/// Whether `code` lists the extension.
pub fn is_listed() -> bool {
    let listed = code().and_then(|x| Command::new(x).arg("--list-extensions").output().ok());
    let listed = listed.filter(|x| x.status.success());
    let text = listed.map_or(Vec::new(), |x| x.stdout);
    let text = String::from_utf8_lossy(&text);
    let mut names = text.split_whitespace();
    names.any(|x| x.eq_ignore_ascii_case(EXTENSION))
}

// The `code` of the test is a shell's script.
#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use nomi_cache::disk::{replace, Mode};

    use super::*;

    /// `code` is given a file with the extension, which is there no longer than
    /// it runs.
    #[test]
    fn code_is_given_the_extension() {
        let dir = Temporary::new(&std::env::temp_dir(), "code").unwrap();
        let (code, got) = (dir.path().join("code"), dir.path().join("got"));
        let script = "#!/bin/sh\necho \"$1 $3 $2\" > \"$0.words\"\ncp \"$2\" \"${0%code}got\"\n";
        replace(&code, script.as_bytes(), Mode(0o755)).unwrap();
        let mut plan = Plan::default();
        install_with(&mut plan, code, b"an extension");
        plan.take().unwrap();
        assert_eq!(std::fs::read(got).unwrap(), b"an extension");
        let words = std::fs::read_to_string(dir.path().join("code.words")).unwrap();
        let file = words.strip_prefix("--install-extension --force ").unwrap();
        let file = Path::new(file.trim_end());
        assert_eq!(file.file_name(), Some("nomi.vsix".as_ref()));
        assert!(!file.exists());
    }
}
