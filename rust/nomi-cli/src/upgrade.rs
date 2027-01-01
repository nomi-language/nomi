//! `nomi upgrade`: replaces the `nomi` of a release's archive with that of
//! another release, and then has the new one write the support of each editor
//! again, since it carries the files.
//!
//! The archive has the engines too, which are beside `nomi` and are of its
//! release. All its files are written beside their places before the first is
//! renamed to its own ([`replace_all`]), so that a download that breaks off and a
//! disk that is full change nothing.
//!
//! Windows lets no file take the place of an executable that runs, as this
//! `nomi` does, but lets that one have another name. There the old file becomes
//! `nomi.exe.old`, as scripts/install.ps1 has it. One that runs cannot be
//! removed, and stays until the next upgrade or install.
//!
//! A `nomi` that Homebrew installed or that was built from source is not
//! replaced. The command prints what updates it, and has this `nomi` write the
//! editors' support.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nomi_cache::disk::{beside, replace, Mode, SHARED};
use nomi_cache::version::{is_release, release_of};
use nomi_compile::command::engine::{host, suffix};
use nomi_compile::command::{is_flag, say, unknown_flag, Ended};
use nomi_compile::release::{File, Releases};
use nomi_host::words;
use nomi_project::files::{real, slashed};
use nomi_text::quote::quote;
use nomi_vm::Standard;

use crate::editor::{has_vscode, supported, Holds};
use crate::version;

pub const USAGE: &str = include_str!("upgrade/usage.txt");

/// How a `nomi` was installed, which is who updates it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// From a release's archive, which upgrades itself.
    Release,
    Homebrew,
    Source,
}

impl Kind {
    fn of(exe: &Path, is_of_an_archive: bool) -> Kind {
        let is_kept = exe.components().any(|x| x.as_os_str() == "Cellar");
        match (is_kept, is_of_an_archive) {
            (true, _) => Kind::Homebrew,
            (_, true) => Kind::Release,
            _ => Kind::Source,
        }
    }

    /// What updates a `nomi` that does not upgrade itself.
    fn instead(self) -> &'static str {
        match self {
            Kind::Release => "",
            Kind::Homebrew => "This nomi was installed by Homebrew, so nomi upgrade does not replace it.\nTo update it: brew upgrade nomi",
            Kind::Source => "This nomi was built from source, so nomi upgrade does not replace it.\nTo update it, in the clone: git pull && make build-cli",
        }
    }
}

/// The `nomi` that is asked to upgrade.
struct Installed<'a> {
    exe: PathBuf,
    /// The system that it is for, `linux/amd64`.
    target: String,
    kind: Kind,
    /// The release that it is.
    release: Option<String>,
    /// What messages call it.
    name: String,
    releases: Releases,
    /// Has the `nomi` at a path write an editor's support.
    write: &'a dyn Fn(&Path, &str) -> Result<(), String>,
    /// What each editor has.
    editors: Vec<(&'static str, Holds)>,
    /// Whether VS Code lists the extension, which is asked only when it counts.
    has_vscode: fn() -> bool,
}

fn own() -> Result<(PathBuf, Kind), String> {
    let exe = std::env::current_exe().map_err(|why| words(&why))?;
    let exe = real(&exe).unwrap_or(exe);
    let kind = Kind::of(&exe, version::is_of_an_archive());
    Ok((exe, kind))
}

/// Whether `nomi upgrade` replaces this `nomi`.
pub fn is_replaced() -> bool {
    own().is_ok_and(|x| x.1 == Kind::Release)
}

pub fn upgrade(args: &[String]) -> Ended {
    let asked = Asked::of(args)?;
    let own = own().map_err(|why| format!("nomi upgrade: finding this nomi: {why}"))?;
    let (exe, kind) = own;
    let installed = Installed {
        exe,
        target: host(),
        kind,
        release: version::release().map(str::to_string),
        name: version::name(),
        releases: Releases::of_environment(),
        write: &write,
        editors: supported(),
        has_vscode,
    };
    installed.upgrade(asked, &mut |on, line| say(on, line))
}

fn write(nomi: &Path, editor: &str) -> Result<(), String> {
    let ran = Command::new(nomi)
        .args(["editor", "install", editor])
        .output()
        .map_err(|why| words(&why))?;
    if ran.status.success() {
        return Ok(());
    }
    let said = [ran.stdout, ran.stderr].concat();
    let said = String::from_utf8_lossy(&said).trim_end().to_string();
    Err(match said.is_empty() {
        true => ran.status.to_string(),
        false => said,
    })
}

struct Asked {
    is_check: bool,
    version: Option<String>,
}

