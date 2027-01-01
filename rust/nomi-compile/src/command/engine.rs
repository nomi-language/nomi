//! The engines that a build writes a program into, and where they are found.
//!
//! Each target has its own: an executable for the system that runs the program,
//! or a module of WebAssembly. A release has the engines of its own system and
//! the modules beside `nomi`, and those of another system in an archive of
//! their own (`crate::release`). [`Engine::read`] looks for one in this order:
//!
//! 1. the file that its own variable names, for this system and the modules;
//! 2. `<os>_<arch>/` in the directory that [`DIRECTORY`] names;
//! 3. beside this command, for this system and the modules, and in
//!    `engines/<os>_<arch>/` there for any;
//! 4. on PATH, for this system and the modules;
//! 5. `nomi-vm/<version>/<os>_<arch>/` in the cache of runners, for a command
//!    that is a release;
//! 6. the release that the command is, whose archive goes into that cache.
//!
//! What is found says itself which system it is for ([`target_of`]).
//!
//! # A program after an engine
//!
//! A build writes the program after the last octet of the engine, whatever the
//! system is, and the engine finds it from the end of its own file
//! (`nomi_vm::attached_trailer`). The loader of each system maps what the
//! headers of the file name and nothing after it, so what follows is only
//! data. Nothing in the engine changes, so a signature of a Mach-O file, which
//! is of the octets up to itself, stays good, and the kernel of a Mac with an
//! ARM processor runs no file without one. The linker signs what it writes for
//! those. An engine must not be signed again once it has a program: a signature
//! in a PE file or a new one in a Mach-O file would come after the trailer.

use std::path::{Path, PathBuf};

use nomi_cache::disk::{replace, Mode};
use nomi_cache::{runners, version};
use nomi_project::files::{real, slashed};
use nomi_vm::Standard;

use super::files::refusal;
use super::say;
use crate::release::{is_forbidden, Releases};

/// The variable that names a directory with one for each target,
/// `linux_amd64/nomi-engine`.
const DIRECTORY: &str = "NOMI_ENGINE_DIR";

/// The directory beside the command that has the same.
const BESIDE: &str = "engines";

/// The target of every module, as Go names it.
pub(super) const WASM: &str = "wasip1/wasm";

/// The systems that a build writes an executable for. A release has an engine
/// for each but `windows/amd64`.
pub(super) const SYSTEMS: [&str; 5] = [
    "darwin/arm64",
    "darwin/amd64",
    "linux/amd64",
    "linux/arm64",
    "windows/amd64",
];

/// This machine, in Go's names.
pub(super) fn host() -> String {
    format!("{}/{}", nomi_host::os(), nomi_host::arch())
}

/// What ends the name of an executable of `target`.
pub(super) fn suffix(target: &str) -> &'static str {
    match target.starts_with("windows/") {
        true => ".exe",
        false => "",
    }
}

pub(super) struct Engine {
    /// `linux/amd64`, or [`WASM`].
    target: String,
    /// Names it in the environment, when it is of this system or a module.
    variable: &'static str,
    file: String,
    /// Whether it has the compiler. It is then beside the one that has not,
    /// which is what [`Engine::variable`] names.
    compiles: bool,
    /// The packages that it is built from.
    packages: &'static str,
    /// What needs it.
    what: &'static str,
}

impl Engine {
    /// The engine of the system `target`, or the one with the compiler.
    pub(super) fn of(target: &str, compiles: bool) -> Engine {
        let (name, what) = match compiles {
            true => (
                "nomi-engine-compiler",
                "a program that uses std::compiler needs",
            ),
            false => ("nomi-engine", "a build writes a program into"),
        };
        Engine {
            target: target.to_string(),
            variable: "NOMI_ENGINE_BIN",
            file: format!("{name}{}", suffix(target)),
            compiles,
            packages: "-p nomi-vm -p nomi-compile",
            what,
        }
    }

    /// The engine as a command of a WASI runtime.
    pub(super) fn wasi() -> Engine {
        Engine {
            target: WASM.to_string(),
            variable: "NOMI_ENGINE_WASI",
            file: "nomi-engine.wasm".to_string(),
            compiles: false,
            packages: "-p nomi-vm",
            what: "--target wasip1/wasm needs",
        }
    }

    /// The engine as a module that its host calls (`nomi-reactor`).
    pub(super) fn reactor() -> Engine {
        Engine {
            target: WASM.to_string(),
            variable: "NOMI_ENGINE_REACTOR",
            file: "nomi_engine_reactor.wasm".to_string(),
            compiles: false,
            packages: "-p nomi-reactor",
            what: "a program with an `export fn` for wasip1/wasm needs",
        }
    }

