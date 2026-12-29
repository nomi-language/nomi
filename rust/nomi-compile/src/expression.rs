//! An expression of a debugger's, compiled for a frame of a program that runs
//! (vmhost/debugeval.go).
//!
//! It is the body of a function that is put after the last line of a copy of
//! the frame's file, whose parameters are the names of the frame that it says,
//! at the types that the frame has them:
//!
//! ```text
//! fn nomi_debug_eval(total: Int, p: Point) -> Int
//!     _ = total
//!     _ = p
//!     (total + p.x)
//! end
//! ```
//!
//! So it sees what the frame's own code sees, and every line of the file keeps
//! its number. A first check, with the expression bound to a name, says what
//! its type is. A type that the file does not import is imported from the one
//! file that declares it, before the text of the first line.
//!
//! The image is the whole program's, with that function after all that the
//! program has ([`nomi_build::program::image_ending_in`]). The program's own
//! functions have the numbers in it that they have in the image that runs, so
//! the function takes the values of that run.

use std::collections::BTreeMap;
use std::path::Path;

use nomi_build::program::image_ending_in;
use nomi_check::arena::FileId;
use nomi_check::known::Item;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_image::{FuncId, Image};
use nomi_syntax::ast::{Node, NodeKind, Visibility};
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::token::Pos;
use nomi_vm::Typed;

use crate::world::World;
use crate::{check, literals, load, name_of, Refused, Setting};

const NAME: &str = "nomi_debug_eval";
/// What the expression is bound to when its type is asked for.
const VALUE: &str = "nomi_debug_value";

/// The file of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'p> {
    File(FileId),
    /// A module of std. An expression there does not see what only that file
    /// does.
    Std(&'p str),
}

/// An expression as a function of an image, which it comes with.
pub struct Expression {
    /// Its type, as Nomi writes it.
    pub ty: String,
    /// The names that the function takes, in order.
    pub params: Vec<String>,
    pub func: FuncId,
    /// The first line of the function in its file.
    pub line: u32,
}

impl Expression {
    /// `text`, which names a function of the image, for whoever wrote the
    /// expression.
    pub fn named(text: &str) -> String {
        let text = text.replace(&format!("{NAME}?"), "the expression");
        text.replace(NAME, "the expression")
    }

    /// What a failure of the function says, without the line when that is in
    /// the function.
    pub fn failure<'t>(&self, text: &'t str) -> &'t str {
        let text = text.trim_end_matches('\n');
        let line = text.strip_prefix("line ").and_then(|x| x.split_once(": "));
        match line.and_then(|(n, rest)| Some((n.parse::<u32>().ok()?, rest))) {
            Some((n, rest)) if n >= self.line => rest,
            _ => text,
        }
    }
}

/// Compiles `text` for a frame of the program of `sources`, which can read
/// `names`, or answers what is wrong with it. The image comes without the
/// contents of the files that the program embeds.
pub fn compile(
    sources: &Sources,
    setting: Setting<'_>,
    place: Place<'_>,
    names: &[Typed],
    text: &str,
) -> Result<(Expression, Image), String> {
    if text.trim().is_empty() {
        return Err("there is no expression to evaluate".into());
    }
    let mut copy = Copy::of(sources, setting, place)?;
    let params = said(text, names);
    let probe = format!("{VALUE} = ({text})\n    _ = {VALUE}");
    let program = loop {
        match copy.checked(&function(NAME, &params, None, &probe)) {
            Ok(program) => break program,
            Err(errors) => copy.import(errors)?,
        }
    };
    let mut locals = program.locals.iter().map(|x| x.1);
    let value = locals.find(|x| x.file == copy.file && program.text(x.name) == VALUE);
    let ty = value
        .and_then(|x| x.ty)
        .ok_or("the expression has no type")?;
    let spelled = program.display(ty);
    if spelled.contains('?') {
        return Err(format!("the expression's type ({spelled}) is not determined; give it a type, as a binding's annotation would"));
    }
    let named = program.types.as_named(ty);
    let name = match named.is_some_and(|x| program.known.is(x.0, Item::Bool)) {
        true => format!("{NAME}?"),
        false => NAME.to_string(),
    };
    let body = format!("({text})");
    let whole = function(&name, &params, Some(&spelled), &body);
    let (image, func) = loop {
        match copy.lowered(&whole) {
            Ok(done) => break done,
            Err(Wrong::Said(errors)) => copy.import(errors)?,
            Err(Wrong::NotYet(why)) => {
                return Err(format!(
                    "the debugger cannot run this expression yet: {why}"
                ));
            }
        }
    };
    let of = Expression {
        ty: spelled,
        params: params.iter().map(|x| x.name.clone()).collect(),
        func,
        line: copy.line,
    };
    Ok((of, image))
}

