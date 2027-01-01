//! Why a project does not load, in the words of the `nomi` command.

use std::fmt;
use std::path::{Path, PathBuf};

use nomi_text::quote::quote;

use crate::lines;
use crate::paths::slashed;
use crate::version::{is_commit, Release};
use crate::Settings;

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// What a `nomi.toml` or a `nomi-workspace.toml` says is wrong.
    Manifest {
        path: PathBuf,
        /// The line that says it, from 1, when one does.
        line: Option<u32>,
        message: String,
    },
    /// The package is written for a later release of nomi.
    TooOld {
        /// What the message calls the package.
        package: String,
        needs: String,
        running: String,
        manifest: PathBuf,
    },
    /// The manifest of a package that this one reaches has a problem.
    Reached(Box<Reached>),
    /// The package is under a workspace that does not name it.
    Unlisted {
        manifest: PathBuf,
        workspace: PathBuf,
        /// The package's directory from the workspace's root.
        entry: String,
    },
    Other(String),
}

/// A problem in the manifest of a package that another file names.
#[derive(Clone, Debug, PartialEq)]
pub struct Reached {
    pub problem: Problem,
    /// The package's release, when it is a copy in the package cache.
    pub fetched: Option<Release>,
    /// The file that names the package.
    pub by: PathBuf,
    /// The key in that file's `[dependencies]`, or the entry of its
    /// `members`.
    pub entry: String,
    pub is_member: bool,
    /// The key in the project's own `[dependencies]` that leads to `by`, when
    /// `by` is the manifest of another package.
    pub through: Option<String>,
}

/// Where a problem is, and its message without that.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: PathBuf,
    /// The line, from 1, when one says it.
    pub line: Option<u32>,
    pub message: String,
}

impl Problem {
    /// Where it is, and then each entry of another file that leads there.
    /// There is nothing for a problem that is in no file.
    pub fn places(&self, settings: &Settings) -> Vec<Place> {
        let line_in = |path: &PathBuf, find: &dyn Fn(&str) -> Option<u32>| {
            let text = settings.text(path).unwrap_or_default();
            find(&text)
        };
        let one = |path: &PathBuf, line, message| {
            let path = path.clone();
            vec![Place {
                path,
                line,
                message,
            }]
        };
        match self {
            Problem::Manifest {
                path,
                line,
                message,
            } => one(path, *line, message.clone()),
            Problem::TooOld { manifest, .. } => {
                let line = line_in(manifest, &|x| lines::of_key(x, &["package", "nomi"]));
                one(manifest, line, self.to_string())
            }
            Problem::Unlisted { manifest, .. } => {
                let said = self.to_string();
                let place = format!("{}:1: ", slashed(manifest));
                let message = said.strip_prefix(&place).unwrap_or(&said);
                one(manifest, Some(1), message.to_string())
            }
            Problem::Reached(x) => {
                let mut out = x.problem.places(settings);
                if !out.is_empty() {
                    let line = line_in(&x.by, &|text| match x.is_member {
                        true => lines::of_entry(text, &x.entry, &["members"]),
                        false => lines::of_key(text, &["dependencies", &x.entry]),
                    });
                    let named = x.to_string();
                    let named = named.strip_prefix("; ").unwrap_or(&named);
                    out.extend(one(&x.by, line, named.to_string()));
                }
                out
            }
            Problem::Other(_) => Vec::new(),
        }
    }

    /// The line of `path`, the project's own manifest or the workspace's, that
    /// shows it there, and what it says there. One of a package that an entry
    /// of the file leads to is at that entry.
    pub fn seen_in(&self, path: &Path, settings: &Settings) -> (Option<u32>, String) {
        let places = self.places(settings);
        let own = places.iter().position(|x| x.path == path);
        let line = match (own, self) {
            (Some(0), _) => return (places[0].line, places[0].message.clone()),
            (Some(n), _) => places[n].line,
            (None, Problem::Reached(x)) => x.through.as_ref().and_then(|x| {
                let text = settings.text(path).ok()?;
                lines::of_key(&text, &["dependencies", x])
            }),
            _ => None,
        };
        (line, self.to_string())
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Problem::Manifest { path, line, message } => match line {
                Some(line) => write!(f, "{}:{line}: {message}", slashed(path)),
                None => write!(f, "{}: {message}", slashed(path)),
            },
            Problem::TooOld {
                package,
                needs,
                running,
                ..
            } => write!(
                f,
                "{package} needs nomi {needs} or later, and this nomi is {running}; install a newer nomi"
            ),
            Problem::Reached(x) => write!(f, "{}{x}", x.problem),
            Problem::Unlisted {
                manifest,
                workspace,
                entry,
            } => write!(
                f,
                "{}:1: this package is under the workspace {}, which does not list it; add {} to its members, or to its exclude if it keeps a nomi.lock of its own",
                slashed(manifest),
                slashed(workspace),
                quote(entry.as_bytes())
            ),
            Problem::Other(why) => f.write_str(why),
        }
    }
}

/// `a, b and c`.
pub fn listed(names: &[String]) -> String {
    match names {
        [] => "nothing".to_string(),
        [one] => one.clone(),
        [more @ .., last] => format!("{} and {last}", more.join(", ")),
    }
}

/// What follows the problem: the entry that names the package, and that a
/// fetched one is not the reader's to edit.
impl fmt::Display for Reached {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (entry, by) = (&self.entry, slashed(&self.by));
        if self.is_member {
            let entry = quote(entry.as_bytes());
            return write!(f, "; members entry {entry} of {by} names this package");
        }
        match &self.fetched {
            None => write!(f, "; [dependencies] {entry} of {by} names this package")?,
            Some(Release { id, version }) => {
                f.write_str("; this is ")?;
                if !id.subdir.is_empty() {
                    write!(f, "the package in {} of ", id.subdir)?;
                }
                let at = if is_commit(version) {
                    "at commit"
                } else {
                    "at"
                };
                write!(
                    f,
                    "{} {at} {version}, which [dependencies] {entry} of {by} names",
                    id.repo
                )?;
            }
        }
        if let Some(through) = &self.through {
            write!(
                f,
                ", which the project reaches through its [dependencies] {through}"
            )?;
        }
        match self.fetched {
            None => Ok(()),
            Some(_) => f.write_str("; it was fetched into the package cache, so it is not yours to edit: take another version of it, or tell its authors"),
        }
    }
}
