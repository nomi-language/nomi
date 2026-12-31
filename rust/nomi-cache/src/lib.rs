//! What every cache of `nomi` has in common: where the user's caches are, how
//! large one is, what in it is no entry of a cache, and which entries are old.
//!
//! [`artifacts`] is the cache of what is made of a program. The engine keeps
//! the machine code of WebAssembly modules there, so this crate depends on
//! nothing of the compiler. [`runners`] is the cache of the engines that came of
//! a release. The package cache is in `nomi-project`. [`disk`] writes what a cache or a project holds, and [`version`] is the version of the
//! command.
//!
//! # When an entry goes
//!
//! One rule holds for every cache. An entry's time of change is its last use,
//! and whoever reads one moves it, at most once an hour. A prune removes what
//! nothing has used for two weeks ([`UNUSED`]), or for less where a kind says
//! so. It runs once a day, when a cache is written to or marked, and `nomi
//! cache prune` runs it now. It takes no lock: no age is less than an hour, so
//! what a process has just used is not old.
//!
//! An entry is made beside its place under a name that starts with
//! [`disk::TEMPORARY`], and is renamed there. So a reader finds a whole entry
//! or none, and two processes that make the same one do no harm.
//!
//! A variable can name a cache's directory. `nomi cache` removes nothing from
//! one that holds what no cache writes ([`foreign_entry`]), so a variable that
//! names a project by mistake costs no files.

pub mod artifacts;
pub mod disk;
pub mod runners;
pub mod version;

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use disk::{names, PRIVATE, TEMPORARY};

/// The file whose time of change is when the cache was last pruned.
pub const MARK: &str = ".pruned";

pub const HOUR: Duration = Duration::from_secs(3600);
pub const DAY: Duration = Duration::from_secs(24 * 3600);

/// How long an entry that nothing uses is kept.
pub const UNUSED: Duration = Duration::from_secs(14 * 24 * 3600);

pub fn set(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|x| !x.is_empty())
}

/// Where the system has the caches of a user.
pub fn user_directory() -> Result<PathBuf, String> {
    let home = || set("HOME").map(PathBuf::from);
    if cfg!(windows) {
        let dir = set("LocalAppData").map(PathBuf::from);
        return dir.ok_or_else(|| "%LocalAppData% is not defined".to_string());
    }
    if cfg!(target_os = "macos") {
        let home = home().ok_or("$HOME is not defined")?;
        return Ok(home.join("Library/Caches"));
    }
    match set("XDG_CACHE_HOME").map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => Ok(dir),
        Some(_) => Err("path in $XDG_CACHE_HOME is relative".to_string()),
        None => match home() {
            Some(home) => Ok(home.join(".cache")),
            None => Err("neither $XDG_CACHE_HOME nor $HOME are defined".to_string()),
        },
    }
}

/// What a prune removed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pruned {
    pub entries: usize,
    /// How many octets its files had.
    pub size: u64,
}

impl Pruned {
    pub fn add(&mut self, more: Pruned) {
        self.entries += more.entries;
        self.size += more.size;
    }

    /// Removes the entry at `path`. The next prune tries one that stays again.
    pub fn remove(&mut self, path: &Path) {
        let size = size(path).unwrap_or_default();
        if disk::remove_tree(path).is_ok() {
            let entries = 1;
            self.add(Pruned { entries, size });
        }
    }
}

/// How many octets the files at `path` and below it have. No link is followed.
pub fn size(path: &Path) -> io::Result<u64> {
    let kind = match fs::symlink_metadata(path) {
        Err(why) if why.kind() == ErrorKind::NotFound => return Ok(0),
        kind => kind?,
    };
    if !kind.is_dir() {
        return Ok(if kind.is_file() { kind.len() } else { 0 });
    }
    let mut out = 0;
    for entry in fs::read_dir(path)? {
        out += size(&entry?.path())?;
    }
    Ok(out)
}

