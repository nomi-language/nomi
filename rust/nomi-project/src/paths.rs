//! Paths, as Go's `path` and `path/filepath` work on their text, and what is
//! on the disk at one.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// A slash path with no `.`, no empty name and no name before a `..`.
pub(crate) fn clean(path: &str) -> String {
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
    below(&here.join(path), "")
}

/// The slash path that leads from `base` to `dir`.
pub(crate) fn from_to(base: &Path, dir: &Path) -> String {
    let (base, dir) = (absolute(base), absolute(dir));
    let (mut up, mut down) = (base.components().peekable(), dir.components().peekable());
    while up.peek().is_some() && up.peek() == down.peek() {
        up.next();
        down.next();
    }
    let up = up.map(|_| "..".to_string());
    let down = down.map(|x| x.as_os_str().to_string_lossy().into_owned());
    let names: Vec<String> = up.chain(down).collect();
    match names.is_empty() {
        true => ".".to_string(),
        false => names.join("/"),
    }
}

/// Whether the two are one directory, by whatever name.
pub(crate) fn is_same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The names in the directory `dir`, in order, each with whether it is a
/// directory and no link to one. None when `dir` cannot be read.
pub(crate) fn names(dir: &Path) -> Option<Vec<(String, bool)>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let is_dir = entry.file_type().is_ok_and(|x| x.is_dir());
        out.push((entry.file_name().to_string_lossy().into_owned(), is_dir));
    }
    out.sort();
    Some(out)
}