/// The function of `name`. It reads each parameter, since one that nothing
/// reads is an error.
fn function(name: &str, params: &[&Typed], result: Option<&str>, body: &str) -> String {
    let all = params.iter().map(|x| format!("{}: {}", x.name, x.ty));
    let all: Vec<String> = all.collect();
    let result = result.map_or(String::new(), |x| format!(" -> {x}"));
    let reads = params.iter().map(|x| format!("    _ = {}\n", x.name));
    let reads: String = reads.collect();
    format!(
        "fn {name}({}){result}\n{reads}    {body}\nend\n",
        all.join(", ")
    )
}

/// Those of `names` that `text` says as a whole word. Of two of one name it is
/// the last.
fn said<'n>(text: &str, names: &'n [Typed]) -> Vec<&'n Typed> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '?');
    let says = |name: &str| {
        text.match_indices(name).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + name.len()..].chars().next();
            !before.is_some_and(is_part) && !after.is_some_and(is_part)
        })
    };
    let mut out: Vec<&Typed> = Vec::new();
    for x in names.iter().filter(|x| says(&x.name)) {
        match out.iter_mut().find(|y| y.name == x.name) {
            Some(outer) => *outer = x,
            None => out.push(x),
        }
    }
    out
}

enum Wrong {
    Said(Vec<Report>),
    /// What the function needs is not built.
    NotYet(String),
}

/// The program's files, with the one that the function goes into.
struct Copy<'c> {
    sources: Sources,
    setting: Setting<'c>,
    names: BTreeMap<FileId, String>,
    file: FileId,
    /// The module of a frame in std.
    std: Option<&'c str>,
    /// The file's text, down to the function.
    text: String,
    line: u32,
    /// The types that were imported.
    imported: Vec<String>,
}

