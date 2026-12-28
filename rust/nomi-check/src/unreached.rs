//! What is said of a path at a use, `jobs::testing`, that reaches no file.
//!
//! A path starts with the name an import binds, and what follows is below
//! what the import names.

use nomi_text::suggest::closest;

use crate::arena::{FileId, ScopeId};
use crate::diagnostic::{joined, Edit, Fix};
use crate::program::{Program, Target};
use crate::source::Sources;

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
    /// `import` binds the first name, and has no `leaf` below it.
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
            Unreached::NoFile { .. } => return None,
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

impl Program {
    /// Why the `path` written where `scope` is seen reaches no file, or none
    /// when its import has an error of its own.
    pub(crate) fn unreached(
        &self,
        sources: &Sources,
        (file, scope): (FileId, ScopeId),
        (path, member): (&str, &str),
    ) -> Option<(Unreached, Option<String>)> {
        let member = if member.is_empty() { "name" } else { member };
        let (head, below) = path.split_once("::")?;
        let imports = &self.files[file].modules;
        let name = self.names.find(head);
        let found = name.and_then(|x| self.lookup(scope, x));
        match found.map(|x| x.target) {
            Some(Target::Unresolved) => return None,
            Some(Target::Module(of)) => {
                let own = imports.iter().find(|x| Some(x.bound) == name);
                let import = match own {
                    Some(x) => x.spelled.clone(),
                    None => sources[of].module.replace('/', "::").into(),
                };
                let leaf = below.rsplit("::").next().unwrap_or(below);
                let module = &sources[of].module;
                let help = held(sources, module, (head, below), &import);
                let what = Unreached::NoFile {
                    path: path.into(),
                    import,
                    leaf: leaf.into(),
                    below_file: !below.contains("::"),
                };
                return Some((what, Some(help)));
            }
            _ => {}
        }
        let starts = |x: &&crate::program::ModuleImport| {
            let rest = path.strip_prefix(&*x.spelled);
            rest.is_some_and(|x| x.is_empty() || x.starts_with("::"))
        };
        let Some(import) = imports.iter().find(starts) else {
            let what = Unreached::NotImported { path: path.into() };
            let help = what.help(member);
            return Some((what, help));
        };
        let segments: Vec<&str> = import.spelled.split("::").collect();
        let what = Unreached::BoundAs {
            path: path.into(),
            import: import.spelled.clone(),
            bound: self.text(import.bound).into(),
            rest: path[import.spelled.len()..].into(),
            is_file: sources.import(file, &segments).is_some(),
        };
        let help = what.help(member);
        Some((what, help))
    }
}

/// The most files that a hint lists.
const MOST_FILES: usize = 6;

/// What there is where `below`, which reaches no file, looks for one below
/// `module`, whose name in the file is `bound` and in its import `import`.
fn held(sources: &Sources, module: &str, (bound, below): (&str, &str), import: &str) -> String {
    let (parent, leaf) = below.rsplit_once("::").unwrap_or(("", below));
    let within = |of: &str, by: &str| match parent {
        "" => of.to_string(),
        _ => format!("{of}{by}{}", parent.replace("::", by)),
    };
    let (dir, place, spelled) = (
        within(module, "/") + "/",
        within(import, "::"),
        within(bound, "::"),
    );
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for name in sources.modules().filter_map(|x| x.strip_prefix(&*dir)) {
        let (into, name) = match name.split_once('/') {
            Some((name, _)) => (&mut dirs, name),
            None => (&mut files, name),
        };
        if !into.contains(&name) {
            into.push(name);
        }
    }
    files.sort_unstable();
    dirs.sort_unstable();
    if let Some(x) = closest(leaf, files.iter().chain(&dirs).copied()) {
        return format!("did you mean `{spelled}::{x}`?");
    }
    let files = files.iter().filter(|x| !x.ends_with("_test"));
    let files = files.map(|x| format!("`{spelled}::{x}`"));
    let dirs = dirs
        .iter()
        .map(|x| format!("the directory `{spelled}::{x}`"));
    let mut all: Vec<String> = files.chain(dirs).collect();
    if all.len() > MOST_FILES {
        all.truncate(MOST_FILES);
        all.push("more".into());
    }
    match (parent, &all[..]) {
        ("", []) => format!("no file is below {place}"),
        ("", all) => format!("{place} has {} below it", joined(all)),
        (_, []) => format!("{place} holds no .nomi file"),
        (_, all) => format!("{place} holds {}", joined(all)),
    }
}
