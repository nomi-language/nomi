//! The TypeScript declarations of the types that cross as JSON, with every type
//! that they reach: the types of a program's files, which `nomi types` writes,
//! and those of the functions that a page calls, which are in the `nomi.d.ts`
//! of `nomi build --web` ([`for_page`]).
//!
//! It goes over the declarations twice. The first time finds what they reach
//! and which type parameters some use of a type gives a `Presence`. The second
//! writes them, with a name for each: two types of one name are told apart by
//! their files.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use nomi_build::input::Rename;
use nomi_build::renamed;
use nomi_check::arena::{DeclId, FileId, ParamId, TypeId};
use nomi_check::known::Item;
use nomi_check::made::Made;
use nomi_check::program::{Field, ImplOrigin, Meaning, Program, Shape, Target, Variant};
use nomi_check::types::{FuncType, TypeKind};
use nomi_syntax::ast::{FuncDef, Node, NodeKind, VariantKind, Visibility};
use nomi_text::quote::quote;

use crate::load::Loaded;

/// What an Int is in JavaScript.
#[derive(Clone, Copy, PartialEq)]
pub enum Ints {
    /// A number, as `JSON.parse` gives it.
    Number,
    /// A number, or a `BigInt` for one past those that it holds, as `nomi.js`
    /// gives it.
    Exact,
}

/// How the JSON of a declared type is known.
#[derive(Clone, Copy, PartialEq)]
enum Json {
    /// It is an alias or a subtype, whose JSON is that of another type
    /// ([`json_type`]).
    Alias,
    /// A derived impl writes it, with the keys renamed so.
    Written(Rename),
    /// A derived impl reads it, and there is none that writes it.
    Read(Rename),
    /// A `ToJson` that is written by hand writes it.
    ByHand,
    /// It has none.
    None,
}

/// A type declaration in the file at a path.
struct Declared<'p> {
    path: &'p Path,
    of: &'p Program,
    decl: DeclId,
    name: &'p str,
    doc: &'p str,
    /// Whether another file sees it, so that it is written although nothing
    /// that is written reaches it.
    is_root: bool,
    json: Json,
}

/// A type parameter, by its declaration's place in [`Writer::all`].
type Param = (usize, ParamId);

/// What names a type: a declaration, by its place there, or a function that a
/// page calls.
#[derive(Clone, Copy)]
struct Namer<'p> {
    of: &'p Program,
    at: Option<usize>,
}

pub struct Writer<'p> {
    ints: Ints,
    /// The names that no declaration has.
    reserved: HashSet<String>,
    all: Vec<Declared<'p>>,
    of_file: HashMap<&'p Path, Vec<usize>>,
    /// The place of each type in `all`, by its path and its name: a file may
    /// be in several programs, and each has ids of its own.
    places: HashMap<(&'p Path, &'p str), usize>,
    paths: HashMap<(*const Program, FileId), &'p Path>,
    /// What is written, in the order it is reached.
    order: Vec<usize>,
    reached: HashSet<usize>,
    /// The parameters that some use gives a `Presence`, and those that each
    /// parameter is passed on to.
    present: HashSet<Param>,
    passed: HashMap<Param, Vec<Param>>,
    /// What each declaration is called, once all are found.
    names: HashMap<usize, String>,
}

const UNKNOWN: &str = "unknown";
/// How deep a written type nests.
const DEEPEST: usize = 32;
/// The one name of TypeScript that a written type uses.
const RECORD: &str = "Record";

/// `nomi.d.ts` for a program that exports nothing.
const PAGE: &str = include_str!("../../nomi-page/web/nomi.d.ts");

/// What stands in it for the calls of the functions that a program exports, and
/// what their types come before.
const ANY_CALL: &str = "  call(name: string, ...args: unknown[]): Promise<unknown>;\n";
const PROGRAM: &str = "/** A program `load` started,";

/// The names that it declares and those of the browser that it uses.
const OF_PAGE: [&str; 11] = [
    "NomiProgram",
    "NomiExport",
    "NomiLoadOptions",
    "NomiRunOptions",
    "NomiRunResult",
    "Promise",
    "URL",
    "Element",
    "HTMLCanvasElement",
    "AbortSignal",
    "Uint8Array",
];

