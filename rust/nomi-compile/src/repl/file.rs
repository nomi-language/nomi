//! The file of an input.

use std::collections::{BTreeMap, BTreeSet};

use nomi_syntax::token::Pos;

use super::input::{Decl, Input, Kind};
use super::{module, Meaning, Retired};

/// What a `case` over the input's last expression names it. A binding would
/// settle its whole type, and who types `Ok(1)` binds nothing.
const VALUE: &str = "nomi_repl_value";
/// The same where its type is asked and nothing reads it. So a type that
/// nothing fixes is an error of the expression and not of the name.
pub(super) const ASKED: &str = "_nomi_repl_value";
/// What each name that it binds is bound to, for its type to be asked.
pub(super) const PROBE: &str = "nomi_repl_probe_";
const IO: &str = "nomi_repl_io";
/// How the name starts that a module of std is imported by for a type's sake.
const ALIAS: &str = "repl_std__";

/// A value that the input's `main` gives the engine.
#[derive(Clone, Debug)]
pub(super) struct Store {
    pub name: String,
    pub id: u32,
    /// Its type, with the file of each that an input declares, and the same
    /// with the module of each of std too, for one that no name in scope is.
    pub ty: String,
    pub whole: String,
}

const GET: &str = "nomi_repl_get_";
const PUT: &str = "nomi_repl_put_";

pub(super) fn put(id: u32) -> String {
    format!("{PUT}{id}")
}

/// Whether the session answers the host function `name`: it gives or takes a
/// value.
pub(super) fn is_answered(name: &str) -> bool {
    let name = name.strip_suffix('?').unwrap_or(name);
    let id = name.strip_prefix(GET).or_else(|| name.strip_prefix(PUT));
    id.is_some_and(|x| x.parse::<u32>().is_ok_and(|n| n.to_string() == x))
}

/// What the file of an input holds beside the input.
#[derive(Default)]
pub(super) struct Plan {
    pub number: u32,
    /// The declarations and names of the session that are in force for it.
    pub decls: Vec<Decl>,
    pub visible: BTreeMap<String, Meaning>,
    /// The impls that it writes again.
    pub replaced: Vec<Decl>,
    /// Whose functions its impls take the place of.
    pub retires: Vec<Retired>,
    /// The file whose `boot` it runs under.
    pub boot: Option<u32>,
    /// The types are asked for, and nothing is kept.
    pub probes: bool,
    /// The last expression is printed.
    pub shows: bool,
    pub stores: Vec<Store>,
}

impl Plan {
    /// The names that the input could say.
    pub fn in_scope(&self) -> Vec<Box<str>> {
        let decls = self.decls.iter();
        let decls = decls.filter(|x| matches!(x.kind, Kind::Type | Kind::Value));
        let mut out: Vec<Box<str>> = decls.map(|x| x.name.as_str().into()).collect();
        out.extend(self.visible.keys().map(|x| x.as_str().into()));
        out.sort();
        out
    }

    /// `ty` as the file writes it, which needs no module for its own types.
    fn spelled(&self, ty: &str) -> String {
        ty.replace(&format!("{}.", module(self.number)), "")
    }
}

/// Where a line of the file is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// This line of the input.
    Typed(u32),
    Earlier,
    Made,
}

#[derive(Default)]
pub(super) struct Source {
    pub text: String,
    pub origins: Vec<Origin>,
    /// How many lines are before the input's first.
    pub above: u32,
    /// Where each declaration of the input starts, by its line there.
    pub lines: BTreeMap<u32, u32>,
    /// The files that it imports.
    pub imports: BTreeSet<u32>,
    /// Where the input's last statement starts.
    pub last: Pos,
}

/// The numbers of the files that `ty` names a type of.
pub(super) fn files_in(ty: &str) -> Vec<u32> {
    let after = ty.split("repl_in").skip(1);
    let numbers = after.filter_map(|x| x.split_once('.')?.0.parse().ok());
    numbers.collect()
}

