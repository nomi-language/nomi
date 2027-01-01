//! Zed, whose extension is in the directory where Zed keeps the ones that it
//! installed. A part of it is built with cargo for a release, so any other build
//! holds none to install.

use std::path::{Path, PathBuf};

use nomi_project::files::joined;

use super::files::{GRAMMAR, ZED, ZED_WASM};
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

pub fn install(plan: &mut Plan) -> Planned {
    let wasm = ZED_WASM.ok_or(HOLDS_NONE)?;
    install_at(plan, places::zed()?, wasm)
}

/// Installs the extension, whose own code is `wasm`, into `dir`.
fn install_at(plan: &mut Plan, dir: PathBuf, wasm: &'static [u8]) -> Planned {
    let instead = "Uninstall it on Zed's extensions page, or run `nomi editor install zed \
                   --force` to replace it.";
    if !plan.options.is_forced {
        refuse(&dir, owner(&dir), instead)?;
    }
    plan.remove_if_there(dir.clone());
    plan.write_all(ZED.iter().map(|x| (x.path, x.held)), &dir);
    let grammar = GRAMMAR.iter().find(|x| x.path == "tree-sitter-nomi.wasm");
    if let Some(grammar) = grammar {
        plan.write(joined(&dir, "grammars/nomi.wasm"), grammar.held);
    }
    plan.write(dir.join("extension.wasm"), wasm);
    plan.mark(&dir);
    plan.note = RESTART;
    Ok(())
}

const RESTART: &str = "Restart Zed to load the change.";

pub fn uninstall(plan: &mut Plan) -> Planned {
    let dir = places::zed()?;
    plan.nothing = format!("Zed has no Nomi extension in {}", dir.display());
    refuse(&dir, owner(&dir), "Uninstall it on Zed's extensions page.")?;
    if is_there(&dir) {
        plan.remove(dir);
        plan.note = RESTART;
    }
    Ok(())
}

/// The refusal of what is in `dir` when it is its `owner`'s and not Nomi's, with
/// what to do `instead`.
fn refuse(dir: &Path, owner: Owner, instead: &str) -> Planned {
    let shown = dir.display();
    match owner {
        Owner::Nobody | Owner::Nomi => Ok(()),
        Owner::Developer(to) => Err(format!(
            "{shown} is a dev extension, a link to {to}, which nomi leaves alone.\n{instead}"
        )),
        Owner::Other => Err(format!(
            "{shown} holds a Nomi extension nomi did not write, from Zed's registry or by hand, \
             which nomi leaves alone.\n{instead}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::MAIN_SEPARATOR;

    use nomi_cache::disk::Temporary;

    use super::*;

    /// Installs over what `make` puts at the directory of the extension, and
    /// answers what that has then, or why it was refused.
    fn installed(make: fn(&Path), is_forced: bool) -> Result<Vec<String>, String> {
        let home = Temporary::new(&std::env::temp_dir(), "zed").unwrap();
        let dir = home.path().join("nomi");
        make(&dir);
        let before = fs::read_link(&dir).ok();
        let mut plan = Plan::default();
        plan.options.is_forced = is_forced;
        let shown = home.path().display().to_string();
        let to = dir.clone();
        let as_shown = |x: String| x.replace(&shown, "<home>").replace(MAIN_SEPARATOR, "/");
        install_at(&mut plan, to, b"code").map_err(as_shown)?;
        plan.take()?;
        // A link is replaced, and what it led to is left.
        assert!(before.is_none_or(|x| x.join("extension.toml").exists()));
        assert_eq!(fs::read(dir.join("extension.wasm")).unwrap(), b"code");
        let grammar = include_bytes!("../../../../tree-sitter-nomi/tree-sitter-nomi.wasm");
        assert_eq!(fs::read(dir.join("grammars/nomi.wasm")).unwrap(), grammar);
        let entries = fs::read_dir(&dir).unwrap().flatten();
        let mut names: Vec<_> = entries
            .map(|x| x.file_name().into_string().unwrap())
            .collect();
        names.sort();
        Ok(names)
    }

    const HOLDS: [&str; 6] = [
        "debug_adapter_schemas",
        "extension.toml",
        "extension.wasm",
        "grammars",
        "languages",
        MARKER,
    ];

    fn with_extension(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("extension.toml"), "id = \"nomi\"\n").unwrap();
    }

    #[test]
    fn an_extension_takes_the_place_of_an_older_one() {
        let older = |dir: &Path| {
            with_extension(dir);
            fs::write(dir.join(MARKER), "v0.0.1\n").unwrap();
            fs::write(dir.join("gone"), "").unwrap();
        };
        assert_eq!(
            installed(|_| {}, false),
            Ok(HOLDS.map(String::from).to_vec())
        );
        assert_eq!(
            installed(older, false),
            Ok(HOLDS.map(String::from).to_vec())
        );
    }

    /// An extension that `nomi` did not write is replaced only by force.
    #[test]
    fn an_extension_of_another_is_left_alone() {
        const INSTEAD: &str = "Uninstall it on Zed's extensions page, or run `nomi editor \
                               install zed --force` to replace it.";
        fn link(dir: &Path) {
            let checkout = dir.with_file_name("checkout");
            with_extension(&checkout);
            crate::system::link_directory(checkout, dir).unwrap();
        }
        let linked = "<home>/nomi is a dev extension, a link to <home>/checkout, which nomi \
                      leaves alone.\n";
        assert_eq!(installed(link, false), Err(format!("{linked}{INSTEAD}")));
        let other = "<home>/nomi holds a Nomi extension nomi did not write, from Zed's registry \
                     or by hand, which nomi leaves alone.\n";
        assert_eq!(
            installed(with_extension, false),
            Err(format!("{other}{INSTEAD}"))
        );
        for make in [link, with_extension] {
            assert_eq!(installed(make, true), Ok(HOLDS.map(String::from).to_vec()));
        }
    }
}