/// The words that no parameter is called in TypeScript, and `name`, which the
/// first of a call is.
const TAKEN: [&str; 47] = [
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "let",
    "static",
    "implements",
    "interface",
    "package",
    "private",
    "protected",
    "public",
    "await",
    "name",
];

/// `nomi.d.ts` for a program whose entry file is called `entry`: what `nomi.js`
/// has, with a `call` for each function that the program exports and the types
/// that they name.
pub fn for_page(entry: &str, loaded: &Loaded, program: &Program) -> String {
    let mut writer = Writer::new([(loaded, program)], Ints::Exact);
    writer.reserved.extend(OF_PAGE.map(str::to_string));
    // As with the declarations, the first time finds what they reach.
    writer.calls(loaded, program);
    writer.name_all();
    let calls = writer.calls(loaded, program);
    let (declared, page) = (writer.declarations(), PAGE.replacen("PROGRAM", entry, 1));
    if calls.is_empty() {
        return page;
    }
    let page = page.replacen(ANY_CALL, &calls, 1);
    page.replacen(PROGRAM, &format!("{declared}{PROGRAM}"), 1)
}

/// The name of a call's parameter that Nomi calls `name`, the `i`th.
fn param_of_call(name: &str, i: usize) -> String {
    if matches!(name, "" | "_") {
        return format!("arg{}", i + 1);
    }
    let is_kept = |c: char| c == '_' || c == '$' || c.is_ascii_alphanumeric();
    let kept = |c: char| if is_kept(c) { c } else { '_' };
    let out: String = name.chars().map(kept).collect();
    match TAKEN.contains(&&*out) {
        true => out + "_",
        false => out,
    }
}

