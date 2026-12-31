//! What a project lacks for an import that names no file (`ImportProblem` and
//! `MissingHint` in internal/pkgcache).

use std::path::{Path, PathBuf};

use nomi_cache::disk::names;

use crate::manifest::{self, Manifest};
use crate::packages::written;
use crate::paths::{from_to, is_same};
use crate::{missing_hint, Origin, Project, Settings};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lacks {
    pub why: Option<Why>,
    /// What to do about the packages that the cache does not hold, which can be
    /// the one that the import means.
    pub to_fetch: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Why {
    pub text: String,
    pub help: String,
    /// Whether nomi.toml names the package, whose directory is none then. Else
    /// the import can mean a file of the project as well.
    pub is_listed: bool,
}

impl Project {
    /// What there is not for an import whose first name is `name` in a file of
    /// the package at `from`.
    pub fn lacks(&self, from: usize, name: &str) -> Lacks {
        Lacks {
            why: self.lacks_package(from, name),
            to_fetch: (!self.missing.is_empty()).then(|| missing_hint(&self.missing)),
        }
    }

    fn lacks_package(&self, from: usize, name: &str) -> Option<Why> {
        let own = &self.packages[from];
        let manifest = own.manifest.as_ref()?;
        let Some(of) = manifest.dependencies.iter().find(|x| *x.name == *name) else {
            let help = match nearby(&own.root, name, &self.settings) {
                Some(dir) => format!(
                    "run `nomi add {}` to add the package in that directory",
                    written(&from_to(&own.root, &dir))
                ),
                None => "run `nomi add <repository>` to add a published package, such as \
                         `nomi add github.com/owner/name`, or `nomi add <directory>` for one on \
                         disk"
                    .into(),
            };
            return Some(Why {
                text: format!("nomi.toml has no dependency named `{name}`"),
                help,
                is_listed: false,
            });
        };
        let text = match &*of.dir {
            "" => {
                let is_it = |x: &Origin| matches!(x, Origin::Fetched(x) if x.id == of.id);
                let mut all = self.packages.iter();
                let is_none = all.any(|x| x.manifest.is_none() && is_it(&x.origin));
                is_none.then(|| {
                    let id = &of.id;
                    format!("package `{id}` has no nomi.toml, so it is not a Nomi package")
                })
            }
            _ => {
                let dir = of.directory(&own.root);
                (!dir.join(manifest::FILE).is_file()).then(|| {
                    let dir = written(&from_to(&own.root, &dir));
                    format!("[dependencies] {name} is the directory {dir}, which has no nomi.toml")
                })
            }
        };
        let help = "a Nomi package's root holds a nomi.toml naming it: `[package]`, then `name = ";
        text.map(|text| Why {
            text,
            help: format!("{help}\"{name}\"`"),
            is_listed: true,
        })
    }
}

/// How far below a package's root a package beside it is looked for.
const DEEPEST: usize = 3;

/// The one directory near `root` with a package called `name`: below it, or
/// beside it.
fn nearby(root: &Path, name: &str, settings: &Settings) -> Option<PathBuf> {
    let mut found = Vec::new();
    let mut add = |dir: &Path| {
        // One that does not read has no name.
        let manifest = Manifest::load(dir, settings).ok().flatten();
        if manifest.is_some_and(|x| x.name == name) && !is_same(dir, root) {
            found.push(dir.to_path_buf());
        }
    };
    below(root, 1, &mut add);
    if let Some(parent) = root.parent() {
        directories(parent).iter().for_each(|x| add(x));
    }
    match found.len() {
        1 => found.pop(),
        _ => None,
    }
}

fn below(dir: &Path, depth: usize, add: &mut dyn FnMut(&Path)) {
    if depth > DEEPEST {
        return;
    }
    for dir in directories(dir) {
        if !dir.ends_with("node_modules") {
            add(&dir);
            below(&dir, depth + 1, add);
        }
    }
}

fn directories(dir: &Path) -> Vec<PathBuf> {
    let all = names(dir).unwrap_or_default().into_iter();
    let all = all.filter(|(name, is_dir)| *is_dir && !name.starts_with('.'));
    all.map(|(name, _)| dir.join(name)).collect()
}
