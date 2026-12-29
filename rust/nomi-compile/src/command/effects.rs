//! `nomi effects`: the effects that a project's programs have, and the lists of
//! its `nomi.toml` that allow them (cmd/nomi/effects_cmd.go). `nomi add` and
//! `nomi update` say what a dependency adds to them
//! (cmd/nomi/dependency_reach.go).
//!
//! [`nomi_effects`] has the words of all three. What is here gives it the
//! programs, and prints.

use std::path::{Path, PathBuf};

use nomi_effects::report::{of_members, Args, Host, Said};
use nomi_effects::{dependency, Diagnostic};
use nomi_project::Settings;
use nomi_vm::write_standard;

pub use nomi_effects::report::USAGE;
pub use nomi_effects::Reach;

use super::check::{refuse, Failed, Refusal};
use super::files::{self, shown};
use super::program::{checked, read, warn, For, Unmade};
use super::{Ended, Standard};
use crate::effects::report;
use crate::lines;
use crate::std::locale_data;

pub fn effects(args: &[String]) -> Ended {
    let args = Args::parse(args)?;
    let members = files::members(&args.path).map_err(|why| format!("nomi effects: {why}"))?;
    // The status of a project that does not check.
    let mut unchecked = 0;
    let mut one = |args: &Args| {
        let reached = reached(&args.path).map_err(|why| format!("nomi effects: {why}"))?;
        match reached {
            Ok(reach) => with_host(|host| reach.report(args, args.path.is_file(), host)),
            Err(status) => {
                unchecked = unchecked.max(status);
                Ok(Said::default())
            }
        }
    };
    let mut print = |text: &str| write_standard(Standard::Output, text.as_bytes());
    let is_failed = match members {
        Some(all) => {
            let named = |x: PathBuf| {
                let name = shown(&files::whole(&x));
                (x, name)
            };
            let all: Vec<_> = all.into_iter().map(named).collect();
            of_members(&args, &all, &mut one, &mut print)?
        }
        None => {
            let said = one(&args)?;
            print(&said.text);
            said.is_failed
        }
    };
    Ok(match is_failed {
        true => 1,
        false => unchecked,
    })
}

/// What `nomi add` says of the entry `key`, which it added to the project at
/// `root`. That can add its effects to the lists.
pub fn added(root: &Path, key: &str) -> String {
    let after = reach(root);
    let after = after.as_ref().map_err(String::as_str);
    with_host(|host| dependency::added(key, after, host))
}

/// What `nomi update` says of `entries`, whose packages it changed. `before` is
/// the project before it did.
pub fn updated(root: &Path, entries: &[String], before: Option<&Reach>) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let after = reach(root);
    dependency::updated(entries, before, after.as_ref().map_err(String::as_str))
}

/// What the programs that `nomi check` checks in `path` reach together, or why
/// the first that does not check does not.
pub fn reach(path: &Path) -> Result<Reach, String> {
    let mut out = Reach::default();
    for file in &programs(path).map_err(|why| format!("nomi effects: {why}"))? {
        let does_not = |why: Refusal| {
            let (file, why) = (shown(file), why.said.lines());
            format!("{file} does not check: {why}")
        };
        add(file, &mut |_| (), &mut out).map_err(does_not)?;
    }
    Ok(out)
}

/// As [`reach`], but each program that does not check is printed as `nomi
/// check` prints it, and the answer is the status that check ends with.
fn reached(path: &Path) -> Result<Result<Reach, u8>, String> {
    let (mut out, mut failed) = (Reach::default(), Failed::default());
    for file in &programs(path)? {
        if let Err(why) = add(file, &mut |all| warn(&all), &mut out) {
            failed.say(file, &why, path.is_file());
        }
    }
    Ok(match failed.status() {
        0 => Ok(out),
        status => Err(status),
    })
}

fn programs(path: &Path) -> Result<Vec<PathBuf>, String> {
    let of = files::checks(path).map_err(|why| why.lines())?;
    match of.programs.is_empty() {
        true => Err(format!("no Nomi files found in {}", path.display())),
        false => Ok(of.programs),
    }
}

/// Adds what the program that starts in `file` reaches to `to`. Its lists do
/// not stop it.
fn add(
    file: &Path,
    warn: &mut dyn FnMut(Vec<nomi_check::render::Report>),
    to: &mut Reach,
) -> Result<(), Refusal> {
    if files::module_at(file).is_some() {
        let file = file.display();
        let why = format!("{file} is a std module, which no nomi.toml holds");
        return Err(Unmade::Other(why).into());
    }
    let checked = checked(read(file)?)?;
    warn(checked.warnings(nomi_check::diagnostic::Diagnostic::is_of_a_run));
    let (_, missing) = checked.image(&|x| shown(x), For::Effects(to))?;
    refuse(missing)
}

fn with_host<T>(with: impl FnOnce(&Host) -> T) -> T {
    with(&Host {
        settings: &Settings::of_command(locale_data),
        line: &|x: &Diagnostic| lines(&[report(x)]),
        save: &|path, text| {
            let wrote = std::fs::write(path, text);
            wrote.map_err(|why| files::refusal("open", path, &why))
        },
    })
}