impl<'p> Writer<'p> {
    pub fn new(
        programs: impl IntoIterator<Item = (&'p Loaded, &'p Program)>,
        ints: Ints,
    ) -> Writer<'p> {
        let mut out = Writer {
            ints,
            reserved: [RECORD.to_string()].into(),
            all: Vec::new(),
            of_file: HashMap::new(),
            places: HashMap::new(),
            paths: HashMap::new(),
            order: Vec::new(),
            reached: HashSet::new(),
            present: HashSet::new(),
            passed: HashMap::new(),
            names: HashMap::new(),
        };
        for (loaded, program) in programs {
            for (&file, path) in &loaded.paths {
                out.paths.insert((program as *const Program, file), path);
                if out.of_file.contains_key(&**path) {
                    continue;
                }
                let found = loaded.sources[file].tree.iter();
                let found = found.filter_map(|x| declared(program, file, path, x));
                let mut places = Vec::new();
                for found in found.collect::<Vec<_>>() {
                    places.push(out.all.len());
                    out.places.insert((path, found.name), out.all.len());
                    out.all.push(found);
                }
                out.of_file.insert(path, places);
            }
        }
        out
    }

    /// Adds the types of the file at `path` that cross as JSON and that other
    /// files see, and says how many they are.
    pub fn add_file(&mut self, path: &Path) -> usize {
        let places = self.of_file.get(path).cloned().unwrap_or_default();
        let mut added = 0;
        for at in places {
            let of = &self.all[at];
            if of.is_root && self.declares_json(at, 0) {
                self.reach(at);
                added += 1;
            }
        }
        added
    }

    fn reach(&mut self, at: usize) {
        if self.reached.insert(at) {
            self.order.push(at);
            self.body(at);
        }
    }

    /// The `call` of each function that `program` exports, on a line of its own.
    fn calls(&mut self, loaded: &'p Loaded, program: &'p Program) -> String {
        let from = Namer {
            of: program,
            at: None,
        };
        let mut out = String::new();
        for &file in loaded.paths.keys() {
            for node in &loaded.sources[file].tree {
                let NodeKind::FuncDef(func) = &node.kind else {
                    continue;
                };
                let Some(ty) = exported(program, file, func) else {
                    continue;
                };
                out += &format!("  call(name: {}", quoted(&func.name));
                for (i, (param, &ty)) in func.params.iter().zip(&ty.params).enumerate() {
                    let ty = self.written(from, ty, 0);
                    out += &format!(", {}: {ty}", param_of_call(&param.name, i));
                }
                let is_unit = matches!(program.types.kind(ty.ret), TypeKind::Named(x, _) if program.known.is(*x, Item::Unit));
                let result = match is_unit {
                    true => "void".to_string(),
                    false => self.written(from, ty.ret, 0),
                };
                out += &format!("): Promise<{result}>;\n");
            }
        }
        out
    }

    /// The text of every declaration that was reached, each with a blank line
    /// after it.
    pub fn finish(mut self) -> String {
        self.name_all();
        self.declarations()
    }

    /// Finds which parameters are given a `Presence`, and names each
    /// declaration.
    fn name_all(&mut self) {
        let mut next: Vec<Param> = self.present.iter().copied().collect();
        while let Some(param) = next.pop() {
            for &to in self.passed.get(&param).into_iter().flatten() {
                if self.present.insert(to) {
                    next.push(to);
                }
            }
        }
        self.name_each();
    }

    fn declarations(&mut self) -> String {
        let mut out = String::new();
        for at in self.order.clone() {
            let Declared {
                name, doc, json, ..
            } = self.all[at];
            let note = match json {
                Json::Alias | Json::Written(_) => None,
                Json::ByHand => {
                    Some("'s ToJson is written by hand, so its JSON is not known here.")
                }
                Json::None => Some(" has no JSON encoding the declarations can read."),
                Json::Read(_) => Some(" has FromJson and no ToJson, so this is the JSON it reads."),
            };
            let doc = match note {
                Some(note) => format!("{doc}\n\n{name}{note}"),
                None => doc.to_string(),
            };
            out += &comment(&doc);
            out += &self.body(at);
            out += "\n\n";
        }
        out
    }

    /// Gives each declaration a name. Those that share one are each told apart
    /// by their file's name, then by its directories', as few as it takes.
    fn name_each(&mut self) {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for &at in &self.order {
            let base = self.all[at].name.replace('.', "");
            match groups.iter_mut().find(|x| x.0 == base) {
                Some(group) => group.1.push(at),
                None => groups.push((base, vec![at])),
            }
        }
        let is_alone = |x: &(String, Vec<usize>)| x.1.len() == 1 && !self.reserved.contains(&x.0);
        let (alone, shared): (Vec<_>, Vec<_>) = groups.into_iter().partition(is_alone);
        let mut taken = self.reserved.clone();
        for (base, group) in alone {
            self.names.extend(group.iter().map(|&x| (x, base.clone())));
            taken.insert(base);
        }
        for (base, group) in shared {
            for count in 1.. {
                let named = group.iter().enumerate().map(|(i, &at)| {
                    let name = last_names(self.all[at].path, count) + &base;
                    // The paths of two may never tell them apart.
                    match count > 16 {
                        true => format!("{name}{}", i + 1),
                        false => name,
                    }
                });
                let named: Vec<String> = named.collect();
                let apart: HashSet<&String> = named.iter().collect();
                if apart.len() == named.len() && !named.iter().any(|x| taken.contains(x)) {
                    self.names.extend(group.iter().copied().zip(named.clone()));
                    taken.extend(named);
                    break;
                }
            }
        }
    }

    fn body(&mut self, at: usize) -> String {
        let Declared {
            of,
            decl,
            name,
            json,
            ..
        } = self.all[at];
        let from = self.namer(at);
        let called = self.names.get(&at).cloned().unwrap_or_default();
        let params: Vec<&str> = params(of, decl)
            .iter()
            .map(|&x| param_name(of, x))
            .collect();
        let called = match params.is_empty() {
            true => called,
            false => format!("{called}<{}>", params.join(", ")),
        };
        if json == Json::Alias {
            let target = json_type(of, decl);
            let target = target.map(|x| self.written(from, x, 1));
            let target = target.unwrap_or_else(|| UNKNOWN.into());
            return format!("export type {called} = {target};");
        }
        let shape = of.type_decl(decl).map(|x| &x.shape);
        let (Json::Written(rename) | Json::Read(rename), Some(shape)) = (json, shape) else {
            return format!("export type {called} = {UNKNOWN};");
        };
        let is = match shape {
            Shape::Struct { fields, .. } => {
                let fields = self.fields(at, fields, rename, 1);
                return match fields.is_empty() {
                    true => format!("export interface {called} {{}}"),
                    false => {
                        let fields = fields.join(";\n  ");
                        format!("export interface {called} {{\n  {fields};\n}}")
                    }
                };
            }
            Shape::Enum { variants } => {
                let variants = variants.iter().filter_map(|&x| match of.meaning(x) {
                    Meaning::Variant(held) => Some((of.text(of.decls[x].name), held)),
                    _ => None,
                });
                let arms = variants.map(|(name, held)| self.variant(at, name, held, rename));
                let arms: Vec<String> = arms.collect();
                let one = format!("export type {called} = {};", arms.join(" | "));
                if one.len() > 100 {
                    return format!("export type {called} =\n  | {};", arms.join("\n  | "));
                }
                match arms.is_empty() {
                    true => "never".to_string(),
                    false => return one,
                }
            }
            Shape::Distinct { inner: Some(x), .. } => self.written(from, *x, 1),
            Shape::Distinct { inner: None, .. } | Shape::Host => quoted(name),
            _ => UNKNOWN.to_string(),
        };
        format!("export type {called} = {is};")
    }

    /// The JSON of the variant `name`: its name where it holds nothing, and
    /// else an object with its name as the one key.
    fn variant(&mut self, at: usize, name: &str, held: &Variant, rename: Rename) -> String {
        let payload = match held.kind {
            VariantKind::Bare => return quoted(name),
            VariantKind::Struct => match &*self.fields(at, &held.fields, rename, 1) {
                [] => "{}".to_string(),
                fields => format!("{{ {} }}", fields.join("; ")),
            },
            VariantKind::Positional | VariantKind::Embedded => {
                let ty = held.embedded.or(held.data);
                let ty = ty.map(|x| self.written(self.namer(at), x, 1));
                ty.unwrap_or_else(|| UNKNOWN.into())
            }
        };
        format!("{{ {}: {payload} }}", key(name))
    }

    /// The properties of `fields`. One whose key may be left out is optional:
    /// that of a `Presence`, and where the type is only read, an `Option` and
    /// one with a default. Where the type is a parameter that some use of the
    /// type gives a `Presence`, the one declaration has to hold for that use
    /// too.
    fn fields(&mut self, at: usize, fields: &[Field], rename: Rename, depth: usize) -> Vec<String> {
        let Declared { of, json, .. } = self.all[at];
        let is_read = matches!(json, Json::Read(_));
        let mut out = Vec::new();
        for field in fields {
            let present = argument_of(of, field.ty, Item::Presence);
            let is_optional = match of.types.kind(field.ty) {
                _ if present.is_some() => true,
                _ if is_read => {
                    field.has_default || argument_of(of, field.ty, Item::Option).is_some()
                }
                TypeKind::Param(x) => self.present.contains(&(at, *x)),
                _ => false,
            };
            let key = key(&renamed(of.text(field.name), rename));
            let mark = if is_optional { "?" } else { "" };
            let ty = self.written(self.namer(at), present.unwrap_or(field.ty), depth + 1);
            out.push(format!("{key}{mark}: {ty}"));
        }
        out
    }

    fn namer(&self, at: usize) -> Namer<'p> {
        Namer {
            of: self.all[at].of,
            at: Some(at),
        }
    }

    /// `ty`, a type that `from` names, in TypeScript.
    fn written(&mut self, from: Namer<'p>, ty: TypeId, depth: usize) -> String {
        if depth > DEEPEST {
            return UNKNOWN.to_string();
        }
        let of = from.of;
        match of.types.kind(ty) {
            TypeKind::Param(x) => param_name(of, *x).to_string(),
            TypeKind::Tuple(items) => {
                let items = items.iter().map(|&x| self.written(from, x, depth + 1));
                format!("[{}]", items.collect::<Vec<_>>().join(", "))
            }
            // A value of several subtypes is one of each, and all have one base.
            TypeKind::Intersection(items) => match items.first() {
                Some(&item) => self.written(from, item, depth + 1),
                None => UNKNOWN.to_string(),
            },
            TypeKind::Named(decl, args) if is_std(of, *decl) => {
                let (decl, args) = std_base(of, *decl, args);
                let is = match (std_form(of, decl), &args[..]) {
                    (Std::Is(name), _) => return name.to_string(),
                    (Std::Int, _) if self.ints == Ints::Exact => {
                        return "number | bigint".to_string();
                    }
                    (Std::Int, _) => return "number".to_string(),
                    (Std::Map, &[key, value]) if is_string(of, key) => {
                        return format!(
                            "{RECORD}<string, {}>",
                            self.written(from, value, depth + 1)
                        );
                    }
                    (Std::List, &[item]) => return array(self.written(from, item, depth + 1)),
                    (Std::OrNull, &[item]) => self.written(from, item, depth + 1),
                    _ => return UNKNOWN.to_string(),
                };
                format!("{is} | null")
            }
            TypeKind::Named(decl, args) => match self.place(of, *decl) {
                Some(to) => self.named(from, to, args, depth),
                None => UNKNOWN.to_string(),
            },
            _ => UNKNOWN.to_string(),
        }
    }

    /// The declaration `to` with the arguments `args`, that `from` gives it.
    fn named(&mut self, from: Namer<'p>, to: usize, args: &[TypeId], depth: usize) -> String {
        let Namer { of, at } = from;
        let params = params(self.all[to].of, self.all[to].decl);
        if self.names.is_empty() {
            for (&arg, &param) in args.iter().zip(params) {
                if argument_of(of, arg, Item::Presence).is_some() {
                    self.present.insert((to, param));
                } else if let (Some(at), TypeKind::Param(from)) = (at, of.types.kind(arg)) {
                    self.passed
                        .entry((at, *from))
                        .or_default()
                        .push((to, param));
                }
            }
        }
        self.reach(to);
        let name = self.names.get(&to).cloned().unwrap_or_default();
        if params.is_empty() {
            return name;
        }
        let args = (0..params.len()).map(|i| match args.get(i) {
            Some(&arg) => self.written(from, arg, depth + 1),
            None => UNKNOWN.to_string(),
        });
        format!("{name}<{}>", args.collect::<Vec<_>>().join(", "))
    }

    fn place(&self, of: &'p Program, decl: DeclId) -> Option<usize> {
        let found = &of.decls[decl];
        let path = self.paths.get(&(of as *const Program, found.file))?;
        self.places.get(&(*path, of.text(found.name))).copied()
    }

    /// Whether values of the type declared at `at` cross as JSON, for
    /// arguments that do.
    fn declares_json(&self, at: usize, depth: usize) -> bool {
        let Declared { of, decl, json, .. } = self.all[at];
        match json {
            Json::None => false,
            Json::Alias => json_type(of, decl).is_some_and(|x| self.crosses(of, x, depth)),
            _ => true,
        }
    }

    /// Whether `ty` crosses as JSON, where what its parameters are given does.
    fn crosses(&self, of: &'p Program, ty: TypeId, depth: usize) -> bool {
        let (decl, args) = match of.types.kind(ty) {
            _ if depth > DEEPEST => return false,
            TypeKind::Named(decl, args) if is_std(of, *decl) => std_base(of, *decl, args),
            TypeKind::Named(decl, args) => (*decl, args.to_vec()),
            TypeKind::Intersection(items) => {
                let first = items.first();
                return first.is_some_and(|&x| self.crosses(of, x, depth + 1));
            }
            TypeKind::Param(_) => return true,
            _ => return false,
        };
        let itself = match is_std(of, decl) {
            false => self
                .place(of, decl)
                .is_some_and(|x| self.declares_json(x, depth + 1)),
            true => match std_form(of, decl) {
                Std::Is(name) => name != UNKNOWN,
                Std::Int => true,
                Std::Map => args.first().is_some_and(|&x| is_string(of, x)),
                Std::List | Std::OrNull => true,
            },
        };
        itself && args.iter().all(|&x| self.crosses(of, x, depth + 1))
    }
}

