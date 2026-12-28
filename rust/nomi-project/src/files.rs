//! Where a program's package is, the file a run starts in, and what a
//! directory of a package holds.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::manifest::{self, Manifest};
use crate::paths::{absolute, below, names};
use crate::problem::Problem;
use crate::workspace::{self, Workspace};
use crate::Settings;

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

/// The file that a run of `path` starts in: the file itself, or the one entry
/// point of the package in the directory.
pub fn entry_of(path: &Path, settings: &Settings) -> Result<PathBuf, Problem> {
    if !path.is_dir() {
        return Ok(path.to_path_buf());
    }
    let shown = path.display();
    let refused = |why: String| Err(Problem::Other(why));
    if path.join(workspace::FILE).is_file() {
        let members = Workspace::of(path, settings)?.map_or(Vec::new(), |x| x.members);
        let members: Vec<_> = members.iter().map(|x| x.display().to_string()).collect();
        let members = listed(&members);
        return refused(format!("{shown} is a workspace's root, which is not a package; name a member's directory or program: {members}"));
    }
    let Some(manifest) = Manifest::load(path, settings)? else {
        return refused(format!(
            "{shown} is not a package (it has no nomi.toml), so it has no entry point to run"
        ));
    };
    let entries = manifest.entry_points.iter();
    let entries: Vec<_> = entries.map(|x| entry_file(path, x)).collect();
    match &entries[..] {
        [one] => Ok(one.clone()),
        [] => refused(format!("{shown} lists no entry point in its nomi.toml; add the file with the program's fn main to entry_points")),
        all => {
            let names: Vec<_> = all.iter().map(|x| x.display().to_string()).collect();
            let (count, all, first) = (names.len(), listed(&names), &names[0]);
            refused(format!("{shown}'s nomi.toml lists {count} entry points, {all}; name the one to run, such as `nomi run {first}`"))
        }
    }
}

/// The file that `entry`, an entry point of the package at `root`, names: one
/// of Nomi, or a script that starts with `#!`.
fn entry_file(root: &Path, entry: &str) -> PathBuf {
    let file = below(&absolute(root), entry);
    let nomi = below(&absolute(root), &format!("{entry}.nomi"));
    match entry.ends_with(".nomi") || !nomi.exists() && is_script(&file) {
        true => file,
        false => nomi,
    }
}

fn is_script(path: &Path) -> bool {
    let mut start = [0; 2];
    let read = File::open(path).and_then(|mut x| x.read_exact(&mut start));
    read.is_ok() && start == *b"#!"
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [more @ .., last] => format!("{} and {last}", more.join(", ")),
    }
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
