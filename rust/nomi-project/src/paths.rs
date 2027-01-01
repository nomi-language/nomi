//! Paths, as Go's `path` and `path/filepath` work on their text, and what is
//! on the disk at one.
//!
//! A path of this crate is never one that Windows starts with `\\?\`, which
//! equals no other path to the same file and takes no `/`.

use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// A slash path with no `.`, no empty name and no name before a `..`.
pub fn clean(path: &str) -> String {
    let root = path.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." if out.last().is_some_and(|x| *x != "..") => _ = out.pop(),
            ".." if root => {}
            _ => out.push(name),
        }
    }
    match (root, out.join("/")) {
        (true, rest) => format!("/{rest}"),
        (false, rest) if rest.is_empty() => ".".to_string(),
        (false, rest) => rest,
    }
}

/// `dir` and the slash path `path` below it, or `path` when it starts at a
/// root, each `..` taken out by its text.
pub(crate) fn below(dir: &Path, path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in dir.join(path).components() {
        let named = matches!(out.components().next_back(), Some(Component::Normal(_)));
        match part {
            Component::CurDir => {}
            Component::ParentDir if named => _ = out.pop(),
            Component::ParentDir if out.has_root() => {}
            _ => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// `path` from the root of its file system.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    plain(below(&here.join(path), ""))
}

/// `path` as text, with `/` between its names on every system.
pub fn slashed(path: &Path) -> String {
    let text = path.display().to_string();
    match cfg!(windows) {
        true => nomi_text::path::slashed(&text),
        false => text,
    }
}

/// `path` without the `\\?\` of Windows.
pub(crate) fn plain(path: PathBuf) -> PathBuf {
    let is_odd = cfg!(windows) && path.to_str().is_some_and(|x| x.starts_with(r"\\?\"));
    match is_odd {
        true => slashed(&path).into(),
        false => path,
    }
}

/// The slash path that leads from `base` to `dir`, which is `dir` itself from
/// another drive.
pub(crate) fn from_to(base: &Path, dir: &Path) -> String {
    let (base, dir) = (absolute(base), absolute(dir));
    let [up, down] = [&base, &dir].map(|x| x.components().collect::<Vec<_>>());
    way(&up, &down).unwrap_or_else(|| slashed(&dir))
}

/// The way from one directory to another, each by the names that lead to it
/// from the root, or None when the two have different ones.
fn way<N: PartialEq + AsRef<OsStr>>(base: &[N], dir: &[N]) -> Option<String> {
    let both = base.iter().zip(dir).take_while(|(x, y)| x == y).count();
    if both == 0 {
        return None;
    }
    let up = base[both..].iter().map(|_| "..".into());
    let down = dir[both..].iter().map(|x| x.as_ref().to_string_lossy());
    let names: Vec<_> = up.chain(down).collect();
    Some(match names.is_empty() {
        true => ".".to_string(),
        false => names.join("/"),
    })
}

/// Whether the two are one directory, by whatever name.
pub(crate) fn is_same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_on_one_drive() {
        let base = ["C:", "\\", "a", "b"];
        for (dir, want) in [
            (&["C:", "\\", "a", "b"][..], Some(".")),
            (&["C:", "\\", "a", "c", "d"], Some("../c/d")),
            (&["C:", "\\"], Some("../..")),
            (&["D:", "\\", "a", "b"], None),
        ] {
            assert_eq!(way(&base, dir).as_deref(), want);
        }
    }

    #[test]
    fn a_path_is_shown_as_the_system_reads_it() {
        let has_one = slashed(Path::new("a\\b")) == "a/b";
        // A name may have a backslash in it on any other system.
        assert_eq!(has_one, cfg!(windows));
        let here = absolute(Path::new(""));
        assert!(!here.starts_with(r"\\?\") && here.is_absolute());
    }
}
