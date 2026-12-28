//! What is said of a path at a use, `jobs::testing`, that reaches no file.
//!
//! A path starts with the name an import binds, and what follows is below
//! what the import names.

use crate::arena::{FileId, ScopeId};
use crate::diagnostic::{Edit, Fix};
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
        path: &str,
    ) -> Option<Unreached> {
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
                return Some(Unreached::NoFile {
                    path: path.into(),
                    import,
                    leaf: leaf.into(),
                    below_file: !below.contains("::"),
                });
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