impl Asked {
    fn of(args: &[String]) -> Result<Asked, String> {
        let (mut is_check, mut version) = (false, None);
        for word in args {
            match &**word {
                "--check" => is_check = true,
                word if is_flag(word) => return Err(unknown_flag("nomi upgrade", word, USAGE)),
                word if version.is_some() => {
                    let word = quote(word.as_bytes());
                    return Err(format!("nomi upgrade: unexpected argument {word}\n{USAGE}"));
                }
                word if word.starts_with('v') => version = Some(word.to_string()),
                word => version = Some(format!("v{word}")),
            }
        }
        match version.as_deref().filter(|x| !is_release(x)) {
            Some(version) => Err(format!(
                "nomi upgrade: {version} is not a release version such as v0.0.1"
            )),
            None => Ok(Asked { is_check, version }),
        }
    }
}

type Say<'a> = &'a mut dyn FnMut(Standard, &str);

impl Installed<'_> {
    fn upgrade(&self, asked: Asked, say: Say) -> Ended {
        let failed = |why: String| format!("nomi upgrade: {why}");
        if asked.is_check {
            return self.check(asked.version, say);
        }
        let is_mine = |from: &str| from == self.name;
        if self.kind != Kind::Release {
            say(Standard::Error, self.kind.instead());
            if let Err(why) = self.rewrite(false, &is_mine, say) {
                say(Standard::Error, &failed(why));
            }
            return Ok(1);
        }
        let is_named = asked.version.is_some();
        let version = self.asked_or_latest(asked.version)?;
        let current = self.release.as_deref().unwrap_or(&self.name);
        if version == current {
            say(Standard::Output, &self.already(&version, is_named));
            return self.rewrite(false, &is_mine, say).map_err(failed);
        }
        let target = &self.target;
        let files = self.releases.files(&version, target, "");
        let files = files.map_err(failed)?;
        let nomi = nomi_of(target);
        if files.iter().all(|x| x.0 != nomi) {
            let why = format!("the archive of {version} for {target} holds no {nomi}");
            return Err(failed(why));
        }
        replace_all(&self.exe, target, files).map_err(failed)?;
        let exe = slashed(&self.exe);
        let line = format!("Upgraded nomi from {current} to {version} at {exe}");
        say(Standard::Output, &line);
        let is_new = |from: &str| release_of(from) == Some(&*version);
        let rewritten = self.rewrite(true, &is_new, say);
        rewritten.map_err(|why| format!("nomi {version} is installed; nomi upgrade: {why}"))
    }

    fn asked_or_latest(&self, version: Option<String>) -> Result<String, String> {
        let failed = |why| format!("nomi upgrade: finding the latest release: {why}");
        version.map_or_else(|| self.releases.latest().map_err(failed), Ok)
    }

    fn already(&self, version: &str, is_named: bool) -> String {
        let exe = slashed(&self.exe);
        match is_named {
            true => format!("nomi at {exe} is already {version}"),
            false => format!("nomi at {exe} is already the latest release, {version}"),
        }
    }

    /// Has each editor's support written again but for what `is_current`, by
    /// the `nomi` that is installed now, and that of VS Code too when it was
    /// replaced. Each is tried.
    fn rewrite(&self, is_replaced: bool, is_current: &dyn Fn(&str) -> bool, say: Say) -> Ended {
        let (mut names, mut failed) = (Vec::new(), Vec::new());
        for (name, holds) in &self.editors {
            match holds {
                Holds::Other(what) => {
                    let line = format!("{name}: left alone ({what})");
                    say(Standard::Output, &line);
                }
                Holds::Version(from) if !is_current(from) => names.push(*name),
                _ => {}
            }
        }
        if is_replaced && (self.has_vscode)() {
            names.push("vscode");
        }
        let count = names.len();
        for name in names {
            match (self.write)(&self.exe, name) {
                Ok(()) => say(Standard::Output, &format!("Rewrote {name}'s Nomi support")),
                Err(why) => failed.push(format!("{name}: {why}")),
            }
        }
        if count > failed.len() {
            let line = "Restart your editor to load the new files.";
            say(Standard::Output, line);
        }
        match failed.is_empty() {
            true => Ok(0),
            false => Err(failed.join("\n")),
        }
    }

    /// Says what an upgrade to `version`, or to the latest release, would do.
    fn check(&self, version: Option<String>, say: Say) -> Ended {
        let latest = self.asked_or_latest(None)?;
        let mut tell = |line: &str| say(Standard::Output, line);
        let exe = slashed(&self.exe);
        tell(&format!("This nomi is {}, at {exe}", self.name));
        tell(&format!("The latest release is {latest}"));
        let is_named = version.is_some();
        let version = version.unwrap_or(latest);
        let is_release = self.kind == Kind::Release;
        let is_replaced = is_release && self.release.as_ref() != Some(&version);
        match (is_release, is_replaced) {
            (false, _) => tell(self.kind.instead()),
            (_, true) => tell(&format!("nomi upgrade would install {version}")),
            _ => tell(&self.already(&version, is_named)),
        }
        let is_current = |from: &str| match is_replaced {
            true => release_of(from) == Some(&*version),
            false => from == self.name,
        };
        let (mut names, mut others) = (Vec::new(), Vec::new());
        for (name, holds) in &self.editors {
            match holds {
                Holds::Other(what) => others.push((name, what)),
                Holds::Version(from) if !is_current(from) => {
                    names.push(format!("{name} (from {from})"));
                }
                _ => {}
            }
        }
        if is_replaced && (self.has_vscode)() {
            names.push("vscode".to_string());
        }
        if let Some((last, before)) = names.split_last() {
            let names = match before {
                [] => last.clone(),
                _ => format!("{} and {last}", before.join(", ")),
            };
            tell(&format!("It would rewrite the Nomi support of {names}"));
        }
        for (name, what) in others {
            tell(&format!("It would leave {name} alone ({what})"));
        }
        Ok(0)
    }
}

