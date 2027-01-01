//! The package cache, which holds each repository at a tag as a tree,
//! `<host>/<path>@<tag>`, with a list of its files beside it, `…+files`.
//! [`crate::packages`] fills it.
//!
//! The list is written before the tree is renamed to its place, so a tree with
//! a list is whole. The files are read-only. The hash that `nomi.lock` has is
//! held to the list alone, so a file that is changed in its place is not found.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nomi_cache::disk::{self, PRIVATE, TEMPORARY};
use nomi_cache::{
    age, foreign_entry, hex, is_old, mark_pruned, mark_used, set, user_directory, Pruned, DAY,
    MARK, UNUSED,
};

use crate::manifest;
use crate::paths::slashed;
use crate::version::Release;

/// The variable that names the cache's directory.
const VARIABLE: &str = "NOMI_PACKAGE_CACHE";

/// What a fetch and a strict load say when there is no cache.
pub(crate) const NO_CACHE: &str =
    "no package cache: NOMI_PACKAGE_CACHE is unset, and the environment names no home directory";

/// The user's cache, or None when the environment has no place for it.
pub(crate) fn of_user() -> Option<PathBuf> {
    root().ok()
}

/// The package cache's directory.
pub fn root() -> Result<PathBuf, String> {
    if let Some(dir) = set(VARIABLE) {
        return Ok(dir.into());
    }
    let dir = user_directory();
    let dir = dir.map_err(|why| format!("no package cache: {VARIABLE} is unset and {why}"))?;
    Ok(dir.join("nomi/packages"))
}

/// What the cache holds of a package.
pub(crate) enum Held {
    Nothing,
    /// A tree without its list, a list without its tree, or a tree that lacks
    /// the package although its list has files of it: what is left of a
    /// repository that something removed in part.
    Incomplete,
    /// The repository, which has no such directory.
    NoDirectory,
    Package(Copy),
}

pub(crate) struct Copy {
    pub dir: PathBuf,
    /// The commit that the tag named when it was fetched.
    pub commit: String,
    /// The hash of the package's files, as `nomi.lock` writes it.
    pub hash: String,
    /// The first link that the package's directory held, which was left out.
    link: Option<String>,
}

impl Copy {
    /// The directory of the package, which the copy is of, when it is one that
    /// a program can use.
    pub fn usable(self, package: &Release) -> Result<PathBuf, String> {
        if let Some(link) = self.link {
            return Err(format!("{package} holds {link}, a link: nomi installs only files and directories, so a package's directory may hold no link"));
        }
        match self.dir.join(manifest::FILE).is_file() {
            true => Ok(self.dir),
            false => Err(format!(
                "{package} has no nomi.toml, so it is not a Nomi package"
            )),
        }
    }
}

/// A file of a repository, or a link, which is not installed.
#[derive(Debug, PartialEq)]
pub(crate) struct Entry {
    /// The slash path from the repository's root.
    pub path: String,
    /// The SHA-256 of its octets in base 16. None is a link.
    pub sum: Option<String>,
}

impl Entry {
    /// The entry's path from `subdir`, when it is in it.
    fn below(&self, subdir: &str) -> Option<&str> {
        match subdir {
            "" => Some(&self.path),
            _ => self.path.strip_prefix(subdir)?.strip_prefix('/'),
        }
    }
}

/// The hash of the package in `subdir` of a repository that holds `entries`,
/// which are in order.
pub(crate) fn hash(entries: &[Entry], subdir: &str) -> String {
    let mut sums = String::new();
    for entry in entries {
        if let (Some(sum), Some(path)) = (&entry.sum, entry.below(subdir)) {
            sums.push_str(&format!("{sum}  {path}\n"));
        }
    }
    format!("sha256:{}", hex(&nomi_crypto::sha256(sums.as_bytes())))
}

/// Where a repository at a version is.
pub(crate) struct Place {
    pub tree: PathBuf,
    list: PathBuf,
}