/// Removes the entries of the cache's directory `dir` that nothing has used
/// for `unused`.
pub fn prune_entries(dir: &Path, unused: Duration) -> Pruned {
    let mut out = Pruned::default();
    for (name, _) in names(dir).unwrap_or_default() {
        let path = dir.join(&name);
        if name != MARK && is_old(&path, &name, unused) {
            out.remove(&path);
        }
    }
    out
}

/// Whether the entry `name` at `path` has gone unused for `unused`. One that
/// is being written has an hour.
pub fn is_old(path: &Path, name: &str, unused: Duration) -> bool {
    let unused = match name.starts_with(TEMPORARY) {
        true => HOUR,
        false => unused,
    };
    age(path).is_some_and(|x| x >= unused)
}

/// The names in `dir` that are of directories.
pub fn directories_in(dir: &Path) -> Vec<String> {
    let all = names(dir).unwrap_or_default().into_iter();
    all.filter(|x| x.1).map(|x| x.0).collect()
}

/// Whether `name` is digits of a hash.
pub fn is_hex(name: &str) -> bool {
    { name.bytes() }.all(|x| matches!(x, b'0'..=b'9' | b'a'..=b'f'))
}

/// Marks the cache's directory `dir` as pruned now. It is false for one that
/// is not there or cannot be marked, which is not to be pruned.
pub fn mark_pruned(dir: &Path) -> bool {
    dir.is_dir() && disk::replace(&dir.join(MARK), b"", PRIVATE).is_ok()
}

/// What is no entry of a cache: a path, its name and its kind have the path of
/// what no cache writes, when that is so.
type Foreign<'a> = &'a mut dyn FnMut(&Path, &str, fs::FileType) -> io::Result<Option<PathBuf>>;

/// The first entry of the cache's directory `dir` that `find` has a path for.
/// What is being written, and the mark of a prune, are every cache's.
pub fn foreign_entry(dir: &Path, find: Foreign) -> io::Result<Option<PathBuf>> {
    let kind = match fs::metadata(dir) {
        Err(why) if why.kind() == ErrorKind::NotFound => return Ok(None),
        kind => kind?,
    };
    if !kind.is_dir() {
        return Ok(Some(dir.to_path_buf()));
    }
    let mut all = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    all.sort_by_key(|x| x.file_name());
    for entry in all {
        let (name, kind) = (entry.file_name(), entry.file_type()?);
        let name = name.to_string_lossy();
        if name.starts_with(TEMPORARY) || name == MARK && kind.is_file() {
            continue;
        }
        if let Some(path) = find(&entry.path(), &name, kind)? {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// Removes all that the cache's directory `dir` holds, and keeps `dir`.
pub fn clean(dir: &Path) -> io::Result<()> {
    let all = match fs::read_dir(dir) {
        Err(why) if why.kind() == ErrorKind::NotFound => return Ok(()),
        all => all?.collect::<io::Result<Vec<_>>>()?,
    };
    let removed = all.iter().map(|x| disk::remove_tree(&x.path()));
    // Each is tried, whatever came of the ones before it.
    let removed: Vec<_> = removed.collect();
    removed.into_iter().collect()
}

/// How long ago `path` was changed.
pub fn age(path: &Path) -> Option<Duration> {
    let changed = fs::symlink_metadata(path).and_then(|x| x.modified()).ok()?;
    SystemTime::now().duration_since(changed).ok()
}

/// `octets` in lowercase digits.
pub fn hex(octets: &[u8]) -> String {
    octets.iter().map(|x| format!("{x:02x}")).collect()
}

/// Marks `path` as used now, at most once an hour, so that it is not removed
/// as unused.
pub fn mark_used(path: &Path) {
    if age(path).is_some_and(|x| x > HOUR) {
        // A cache that cannot be marked is still read.
        let _ = File::open(path).and_then(|x| x.set_modified(SystemTime::now()));
    }
}
