//! What a name that nothing has was most likely meant to be: the hints that
//! say `import …` and "did you mean".

use nomi_syntax::ast::{ImportStmt, Visibility};
use nomi_syntax::token::Pos;
use nomi_text::suggest::closest;

use crate::arena::{DeclId, FileId, ScopeId};
use crate::declare::annotation::Env;
use crate::diagnostic::{article_for, Missing};
use crate::names::Name;
use crate::program::{DeclKind, Meaning, Program, Shape, Target};
use crate::scope::name_of;
use crate::source::{Listing, Sources};

/// How many modules a hint lists for a name that several export.
const MOST_IMPORTS: usize = 3;

/// "did you mean 'x'?"
pub(crate) fn did_you_mean<'n>(
    name: &str,
    among: impl IntoIterator<Item = &'n str>,
) -> Option<String> {
    closest(name, among).map(|x| format!("did you mean '{x}'?"))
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
    /// The names in scope in `home`, its imports' and the prelude's too, whose
    /// declarations `file` sees, for a name that `home` does not have. Any
    /// file's name counts for the program's own files, as in Go.
    pub(crate) fn exported(&self, sources: &Sources, file: FileId, home: FileId) -> Vec<&str> {
        let is_seen = |target| match target {
            Target::Decl(decl) => {
                let of = &self.decls[decl];
                self.sees(sources, file, of.visibility, of.file)
            }
            Target::Module(_) | Target::Directory(_) => sources[file].package.is_empty(),
            Target::Unresolved => false,
        };
        let own = self.module_scope(home);
        let around = own.parent.map(|x| &self.scopes[x]);
        let names = [own].into_iter().chain(around).flat_map(|x| &x.names);
        let seen = names.filter(|x| is_seen(x.1.target));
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
                    Target::Module(_) | Target::Directory(_) => None,
                    Target::Unresolved => continue,
                };
                if is(kind) {
                    out.push(self.text(name));
                }
            }
            at = scope.parent;
        }
        let is_type = |x: &str| x.starts_with(|c: char| c.is_ascii_uppercase());
        let also = self.in_session.iter().flatten().map(|&x| self.text(x));
        out.extend(also.filter(|x| match is_type(x) {
            true => is(Some(DeclKind::Struct)),
            false => is(Some(DeclKind::Once)),
        }));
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

    /// The modules of std that have a public type `name`, as an import writes
    /// them after `std::`, in order. Every file has the names of the prelude.
    pub fn modules_with_type(&self, name: &str) -> Vec<String> {
        let mut out = self.std_modules(|x, kind| x == name && kind.is_type());
        out.retain(|x| x != "prelude");
        out
    }

    /// Whether an import can name the module `name` of std, `io`. One that
    /// declares nothing public is a part of others.
    pub fn is_public_in_std(&self, name: &str) -> bool {
        let modules = || self.std_modules(|_, _| true);
        name != "prelude" && modules().iter().any(|x| x == name)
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
    pub(crate) fn type_help(&self, env: &Env, name: &str) -> Option<String> {
        let scope = env.scope;
        let types = |x: Option<DeclKind>| x.is_some_and(DeclKind::is_type);
        let dotted = self.types_in_modules(env);
        if name.contains('.') {
            return did_you_mean(name, dotted.iter().map(|x| &**x));
        }
        let mut whole = dotted.iter().filter_map(|x| {
            let module = x.strip_suffix(name)?.strip_suffix('.')?;
            Some((x, module))
        });
        if let Some((whole, module)) = whole.next() {
            return Some(format!(
                "did you mean \"{whole}\"? That is one name, not \"{name}\" inside \"{module}\""
            ));
        }
        self.type_import(name)
            .or_else(|| self.variant_help(scope, name))
            .or_else(|| did_you_mean(name, self.names_seen(scope, types)))
    }

    /// The types of the other modules that `env` sees, in the order of their
    /// names, as it writes them: `shapes.Shape`.
    fn types_in_modules(&self, env: &Env) -> Vec<String> {
        let mut out = Vec::new();
        let mut at = Some(env.scope);
        while let Some(scope) = at {
            let scope = &self.scopes[scope];
            for (&module, binding) in &scope.names {
                let home = match binding.target {
                    Target::Module(home) if home != env.file => home,
                    _ => continue,
                };
                for (&name, held) in &self.module_scope(home).names {
                    let decl = held.target.decl().map(|x| &self.decls[x]);
                    if decl.is_some_and(|x| x.kind.is_type() && x.file == home) {
                        out.push(format!("{}.{}", self.text(module), self.text(name)));
                    }
                }
            }
            at = scope.parent;
        }
        out.sort_unstable();
        out
    }

    /// What to write for the type `owner.name`, where `owner` has none.
    pub(crate) fn member_type_help(
        &self,
        scope: ScopeId,
        owner: &str,
        name: &str,
    ) -> Option<String> {
        let decl = self.find_type(scope, None, owner)?;
        self.variant_help_of(decl, owner, name)
    }

    /// The enums that `env` sees with a variant `name`, those of its file first.
    pub(crate) fn enums_with(&self, env: &Env, name: Name) -> Vec<String> {
        let (scope, file) = (env.scope, env.file);
        let mut found: Vec<(bool, &str, Pos, &str)> = Vec::new();
        for owner in self.names_seen(scope, |x| x == Some(DeclKind::Enum)) {
            let Some(decl) = self.find_type(scope, None, owner) else {
                continue;
            };
            let member = self.members.get(&(decl, name));
            if member.is_some_and(|&x| self.decls[x].kind == DeclKind::Variant) {
                let of = &self.decls[decl];
                let module = &*self.files[of.file].module;
                found.push((of.file != file, module, of.pos, self.text(of.name)));
            }
        }
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(|x| x.3.to_string()).collect()
    }

    /// What to write for the variant `name` of an enum in scope, which is no
    /// type.
    fn variant_help(&self, scope: ScopeId, name: &str) -> Option<String> {
        let enums = |x: Option<DeclKind>| x == Some(DeclKind::Enum);
        let mut owners = self.names_seen(scope, enums);
        owners.sort_unstable();
        owners.into_iter().find_map(|owner| {
            let decl = self.find_type(scope, None, owner)?;
            self.variant_help_of(decl, owner, name)
        })
    }

    fn variant_help_of(&self, decl: DeclId, owner: &str, name: &str) -> Option<String> {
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
        let take = format!("`{name}` is a variant of `{owner}`, not a type: take {a} `{owner}`");
        let of_std = self.files[self.decls[decl].file].module.starts_with("std/");
        Some(match of_std {
            true => take,
            false => format!(
                "{take}, or declare `{name}` on its own and write `embeds {name}` in `{owner}`"
            ),
        })
    }

    /// What the directory that `path` names in an import in `from` holds that
    /// an import can name. Std's modules are all listed below it, `jobs` and
    /// `jobs::testing`.
    pub(crate) fn listing(&self, sources: &Sources, from: FileId, path: &[&str]) -> Listing {
        let Some((&"std", below)) = path.split_first() else {
            return sources.listing(from, path);
        };
        let below: String = below.iter().map(|x| format!("{x}::")).collect();
        let files = self.std_modules(|_, _| true).into_iter();
        let files = files.filter_map(|x| Some(x.strip_prefix(&below)?.into()));
        Listing {
            files: files.collect(),
            directories: Vec::new(),
        }
    }

    /// What to write for `import`, whose `path` names no file for want of
    /// what is `missing`.
    pub(crate) fn module_help(
        &self,
        sources: &Sources,
        from: FileId,
        import: &ImportStmt,
        path: &[&str],
        missing: Missing,
    ) -> Option<String> {
        let (leaf, parent) = path.split_last()?;
        let spelled = path.join("::");
        // The file a hint names is one that a program imports.
        let example = |path: &[&str]| {
            let files = sources.listing(from, path).files;
            files.into_iter().find(|x| !x.ends_with("_test"))
        };
        match missing {
            Missing::Std => {
                let modules = self.listing(sources, from, &["std"]).files;
                let path = parent.get(1..)?.iter().map(|x| format!("{x}::"));
                let meant = path.collect::<String>() + leaf;
                closest(&meant, modules.iter().map(|x| &**x))
                    .map(|x| format!("did you mean 'std::{x}'?"))
            }
            Missing::Root => {
                if let [first, ..] = &import.names[..] {
                    let first = name_of(first);
                    // The program has not loaded a file that nothing imports.
                    let listed = sources.listing(from, path).files;
                    let file = [path, &[first]].concat();
                    if listed.iter().any(|x| **x == *first) || sources.import(from, &file).is_some()
                    {
                        let alias = match &import.aliases[..] {
                            [Some(alias)] if !import.braced => {
                                format!(" as {}", name_of(alias))
                            }
                            _ => String::new(),
                        };
                        return Some(format!("did you mean `import {spelled}::{first}{alias}`?"));
                    }
                }
                let file = match path {
                    ["std"] => "io".into(),
                    _ => example(path).unwrap_or_else(|| "file".into()),
                };
                Some(format!("import a file in it, such as `{spelled}::{file}`"))
            }
            Missing::Package => Some(format!(
                "a package is reached by its own name: run `nomi add ./{}` and import it by that \
                 name",
                sources.below_root(from, path).join("/")
            )),
            Missing::Program | Missing::Own | Missing::Dependency => {
                if sources.is_directory(from, path) {
                    return Some(match example(path) {
                        Some(file) => format!(
                            "`{spelled}` is a directory; import a file in it, such as \
                             `{spelled}::{file}`"
                        ),
                        None => {
                            format!("`{spelled}` is a directory, and an import names a .nomi file")
                        }
                    });
                }
                let mut files = sources.listing(from, parent).files;
                files.retain(|x| !x.ends_with("_test"));
                let near = closest(leaf, files.iter().map(|x| &**x))?;
                let near = [parent, &[near]].concat().join("::");
                Some(format!("did you mean '{near}'?"))
            }
        }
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