impl Place {
    pub fn of(cache: &Path, repo: &str, version: &str) -> Place {
        let name = format!("{}@{}", escape(repo), escape(version));
        Place {
            tree: cache.join(&name),
            // A tag has no `+`, so this is the tree of none.
            list: cache.join(name + "+files"),
        }
    }

    /// The directory that the tree is in, and the tree's name there.
    pub fn parent(&self) -> (&Path, String) {
        let name = self.tree.file_name().unwrap_or_default();
        let dir = self.tree.parent().unwrap_or(Path::new("."));
        (dir, name.to_string_lossy().into_owned())
    }

    /// The commit that the list names, and the entries.
    fn read(&self) -> Result<(String, Vec<Entry>), String> {
        let at = slashed(&self.list);
        let text = fs::read(&self.list).map_err(|why| format!("open {at}: {why}"))?;
        let text = String::from_utf8_lossy(&text);
        let mut commit = "";
        let mut entries = Vec::new();
        for line in text.lines() {
            match line.split_once(' ') {
                Some(("commit", named)) if commit.is_empty() => commit = named,
                Some((sum, path)) => entries.push(Entry {
                    path: path.to_string(),
                    sum: (sum != "link").then(|| sum.to_string()),
                }),
                None => {
                    let line = nomi_text::quote::quote(line.as_bytes());
                    return Err(format!("{at}: a line is a sum and a path: {line}"));
                }
            }
        }
        Ok((commit.to_string(), entries))
    }
}

/// Looks for `package`. Its hash is of the list of sums, and the files are not
/// held to that list.
pub(crate) fn look(cache: &Path, package: &Release) -> Result<Held, String> {
    let place = Place::of(cache, &package.id.repo, &package.version);
    let tree = fs::symlink_metadata(&place.tree).map(|x| x.is_dir());
    let list = fs::metadata(&place.list).map(|x| !x.is_dir());
    match (tree, list) {
        (Err(_), Err(_)) => return Ok(Held::Nothing),
        (Ok(true), Ok(true)) => {}
        _ => return Ok(Held::Incomplete),
    }
    let subdir = &*package.id.subdir;
    let dir = crate::paths::below(&place.tree, subdir);
    if !dir.is_dir() {
        let is_file = |x: &Entry| x.sum.is_some() && x.below(subdir).is_some();
        return Ok(match place.read() {
            Ok((_, entries)) if !entries.iter().any(is_file) => Held::NoDirectory,
            _ => Held::Incomplete,
        });
    }
    let (commit, entries) = place.read()?;
    for used in [&place.tree, &place.list] {
        mark_used(used);
    }
    let is_link = |x: &&Entry| x.sum.is_none() && x.below(subdir).is_some();
    Ok(Held::Package(Copy {
        dir,
        commit,
        hash: hash(&entries, subdir),
        link: entries.iter().find(is_link).map(|x| x.path.clone()),
    }))
}

/// Puts the tree `made`, which is beside its place, into the cache as
/// `package`'s repository, whose version names `commit`. When another process
/// was first, its copy stays.
pub(crate) fn install(
    cache: &Path,
    package: &Release,
    commit: &str,
    (made, entries): (&Path, &[Entry]),
) -> Result<(), String> {
    remove_incomplete(cache, package)?;
    disk::seal(made);
    let place = Place::of(cache, &package.id.repo, &package.version);
    let mut list = format!("commit {commit}\n");
    for Entry { path, sum } in entries {
        let sum = sum.as_deref().unwrap_or("link");
        list.push_str(&format!("{sum} {path}\n"));
    }
    let said = |why| format!("write {}: {why}", slashed(&place.list));
    disk::replace(&place.list, list.as_bytes(), PRIVATE).map_err(said)?;
    match fs::rename(made, &place.tree) {
        Err(why) if !place.tree.is_dir() => {
            Err(format!("rename to {}: {why}", slashed(&place.tree)))
        }
        _ => Ok(()),
    }
}

