//! `nomi cache`: where each cache of `nomi` is, how large it is, and its
//! removal, whole or of what is old (cmd/nomi/cache_cmd.go).
//!
//! Only the package cache is one that this command fills. The others are those
//! of the Go command on the same machine: `artifacts` (internal/artifactcache,
//! internal/progcache, internal/stdwasm), `runners` (internal/runners) and
//! `std` (internal/stdcache). Their layouts are read here and written nowhere.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use nomi_compile::command::Ended;
use nomi_project::cache::{
    self, age, clean, foreign_entry, mark_pruned, prune_entries, size, Pruned, UNUSED,
};
use nomi_project::packages::command::columns;
use nomi_text::quote::quote;
use nomi_vm::{write_standard, Json, Standard};

pub const USAGE: &str = "usage: nomi cache [clean|prune [packages|artifacts|runners|std]]

nomi cache prints each cache's directory and the size of what it holds.
nomi cache clean removes what every cache holds, and with a name, what
that cache holds. nomi cache prune removes now what each cache removes by
age on its own, what nothing has used for long enough, and with a name,
from that cache alone. Both refuse a directory a cache's environment
variable names that holds anything the cache does not write, and remove
nothing.";

struct Cache {
    name: &'static str,
    /// The variable that names its directory.
    variable: &'static str,
    /// Its directory, or None when it is turned off.
    dir: fn() -> Result<Option<PathBuf>, String>,
    /// The first entry of the directory that the cache does not write.
    foreign: fn(&Path) -> io::Result<Option<PathBuf>>,
    prune: fn(&Path) -> Pruned,
}

const CACHES: &[Cache] = &[
    Cache {
        name: "packages",
        variable: "NOMI_PACKAGE_CACHE",
        dir: || cache::root().map(Some),
        foreign: cache::foreign,
        prune: cache::prune_now,
    },
    Cache {
        name: "artifacts",
        variable: "NOMI_ARTIFACT_CACHE",
        dir: || {
            let user = || cache::user_directory().ok();
            Ok(match set("NOMI_ARTIFACT_CACHE") {
                Some(dir) if dir == *"off" => None,
                Some(dir) => Some(dir),
                None => user().map(|x| x.join("nomi/artifacts")),
            })
        },
        foreign: |dir| {
            foreign_entry(dir, &mut |kind, _, of| match of.is_dir() {
                false => Ok(Some(kind.to_path_buf())),
                true => foreign_entry(kind, &mut |path, name, _| {
                    let hash = name.split('.').next().unwrap_or_default();
                    let is_own = hash.len() >= 2 && is_hex(hash);
                    Ok((!is_own).then(|| path.to_path_buf()))
                }),
            })
        },
        prune: prune_artifacts,
    },
    Cache {
        name: "runners",
        variable: "NOMI_RUNNER_CACHE_ROOT",
        dir: || {
            let failed = |why| format!("locating user cache dir: {why}");
            match set("NOMI_RUNNER_CACHE_ROOT") {
                Some(dir) => Ok(Some(dir)),
                None => {
                    let user = cache::user_directory().map_err(failed)?;
                    Ok(Some(user.join("nomi/builds")))
                }
            }
        },
        foreign: |dir| {
            foreign_entry(dir, &mut |path, name, kind| {
                let is_named = is_key(name) || name == RELEASES || name.starts_with(TRASH);
                Ok((!is_named || !kind.is_dir()).then(|| path.to_path_buf()))
            })
        },
        prune: prune_runners,
    },
    Cache {
        name: "std",
        variable: "NOMI_STD_CACHE_ROOT",
        dir: || {
            let home = || Some(set("HOME")?.join(".cache/nomi"));
            let base = set("NOMI_STD_CACHE_ROOT").or_else(home);
            let base = base.unwrap_or_else(|| std::env::temp_dir().join("nomi-cache"));
            Ok(Some(base.join("std")))
        },
        foreign: |dir| {
            foreign_entry(dir, &mut |path, name, kind| {
                Ok((!is_key(name) || !kind.is_dir()).then(|| path.to_path_buf()))
            })
        },
        prune: |dir| prune_entries(dir, UNUSED),
    },
];

fn set(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os(name).filter(|x| !x.is_empty());
    dir.map(PathBuf::from)
}

