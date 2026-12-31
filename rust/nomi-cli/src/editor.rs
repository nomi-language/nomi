//! `nomi editor` (cmd/nomi/editor_cmd.go and internal/editors): what each
//! editor has of Nomi's support, and what writes and removes it.
//!
//! Helix and Neovim are installed from the files that this command holds
//! ([`files`]), as in Go. What Zed and VS Code get is built with cargo and Node
//! for a release, and there is no release of this command, so it refuses those
//! two as a Go command that no release was made of does. It runs no `code` that
//! would take an extension away.
//!
//! An install works out every step before the first is taken ([`plan`]), and
//! `--dry-run` prints them.

mod files;
mod helix;
mod nvim;
mod places;
mod plan;
mod vscode;
mod zed;

use nomi_cache::version::is_release;
use nomi_compile::command::{is_flag, say, unknown_flag, Ended};
use nomi_text::quote::quote;
use nomi_vm::Standard;

use crate::{upgrade, version};
use places::Found;
pub use places::Holds;
use plan::{Options, Plan, Planned};

pub const USAGE: &str = include_str!("editor/usage.txt");

struct Editor {
    name: &'static str,
    /// Adds the steps to a plan. An error is before any step is taken.
    install: fn(&mut Plan) -> Planned,
    uninstall: fn(&mut Plan) -> Planned,
    /// What is there of Nomi's support. None for VS Code, whose extensions its
    /// own command keeps.
    find: Option<fn() -> Result<Found, String>>,
}

/// Each editor, in the order that they are listed.
const EDITORS: [Editor; 4] = [
    Editor {
        name: "helix",
        install: helix::install,
        uninstall: helix::uninstall,
        find: Some(helix::find),
    },
    Editor {
        name: "nvim",
        install: nvim::install,
        uninstall: nvim::uninstall,
        find: Some(nvim::find),
    },
    Editor {
        name: "vscode",
        install: vscode::install,
        uninstall: vscode::uninstall,
        find: None,
    },
    Editor {
        name: "zed",
        install: zed::install,
        uninstall: zed::uninstall,
        find: Some(zed::find),
    },
];

pub fn editor(args: &[String]) -> Ended {
    let usage = || Err(USAGE.to_string());
    let Some((action, words)) = args.split_first() else {
        status();
        return Ok(0);
    };
    let is_install = action == "install";
    if !is_install && action != "uninstall" {
        return usage();
    }
    let mut options = Options::default();
    let (mut names, mut installed) = (Vec::new(), false);
    for word in words {
        match &**word {
            "--dry-run" => options.is_dry = true,
            // It replaces a Zed extension, which this command holds none of.
            "--force" if is_install => {}
            "--installed" if is_install => installed = true,
            word if is_flag(word) => {
                let command = format!("nomi editor {action}");
                return Err(unknown_flag(&command, word, USAGE));
            }
            word => names.push(word),
        }
    }
    if installed {
        if !names.is_empty() {
            return Err(format!(
                "nomi editor install: --installed installs for each editor that has Nomi \
                 support, and takes no editor ({})\n{}",
                names.join(" "),
                USAGE
            ));
        }
        return reinstall(options);
    }
    let [name] = names[..] else { return usage() };
    let editor = EDITORS.iter().find(|x| x.name == name).ok_or_else(|| {
        let name = quote(name.as_bytes());
        format!("unknown editor {name}; the editors are helix, nvim, vscode and zed")
    })?;
    let plan = if is_install {
        editor.install
    } else {
        editor.uninstall
    };
    plan::carry_out(plan, options).map(|()| 0)
}

/// Says of each editor whether it has Nomi's support, from which version, and
/// where it goes.
fn status() {
    for editor in &EDITORS {
        let lines = match editor.find {
            Some(find) => described(editor.name, find()),
            None => vec![vscode::STATUS.to_string()],
        };
        for (at, line) in lines.iter().enumerate() {
            let label = if at == 0 { editor.name } else { "" };
            say(Standard::Output, &format!("{label:<8}{line}"));
        }
    }
}

fn described(name: &str, found: Result<Found, String>) -> Vec<String> {
    let Found { dir, holds } = match found {
        Ok(found) => found,
        Err(why) => return vec![why],
    };
    let first = match holds {
        Err(why) => why,
        Ok(Holds::Other(what)) => what,
        Ok(Holds::Nothing) if name == "zed" => zed::NOTHING.to_string(),
        Ok(Holds::Nothing) => "not installed".to_string(),
        Ok(Holds::Version(version)) if version == version::name() => {
            format!("installed, from {version}")
        }
        Ok(Holds::Version(version)) => format!(
            "installed from another version ({version}); run `nomi editor install {name}` again"
        ),
    };
    vec![first, dir.display().to_string()]
}

/// Installs for each editor that has some support, also one that `nomi` did
/// not write, and VS Code when it lists the extension.
fn reinstall(options: Options) -> Ended {
    let supported = supported();
    let has_support = |x: &&Editor| supported.iter().any(|y| y.0 == x.name);
    // VS Code comes after the others.
    let listed = EDITORS.iter().filter(|x| x.find.is_none());
    let listed = listed.filter(|_| vscode::is_listed());
    let editors: Vec<&Editor> = EDITORS.iter().filter(has_support).chain(listed).collect();
    if editors.is_empty() {
        let none = "No editor has Nomi support. `nomi editor install <editor>` sets one up.";
        say(Standard::Output, none);
        return Ok(0);
    }
    let mut failed = Vec::new();
    for editor in editors {
        say(Standard::Output, &format!("{}:", editor.name));
        if let Err(why) = plan::carry_out(editor.install, options) {
            failed.push(format!("{}: {why}", editor.name));
        }
    }
    match failed.is_empty() {
        true => Ok(0),
        false => Err(failed.join("\n")),
    }
}

/// Each editor that has Nomi's support, which is that of a version of `nomi` or
/// what else it is. VS Code does not say, and [`has_vscode`] is for it.
pub fn supported() -> Vec<(&'static str, Holds)> {
    let found = EDITORS
        .iter()
        .filter_map(|x| Some((x.name, x.find?().ok()?.holds.ok()?)));
    found.filter(|x| !matches!(x.1, Holds::Nothing)).collect()
}

pub use vscode::is_listed as has_vscode;

/// What `nomi version` says of each editor whose support another version wrote.
/// Two builds from source differ at every commit, and nobody is told of that.
pub fn stale_lines() -> Vec<String> {
    let own = version::name();
    let lines = supported().into_iter().filter_map(|(name, holds)| {
        let Holds::Version(from) = holds else {
            return None;
        };
        let is_from_source = version::release().is_none() && !is_release(&from);
        if from == own || is_from_source {
            return None;
        }
        let fix = match upgrade::is_replaced() {
            true => "nomi upgrade".to_string(),
            false => format!("nomi editor install {name}"),
        };
        let from = match &*from {
            "unknown" => "another version",
            from => from,
        };
        Some(format!(
            "{name}: its Nomi support is from {from}; run `{fix}`"
        ))
    });
    lines.collect()
}
