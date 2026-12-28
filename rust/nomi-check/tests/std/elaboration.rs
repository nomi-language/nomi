//! Holds what the checker decides about bodies to Go's elaboration.
//!
//! Go's rows are in each program's `elaboration.jsonl`, one for each entry of
//! a table of its file analysis. Both sides are written as one line of text
//! for each entry, by its table and its node, and the lines are compared.
//!
//! What Go repeats is left out of a line: the symbol and the file of a
//! callee, its names in std and the type that qualifies it all follow from
//! its declaration. The call Go writes of a subtype's `option_from` for a
//! literal is left out too: the literal's own entry names the function.
//!
//! Go's place of an argument has the type its parameter is declared with, `T`
//! where the crate has what `T` is in the call, so a type parameter in one
//! stands for any type in the other.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use nomi_check::arena::{DeclId, FileId, ImplId, TypeId};
use nomi_check::elaborate::{Call, Display, Fill, Form, Reach, Table, Through};
use nomi_check::program::{DeclKind, Shape};
use nomi_syntax::ast::{NodeId, NodeKind};

use super::bodies::{keys, listed};
use super::json::Json;
use super::rows::Writer;

/// What each entry says, by its table and its node.
type Lines = BTreeMap<(&'static str, String), String>;

pub type Keys = HashMap<FileId, HashMap<NodeId, String>>;

/// The tables that are compared.
const TABLES: &[&str] = &[
    "Calls",
    "CallDefaults",
    "ExpectedTypes",
    "HoleDisplays",
    "Operators",
    "UnwrapFailures",
];

fn go_slots(slots: &[Json]) -> String {
    let slots = slots.iter().map(|x| match x.text("Fill") {
        "SlotArg" => match x.text("Arg") {
            "" => "0".to_string(),
            at => at.to_string(),
        },
        "SlotPiped" => "|".to_string(),
        "SlotDefault" => "=".to_string(),
        _ => "-".to_string(),
    });
    slots.collect::<Vec<_>>().join(" ")
}

fn go_display(x: &Json) -> String {
    let form = x.text("Form").trim_start_matches("Display");
    let parts: Vec<String> = x.items("Parts").iter().map(go_display).collect();
    format!(
        "{form} {} {} [{}]",
        x.text("Type"),
        x.text("Method"),
        parts.join(", ")
    )
}

/// What a row of Go's says.
fn go_line(table: &str, x: &Json) -> String {
    match table {
        "Calls" => {
            let of = x.get("Callee").expect("a callee");
            let kind = of.text("Kind").trim_start_matches("Callee");
            let mut decl = of.text("Decl").to_string();
            if kind == "Variant" {
                decl = format!("{decl}.{}", of.get("Ref").map_or("", |x| x.text("name")));
            }
            let form = of.text("Form").trim_start_matches("Operator");
            let (block, receiver) = (of.text("Impl"), of.text("For"));
            let slots = go_slots(x.items("Slots"));
            format!("{kind} {decl} ({form} {block} {receiver}) {slots}")
        }
        "CallDefaults" => {
            let slots = x.items("Slots").iter().zip(x.items("From"));
            let slots = slots.map(|(slot, of)| format!("{} {}", slot.own_text(), of.own_text()));
            slots.collect::<Vec<_>>().join(", ")
        }
        "Operators" => {
            let form = x.text("Form").trim_start_matches("Operator");
            match x.get("Impl") {
                Some(of) => {
                    let args = of.items("Args").iter().map(Json::own_text);
                    let args: Vec<&str> = args.collect();
                    format!(
                        "{form} {}<{}> {} {}",
                        of.text("Interface"),
                        args.join(", "),
                        of.text("Receiver"),
                        of.text("Method")
                    )
                }
                None => format!("{form} {}", x.text("Bound")).trim_end().to_string(),
            }
        }
        "HoleDisplays" | "UnwrapFailures" => go_display(x),
        _ => x.own_text().to_string(),
    }
}

fn expected(path: &Path) -> Lines {
    let mut out = Lines::new();
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    for row in text.lines() {
        let table = row
            .strip_prefix("{\"table\":\"")
            .and_then(|x| x.split('"').next());
        let Some(table) = TABLES.iter().find(|x| Some(**x) == table) else {
            continue;
        };
        let row = Json::read(row);
        if row.text("at").contains(".SubtypeLiterals") {
            continue;
        }
        let value = row.get("value").expect("a value");
        out.insert((table, row.text("at").to_string()), go_line(table, value));
    }
    out
}

/// Writes the crate's records as Go's are written.
struct Records<'w, 'a> {
    writer: &'w Writer<'a>,
    keys: &'w Keys,
}

impl Records<'_, '_> {
    fn key(&self, file: FileId, node: NodeId) -> Option<&str> {
        self.keys.get(&file)?.get(&node).map(String::as_str)
    }

    fn decl(&self, decl: DeclId) -> String {
        let program = self.writer.program;
        let of = &program.decls[decl];
        if let (DeclKind::Variant, Some(parent)) = (of.kind, of.parent) {
            return format!("{}.{}", self.decl(parent), program.text(of.name));
        }
        if let Some(key) = of.node.and_then(|x| self.key(of.file, x)) {
            return key.to_string();
        }
        match of.holder {
            Some(block) => self.writer.function_key(block, decl),
            None => self.member(decl).unwrap_or_default(),
        }
    }

    /// An interface's function, which is no node of its own to `keys`.
    fn member(&self, decl: DeclId) -> Option<String> {
        let of = &self.writer.program.decls[decl];
        let tree = &self.writer.sources[of.file].tree;
        let mut found = tree.iter().filter_map(|x| match &x.kind {
            NodeKind::InterfaceDef(x) => x.methods.iter().find(|x| Some(x.head.id) == of.node),
            _ => None,
        });
        let span = found.next()?.head.span;
        let name = self.writer.file_name(of.file);
        let start = self.writer.offset(of.file, span.start)?;
        let end = self.writer.offset(of.file, span.end)?;
        Some(format!("{name}:{start}-{end}:InterfaceMethod"))
    }

    fn block(&self, id: ImplId) -> String {
        self.writer.block_key(id, &self.writer.program.impls[id])
    }

    fn ty(&self, ty: TypeId) -> String {
        self.writer.ty(ty)
    }

    /// The first function of an interface, which is the operator's.
    fn first_member(&self, interface: DeclId) -> Option<DeclId> {
        match &self.writer.program.type_decl(interface)?.shape {
            Shape::Interface { members, .. } => members.first().copied(),
            _ => None,
        }
    }

    fn kind(&self, x: &Call) -> &'static str {
        let program = self.writer.program;
        let Some(decl) = x.decl else {
            return "Value";
        };
        let of = &program.decls[decl];
        let module = &self.writer.sources[of.file].module;
        if program.text(of.name) == "check" && **module == *"std/testing" {
            return "Keyword";
        }
        if matches!(
            x.through,
            Some(Through {
                reach: Some(Reach::Impl(_)),
                ..
            })
        ) {
            return "Impl";
        }
        let nested = of.holder.is_none() && of.scope != program.files[of.file].scope;
        match of.kind {
            DeclKind::Function if nested => "Value",
            DeclKind::Function => "Function",
            DeclKind::HostFunction => "Host",
            DeclKind::Member => "Interface",
            DeclKind::Variant => "Variant",
            _ => "Constructor",
        }
    }

    fn call(&self, x: &Call) -> String {
        let kind = self.kind(x);
        let program = self.writer.program;
        let reach = x.through.as_ref().and_then(|x| x.reach);
        let decl = match (x.decl, reach) {
            _ if kind == "Keyword" => None,
            (Some(decl), Some(Reach::Impl(block))) => Some(program.runs(block, decl)),
            (decl, _) => decl.or(x.copies),
        };
        let decl = decl.map_or(String::new(), |x| self.decl(x));
        let (form, block) = match reach {
            Some(Reach::Impl(block)) => ("ByImpl", self.block(block)),
            Some(Reach::Structure) => ("Structural", String::new()),
            Some(Reach::Held) => ("Dispatched", String::new()),
            Some(Reach::Instance) => ("PerInstance", String::new()),
            None => ("", String::new()),
        };
        let receiver = x
            .through
            .as_ref()
            .map_or(String::new(), |x| self.ty(x.receiver));
        let slots = x.slots.iter().map(|x| match x {
            Fill::Argument(at) => at.to_string(),
            Fill::Piped => "|".to_string(),
            Fill::Default(_) => "=".to_string(),
            Fill::Nothing => "-".to_string(),
        });
        let slots = slots.collect::<Vec<_>>().join(" ");
        format!("{kind} {decl} ({form} {block} {receiver}) {slots}")
    }

    fn defaults(&self, x: &Call) -> Option<String> {
        let slots = x.slots.iter().enumerate().filter_map(|(i, x)| match x {
            Fill::Default(Some(of)) => Some(format!("{i} {}", self.decl(*of))),
            _ => None,
        });
        let slots: Vec<String> = slots.collect();
        (!slots.is_empty()).then(|| slots.join(", "))
    }

    fn operator(&self, x: &Through) -> Option<String> {
        let program = self.writer.program;
        let interface = program.text(program.decls[x.interface].name);
        Some(match x.reach? {
            Reach::Impl(block) => {
                let args: Vec<String> = x.args.iter().map(|&x| self.ty(x)).collect();
                let member = self.first_member(x.interface)?;
                format!(
                    "ByImpl {interface}<{}> {} {}",
                    args.join(", "),
                    self.ty(x.receiver),
                    self.decl(program.runs(block, member))
                )
            }
            Reach::Structure => "Structural".to_string(),
            Reach::Held => "Dispatched".to_string(),
            Reach::Instance => format!("PerInstance {interface}"),
        })
    }

    fn display(&self, x: &Display) -> String {
        let program = self.writer.program;
        let mut method = String::new();
        let mut inside = Vec::new();
        let form = match &x.form {
            Form::Open => "Open",
            Form::Text => "Text",
            Form::Scalar => "Scalar",
            Form::Structure => "Structural",
            Form::Parts(parts) => {
                inside = parts.iter().map(|x| self.display(x)).collect();
                "Parts"
            }
            Form::Impl(block) => {
                let display = program.known.get(nomi_check::known::Item::Display);
                let member = display.and_then(|x| self.first_member(x));
                if let (Some(block), Some(member)) = (*block, member) {
                    method = self.decl(program.runs(block, member));
                }
                "Impl"
            }
            Form::Held => "Interface",
            Form::Instance => "TypeParam",
        };
        format!("{form} {} {method} [{}]", self.ty(x.ty), inside.join(", "))
    }

    /// The entries of one file.
    fn lines(&self, file: FileId) -> Lines {
        let of = &self.writer.program.elaboration;
        let mut out = Lines::new();
        self.table(&mut out, "Calls", file, &of.calls, |x| Some(self.call(x)));
        self.table(&mut out, "CallDefaults", file, &of.calls, |x| {
            self.defaults(x)
        });
        self.table(&mut out, "ExpectedTypes", file, &of.places, |x| {
            Some(self.ty(*x))
        });
        self.table(&mut out, "HoleDisplays", file, &of.shown, |x| {
            Some(self.display(x))
        });
        self.table(&mut out, "Operators", file, &of.operators, |x| {
            self.operator(x)
        });
        self.table(&mut out, "UnwrapFailures", file, &of.failures, |x| {
            Some(self.display(x))
        });
        out
    }

    fn table<T>(
        &self,
        out: &mut Lines,
        name: &'static str,
        file: FileId,
        table: &Table<T>,
        line: impl Fn(&T) -> Option<String>,
    ) {
        for (&(_, node), x) in table.iter().filter(|x| x.0 .0 == file) {
            if let (Some(key), Some(line)) = (self.key(file, node), line(x)) {
                out.insert((name, key.to_string()), line);
            }
        }
    }
}

