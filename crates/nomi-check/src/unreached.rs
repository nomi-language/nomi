//! What is said of a path at a use, `jobs::testing`, that reaches no file.
//!
//! A path starts with the name an import binds, and what follows is below
//! what the import names.

use nomi_text::suggest::closest;

use crate::arena::{FileId, ScopeId};
use crate::diagnostic::{joined, Edit, Fix, Missing};
use crate::program::{Program, Target};
use crate::source::{Listing, Reached, Sources};

/// What has the name of an import where a body reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holder {
    pub what: &'static str,
    pub line: u32,
}

impl std::fmt::Display for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the {} on line {}", self.what, self.line)
    }
}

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
    /// `by` has its first name, which `import` binds elsewhere in the file.
    Shadowed {
        name: Box<str>,
        by: Holder,
        import: Box<str>,
        is_file: bool,
    },
    /// It names a file, where a value is needed.
    File { path: Box<str> },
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
            Unreached::Shadowed {
                name,
                by,
                import,
                is_file,
            } => {
                let what = if *is_file { "file" } else { "directory" };
                format!("`{name}` here is {by}, not the {what} {import}")
            }
            Unreached::File { path } => format!("`{path}` is a file, not a value"),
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

    /// What to write for `member` of the file that the path is meant to
    /// reach.
    fn help(&self, member: &str) -> Option<String> {
        let (path, bound, rest) = match self {
            Unreached::NotImported { path } => (path, "", ""),
            Unreached::BoundAs {
                path, bound, rest, ..
            } => (path, &**bound, &**rest),
            Unreached::Shadowed { by, is_file, .. } => {
                let import = if *is_file { "file" } else { "directory" };
                return Some(format!(
                    "rename the {}, or import the {import} under another name with `as`",
                    by.what
                ));
            }
            _ => return None,
        };
        if !rest.is_empty() {
            return Some(format!("write `{bound}{rest}.{member}`"));
        }
        let (above, file) = path.rsplit_once("::")?;
        let keep = format!("import its directory (`import {above}`) and keep `{path}.{member}`");
        let dir = above.rsplit("::").next().unwrap_or(above);
        Some(if !bound.is_empty() {
            format!("write `{bound}.{member}`, or {keep}")
        } else if dir == above {
            format!("import the file (`import {path}`) and write `{file}.{member}`, or {keep}")
        } else {
            format!(
                "import the file (`import {path}`) and write `{file}.{member}`, or a directory \
                 above it (`import {above}`) and write `{dir}::{file}.{member}`"
            )
        })
    }

    /// What to write for a path of `from` that is `below` the name `bound`,
    /// which `import` binds.
    fn reached_help(
        &self,
        program: &Program,
        sources: &Sources,
        from: FileId,
        (bound, below): (&str, &str),
        import: &str,
    ) -> Option<String> {
        let listing = |path: &str| {
            let path: Vec<&str> = path.split("::").collect();
            program.listing(sources, from, &path)
        };
        match self {
            Unreached::Directory { path, .. } => {
                Some(match listing(&format!("{import}::{below}")).files.first() {
                    Some(file) => format!("name a file in it, as in `{path}::{file}.name`"),
                    None => "a path at a use names a .nomi file".into(),
                })
            }
            Unreached::OtherPackage { dir: None, .. } => Some(
                "a package is reached by its own name: add it with `nomi add` and import it by \
                 that name"
                    .into(),
            ),
            Unreached::NoFile {
                import: place,
                leaf,
                below_file,
                ..
            } => {
                let spelled = match below.rsplit_once("::") {
                    Some((parent, _)) => format!("{bound}::{parent}"),
                    None => bound.to_string(),
                };
                let place = (&**place, *below_file);
                Some(held(&listing(place.0), leaf, &spelled, place))
            }
            _ => None,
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
    // No directory of std's is listed.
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
    /// when its import has an error of its own. `held` is the local that has
    /// its first name there.
    pub(crate) fn unreached(
        &self,
        sources: &Sources,
        (file, scope): (FileId, ScopeId),
        (path, member): (&str, &str),
        held: Option<Holder>,
    ) -> Option<(Unreached, Option<String>)> {
        let member = if member.is_empty() { "name" } else { member };
        let (head, below) = path.split_once("::")?;
        let imports = &self.files[file].modules;
        let name = self.names.find(head);
        let found = name.filter(|_| held.is_none());
        let found = found.and_then(|x| self.lookup(scope, x));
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
                let what = below_import(sources, file, path, (&import, is_file), below);
                let help = what.reached_help(self, sources, file, (head, below), &import);
                return Some((what, help));
            }
            _ => {}
        }
        let is_file = |import: &crate::program::ModuleImport| {
            let segments: Vec<&str> = import.spelled.split("::").collect();
            !matches!(sources.reach(file, &segments), Reached::Directory(_))
        };
        let starts = |x: &&crate::program::ModuleImport| {
            let rest = path.strip_prefix(&*x.spelled);
            rest.is_some_and(|x| x.is_empty() || x.starts_with("::"))
        };
        let Some(import) = imports.iter().find(starts) else {
            let decl = found.and_then(|x| x.target.decl()).map(|x| &self.decls[x]);
            let decl = decl.map(|x| Holder {
                what: x.kind.label(),
                line: x.pos.line,
            });
            let bound = imports.iter().find(|x| Some(x.bound) == name);
            let what = match (bound, held.or(decl)) {
                (Some(import), Some(by)) => Unreached::Shadowed {
                    name: head.into(),
                    by,
                    import: import.spelled.clone(),
                    is_file: is_file(import),
                },
                _ => Unreached::NotImported { path: path.into() },
            };
            let help = what.help(member);
            return Some((what, help));
        };
        let what = Unreached::BoundAs {
            path: path.into(),
            import: import.spelled.clone(),
            bound: self.text(import.bound).into(),
            rest: path[import.spelled.len()..].into(),
            is_file: is_file(import),
        };
        let help = what.help(member);
        Some((what, help))
    }
}

/// The most files that a hint lists.
const MOST_FILES: usize = 6;

/// What `listing` holds, at `place`, which `leaf` is none of. The file names
/// what is there with `spelled` before it. `below_file` says that `place` is a
/// file, whose directory has its name.
fn held(listing: &Listing, leaf: &str, spelled: &str, (place, below_file): (&str, bool)) -> String {
    let Listing { files, directories } = listing;
    let all = files.iter().chain(directories).map(|x| &**x);
    if let Some(x) = closest(leaf, all) {
        return format!("did you mean `{spelled}::{x}`?");
    }
    let files = files.iter().filter(|x| !x.ends_with("_test"));
    let files = files.map(|x| format!("`{spelled}::{x}`"));
    let directories = directories.iter();
    let directories = directories.map(|x| format!("the directory `{spelled}::{x}`"));
    let mut all: Vec<String> = files.chain(directories).collect();
    if all.len() > MOST_FILES {
        all.truncate(MOST_FILES);
        all.push("more".into());
    }
    match (below_file, &all[..]) {
        (true, []) => format!("no file is below {place}"),
        (true, all) => format!("{place} has {} below it", joined(all)),
        (false, []) => format!("{place} holds no .nomi file"),
        (false, all) => format!("{place} holds {}", joined(all)),
    }
}