/// Removes the tree of `package`'s repository when the cache holds the
/// repository in part. The tree is renamed first, so that no reader sees less
/// of it.
fn remove_incomplete(cache: &Path, package: &Release) -> Result<(), String> {
    let is_part = || matches!(look(cache, package), Ok(Held::Incomplete));
    if !is_part() {
        return Ok(());
    }
    let place = Place::of(cache, &package.id.repo, &package.version);
    let (dir, name) = place.parent();
    let aside = disk::beside(dir, &name);
    // Windows refuses the rename for as long as another process reads a file
    // of the tree.
    let until = Instant::now() + Duration::from_secs(2);
    let failed = |why| format!("remove {}: {why}", slashed(&place.tree));
    loop {
        let why = match fs::rename(&place.tree, &aside) {
            Ok(()) => return disk::remove_tree(&aside).map_err(failed),
            Err(why) if why.kind() == ErrorKind::NotFound || !is_part() => return Ok(()),
            Err(why) => why,
        };
        if why.kind() != ErrorKind::PermissionDenied || Instant::now() > until {
            return Err(failed(why));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Removes each repository that nothing has used for two weeks, and what a
/// fetch left unfinished an hour ago. It is done once a day.
pub(crate) fn prune(cache: &Path) {
    if age(&cache.join(MARK)).is_none_or(|x| x >= DAY) {
        prune_now(cache);
    }
}

/// `prune`, whenever it was last done.
pub fn prune_now(cache: &Path) -> Pruned {
    let mut out = Pruned::default();
    if mark_pruned(cache) {
        prune_below(cache, &mut out);
    }
    out
}

fn prune_below(dir: &Path, out: &mut Pruned) {
    for (name, is_dir) in disk::names(dir).unwrap_or_default() {
        let path = dir.join(&name);
        if !name.starts_with(TEMPORARY) && !name.contains('@') {
            if is_dir {
                prune_below(&path, out);
            }
        } else if is_old(&path, &name, UNUSED) {
            out.remove(&path);
        }
    }
}

/// The first entry below `dir` that the package cache does not write.
pub fn foreign(dir: &Path) -> io::Result<Option<PathBuf>> {
    foreign_entry(dir, &mut |path, name, kind| {
        let is_own = match name.contains('@') {
            false if kind.is_dir() => return foreign(path),
            false => false,
            true if name.ends_with("+files") => kind.is_file(),
            true => kind.is_dir(),
        };
        Ok((!is_own).then(|| path.to_path_buf()))
    })
}

/// `name` with each capital as `!` and its small letter, so that two names
/// are two directories where a file system does not tell them apart.
fn escape(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('!');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    use nomi_cache::disk::Temporary;

    /// A repository is removed when it is old, a new one stays, and so does
    /// all of it when the cache was pruned today.
    #[test]
    fn prunes_what_is_old_once_a_day() -> std::io::Result<()> {
        let dir = Temporary::new(&std::env::temp_dir(), "prune")?;
        let cache = dir.path();
        let host = cache.join("example.com/a");
        let old = SystemTime::now() - Duration::from_secs(15 * 24 * 3600);
        let make = |name: &str| -> std::io::Result<PathBuf> {
            let tree = host.join(name);
            fs::create_dir_all(tree.join("in"))?;
            fs::write(tree.join("in/x.nomi"), "")?;
            disk::seal(&tree);
            Ok(tree)
        };
        let (stale, fresh) = (make("x@v1.0.0")?, make("x@v1.1.0")?);
        let (left, now) = (make(".tmp-x@v1.0.0-1")?, make(".tmp-x@v1.0.0-2")?);
        for path in [&stale, &left] {
            disk::set_modified(path, old)?;
        }
        prune(cache);
        let there = || [&stale, &fresh, &left, &now].map(|x| x.exists());
        assert_eq!(there(), [false, true, false, true]);
        disk::set_modified(&fresh, old)?;
        prune(cache);
        assert!(fresh.exists(), "it was pruned a moment ago");
        disk::set_modified(&cache.join(MARK), old)?;
        prune(cache);
        assert_eq!(there(), [false, false, false, true]);
        Ok(())
    }
}
