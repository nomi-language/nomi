//! What a name that nothing has was most likely meant to be: the hints that
//! say `import …` and "did you mean".
//!
//! A name is close enough when its edit distance, with two letters swapped as
//! one edit, is at most a third of the length of what was written, and at
//! least 1. One that differs in case only is the closest. Two that are as
//! close are no suggestion.

use std::collections::HashSet;

use nomi_syntax::ast::Visibility;

use crate::arena::{FileId, ScopeId};
use crate::diagnostic::article_for;
use crate::program::{DeclKind, Meaning, Program, Shape, Target};
use crate::source::Sources;

/// How many modules a hint lists for a name that several export.
const MOST_IMPORTS: usize = 3;

/// The one of `among` that `name` is close to.
pub(crate) fn closest<'n>(name: &str, among: impl IntoIterator<Item = &'n str>) -> Option<&'n str> {
    let limit = (name.chars().count() / 3).max(1);
    let lower = name.to_lowercase();
    let mut best = None;
    let mut tied = false;
    let mut seen = HashSet::new();
    for x in among {
        if x == name || x.is_empty() || !is_suggestable(x) || !seen.insert(x) {
            continue;
        }
        let folded = distance(&lower, &x.to_lowercase());
        let far = if folded == 0 { 0 } else { distance(name, x) };
        if far > limit {
            continue;
        }
        let rank = (far, folded);
        match best {
            Some((least, _)) if rank > least => {}
            Some((least, _)) if rank == least => tied = true,
            _ => (best, tied) = (Some((rank, x)), false),
        }
    }
    best.filter(|_| !tied).map(|x| x.1)
}

/// "did you mean 'x'?"
pub(crate) fn did_you_mean<'n>(
    name: &str,
    among: impl IntoIterator<Item = &'n str>,
) -> Option<String> {
    closest(name, among).map(|x| format!("did you mean '{x}'?"))
}

/// Whether a program could have meant `name`, which the checker did not make.
fn is_suggestable(name: &str) -> bool {
    let plain = |x: char| matches!(x, '_' | '.' | ':') || x.is_alphanumeric();
    !name.starts_with('_') && name.chars().all(plain)
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut older = vec![0; b.len() + 1];
    let mut old: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (old[j] + 1).min(row[j - 1] + 1).min(old[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(older[j - 2] + 1);
            }
        }
        (older, old) = (old, row);
    }
    old[b.len()]
}

/// The names that other languages give a function, with Nomi's for it.
const ALIASES: &[(&str, &[&str])] = &[
    ("len", &["length", "count"]),
    ("size", &["length", "count"]),
    ("length", &["length", "count"]),
    ("count", &["count", "length"]),
    ("push", &["append"]),
    ("add", &["append", "insert"]),
    ("str", &["to_string"]),
    ("tostring", &["to_string"]),
    ("to_s", &["to_string"]),
    ("string", &["to_string"]),
    ("includes", &["contains?"]),
    ("has", &["contains?"]),
    ("for_each", &["each"]),
    ("foreach", &["each"]),
    ("upper", &["uppercase"]),
    ("lower", &["lowercase"]),
    ("to_upper", &["uppercase"]),
    ("to_lower", &["lowercase"]),
    ("to_upper_case", &["uppercase"]),
    ("to_lower_case", &["lowercase"]),
    ("strip", &["trim"]),
    ("head", &["first"]),
    ("collect", &["to_list"]),
    ("iter", &["to_list"]),
];

/// The names that a function another language calls `name` may have: that
/// one, the same in snake case, as one that answers a Bool, and Nomi's own.
pub(crate) fn spellings(name: &str) -> Vec<String> {
    let mut snake = String::new();
    for (i, x) in name.chars().enumerate() {
        if x.is_uppercase() && i > 0 {
            snake.push('_');
        }
        snake.extend(x.to_lowercase());
    }
    let mut out = vec![name.to_string()];
    if snake != name {
        out.push(snake.clone());
    }
    if !snake.ends_with('?') {
        out.push(format!("{}?", snake.strip_prefix("is_").unwrap_or(&snake)));
    }
    let own = ALIASES.iter().find(|x| x.0 == snake);
    out.extend(own.iter().flat_map(|x| x.1).map(|x| x.to_string()));
    out
}

impl Program {
    /// The names of `home` that `file` may use, for one that it does not
    /// have.
    pub(crate) fn exported(&self, sources: &Sources, file: FileId, home: FileId) -> Vec<&str> {
        let names = self.module_scope(home).names.iter();
        let seen = names.filter(|x| self.sees(sources, file, x.1.visibility, home));
        seen.map(|x| self.text(*x.0)).collect()
    }

