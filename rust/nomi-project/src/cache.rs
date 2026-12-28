//! The package cache, which holds each repository at a tag as a tree,
//! `<host>/<path>@<tag>`, with a list of its files beside it, `…+files`. The
//! `nomi` command fills it.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::version::Release;

/// The variable that names the cache's directory.
const VARIABLE: &str = "NOMI_PACKAGE_CACHE";

/// The user's cache, or None when the environment has no place for it.
pub(crate) fn of_user() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|x| !x.is_empty());
    if let Some(dir) = set(VARIABLE) {
        return Some(dir.into());
    }
    let home = || set("HOME").map(PathBuf::from);
    let dir = if cfg!(windows) {
        set("LocalAppData")?.into()
    } else if cfg!(target_os = "macos") {
        home()?.join("Library/Caches")
    } else {
        let named = set("XDG_CACHE_HOME").map(PathBuf::from);
        named.or_else(|| Some(home()?.join(".cache")))?
    };
    Some(dir.join("nomi/packages"))
}

/// What the cache holds of a package.
pub(crate) enum Held {
    Nothing,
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
    pub link: Option<String>,
}

/// A line of the list: a file's SHA-256, or `link`, and its path.
struct Entry<'a> {
    sum: &'a str,
    path: &'a str,
}

/// Looks for `package`. A tree without its list, or a list without its tree,
/// is what is left of one that something removed in part, and counts as
/// nothing.
pub(crate) fn look(cache: &Path, package: &Release) -> Result<Held, String> {
    let (repo, tag) = (escape(&package.id.repo), escape(&package.version));
    let tree = cache.join(format!("{repo}@{tag}"));
    let list = cache.join(format!("{repo}@{tag}+files"));
    let is_tree = fs::symlink_metadata(&tree).is_ok_and(|x| x.is_dir());
    if !is_tree || !list.is_file() {
        return Ok(Held::Nothing);
    }
    let text = fs::read(&list).map_err(|why| format!("open {}: {why}", list.display()))?;
    let text = String::from_utf8_lossy(&text);
    let mut commit = "";
    let mut entries = Vec::new();
    for line in text.lines() {
        match line.split_once(' ') {
            Some(("commit", named)) if commit.is_empty() => commit = named,
            Some((sum, path)) => entries.push(Entry { sum, path }),
            None => {
                let (list, line) = (list.display(), nomi_text::quote::quote(line.as_bytes()));
                return Err(format!("{list}: a line is a sum and a path: {line}"));
            }
        }
    }
    let subdir = &*package.id.subdir;
    let inside = |entry: &Entry| match subdir {
        "" => true,
        _ => below(entry, subdir) != entry.path,
    };
    entries.retain(inside);
    let dir = crate::paths::below(&tree, subdir);
    let (links, files): (Vec<_>, Vec<_>) = entries.iter().partition(|x| x.sum == "link");
    if !dir.is_dir() {
        return Ok(match files.is_empty() {
            true => Held::NoDirectory,
            false => Held::Nothing,
        });
    }
    let mut sums = String::new();
    for file in files {
        sums.push_str(&format!("{}  {}\n", file.sum, below(file, subdir)));
    }
    let sum = nomi_crypto::sha256(sums.as_bytes());
    for used in [&tree, &list] {
        mark_used(used);
    }
    Ok(Held::Package(Copy {
        dir,
        commit: commit.to_string(),
        hash: format!("sha256:{}", hex(&sum)),
        link: links.first().map(|x| x.path.to_string()),
    }))
}

/// The entry's path from `subdir`, or from the root when it is not in it.
fn below<'a>(entry: &Entry<'a>, subdir: &str) -> &'a str {
    let rest = entry.path.strip_prefix(subdir);
    let rest = rest.and_then(|x| x.strip_prefix('/'));
    rest.unwrap_or(entry.path)
}

pub(crate) fn hex(octets: &[u8]) -> String {
    octets.iter().map(|x| format!("{x:02x}")).collect()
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

/// Marks `path` as used now, at most once an hour, so that `nomi` does not
/// remove it as unused.
fn mark_used(path: &Path) {
    let now = SystemTime::now();
    let changed = fs::metadata(path).and_then(|x| x.modified());
    let is_old = |x| {
        now.duration_since(x)
            .is_ok_and(|x| x > Duration::from_secs(3600))
    };
    if changed.is_ok_and(is_old) {
        // A cache that cannot be marked is still read.
        let _ = File::open(path).and_then(|x| x.set_modified(now));
    }
}