/// Whether `ty` is `declared` with a type for each type parameter in it.
fn is_instance(declared: &str, ty: &str) -> bool {
    let Some(at) = declared.find('\'') else {
        return declared == ty;
    };
    let (Some(ty), rest) = (ty.strip_prefix(&declared[..at]), &declared[at + 1..]) else {
        return false;
    };
    let is_name = |x: char| x.is_alphanumeric() || x == '_';
    let rest = rest.trim_start_matches(is_name);
    let mut depth = 0;
    let ends = ty.char_indices().map(|x| x.0).skip(1).chain([ty.len()]);
    let mut from = 0;
    for end in ends {
        for x in ty[from..end].chars() {
            depth += match x {
                '<' | '(' | '{' => 1,
                '>' | ')' | '}' => -1,
                _ => 0,
            };
        }
        from = end;
        if depth <= 0 && is_instance(rest, &ty[end..]) {
            return true;
        }
    }
    false
}

/// How the two sides of some programs compare.
#[derive(Default)]
struct Compared {
    /// For each table, how many entries agree, how many Go has, and how many
    /// the crate alone has.
    agree: BTreeMap<&'static str, (usize, usize, usize)>,
    differ: BTreeMap<String, usize>,
    shown: Vec<String>,
}

impl Compared {
    fn add(&mut self, want: &Lines, have: &Lines) {
        for (key, want) in want {
            let counts = self.agree.entry(key.0).or_default();
            counts.1 += 1;
            let have = have.get(key);
            let agrees = match key.0 {
                "ExpectedTypes" => have.is_some_and(|x| is_instance(want, x)),
                _ => have == Some(want),
            };
            if agrees {
                counts.0 += 1;
                continue;
            }
            self.differs(
                key,
                format!("  Go   {want}\n  Rust {}", have.map_or("", |x| x)),
            );
        }
        for (key, have) in have.iter().filter(|x| !want.contains_key(x.0)) {
            self.agree.entry(key.0).or_default().2 += 1;
            self.differs(key, format!("  Rust alone {have}"));
        }
    }