    /// The engine for a page.
    pub(super) fn page() -> Engine {
        Engine {
            target: WASM.to_string(),
            variable: "NOMI_ENGINE_WEB",
            file: "nomi-engine-web.wasm".to_string(),
            compiles: false,
            packages: "-p nomi-page",
            what: "--web needs",
        }
    }

    /// Its octets, or why there are none.
    pub(super) fn read(&self) -> Result<Vec<u8>, String> {
        self.read_from(&Places::of_command())
    }

    fn read_from(&self, places: &Places) -> Result<Vec<u8>, String> {
        let path = self.find(places)?;
        let octets = std::fs::read(&path).map_err(|e| refusal("open", &path, &e))?;
        let (path, target) = (slashed(&path), &self.target);
        match target_of(&octets) {
            Some(is) if is == target => Ok(octets),
            // What the engine of a system that no release is for starts with is
            // not known here.
            None if !is_known(target) => Ok(octets),
            Some(is) => Err(format!("{path} is built for {is}, not {target}")),
            None if target == WASM => Err(format!("{path} is not a WebAssembly module")),
            None => Err(format!("{path} is not an executable for {target}")),
        }
    }

    /// Where it is, once it is there.
    fn find(&self, places: &Places) -> Result<PathBuf, String> {
        let file = &*self.file;
        // What runs here, or a module, is not looked for by its target alone.
        let is_own = self.target == WASM || self.target == host();
        let is_one = match self.target == host() {
            true => runs,
            false => Path::is_file,
        };
        if let Some(named) = (places.variable)(self.variable).filter(|_| is_own) {
            return self.named(&named, is_one);
        }
        let of_target = self.target.replace('/', "_");
        let mut looked = Vec::new();
        looked.extend(places.named.as_ref().map(|x| x.join(&of_target)));
        for beside in &places.beside {
            looked.extend(is_own.then(|| beside.clone()));
            looked.push(beside.join(BESIDE).join(&of_target));
        }
        let found = |dir: &PathBuf| Some(dir.join(file)).filter(|x| is_one(x));
        if let Some(found) = looked.iter().find_map(found) {
            return Ok(found);
        }
        if let Some(found) = is_own.then(|| among_path(file.as_ref(), is_one)).flatten() {
            return Ok(found);
        }
        let kept = places.release.as_ref().zip(places.cache.as_ref().ok());
        let kept = kept.map(|(version, cache)| {
            let release = cache.join(runners::RELEASES).join(version);
            (version, cache, release.join(&of_target))
        });
        if let Some((version, cache, dir)) = &kept {
            if let Some(found) = found(dir) {
                runners::used(cache, version);
                return Ok(found);
            }
            looked.push(dir.clone());
        }
        let missing = |why: &str| self.missing(&looked, is_own, why);
        let Some((version, cache, dir)) = &kept else {
            return Err(missing(&match &places.cache {
                Err(why) if places.release.is_some() => why.clone(),
                _ => "this nomi is no release, so there is none to download it from".to_string(),
            }));
        };
        if places.is_offline {
            let why = format!("--offline forbids downloading it from release {version}");
            return Err(missing(&why));
        }
        self.fetch(places, version, dir)
            .map_err(|why| missing(&format!("downloading it failed: {why}")))?;
        runners::used(cache, version);
        Ok(dir.join(file))
    }

    /// The file that its variable names.
    fn named(&self, named: &Path, is_one: fn(&Path) -> bool) -> Result<PathBuf, String> {
        let variable = self.variable;
        let plain = among_path(named, is_one).ok_or_else(|| {
            let why = match named.components().count() {
                1 => "executable file not found in $PATH",
                _ if named.exists() => "permission denied",
                _ => "no such file or directory",
            };
            format!("{variable}={}: {why}", slashed(named))
        })?;
        if !self.compiles {
            return Ok(plain);
        }
        let with = plain.with_file_name(&self.file);
        let absent = || {
            let dir = slashed(with.parent().unwrap_or(Path::new("")));
            format!("no {} in {dir}, which {}", self.file, self.what)
        };
        Some(&with)
            .filter(|x| is_one(x))
            .cloned()
            .ok_or_else(absent)
    }

    /// Puts each engine that the release `version` has for the target into
    /// `dir`.
    fn fetch(&self, places: &Places, version: &str, dir: &Path) -> Result<(), String> {
        let (file, target) = (&self.file, &self.target);
        let part = "_engines";
        let url = places.releases.archive(version, target, part);
        say(
            Standard::Error,
            &format!("nomi: downloading {file} for {target} from {url}"),
        );
        let files = places.releases.files(version, target, part)?;
        if files.iter().all(|x| x.0 != *file) {
            return Err(format!("{url} holds no {file}"));
        }
        for (name, octets) in files {
            let path = dir.join(name);
            let wrote = replace(&path, &octets, Mode(0o755));
            wrote.map_err(|e| refusal("open", &path, &e))?;
        }
        Ok(())
    }

