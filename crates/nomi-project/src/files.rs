//! Where a program's package is, the file that an entry point names, and what
//! a directory holds.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use nomi_cache::disk::names;

use crate::manifest;
use crate::paths::{absolute, below, plain};

pub use crate::paths::slashed;

/// The directory that the imports of `file` are looked up from: the nearest
/// one above it with a `nomi.toml`, else the nearest with a `main.nomi`, else
/// its own. None above `bound` is looked at. A script with no `.nomi` is on
/// its own, whatever is above it.
pub fn root_of(file: &Path, bound: Option<&Path>) -> PathBuf {
    let file = absolute(file);
    let dir = file.parent().unwrap_or(Path::new(""));
    let bound = match file.extension() {
        Some(x) if x == "nomi" => bound.map(absolute),
        _ => Some(dir.to_path_buf()),
    };
    let up = || {
        let mut go = true;
        let within = move |x: &&Path| std::mem::replace(&mut go, bound.as_deref() != Some(*x));
        dir.ancestors().take_while(within).collect::<Vec<_>>()
    };
    let dirs = up();
    let with = |name| dirs.iter().find(|x| x.join(name).is_file());
    let found = with(manifest::FILE).or_else(|| with("main.nomi"));
    found.unwrap_or(&dir).to_path_buf()
}

/// The root of the package that the directory `dir` is in: the nearest at or
/// above it with a `nomi.toml`.
pub fn package_above(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|x| x.join(manifest::FILE).is_file())
}

/// The file that `entry`, an entry point of the package at `root`, names: one
/// of Nomi, or a script that starts with `#!`.
pub fn entry_file(root: &Path, entry: &str) -> PathBuf {
    let file = below(&absolute(root), entry);
    let nomi = below(&absolute(root), &format!("{entry}.nomi"));
    match entry.ends_with(".nomi") || !nomi.exists() && is_script(&file) {
        true => file,
        false => nomi,
    }
}

/// Whether `path` is a file that starts with `#!`.
pub fn is_script(path: &Path) -> bool {
    starts_with(path, b"#!")
}

/// Whether `path` is a file that starts with these bytes.
pub fn starts_with(path: &Path, bytes: &[u8]) -> bool {
    let mut start = vec![0; bytes.len()];
    let read = path.is_file() && {
        let file = File::open(path);
        file.and_then(|mut x| x.read_exact(&mut start)).is_ok()
    };
    read && start == bytes
}

/// `path` from the root of its file system, each `..` taken out by its text.
pub fn whole(path: &Path) -> PathBuf {
    absolute(path)
}

/// The path of the file that `path` leads to, with no link in it.
pub fn real(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path).map(plain)
}

/// `dir` and the slash path `path` below it, each `..` taken out by its text.
pub fn joined(dir: &Path, path: &str) -> PathBuf {
    below(dir, path)
}

/// `path` as a message spells it: from the working directory when it is below
/// that, and else as it is.
pub fn shown(path: &Path) -> String {
    let path = match path.strip_prefix(absolute(Path::new(""))) {
        Ok(below) if below.as_os_str().is_empty() => Path::new("."),
        Ok(below) => below,
        Err(_) => path,
    };
    slashed(path)
}

/// Each `.nomi` file below the directory `dir`, a directory's in the place of
/// its name. A link is a file, whatever it leads to. No directory that is
/// named in `skipped` is read.
pub fn nomi_files(dir: &Path, skipped: &[&str]) -> io::Result<Vec<PathBuf>> {
    let is_named = |x: &Path| skipped.iter().any(|y| x.ends_with(y));
    nomi_files_but(dir, &is_named).map_err(|(_, why)| why)
}

/// [`nomi_files`] with no file of a directory below `dir` that `skips` is true
/// for. An error names what could not be read.
pub fn nomi_files_but(
    dir: &Path,
    skips: &dyn Fn(&Path) -> bool,
) -> Result<Vec<PathBuf>, (PathBuf, io::Error)> {
    let mut out = Vec::new();
    // The walk reads no link, not even the one it is given.
    let kind = fs::symlink_metadata(dir).map_err(|why| (dir.to_path_buf(), why))?;
    if kind.is_dir() {
        add_nomi_files(dir, skips, &mut out)?;
    }
    Ok(out)
}

fn add_nomi_files(
    dir: &Path,
    skips: &dyn Fn(&Path) -> bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), (PathBuf, io::Error)> {
    let failed = |why| (dir.to_path_buf(), why);
    let entries = fs::read_dir(dir).and_then(|x| x.collect::<io::Result<Vec<_>>>());
    let mut entries = entries.map_err(failed)?;
    entries.sort_by_key(|x| x.file_name());
    for entry in entries {
        let name = entry.file_name();
        let path = below(dir, &name.to_string_lossy());
        if entry.file_type().map_err(failed)?.is_dir() {
            if !skips(&path) {
                add_nomi_files(&path, skips, out)?;
            }
        } else if name.to_string_lossy().ends_with(".nomi") {
            out.push(path);
        }
    }
    Ok(())
}

/// What a directory of a package holds, each by its name and in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directory {
    /// The modules, without `.nomi`.
    pub files: Vec<String>,
    /// The directories that are no package of their own.
    pub directories: Vec<String>,
    /// Whether it is the root of another package, which no path of this one
    /// leads to.
    pub is_package: bool,
}

/// What the directory `path` of the package at `root` holds, or None when
/// there is none.
pub(crate) fn directory(root: &Path, path: &[String]) -> Option<Directory> {
    let dir = below(root, &path.join("/"));
    let mut out = Directory::default();
    for (name, is_dir) in names(&dir)? {
        if is_dir {
            if !name.starts_with('.') && !dir.join(&name).join(manifest::FILE).exists() {
                out.directories.push(name);
            }
        } else if let Some(name) = name.strip_suffix(".nomi") {
            out.files.push(name.to_string());
        } else if name == manifest::FILE {
            out.is_package = !path.is_empty();
        }
    }
    Some(out)
}
