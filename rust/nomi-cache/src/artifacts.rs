//! The artifact cache: what a command keeps of a program, so that it need not
//! work it out again.
//!
//! A record is one file, `<kind>/<the key's first two digits>/<key>`, and a
//! key is a SHA-256 in lowercase hex. The Go command's records are laid out so
//! too (internal/artifactcache, internal/progcache), in the same directory and
//! under other kinds, and each command prunes and cleans both. One that this
//! command cannot read or write is as good as none.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, UNIX_EPOCH};

use crate::disk::{self, PRIVATE};
use crate::{
    age, directories_in, foreign_entry, hex, is_hex, mark_pruned, mark_used, prune_entries, set,
    user_directory, Pruned, DAY, HOUR, MARK, UNUSED,
};

/// The variable that names the cache's directory, or is `off` for no cache.
pub const VARIABLE: &str = "NOMI_ARTIFACT_CACHE";

/// The variable that is `1` to have what comes of each record said on standard
/// error, as the Go command says it.
pub const DEBUG: &str = "NOMI_DEBUG_ARTIFACT_CACHE";

/// How long a program's record is kept that nothing uses.
const UNUSED_RECORD: Duration = Duration::from_secs(5 * 24 * 3600);

/// The cache's directory, or None when it is off or the environment has no
/// place for it.
pub fn root() -> Option<PathBuf> {
    match set(VARIABLE) {
        Some(dir) if dir == *"off" => None,
        Some(dir) => Some(dir.into()),
        None => Some(user_directory().ok()?.join("nomi/artifacts")),
    }
}

/// The commit that this command was built from ([`built_from`]).
static COMMIT: OnceLock<String> = OnceLock::new();

/// Has [`build`] name `commit`, which a command that knows its own says when it
/// starts.
pub fn built_from(commit: String) {
    let _ = COMMIT.set(commit);
}

/// What tells this build of the command from another. Std and the engine are
/// in it, so a record that names it need not name them. The commit tells two
/// releases apart whose files an installer gave one time, and the length and the
/// time tell two builds of one commit.
pub fn build() -> Option<String> {
    let file = std::env::current_exe().ok()?.metadata().ok()?;
    let made = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let commit = COMMIT.get().map_or("unknown", String::as_str);
    Some(format!("{commit} {} {}", file.len(), made.as_nanos()))
}

/// The place of one record.
#[derive(Clone, Debug)]
pub struct Record {
    /// The directory of its kind.
    kind: PathBuf,
    path: PathBuf,
    /// What [`Record::log`] calls it.
    label: String,
}

impl Record {
    /// The record of `kind` that `key` names, in the user's cache. `label` is
    /// the file that it is of.
    pub fn of(kind: &str, key: &[u8], label: String) -> Option<Record> {
        let kind = root()?.join(kind);
        let key = hex(&nomi_crypto::sha256(key));
        let path = kind.join(&key[..2]).join(&key);
        Some(Record { kind, path, label })
    }

    /// Says `what` came of the record, when [`DEBUG`] asks for that.
    pub fn log(&self, what: &str) {
        if set(DEBUG).is_some_and(|x| x == *"1") {
            let line = format!("artifact cache: {}: {what}\n", self.label);
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }

    /// What it holds, or why there is nothing.
    pub fn read(&self) -> Result<Vec<u8>, String> {
        let data = fs::read(&self.path).map_err(|why| match why.kind() {
            ErrorKind::NotFound => "no record".to_string(),
            _ => why.to_string(),
        })?;
        // It is marked as used, once an hour.
        if age(&self.path).is_some_and(|x| x >= HOUR) {
            let file = fs::File::options().append(true).open(&self.path);
            let now = std::time::SystemTime::now();
            // One that is not marked is pruned sooner.
            let _ = file.and_then(|x| x.set_modified(now));
        }
        Ok(data)
    }

    /// Writes it, and once a day removes the old records of its kind.
    pub fn store(&self, data: &[u8]) {
        if let Err(why) = disk::replace(&self.path, data, PRIVATE) {
            return self.log(&format!("not stored: {why}"));
        }
        self.log("stored");
        if age(&self.kind.join(MARK)).is_none_or(|x| x >= DAY) {
            prune_kind(&self.kind);
        }
    }
}

/// The directory of compiled WebAssembly. Each entry is a directory: the Go
/// command has one for each module, and each build of this command has one,
/// where wasmtime names what it keeps.
const MODULES: &str = "wasm";

/// The directory, whose path is absolute, where this build of the command keeps
/// the machine code of modules. It is marked as used, and once a day the
/// directories that nothing uses are removed.
pub fn modules() -> Option<PathBuf> {
    let all = std::path::absolute(root()?).ok()?.join(MODULES);
    let dir = all.join(hex(&nomi_crypto::sha256(build()?.as_bytes())));
    fs::create_dir_all(&dir).ok()?;
    mark_used(&dir);
    if age(&all.join(MARK)).is_none_or(|x| x >= DAY) {
        prune_modules(&all);
    }
    Some(dir)
}

fn prune_modules(all: &Path) -> Pruned {
    match mark_pruned(all) {
        true => prune_entries(all, UNUSED),
        false => Pruned::default(),
    }
}

/// Removes the records below `kind` that nothing uses. A kind that has no
/// directory of a key's first two digits is laid out in another way.
fn prune_kind(kind: &Path) -> Pruned {
    let mut out = Pruned::default();
    let mut records = directories_in(kind);
    records.retain(|x| x.len() == 2 && is_hex(x));
    if !records.is_empty() && mark_pruned(kind) {
        for records in records {
            out.add(prune_entries(&kind.join(records), UNUSED_RECORD));
        }
    }
    out
}

/// What a build of the compiler keeps of std goes after a day, a program's
/// records after five, and compiled WebAssembly after two weeks.
pub fn prune_now(root: &Path) -> Pruned {
    let mut out = prune_entries(&root.join("std"), DAY);
    for kind in directories_in(root) {
        out.add(prune_kind(&root.join(kind)));
    }
    out.add(prune_modules(&root.join(MODULES)));
    out
}

/// The first entry below `dir` that no command writes to the cache.
pub fn foreign(dir: &Path) -> std::io::Result<Option<PathBuf>> {
    foreign_entry(dir, &mut |kind, _, of| match of.is_dir() {
        false => Ok(Some(kind.to_path_buf())),
        true => foreign_entry(kind, &mut |path, name, _| {
            let hash = name.split('.').next().unwrap_or_default();
            let is_own = hash.len() >= 2 && is_hex(hash);
            Ok((!is_own).then(|| path.to_path_buf()))
        }),
    })
}