fn is_hex(name: &str) -> bool {
    { name.bytes() }.all(|x| matches!(x, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `name` is one that a runner's directory has, or a version of std.
fn is_key(name: &str) -> bool {
    name.len() == 16 && is_hex(name)
}

pub fn cache(args: &[String]) -> Ended {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (verb, name) = match words[..] {
        [] => return list(),
        [verb @ ("clean" | "prune")] => (verb, None),
        [verb @ ("clean" | "prune"), name] => (verb, Some(name)),
        _ => return Err(USAGE.to_string()),
    };
    let mut chosen: Vec<&Cache> = CACHES.iter().collect();
    if let Some(name) = name {
        chosen.retain(|x| x.name == name);
        if chosen.is_empty() {
            let name = quote(name.as_bytes());
            return Err(format!("nomi cache {verb}: no cache is named {name}; the caches are packages, artifacts, runners and std"));
        }
    }
    let dirs = directories(verb, &chosen)?;
    let (mut rows, mut failed) = (Vec::new(), Vec::new());
    for (cache, dir) in chosen.into_iter().zip(dirs) {
        let Some(dir) = dir else {
            rows.push(cache.off());
            continue;
        };
        let came = match verb {
            "prune" => match (cache.prune)(&dir) {
                Pruned { entries: 0, .. } => "nothing old enough".to_string(),
                Pruned { entries, size } => {
                    let entries = match entries {
                        1 => "1 entry".to_string(),
                        _ => format!("{entries} entries"),
                    };
                    format!("removed {entries}, {}", in_units(size))
                }
            },
            _ => match size(&dir).and_then(|x| clean(&dir).map(|()| x)) {
                Ok(0) => "empty".to_string(),
                Ok(size) => format!("removed {}", in_units(size)),
                Err(why) => {
                    let (name, why) = (cache.name, nomi_host::words(&why));
                    failed.push(format!("nomi cache clean: {name}: {why}"));
                    "not all removed".to_string()
                }
            },
        };
        rows.push(cache.row(&dir, came));
    }
    write_standard(Standard::Output, columns(&rows).as_bytes());
    match failed.is_empty() {
        true => Ok(0),
        false => Err(failed.join("\n")),
    }
}

impl Cache {
    fn off(&self) -> Vec<String> {
        vec![
            self.name.to_string(),
            format!("off ({}=off)", self.variable),
        ]
    }

    fn row(&self, dir: &Path, came: String) -> Vec<String> {
        vec![self.name.to_string(), dir.display().to_string(), came]
    }
}

fn list() -> Ended {
    let mut rows = Vec::new();
    for cache in CACHES {
        let failed = |why: String| format!("nomi cache: {}: {why}", cache.name);
        let Some(dir) = (cache.dir)().map_err(failed)? else {
            rows.push(cache.off());
            continue;
        };
        let size = size(&dir).map_err(|why| failed(nomi_host::words(&why)))?;
        rows.push(cache.row(
            &dir,
            match size {
                0 => "empty".to_string(),
                _ => in_units(size),
            },
        ));
    }
    write_standard(Standard::Output, columns(&rows).as_bytes());
    Ok(0)
}

/// The directory of each of `chosen`. One that a variable names and that holds
/// what its cache does not write ends the command before anything is removed.
fn directories(verb: &str, chosen: &[&Cache]) -> Result<Vec<Option<PathBuf>>, String> {
    let find = |cache: &&Cache| {
        let Cache { name, variable, .. } = cache;
        let failed = |why: String| format!("nomi cache {verb}: {name}: {why}");
        let dir = (cache.dir)().map_err(failed)?;
        let Some(named) = dir.as_ref().filter(|_| set(variable).is_some()) else {
            return Ok(dir);
        };
        let foreign = (cache.foreign)(named).map_err(|why| failed(nomi_host::words(&why)))?;
        let Some(foreign) = foreign else {
            return Ok(dir);
        };
        let (named, foreign) = (named.display(), foreign.display());
        Err(format!("nomi cache {verb}: {named} holds {foreign}, which the {name} cache does not write, so {variable} may name a directory that is not the cache. Nothing was removed"))
    };
    chosen.iter().map(find).collect()
}

/// `512 B`, `1.5 KiB`, `3.2 MiB`, `1.1 GiB`.
fn in_units(octets: u64) -> String {
    if octets < 1024 {
        return format!("{octets} B");
    }
    let mut size = octets as f64 / 1024.0;
    let mut unit = "KiB";
    for (above, next) in [(1 << 20, "MiB"), (1 << 30, "GiB")] {
        if octets >= above {
            (size, unit) = (size / 1024.0, next);
        }
    }
    format!("{size:.1} {unit}")
}

const DAY: Duration = Duration::from_secs(24 * 3600);

/// The names in `dir` that are of directories.
fn directories_in(dir: &Path) -> Vec<String> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    let all = all.filter(|x| x.file_type().is_ok_and(|x| x.is_dir()));
    let mut all: Vec<String> = all
        .map(|x| x.file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

/// What a build of the compiler keeps of std goes after a day, a program's
/// records after five, and compiled WebAssembly after two weeks.
fn prune_artifacts(root: &Path) -> Pruned {
    let mut out = prune_entries(&root.join("std"), DAY);
    for kind in directories_in(root) {
        let dir = root.join(kind);
        // A record is in the directory of its key's first two digits.
        let mut records = directories_in(&dir);
        records.retain(|x| x.len() == 2 && is_hex(x));
        if !records.is_empty() && mark_pruned(&dir) {
            for records in records {
                out.add(prune_entries(&dir.join(records), 5 * DAY));
            }
        }
    }
    let modules = root.join("wasm");
    if mark_pruned(&modules) {
        out.add(prune_entries(&modules, UNUSED));
    }
    out
}

/// The directory of the runners that releases carry, one for each release.
const RELEASES: &str = "nomi-vm";
/// What starts the name of a runner's directory that is being removed.
const TRASH: &str = ".trash-";
/// The file of a runner's directory that says which compiler it is of. Its
/// time of change is when the runner was last used.
const ORIGIN: &str = "origin.json";
/// How many runners are kept, unless the variable names another count.
const KEPT: i64 = 256;
const KEPT_VARIABLE: &str = "NOMI_RUNNER_CACHE_MAX_ENTRIES";
/// How long a runner that is in use is safe.
const IN_USE: Duration = Duration::from_secs(3600);

fn prune_runners(root: &Path) -> Pruned {
    let mut out = evict(root).unwrap_or_default();
    let releases = root.join(RELEASES);
    if mark_pruned(&releases) {
        out.add(prune_entries(&releases, UNUSED));
    }
    out
}

struct Runner {
    name: String,
    used: SystemTime,
    is_old: bool,
    is_in_use: bool,
}

/// Removes each runner whose compiler is not there any more, each that nothing
/// has used for two weeks, and then the oldest of those that are too many.
fn evict(root: &Path) -> io::Result<Pruned> {
    let mut out = Pruned::default();
    let named = std::env::var(KEPT_VARIABLE).ok();
    let kept = named.and_then(|x| x.parse().ok()).unwrap_or(KEPT);
    let Ok(kept @ 1..) = usize::try_from(kept) else {
        return Ok(out);
    };
    fs::read_dir(root)?;
    let mut names = directories_in(root);
    for name in names.iter().filter(|x| x.starts_with(TRASH)) {
        // What stays is removed the next time.
        let _ = fs::remove_dir_all(root.join(name));
    }
    mark_pruned(root);
    names.retain(|x| is_key(x));
    let mut runners: Vec<Runner> = names.into_iter().map(|x| runner(root, x)).collect();
    // The newest first.
    runners.sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.name.cmp(&b.name)));
    let mut count = 0;
    for x in runners {
        count += usize::from(!x.is_old);
        if x.is_in_use || !x.is_old && count <= kept {
            continue;
        }
        let dir = root.join(&x.name);
        // It may have been used since.
        let used = dir.join(ORIGIN).metadata().and_then(|x| x.modified());
        let trash = root.join(format!("{TRASH}{}", x.name));
        if used.is_ok_and(|now| now > x.used) || fs::rename(&dir, &trash).is_err() {
            continue;
        }
        out.remove(&trash);
    }
    Ok(out)
}

fn runner(root: &Path, name: String) -> Runner {
    let dir = root.join(&name);
    let origin = dir.join(ORIGIN);
    let marked = Some(&origin).filter(|x| x.exists()).unwrap_or(&dir);
    let used = marked.metadata().and_then(|x| x.modified());
    let used = used.unwrap_or(SystemTime::UNIX_EPOCH);
    let text = fs::read_to_string(&origin).unwrap_or_default();
    let origin = Json::parse(&text).unwrap_or(Json::Null);
    let compiler = origin.get("compiler_root").and_then(Json::str);
    let is_gone = |path: &str| {
        let why = fs::metadata(path).err();
        !path.is_empty() && why.is_some_and(|x| x.kind() == io::ErrorKind::NotFound)
    };
    let is_dead = compiler.is_some_and(is_gone);
    let since = age(marked).unwrap_or_default();
    let is_in_use = since < IN_USE;
    Runner {
        name,
        used,
        is_old: !is_in_use && (is_dead || since >= UNUSED),
        is_in_use,
    }
}