/// The type that `node`, in the file at `path`, declares.
fn declared<'p>(
    of: &'p Program,
    file: FileId,
    path: &'p Path,
    node: &'p Node,
) -> Option<Declared<'p>> {
    let (name, doc) = match &node.kind {
        NodeKind::StructDef(x) => (&x.name, &x.doc),
        NodeKind::EnumDef(x) => (&x.name, &x.doc),
        NodeKind::TypeDef(x) => (&x.name, &x.doc),
        NodeKind::ExternType(x) => (&x.name, &x.doc),
        NodeKind::TypeAlias(x) => (&x.name, &x.doc),
        _ => return None,
    };
    let found = of.module_scope(file).names.get(&of.names.find(name)?)?;
    let Target::Decl(decl) = found.target else {
        return None;
    };
    let json = match json_type(of, decl) {
        Some(_) => Json::Alias,
        None => json_of(of, decl),
    };
    let is_root = of.decls[decl].visibility != Visibility::Private;
    Some(Declared {
        path,
        of,
        decl,
        name,
        doc,
        is_root,
        json,
    })
}

/// The type of `func`, in `file`, when it is exported.
fn exported<'p>(of: &'p Program, file: FileId, func: &FuncDef) -> Option<&'p FuncType> {
    let found = of
        .module_scope(file)
        .names
        .get(&of.names.find(&func.name)?)?;
    let Target::Decl(decl) = found.target else {
        return None;
    };
    match of.meaning(decl) {
        Meaning::Function(x) if func.export => match of.types.kind(x.ty) {
            TypeKind::Func(ty) => Some(ty),
            _ => None,
        },
        _ => None,
    }
}