/// `ty`, which has `std/fs/testing.` before a type of that module, with the
/// name instead that the file imports the module by.
pub(super) fn by_alias(ty: &str) -> String {
    let mut out = String::new();
    let mut rest = ty;
    while let Some(at) = rest.find("std/") {
        let (before, module) = rest.split_at(at);
        let end = module.find('.').unwrap_or(module.len());
        out.push_str(before);
        out.push_str(ALIAS);
        out.push_str(&module["std/".len().min(end)..end].replace('/', "__"));
        rest = &module[end..];
    }
    out + rest
}

/// The names of a type's text, apart from the ones that have a module.
fn names_in(ty: &str) -> impl Iterator<Item = &str> {
    let is_part = |c: char| c == '_' || c == '.' || c.is_ascii_alphanumeric();
    let all = ty.split(move |c| !is_part(c));
    all.filter(|x| x.starts_with(|c: char| c.is_ascii_uppercase()) && !x.contains('.'))
}

fn aliases_in(ty: &str) -> impl Iterator<Item = &str> {
    let starts = ty.match_indices(ALIAS).map(|x| x.0);
    starts.filter_map(|at| Some(ty[at..].split_once('.')?.0))
}

impl Source {
    fn add(&mut self, text: &str, origin: Origin) {
        if let (Origin::Typed(first), 0) = (origin, self.typed()) {
            self.above = self.origins.len() as u32 + 1 - first;
        }
        for (i, line) in text.split('\n').enumerate() {
            self.text.push_str(line);
            self.text.push('\n');
            self.origins.push(match origin {
                Origin::Typed(first) => Origin::Typed(first + i as u32),
                origin => origin,
            });
        }
    }

    /// How many lines are the input's.
    fn typed(&self) -> usize {
        let typed = self.origins.iter();
        typed.filter(|x| matches!(x, Origin::Typed(_))).count()
    }

    fn made(&mut self, text: &str) {
        self.add(text, Origin::Made);
    }

    fn decl(&mut self, x: &Decl) {
        self.lines.insert(x.first, self.origins.len() as u32 + 1);
        self.add(&x.text, Origin::Typed(x.first));
    }

    pub fn of(input: &Input, plan: &Plan) -> Source {
        let mut out = Source::default();
        if plan.shows {
            out.made(&format!("import std::io as {IO}"));
        }
        let imports = |x: &&Decl| x.kind == Kind::Import;
        for x in plan.decls.iter().filter(imports) {
            if !input.decls.iter().any(|y| y.key == x.key) {
                out.add(&x.text, Origin::Earlier);
            }
        }
        for x in input.decls.iter().filter(imports) {
            out.decl(x);
        }
        let values = out.import(input, plan);
        for (name, id, ty) in values {
            let is_bool = if ty == "Bool" { "?" } else { "" };
            let (get, ty) = (format!("{GET}{id}{is_bool}"), plan.spelled(ty));
            out.made(&format!("private host fn {get}() -> {ty}"));
            out.made(&format!("private once {name}: {ty} = {get}()"));
        }
        for x in &plan.stores {
            let ty = plan.spelled(&x.ty);
            out.made(&format!(
                "private host fn {}(value: {ty}) -> Unit",
                put(x.id)
            ));
        }
        for x in input.decls.iter().filter(|x| !imports(x) && !x.is_held) {
            out.decl(x);
        }
        out.main(input, plan);
        out
    }