    fn differs(&mut self, (table, at): &(&'static str, String), how: String) {
        *self
            .differ
            .entry(format!("{table} {}", listed(at)))
            .or_default() += 1;
        self.shown.push(format!("{table} {at}\n{how}"));
    }

    fn report(&self) {
        for (table, (agree, total, more)) in &self.agree {
            println!("{table}: {agree} of {total} agree, {more} of the crate's own");
        }
        if let Some(path) = std::env::var_os("NOMI_CHECK_SHOW_ELABORATION") {
            fs::write(path, self.shown.join("\n")).expect("the differences are written");
        }
    }
}

/// Every record of std is Go's but the ones `elaboration.txt` lists.
/// `NOMI_CHECK_WRITE=1` writes the list again, and
/// `NOMI_CHECK_SHOW_ELABORATION=<file>` writes both sides of each that is not
/// there.
#[test]
fn std_elaboration_agrees_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let (sources, program) = super::check();
    let writer = Writer::new(&sources, &program);
    let all: Keys = sources.ids().map(|x| (x, keys(&writer, x))).collect();
    let records = Records {
        writer: &writer,
        keys: &all,
    };
    let mut found = Compared::default();
    for file in sources.ids() {
        let dir = sources[file].module.replace('/', "__");
        let want = expected(&cases.join("std").join(dir).join("elaboration.jsonl"));
        found.add(&want, &records.lines(file));
    }
    found.report();
    let now: Vec<String> = found
        .differ
        .iter()
        .map(|(at, n)| format!("{n} {at}"))
        .collect();
    super::programs::held("tests/std/elaboration.txt", now.iter().map(String::as_str));
}