fn json_of(of: &Program, decl: DeclId) -> Json {
    let impls = |interface: Item| {
        let interface = of.known.get(interface);
        let found = interface.and_then(|x| of.answers.get(&(decl, x)));
        found.into_iter().flatten().copied()
    };
    let derived = |x| of.impls[x].origin == ImplOrigin::Derive;
    let rename = |interface| {
        impls(interface)
            .find(|&x| derived(x))
            .map(|x| match of.made.get(&x) {
                Some(Made::Parts { case: Some(case) }) => {
                    Rename::of_case(of.text(of.decls[*case].name))
                }
                _ => Rename::Snake,
            })
    };
    if let Some(rename) = rename(Item::ToJson) {
        return Json::Written(rename);
    }
    match rename(Item::FromJson) {
        _ if impls(Item::ToJson).next().is_some() => Json::ByHand,
        Some(rename) => Json::Read(rename),
        None => Json::None,
    }
}

/// The type whose JSON is that of `decl`, which has none of its own: what an
/// alias names, or what a subtype is one of. Where that is several, they have
/// one base.
fn json_type(of: &Program, decl: DeclId) -> Option<TypeId> {
    match &of.type_decl(decl)?.shape {
        Shape::Alias { target } => Some(*target),
        Shape::Subtype { parents, .. } => parents.first().copied(),
        _ => None,
    }
}