    /// The names that `scope` sees of what `is` answers for. A module is
    /// None.
    pub(crate) fn names_seen(
        &self,
        scope: ScopeId,
        is: impl Fn(Option<DeclKind>) -> bool,
    ) -> Vec<&str> {
        let mut out = Vec::new();
        let mut at = Some(scope);
        while let Some(scope) = at {
            let scope = &self.scopes[scope];
            for (&name, binding) in &scope.names {
                let kind = match binding.target {
                    Target::Decl(decl) => Some(self.decls[decl].kind),
                    Target::Module(_) => None,
                    Target::Unresolved => continue,
                };
                if is(kind) {
                    out.push(self.text(name));
                }
            }
            at = scope.parent;
        }
        out
    }

    /// The modules of std whose public declarations have one that `is`
    /// answers for, as an import writes them after `std::`, in order.
    fn std_modules(&self, is: impl Fn(&str, DeclKind) -> bool) -> Vec<String> {
        let mut out = Vec::new();
        for file in self.files.ids() {
            let Some(module) = self.files[file].module.strip_prefix("std/") else {
                continue;
            };
            let own = self.module_scope(file).names.iter();
            let mut own = own.filter(|x| !x.1.imported && x.1.visibility == Visibility::Public);
            if own.any(|(&name, x)| {
                let kind = x.target.decl().map(|x| self.decls[x].kind);
                kind.is_some_and(|x| is(self.text(name), x))
            }) {
                out.push(module.replace('/', "::"));
            }
        }
        out.sort_unstable();
        out
    }

    /// The one module of std that has a public type `name`.
    pub(crate) fn home_in_std(&self, name: &str) -> Option<String> {
        let mut modules = self.std_modules(|x, kind| x == name && kind.is_type());
        let home = modules.pop()?;
        modules.is_empty().then_some(home)
    }

    /// How to import the type `name` from std, when a few modules have one.
    pub(crate) fn type_import(&self, name: &str) -> Option<String> {
        let modules = self.std_modules(|x, kind| x == name && kind.is_type());
        if modules.len() > MOST_IMPORTS {
            return None;
        }
        let imports: Vec<String> = modules
            .iter()
            .map(|x| format!("`std::{x}.{name}`"))
            .collect();
        let (last, before) = imports.split_last()?;
        Some(match before {
            [] => format!("import {last}"),
            _ => format!("import {} or {last}", before.join(", ")),
        })
    }

    /// What the type `name` in an annotation, which nothing is called, was
    /// meant to be.
    pub(crate) fn type_help(&self, scope: ScopeId, name: &str) -> Option<String> {
        let types = |x: Option<DeclKind>| x.is_some_and(DeclKind::is_type);
        if name.contains('.') {
            return None;
        }
        self.type_import(name)
            .or_else(|| self.variant_help(scope, name))
            .or_else(|| did_you_mean(name, self.names_seen(scope, types)))
    }

    /// What to write for the variant `name` of an enum in scope, which is no
    /// type.
    fn variant_help(&self, scope: ScopeId, name: &str) -> Option<String> {
        let enums = |x: Option<DeclKind>| x == Some(DeclKind::Enum);
        let mut owners = self.names_seen(scope, enums);
        owners.sort_unstable();
        owners.into_iter().find_map(|owner| {
            let decl = self.find_type(scope, None, owner)?;
            let Shape::Enum { variants } = &self.type_decl(decl)?.shape else {
                return None;
            };
            let mut variants = variants.iter();
            let variant = variants.find(|&&x| self.text(self.decls[x].name) == name)?;
            if let Meaning::Variant(of) = self.meaning(*variant) {
                if let Some(ty) = of.embedded {
                    let ty = self.display(ty);
                    return Some(format!("write `{ty}`, the embedded variant's own type"));
                }
            }
            let a = article_for(owner);
            let take =
                format!("`{name}` is a variant of `{owner}`, not a type: take {a} `{owner}`");
            let of_std = self.files[self.decls[decl].file].module.starts_with("std/");
            Some(match of_std {
                true => take,
                false => format!(
                    "{take}, or declare `{name}` on its own and write `embeds {name}` in `{owner}`"
                ),
            })
        })
    }

    /// How to import the module of std that `name` is.
    pub(crate) fn module_import(&self, name: &str) -> Option<String> {
        let modules = self.std_modules(|_, _| true);
        let found = modules.iter().any(|x| x == name);
        found.then(|| format!("import `std::{name}`"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_name_is_the_one_meant() {
        for (name, among, want) in [
            ("Itn", &["Int", "Iter"][..], Some("Int")),
            ("println", &["print", "read"], Some("print")),
            ("TRUE", &["True", "Tree"], Some("True")),
            ("ab", &["ac", "ad"], None),
            ("nothing", &["everything"], None),
            ("x", &["_x", "x"], None),
        ] {
            assert_eq!(closest(name, among.iter().copied()), want, "{name}");
        }
    }
}
