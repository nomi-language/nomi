//! What is wrong with the text of the lists: a name that no module of std
//! has, a module that the project does not have, and an entry that is
//! required and not there.

use std::cell::LazyCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use nomi_project::lines::{of_entry, of_key};
use nomi_project::manifest::{Manifest, OwnEffects, FILE};
use nomi_text::quote::quote;
use nomi_text::suggest::closest;

use crate::diagnostic::{Diagnostic, Spot};
use crate::fix::Fix;
use crate::lists::tightest;
use crate::names::unknown;
use crate::program::{Program, Walked};

const OWN: &[&str] = &["effects", "self", "effects"];
const DEPENDENCIES: &[&str] = &["effects", "dependencies", "effects"];

/// The errors of one manifest's text.
struct Found<'t> {
    at: &'t Path,
    text: String,
    out: Vec<Diagnostic>,
}

impl Found<'_> {
    fn of(manifest: &Manifest) -> Found<'_> {
        let text = fs::read(&manifest.path).unwrap_or_default();
        Found {
            at: &manifest.path,
            text: String::from_utf8_lossy(&text).into_owned(),
            out: Vec::new(),
        }
    }

    fn add(&mut self, line: Option<u32>, message: String, hint: String, fix: Option<Fix>) {
        self.out.push(Diagnostic {
            at: Spot {
                path: self.at.to_path_buf(),
                line: line.unwrap_or(0) as i32,
                col: 0,
            },
            message,
            code: "",
            args: Vec::new(),
            hints: vec![hint],
            related: Vec::new(),
            fix,
        });
    }

    /// Looks at each name of the list at `path`, which is `list` of `table`.
    fn names(&mut self, table: &str, list: &str, names: &[String], path: &[&str]) {
        for name in names {
            if let Some(hint) = unknown(name) {
                let line = of_entry(&self.text, name, path);
                let what = format!("[{table}] {list} names {name}, which is not a std module");
                self.add(line, what, hint, None);
            }
        }
    }

    /// Looks at the lists that a dependency has of its own.
    fn of_dependency(&mut self, own: &OwnEffects) {
        self.names("effects.self", "effects", &own.effects, OWN);
        for (key, names) in own.modules.iter().flatten() {
            let path = ["effects", "self", "modules", key];
            let list = quote(key.as_bytes());
            self.names("effects.self.modules", &list, names, &path);
        }
    }
}

impl Program<'_> {
    /// An entry that is required and not there has the fix that writes it when
    /// one of `walks` is from the public functions, as a check's are.
    pub(crate) fn list_problems(&self, walks: &[Walked]) -> Vec<Diagnostic> {
        let is_checked = walks.iter().any(|x| x.is_public);
        let tightest = LazyCell::new(|| {
            let calls = walks.iter().map(|x| (x.is_tests, &x.calls[..]));
            is_checked.then(|| tightest(calls, &self.entries(), Some(&self.modules())))
        });
        let Some(manifest) = self.project.own().manifest.as_deref() else {
            return Vec::new();
        };
        let Some(lists) = &manifest.effects else {
            return Vec::new();
        };
        let mut found = Found::of(manifest);
        if let Some(own) = &lists.own {
            let fix = |x: &str| self.fix_of_module(x, tightest.as_ref()?);
            self.of_own(own, &mut found, &fix);
        }
        let Some(of) = &lists.dependencies else {
            return found.out;
        };
        let table = "effects.dependencies";
        let effects = of.effects.as_deref().unwrap_or_default();
        found.names(table, "effects", effects, DEPENDENCIES);
        let in_tests = "effects_in_tests";
        let path = ["effects", "dependencies", in_tests];
        found.names(table, in_tests, &of.effects_in_tests, &path);
        let entries = [("effects", &of.entries), (in_tests, &of.entries_in_tests)];
        for (list, entries) in entries {
            for (key, names) in entries {
                let path = ["dependencies", key, list];
                found.names("dependencies", &format!("{key}.{list}"), names, &path);
            }
        }
        for package in self.required() {
            if let (Some(own), Some(manifest)) = (self.declared(&package.key), &package.manifest) {
                let mut theirs = Found::of(manifest);
                theirs.of_dependency(own);
                found.out.append(&mut theirs.out);
            }
        }
        let is_missing = |x: &String| !of.entries.contains_key(x) && self.declared(x).is_none();
        let missing = self.entries().into_iter().filter(is_missing);
        for key in missing.filter(|_| of.entries_required) {
            let line = of_key(
                &found.text,
                &["effects", "dependencies", "entries_required"],
            );
            let what = format!(
                "[{table}] entries_required: the [dependencies] entry {key} has no effects key"
            );
            let hint = format!("add effects = [...] to {key} under [dependencies] in nomi.toml, or give {key} an [effects.self] table in its own nomi.toml");
            let fix = tightest.as_ref();
            let fix = fix.and_then(|x| self.fix_of_entry(&key, x));
            found.add(line, what, hint, fix);
        }
        found.out
    }

    /// `fix` is the fix that writes a module's entry.
    fn of_own(&self, own: &OwnEffects, found: &mut Found, fix: &dyn Fn(&str) -> Option<Fix>) {
        let table = "effects.self";
        found.names(table, "effects", &own.effects, OWN);
        let in_tests = "effects_in_tests";
        let path = ["effects", "self", in_tests];
        found.names(table, in_tests, &own.effects_in_tests, &path);
        let entries = own.modules.iter().flatten();
        let modules = own.modules.as_ref().map(|_| self.all_modules());
        let modules = modules.unwrap_or_default();
        for (key, names) in entries {
            let path = ["effects", "self", "modules", key];
            if modules.contains(key) {
                let list = quote(key.as_bytes());
                found.names("effects.self.modules", &list, names, &path);
                continue;
            }
            let near = closest(key, modules.iter().map(String::as_str));
            let hint = match near {
                Some(near) => format!("did you mean {}?", quote(near.as_bytes())),
                None => format!(
                    "a key is a module of this project as its own code imports it: {}",
                    modules.join(", ")
                ),
            };
            let line = of_key(&found.text, &path);
            let what =
                format!("[effects.self.modules] names {key}, which is no module of this project");
            found.add(line, what, hint, None);
        }
        let has = |x: &String| own.modules.as_ref().is_some_and(|y| y.contains_key(x));
        let missing = self.modules().into_iter().filter(|x| !has(x));
        for module in missing.filter(|_| own.entries_required) {
            let line = of_key(&found.text, &["effects", "self", "entries_required"]);
            let what = format!("[{table}] entries_required: {module} has no entry");
            let name = quote(module.as_bytes());
            let hint = format!("add {name} under [effects.self.modules] in nomi.toml");
            found.add(line, what, hint, fix(&module));
        }
    }

    /// Every module of the project, whether or not the program has it.
    fn all_modules(&self) -> Vec<String> {
        let mut out: BTreeSet<String> = self.modules().into_iter().collect();
        let root = &self.project.own().root;
        add_modules(root, root, &mut out);
        out.into_iter().collect()
    }
}

/// Adds the modules below `dir` that are in no other package's directory.
fn add_modules(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        if entry.file_type().is_ok_and(|x| x.is_dir()) {
            let is_out =
                name.starts_with(['.', '_']) || ["testdata", "node_modules"].contains(&&*name);
            if !is_out && !path.join(FILE).is_file() {
                add_modules(root, &path, out);
            }
        } else if name.ends_with(".nomi") {
            let below = path.strip_prefix(root).unwrap_or(&path);
            out.insert(crate::program::import(below));
        }
    }
}