/// The base of a type of std, which has no declaration in what is written: a
/// subtype's with its arguments, and any other itself. Each argument of a
/// parent is a parameter of the subtype or has none in it.
fn std_base(of: &Program, decl: DeclId, args: &[TypeId]) -> (DeclId, Vec<TypeId>) {
    let (mut decl, mut args) = (decl, args.to_vec());
    while let Some(TypeKind::Named(parent, given)) = json_type(of, decl).map(|x| of.types.kind(x)) {
        let own = params(of, decl);
        let argument = |x: &TypeId| {
            let at = own
                .iter()
                .position(|y| matches!(of.types.kind(*x), TypeKind::Param(x) if x == y));
            at.and_then(|at| args.get(at)).copied().unwrap_or(*x)
        };
        args = given.iter().map(argument).collect();
        decl = *parent;
    }
    (decl, args)
}

fn params(of: &Program, decl: DeclId) -> &[ParamId] {
    of.type_decl(decl).map_or(&[], |x| &x.params)
}

fn param_name(of: &Program, param: ParamId) -> &str {
    of.text(of.types.params[param].name)
}

fn is_std(of: &Program, decl: DeclId) -> bool {
    let module = &of.files[of.decls[decl].file].module;
    module.starts_with("std/")
}

fn is_string(of: &Program, ty: TypeId) -> bool {
    matches!(of.types.kind(ty), TypeKind::Named(x, _) if of.known.is(*x, Item::String))
}