    /// Says that it is in none of the directories `looked` in, `why` it was not
    /// downloaded, and how to get one.
    fn missing(&self, looked: &[PathBuf], is_own: bool, why: &str) -> String {
        let Engine {
            target,
            variable,
            file,
            packages,
            what,
            ..
        } = self;
        let mut all: Vec<String> = looked.iter().map(|x| slashed(x)).collect();
        if is_own {
            all.push("a directory on PATH".to_string());
        }
        let looked: String = all.iter().map(|x| format!("\n  {x}")).collect();
        let (on, needs) = match target == WASM {
            true => (
                " --target wasm32-wasip1",
                ", which needs `rustup target add wasm32-wasip1`",
            ),
            false => ("", ""),
        };
        let there = match is_own {
            true => String::new(),
            false => format!(" on {target}"),
        };
        let of_target = target.replace('/', "_");
        let mut names =
            format!("name the directory that has it as {of_target}/{file} with {DIRECTORY}");
        if is_own {
            names = format!("name the file with {variable}, or {names}");
        }
        format!("no {file} for {target}, which {what}. It is not in{looked}\nand {why}.\nTo get one, build it{there} in a checkout of Nomi with `cargo build --release --manifest-path rust/Cargo.toml{on} {packages}`{needs}, and {names}")
    }
}

/// Where engines are looked for.
struct Places {
    /// What a variable of the environment names.
    variable: fn(&str) -> Option<PathBuf>,
    /// The directory that [`DIRECTORY`] names.
    named: Option<PathBuf>,
    /// The directory that this command is in, and the one that it is linked
    /// from when that is another, as Homebrew has it.
    beside: Vec<PathBuf>,
    /// The cache of runners.
    cache: Result<PathBuf, String>,
    /// The release that this command is.
    release: Option<String>,
    is_offline: bool,
    releases: Releases,
}

impl Places {
    fn of_command() -> Places {
        let own = std::env::current_exe().ok();
        let linked = own.as_ref().and_then(|x| real(x).ok());
        let dirs = [own, linked].into_iter().flatten();
        let mut beside: Vec<_> = dirs
            .filter_map(|x| Some(x.parent()?.to_path_buf()))
            .collect();
        beside.dedup();
        Places {
            variable: set,
            named: set(DIRECTORY),
            beside,
            cache: runners::root(),
            release: version::release().map(str::to_string),
            is_offline: is_forbidden(),
            releases: Releases::of_environment(),
        }
    }
}

fn set(name: &str) -> Option<PathBuf> {
    nomi_cache::set(name).map(PathBuf::from)
}

fn is_known(target: &str) -> bool {
    target == WASM || SYSTEMS.contains(&target)
}

/// The target that a file is for, by its first octets: a module, or an
/// executable of 64 bits in the form of its system, which names its processor.
/// None is for any other file.
fn target_of(file: &[u8]) -> Option<&'static str> {
    let two = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
    let four = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
    if file.starts_with(b"\0asm") {
        return Some(WASM);
    }
    // ELF, of 64 bits with the low octet first, which names no system.
    if file.starts_with(b"\x7fELF\x02\x01") {
        return match two(18)? {
            0x3e => Some("linux/amd64"),
            0xb7 => Some("linux/arm64"),
            _ => None,
        };
    }
    // Mach-O of 64 bits.
    if four(0) == Some(0xfeed_facf) {
        return match four(4)? {
            0x0100_0007 => Some("darwin/amd64"),
            0x0100_000c => Some("darwin/arm64"),
            _ => None,
        };
    }
    // PE, whose header is where the one of DOS says.
    if file.starts_with(b"MZ") {
        let head = usize::try_from(four(0x3c)?).ok()?;
        let is_pe = file.get(head..)?.starts_with(b"PE\0\0");
        return (is_pe && two(head + 4)? == 0x8664).then_some("windows/amd64");
    }
    None
}

/// The executable that a shell runs for `name`.
pub fn on_path(name: &Path) -> Option<PathBuf> {
    among_path(name, runs)
}

fn among_path(name: &Path, is_one: fn(&Path) -> bool) -> Option<PathBuf> {
    if name.components().count() != 1 {
        return Some(name.to_path_buf()).filter(|x| is_one(x));
    }
    let path = std::env::var_os("PATH")?;
    let mut all = std::env::split_paths(&path).map(|x| x.join(name));
    all.find(|x| is_one(x))
}

fn runs(path: &Path) -> bool {
    #[cfg(unix)]
    let may = |x: std::fs::Metadata| {
        use std::os::unix::fs::PermissionsExt;
        x.is_file() && x.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let may = |x: std::fs::Metadata| x.is_file();
    path.metadata().is_ok_and(may)
}

#[cfg(test)]
mod tests;