impl<'c> Copy<'c> {
    fn of(sources: &Sources, setting: Setting<'c>, place: Place<'c>) -> Result<Copy<'c>, String> {
        let mut sources = sources.clone();
        let mut names = setting.names.clone();
        let (file, std) = match place {
            Place::File(file) => (file, None),
            Place::Std(module) => {
                let entry = sources.entry.filter(|&x| !sources.is_std(x));
                let entry = entry.ok_or("expressions are evaluated in a standard library frame only when the program is not itself the standard library's")?;
                let beside = Path::new(names.get(&entry).map_or("", |x| x));
                let name = beside.with_file_name(format!("{NAME}.nomi"));
                let package = sources[entry].package.clone();
                let file = sources.add(&package, NAME, "").map_err(|x| x.to_string())?;
                names.insert(file, name.display().to_string());
                (file, Some(module))
            }
        };
        let text = sources[file].text.trim_end_matches('\n').to_string() + "\n\n";
        Ok(Copy {
            line: text.matches('\n').count() as u32 + 1,
            sources,
            setting,
            names,
            file,
            std,
            text,
            imported: Vec::new(),
        })
    }

    fn write(&mut self, function: &str) -> Result<(), Vec<Report>> {
        let text = format!("{}{function}", self.text);
        let replaced = self.sources.replace(self.file, &text);
        replaced.map_err(|why: Failure| {
            let all = load::every_error(&text, why.at(Pos::default()));
            let path = self.path();
            let all = all.iter();
            all.map(|x| Report::of_syntax(&path, &text, x)).collect()
        })
    }

    fn checked(&mut self, function: &str) -> Result<nomi_check::program::Program, Vec<Report>> {
        self.write(function)?;
        match check(&self.sources, &self.names) {
            Ok(program) => Ok(program),
            Err(Refused::Checker(errors)) => Err(errors),
            Err(Refused::Builder(_)) => Err(Vec::new()),
        }
    }

    fn lowered(&mut self, function: &str) -> Result<(Image, FuncId), Wrong> {
        let program = self.checked(function).map_err(Wrong::Said)?;
        let name = |file: FileId| name_of(&self.sources, &self.names, file);
        let not_yet = |x: nomi_build::input::Gap| Wrong::NotYet(x.0);
        let world = World::new(&self.sources, program, &name, self.setting.root);
        let world = world.map_err(not_yet)?;
        let last = world.since_line(self.file, self.line).map_err(not_yet)?;
        let made = image_ending_in(&world, &last).map_err(not_yet)?;
        let setting = Setting {
            names: &self.names,
            paths: &self.names,
            ..self.setting
        };
        let wrong = literals::check(&world, &made, setting);
        if !wrong.is_empty() {
            return Err(Wrong::Said(wrong));
        }
        let func = made
            .functions
            .iter()
            .find(|x| last.functions.contains(&x.0));
        match func {
            Some(&(_, func)) => match nomi_effects::lacks(&made.image, func) {
                None => Ok((made.image, func)),
                Some(name) => {
                    let gap = made.gaps.iter().find(|x| x.name == name);
                    let why = gap.map_or("it has no body", |x| &x.why.0);
                    Err(Wrong::NotYet(format!("{name}: {why}")))
                }
            },
            None => {
                let is_it = |x: &&nomi_build::program::Missing| x.name.contains(NAME);
                let gap = made.gaps.iter().find(is_it);
                let why = gap.map_or("it has no body", |x| &x.why.0);
                Err(Wrong::NotYet(why.to_string()))
            }
        }
    }

    fn path(&self) -> String {
        name_of(&self.sources, &self.names, self.file)
    }

    /// Imports the types that `errors` says the file does not know. When that
    /// is none, answers the errors in words.
    fn import(&mut self, errors: Vec<Report>) -> Result<(), String> {
        let unknown = errors.iter();
        let unknown = unknown
            .filter(|x| matches!(x.code, "unknown-type" | "undefined-type-or-variant"))
            .filter_map(|x| x.args.first().filter(|x| is_type_name(x)));
        let before = self.imported.len();
        for name in unknown {
            if self.imported.contains(name) {
                continue;
            }
            if let Some(module) = self.declares(name) {
                let start = match self.text.starts_with("#!") {
                    true => self.text.find('\n').map_or(0, |x| x + 1),
                    false => 0,
                };
                let import = format!("import {}.{name}; ", module.replace('/', "::"));
                self.text.insert_str(start, &import);
                self.imported.push(name.clone());
            }
        }
        match self.imported.len() > before {
            true => Ok(()),
            false => Err(self.words(&errors)),
        }
    }

    /// The module of the one other file of the program that has a public type
    /// of this name, or else the frame's own of std.
    fn declares(&self, name: &str) -> Option<String> {
        let has = |x: &FileId| self.sources[*x].tree.iter().any(|x| is_public(x, name));
        let others = self.sources.ids();
        let others = others.filter(|&x| x != self.file && !self.sources.is_std(x));
        let found: Vec<FileId> = others.filter(has).collect();
        let found = match found[..] {
            [one] => Some(one),
            _ => self.sources.find(self.std?).filter(has),
        };
        found.map(|x| self.sources[x].module.to_string())
    }

    /// What `errors` say of the expression, each once. One that is elsewhere
    /// says where.
    fn words(&self, errors: &[Report]) -> String {
        let path = self.path();
        let mut out: Vec<String> = Vec::new();
        for x in errors {
            let text = match x.path == path && x.pos.line >= self.line {
                true => x.message.clone(),
                false => {
                    let (path, at) = (load::shown(Path::new(&x.path)), x.pos);
                    format!("{path}:{}:{}: {}", at.line, at.col, x.message)
                }
            };
            let text = text.replace(VALUE, "the expression");
            if !out.contains(&text) {
                out.push(text);
            }
        }
        out.join("\n")
    }
}

/// Whether `name` is a type's, with no module and no arguments.
fn is_type_name(name: &str) -> bool {
    let is_part = |c: char| c == '_' || c.is_ascii_alphanumeric();
    name.starts_with(|c: char| c.is_ascii_uppercase()) && name.chars().all(is_part)
}

fn is_public(node: &Node, name: &str) -> bool {
    let (seen_by, of) = match &node.kind {
        NodeKind::StructDef(x) => (x.visibility, &x.name),
        NodeKind::EnumDef(x) => (x.visibility, &x.name),
        NodeKind::TypeDef(x) => (x.visibility, &x.name),
        NodeKind::InterfaceDef(x) => (x.visibility, &x.name),
        _ => return false,
    };
    seen_by == Visibility::Public && **of == *name
}