/// What a type of std is in JSON.
enum Std {
    Is(&'static str),
    Int,
    /// The JSON of its one argument, or null.
    OrNull,
    List,
    Map,
}

fn std_form(of: &Program, decl: DeclId) -> Std {
    match of.known.item(decl) {
        Some(Item::Int) => Std::Int,
        Some(Item::Float) => Std::Is("number"),
        Some(
            Item::String
            | Item::Decimal
            | Item::Instant
            | Item::Date
            | Item::Time
            | Item::NaiveDateTime
            | Item::Uuid,
        ) => Std::Is("string"),
        Some(Item::Bool) => Std::Is("boolean"),
        Some(Item::Unit) => Std::Is("null"),
        Some(Item::List | Item::Set | Item::Vector) => Std::List,
        Some(Item::Map) => Std::Map,
        Some(Item::Option | Item::Presence) => Std::OrNull,
        _ => Std::Is(UNKNOWN),
    }
}

/// The argument of `ty`, when it is the type `item` of std.
fn argument_of(of: &Program, ty: TypeId, item: Item) -> Option<TypeId> {
    match of.types.kind(ty) {
        TypeKind::Named(decl, args) if of.known.is(*decl, item) => args.first().copied(),
        _ => None,
    }
}

/// `text` as a comment of a declaration, or nothing.
fn comment(text: &str) -> String {
    let text = text.replace("*/", "*\\/");
    let lines: Vec<&str> = text.trim().split('\n').collect();
    match lines[..] {
        [""] => String::new(),
        [one] => format!("/** {one} */\n"),
        _ => {
            let lines = lines.iter().map(|x| format!(" * {x}"));
            let lines = lines.map(|x| x.trim_end_matches(' ').to_string() + "\n");
            format!("/**\n{} */\n", lines.collect::<String>())
        }
    }
}

/// The last `count` names of the path without `.nomi`, each `user_api` as
/// `UserApi`.
fn last_names(path: &Path, count: usize) -> String {
    let path = path.with_extension("");
    let names: Vec<String> = path.iter().map(|x| pascal(&x.to_string_lossy())).collect();
    names[names.len().saturating_sub(count)..].concat()
}

fn pascal(name: &str) -> String {
    let (mut out, mut starts) = (String::new(), true);
    for c in name.chars() {
        match c {
            '_' | '-' | '.' | ' ' => starts = true,
            c if !c.is_alphanumeric() => {}
            c if starts => {
                out.extend(c.to_uppercase());
                starts = false;
            }
            c => out.push(c),
        }
    }
    out
}

/// An array of `item`, which has parentheses where it is a union.
fn array(item: String) -> String {
    let mut nested = 0;
    for c in item.chars() {
        match c {
            '<' | '[' | '{' | '(' => nested += 1,
            '>' | ']' | '}' | ')' => nested -= 1,
            '|' if nested == 0 => return format!("({item})[]"),
            _ => {}
        }
    }
    item + "[]"
}

/// The name of a property, which has quotes where it is no identifier.
fn key(name: &str) -> String {
    let is_letter = |c: char| c.is_ascii_alphabetic() || c == '_' || c == '$';
    let is_name =
        name.starts_with(is_letter) && name.chars().all(|c| is_letter(c) || c.is_ascii_digit());
    match is_name {
        true => name.to_string(),
        false => quoted(name),
    }
}

fn quoted(text: &str) -> String {
    quote(text.as_bytes())
}
