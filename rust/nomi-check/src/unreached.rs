//! What is said of a path at a use, `jobs::testing`, that reaches no file.
//!
//! A path starts with the name an import binds, and what follows is below
//! what the import names.

use crate::arena::{FileId, ScopeId};
use crate::diagnostic::{Edit, Fix, Missing};
use crate::program::{Program, Target};
use crate::source::{Reached, Sources};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreached {
    /// Nothing binds its first name.
    NotImported { path: Box<str> },
    /// `import` binds the file, or what is above it, as `bound`.
    BoundAs {
        path: Box<str>,
        import: Box<str>,
        bound: Box<str>,
        /// What follows the import's path.
        rest: Box<str>,
        is_file: bool,
    },
    /// It names a directory, where a file is needed or a `value`.
    Directory { path: Box<str>, value: bool },
    /// It names `dir`, or what is below it, which is another package's root.
    OtherPackage {
        path: Box<str>,
        /// Absent when the path is that directory's.
        dir: Option<Box<str>>,
    },
    /// The directory it names a file of is none.
    NoDirectory { path: Box<str>, dir: Box<str> },
    /// `import` is what binds the first name, with the directories after it,
    /// and has no `leaf` below it.
    NoFile {
        path: Box<str>,
        import: Box<str>,
        leaf: Box<str>,
        below_file: bool,
    },
}

impl Unreached {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Unreached::BoundAs { .. } => "path-at-use",
            _ => "",
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Unreached::NotImported { path } => format!("`{path}` is not imported"),
            Unreached::BoundAs {
                path,
                import,
                bound,
                is_file,
                ..
            } => {
                let what = if *is_file { "file" } else { "directory" };
                format!(
                    "`{path}` is not a name in this file: `import {import}` binds the {what} as \
                     `{bound}`"
                )
            }
            Unreached::Directory { path, value } => {
                let what = if *value { "value" } else { "file" };
                format!("`{path}` is a directory, not a {what}")
            }
            Unreached::OtherPackage { path, dir: None } => {
                format!("`{path}` is another package's directory: it holds a nomi.toml")
            }
            Unreached::OtherPackage {
                path,
                dir: Some(dir),
            } => format!("`{path}` is in another package's directory: {dir}/ holds a nomi.toml"),
            Unreached::NoDirectory { path, dir } => {
                format!("`{path}` names no file: there is no directory {dir}/")
            }
            Unreached::NoFile {
                path,
                import,
                leaf,
                below_file,
            } => {
                let below = if *below_file { " below it" } else { "" };
                format!("`{path}` names no file: {import} has no {leaf}.nomi{below}")
            }
        }
    }

    /// The fix that writes the name the import binds, for a path from
    /// `start` to `end`.
    pub(crate) fn fix(
        &self,
        start: nomi_syntax::token::Pos,
        end: nomi_syntax::token::Pos,
    ) -> Option<Fix> {
        let Unreached::BoundAs { bound, rest, .. } = self else {
            return None;
        };
        let text = format!("{bound}{rest}");
        let title = format!("Write `{text}`");
        Some(Fix::new(title, vec![Edit::new(start, end, text)]))
    }
}

/// Why `path` reaches no file, where `import`, of a file or of a directory,
/// binds its first name and the rest is `below`.
fn below_import(
    sources: &Sources,
    from: FileId,
    path: &str,
    (import, is_file): (&str, bool),
    below: &str,
) -> Unreached {
    let whole = format!("{import}::{below}");
    let all: Vec<&str> = whole.split("::").collect();
    let path = path.into();
    if let Some(dir) = sources.passes(from, &all) {
        let dir = Some(dir.into());
        return Unreached::OtherPackage { path, dir };
    }
    let std = match sources.reach(from, &all) {
        Reached::Directory(_) => return Unreached::Directory { path, value: false },
        Reached::Nothing(Missing::Package) => {
            return Unreached::OtherPackage { path, dir: None };
        }
        found => found == Reached::Nothing(Missing::Std),
    };
    let (parent, leaf) = whole.rsplit_once("::").unwrap_or((import, below));
    let within = below.contains("::");
    // Go lists no directory of std's.
    let is_there = || !std && sources.is_directory(from, &all[..all.len() - 1]);
    if within && !is_there() {
        let dir = parent.replace("::", "/").into();
        return Unreached::NoDirectory { path, dir };
    }
    Unreached::NoFile {
        path,
        import: parent.into(),
        leaf: leaf.into(),
        below_file: is_file && !within,
    }
}

impl Program {
    /// Why the `path` written where `scope` is seen reaches no file, or none
    /// when its import has an error of its own.
    pub(crate) fn unreached(
        &self,
        sources: &Sources,
        (file, scope): (FileId, ScopeId),
        path: &str,
    ) -> Option<Unreached> {
        let (head, below) = path.split_once("::")?;
        let imports = &self.files[file].modules;
        let name = self.names.find(head);
        let found = name.and_then(|x| self.lookup(scope, x));
        match found.map(|x| x.target) {
            Some(Target::Unresolved) => return None,
            Some(at @ (Target::Module(_) | Target::Directory(_))) => {
                let own = imports.iter().find(|x| Some(x.bound) == name);
                let import = match (own, at) {
                    (Some(x), _) => x.spelled.to_string(),
                    (None, Target::Directory(spelled)) => self.text(spelled).to_string(),
                    (None, Target::Module(of)) => sources[of].module.replace('/', "::"),
                    _ => return None,
                };
                let is_file = matches!(at, Target::Module(_));
                return Some(below_import(sources, file, path, (&import, is_file), below));
            }
            _ => {}
        }
        let starts = |x: &&crate::program::ModuleImport| {
            let rest = path.strip_prefix(&*x.spelled);
            rest.is_some_and(|x| x.is_empty() || x.starts_with("::"))
        };
        let Some(import) = imports.iter().find(starts) else {
            return Some(Unreached::NotImported { path: path.into() });
        };
        let segments: Vec<&str> = import.spelled.split("::").collect();
        Some(Unreached::BoundAs {
            path: path.into(),
            import: import.spelled.clone(),
            bound: self.text(import.bound).into(),
            rest: path[import.spelled.len()..].into(),
            is_file: sources.import(file, &segments).is_some(),
        })
    }
}