/// What the archive of `target` calls `nomi`.
fn nomi_of(target: &str) -> String {
    format!("nomi{}", suffix(target))
}

/// Puts each of `files`, of the archive of `target`, in the place of the one of
/// its name beside `exe`, and `nomi` in the place of `exe`, whatever that is
/// called. A process that runs one of the old files keeps it.
///
/// The new files are all written first, each beside its place, and the old ones
/// are kept until each new one is there. When one cannot be put there, those
/// before it are put back.
fn replace_all(exe: &Path, target: &str, files: Vec<File>) -> Result<(), String> {
    let dir = exe.parent().unwrap_or(Path::new("."));
    let nomi = nomi_of(target);
    let moves_old = target.starts_with("windows/");
    let mut made = Swaps::default();
    for (name, octets) in files {
        let place = match name == nomi {
            true => exe.to_path_buf(),
            false => dir.join(&name),
        };
        let swap = Swap {
            new: beside(dir, &name),
            old: match moves_old {
                true => dir.join(format!("{name}.old")),
                false => beside(dir, &name),
            },
            moves_old,
            place,
            is_done: false,
        };
        // Each is run, but a module, which nothing runs by itself.
        let mode = match name.ends_with(".wasm") {
            true => SHARED,
            false => Mode(0o755),
        };
        let wrote = replace(&swap.new, &octets, mode);
        made.0.push(swap);
        wrote.map_err(|why| {
            let (dir, why) = (slashed(dir), words(&why));
            format!("{dir}, the directory nomi is in, is not writable: {why}")
        })?;
    }
    // `nomi` is the last, since it is what upgrades again.
    made.0.sort_by_key(|x| x.place == exe);
    for swap in &mut made.0 {
        swap.take_place()?;
    }
    made.0.iter_mut().for_each(|x| x.is_done = false);
    Ok(())
}

struct Swap {
    new: PathBuf,
    /// Another name of the file that was in the place, while it is kept.
    old: PathBuf,
    /// Whether the old file has to leave the place before the new one takes it.
    moves_old: bool,
    place: PathBuf,
    /// Whether the place is not as it was, and has to be again when another
    /// fails.
    is_done: bool,
}

impl Swap {
    fn take_place(&mut self) -> Result<(), String> {
        let place = slashed(&self.place);
        let failed = |why| format!("moving the new nomi to {place}: {}", words(&why));
        match (self.place.exists(), self.moves_old) {
            (false, _) => {}
            (true, true) => {
                fs::rename(&self.place, &self.old).map_err(|why| {
                    let (old, why) = (slashed(&self.old), words(&why));
                    format!("moving {place} to {old}: {why}. When {old} is there, a program such as an editor may still run it: close that, and run nomi upgrade again")
                })?;
                self.is_done = true;
            }
            (true, false) => {
                if fs::hard_link(&self.place, &self.old).is_err() {
                    // Not every file system gives a file two names.
                    fs::copy(&self.place, &self.old).map_err(failed)?;
                }
            }
        }
        fs::rename(&self.new, &self.place).map_err(failed)?;
        self.is_done = true;
        Ok(())
    }
}

#[derive(Default)]
struct Swaps(Vec<Swap>);

impl Drop for Swaps {
    fn drop(&mut self) {
        for swap in &self.0 {
            // What cannot be put back or removed stays under a name that says
            // it is temporary.
            let _ = match (swap.is_done, swap.old.exists()) {
                (true, true) => fs::rename(&swap.old, &swap.place),
                (true, false) => fs::remove_file(&swap.place),
                (false, true) => fs::remove_file(&swap.old),
                (false, false) => Ok(()),
            };
            let _ = fs::remove_file(&swap.new);
        }
    }
}

#[cfg(test)]
mod tests;