    /// Imports what the input says of the session, and what the types of its
    /// values do. Answers the values that it says, each with its number and its
    /// type.
    fn import<'p>(&mut self, input: &Input, plan: &'p Plan) -> Vec<(&'p str, u32, &'p str)> {
        let mut words: BTreeSet<&str> = input.words.iter().map(|x| &**x).collect();
        let mut types: Vec<&str> = plan.stores.iter().map(|x| &*x.ty).collect();
        for x in &input.words {
            if let Some(Meaning::Value { ty, .. }) = plan.visible.get(x) {
                types.push(ty);
            }
        }
        let mut whole: BTreeSet<u32> = plan.boot.into_iter().collect();
        for ty in &types {
            whole.extend(files_in(ty).into_iter().filter(|&x| x != plan.number));
            words.extend(names_in(ty));
        }
        let named = |x: &&Decl| matches!(x.kind, Kind::Type | Kind::Value);
        let by_name: BTreeMap<&str, &Decl> = plan
            .decls
            .iter()
            .filter(named)
            .map(|x| (&*x.name, x))
            .collect();
        let mut names: BTreeMap<String, (u32, Vec<&str>)> = BTreeMap::new();
        let mut values = Vec::new();
        for word in words {
            let mut own = input.decls.iter().filter(named);
            if input.functions.contains(word) || own.any(|x| x.name == word && !x.is_held) {
                continue;
            }
            let file = match (plan.visible.get_key_value(word), by_name.get(word)) {
                (Some((name, Meaning::Value { id, ty })), _) => {
                    values.push((&**name, *id, &**ty));
                    continue;
                }
                (Some((_, Meaning::Declared(file))), _) => *file,
                (None, Some(ty)) => {
                    // Its functions are found through the files that give them.
                    let decls = plan.decls.iter();
                    let of = decls.filter(|x| x.is_inherent && x.of_file == Some(ty.file));
                    let of = of.filter(|x| x.receiver.as_deref() == Some(word));
                    whole.extend(of.map(|x| x.file));
                    ty.file
                }
                (None, None) => continue,
            };
            let of = names.entry(module(file));
            of.or_insert((file, Vec::new())).1.push(word);
        }
        for (module, (file, names)) in &names {
            self.imports.insert(*file);
            self.made(&format!("import {module}.{{{}}}", names.join(", ")));
        }
        for &file in &whole {
            self.imports.insert(file);
            self.made(&format!("import {}", module(file)));
        }
        let aliases: BTreeSet<&str> = types.iter().flat_map(|x| aliases_in(x)).collect();
        for alias in aliases {
            let path = alias.trim_start_matches(ALIAS).replace("__", "::");
            self.made(&format!("import std::{path} as {alias}"));
        }
        values
    }

    fn main(&mut self, input: &Input, plan: &Plan) {
        self.made("fn main()");
        let last = input.statements.len();
        for (i, x) in input.statements.iter().enumerate() {
            let is_value = i + 1 == last && input.ends_in_a_value;
            let is_named = is_value && (plan.probes || plan.shows);
            if is_named {
                self.made("case (");
            }
            let blank = &x.text[..x.text.len() - x.text.trim_start().len()];
            let above = self.origins.len() + blank.matches('\n').count();
            let indent = blank.len() - blank.rfind('\n').map_or(0, |x| x + 1);
            self.last = Pos::new(above as u32 + 1, indent as u32 + 1);
            self.add(&x.text, Origin::Typed(x.first));
            if is_named {
                let (name, used) = match plan.probes {
                    true => (ASKED, "Unit".to_string()),
                    false => (VALUE, format!("{IO}.inspect({VALUE})")),
                };
                self.made(&format!(")\n{name} ->\n{used}\nend"));
            }
        }
        for x in &plan.stores {
            self.made(&format!("{}({})", put(x.id), x.name));
        }
        // Nothing else may read a name that the input binds, which an error is
        // for in a program.
        for (i, name) in input.bound.iter().enumerate() {
            if plan.probes {
                self.made(&format!("{PROBE}{i} = {name}"));
                self.made(&format!("_ = {PROBE}{i}"));
            } else if !plan.stores.iter().any(|x| x.name == *name) {
                self.made(&format!("_ = {name}"));
            }
        }
        self.made("Unit\nend");
    }
}
