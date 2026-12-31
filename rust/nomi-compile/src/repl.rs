//! The REPL: a session of inputs, each of which sees the ones before it
//! (cmd/nomi/repl_vm.go).
//!
//! Each input is a file of the session's program, `repl_in3` ([`file`]). It
//! imports each earlier name that its text says from the file that made it,
//! the one in scope when the input was typed. So `fn f` typed again is another
//! function, which later inputs call, and what an earlier input wrote goes on
//! with the `f` it was written against. A statement is in the file's `fn main`.
//! What it binds is kept by the engine under a number: `main` ends with a call
//! of `nomi_repl_put_7(x)`, and a later file that says `x` starts with
//!
//! ```text
//! private host fn nomi_repl_get_7() -> Int
//! private once x: Int = nomi_repl_get_7()
//! ```
//!
//! An input is checked twice. The first check says what the type of each name
//! is that it binds, and the second is of the file with the types written.
//! Then the whole program is lowered, and the engine takes what is new of its
//! image ([`nomi_vm::Inputs`]), so nothing runs twice and every value stays
//! what it was. An input that fails leaves the session as it was.
//!
//! An impl is not told from an earlier one of its type: `impl Display for P`
//! typed again takes the place of the first for everything. That one is taken
//! out of its file's text, and the engine gives its functions the bodies of the
//! new one's. A type typed again is another type, and what has the first keeps
//! it.
//!
//! The program of an input holds the files of the session that declare what is
//! in force and the ones that those import. The file of a statement declares
//! nothing, so its values are all that stays of it.

mod explain;
mod file;
mod input;

use ::std::collections::{BTreeMap, BTreeSet};
use ::std::io::{BufRead, Read};
use ::std::path::PathBuf;
use ::std::sync::{Arc, Mutex, PoisonError};

use nomi_check::arena::{FileId, TypeId};
use nomi_check::diagnostic::Diagnostic;
use nomi_check::known::Item;
use nomi_check::program::Program;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_syntax::complete::is_complete;
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::token::Pos;
use nomi_vm::{Host, Input as Given, Inputs, Sink, Standard};

use crate::hosts::unmet_in;
use crate::{check, load, made, Refused, Setting};
use file::{Plan, Source, Store};
use input::{Decl, Input, Kind};

pub const BANNER: &str = "REPL on the VM: bindings, functions and types carry between inputs.";

/// Why a value is not kept.
const UNWRITABLE: &str = "its type cannot be written in source";
const UNCARRIED: &str = "the VM cannot carry a value of its type between inputs";

/// Runs a session over the inputs that `next` gives, each a line or more. It
/// is asked with whether the line goes on with an input.
pub fn run(session: &mut Session, mut next: impl FnMut(bool) -> Option<String>) {
    while let Some(line) = next(false) {
        if line.trim().is_empty() {
            continue;
        }
        let mut input = line;
        while !is_complete(&input) {
            let Some(line) = next(true) else {
                return;
            };
            input.push('\n');
            input.push_str(&line);
        }
        session.eval(&input);
    }
}

/// The lines of `from`, for [`run`].
pub fn lines(mut from: impl BufRead) -> impl FnMut(bool) -> Option<String> {
    move |_| {
        let mut line = Vec::new();
        let count = from.read_until(b'\n', &mut line).ok()?;
        if count == 0 {
            return None;
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.strip_suffix('\n').unwrap_or(&line);
        Some(line.strip_suffix('\r').unwrap_or(line).to_string())
    }
}

/// What a name means to the next input.
#[derive(Clone)]
enum Meaning {
    /// A function or a `once` of the file of that number.
    Declared(u32),
    /// A value that the engine keeps under a number.
    Value { id: u32, ty: String },
}

/// A file of the session.
struct File {
    text: String,
    /// The files that it imports.
    imports: BTreeSet<u32>,
    /// How many of its lines are before the input's first.
    above: u32,
}

/// An impl that another took the place of.
struct Retired {
    /// The file it is in, and the one of the impl now.
    from: u32,
    to: u32,
    /// `impl Display for P`, or the type alone for its own functions.
    path: String,
}

pub struct Session {
    std: &'static Sources,
    root: PathBuf,
    engine: Inputs,
    out: Arc<Mutex<Sink>>,
    files: BTreeMap<u32, File>,
    /// The declarations in force, but for functions and `once`s.
    decls: Vec<Decl>,
    visible: BTreeMap<String, Meaning>,
    retired: Vec<Retired>,
    inputs: u32,
    values: u32,
}

/// The name of the module of an input.
fn module(n: u32) -> String {
    format!("repl_in{n}")
}

/// What an input came to that did not run.
enum Failed {
    /// Its file is wrong.
    Checked(Vec<Report>),
    /// It ran and failed, or could not run.
    Ran(String),
}

impl From<Refused> for Failed {
    fn from(why: Refused) -> Failed {
        match why {
            Refused::Checker(all) => Failed::Checked(all),
            Refused::Builder(gap) => Failed::Ran(format!("unsupported: {}\n", gap.0)),
        }
    }
}

impl Session {
    /// One whose programs read `input` and write to `out`, as what the session
    /// says of them does. An `embed` names files of the directory `root`.
    pub fn new(root: PathBuf, input: Box<dyn Read + Send>, out: Sink) -> Result<Session, String> {
        let of_std = |why: &Failure| why.clone().at(Pos::default()).to_string();
        let std = crate::std::shared().map_err(of_std)?;
        let out = Arc::new(Mutex::new(out));
        let to = out.clone();
        let host = Host {
            input,
            output: Some(Box::new(move |on, octets| {
                (*to.lock().unwrap_or_else(PoisonError::into_inner))(on, octets)
            })),
            standard: true,
            ..Host::default()
        };
        Ok(Session {
            std,
            root,
            engine: Inputs::new(host, crate::literals::locales(None)),
            out,
            files: BTreeMap::new(),
            decls: Vec::new(),
            visible: BTreeMap::new(),
            retired: Vec::new(),
            inputs: 0,
            values: 0,
        })
    }

    /// Says `text` of an input, a line or more.
    fn say(&self, text: &str) {
        let text = format!("{}\n", text.trim_end_matches('\n'));
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        (*out)(Standard::Error, text.as_bytes());
    }

    /// Runs one input. What is wrong with it is said, and the session is then
    /// as it was.
    pub fn eval(&mut self, text: &str) {
        self.inputs += 1;
        let number = self.inputs;
        let mut input = match Input::read(text) {
            Ok(input) => input,
            Err(why) => return self.say(&why),
        };
        if input.functions.contains("main") {
            let why = "repl: an input cannot declare `fn main`; the REPL runs each input as main";
            return self.say(why);
        }
        let mut plan = self.plan(&mut input, number);
        // The impls that the input writes again leave their files.
        let mut cut = Vec::new();
        for x in &plan.replaced {
            if let Some(file) = self.files.get_mut(&x.file) {
                cut.push((x.file, file.text.clone()));
                file.cut(x);
            }
        }
        let mut source = Source::default();
        match self.enter(&input, &mut plan, &mut source) {
            Ok(notes) => {
                self.commit(input, plan, source, number);
                for (name, why) in notes {
                    self.say(&format!("note: {name} is not kept for later inputs: {why}"));
                }
            }
            Err(why) => {
                for (file, text) in cut.into_iter().rev() {
                    self.files.entry(file).and_modify(|x| x.text = text);
                }
                let above = |n: u32| self.files.get(&n).map_or(0, |x| x.above);
                match why {
                    Failed::Checked(all) => {
                        let text = explain::reports(&all, &module(number));
                        self.say(&explain::checked(&text, number, &source, &above));
                    }
                    Failed::Ran(text) => self.say(&explain::ran(&text, number)),
                }
            }
        }
    }

    /// Checks the input, and runs it. Answers the names it binds that cannot
    /// be kept, each with why.
    fn enter(
        &mut self,
        input: &Input,
        plan: &mut Plan,
        source: &mut Source,
    ) -> Result<Vec<(String, &'static str)>, Failed> {
        let number = plan.number;
        plan.probes = true;
        let (sources, names) = self.checked(input, plan, source)?;
        let program = check(&sources, &names)?;
        let entry = sources.entry;
        let own = entry.map(|x| ("", &*sources[x].tree));
        if let Some(why) = unmet_in(own.into_iter(), file::is_answered) {
            return Err(Failed::Ran(why + "\n"));
        }
        let local = |name: &str| -> Option<TypeId> {
            let mut all = program.locals.iter().map(|x| x.1);
            let found = all.find(|x| Some(x.file) == entry && program.text(x.name) == name);
            found.and_then(|x| x.ty)
        };
        plan.probes = false;
        let value = local(file::VALUE);
        plan.shows = input.ends_in_a_value && !value.is_some_and(|x| is(&program, x, Item::Unit));
        let mut notes: Vec<(String, &'static str)> = Vec::new();
        for (i, name) in input.bound.iter().enumerate() {
            let of_session = |x: &str| x.starts_with("repl_in");
            let ty = local(&format!("{}{i}", file::PROBE));
            let of = |from: &dyn Fn(&str) -> bool| program.display_from(ty?, from);
            let (Some(ty), Some(whole)) = (
                of(&of_session),
                of(&|x| of_session(x) || x.starts_with("std/")),
            ) else {
                notes.push((name.clone(), UNWRITABLE));
                continue;
            };
            self.values += 1;
            plan.stores.push(Store {
                name: name.clone(),
                id: self.values,
                ty,
                whole: file::by_alias(&whole),
            });
        }
        let stores = plan.stores.clone();
        let (mut sources, mut names) = self.checked(input, plan, source)?;
        let mut program = check(&sources, &names);
        if program.is_err() && !stores.is_empty() {
            // The first check had no error, so it is a type as it is written.
            let mut kept = Vec::new();
            for mut store in stores {
                let mut checks = |store: &Store| -> Result<bool, Failed> {
                    plan.stores = vec![store.clone()];
                    let (sources, names) = self.checked(input, plan, &mut Source::default())?;
                    Ok(check(&sources, &names).is_ok())
                };
                if store.whole != store.ty && !checks(&store)? {
                    store.ty = store.whole.clone();
                }
                match checks(&store)? {
                    true => kept.push(store),
                    false => notes.push((store.name, UNWRITABLE)),
                }
            }
            plan.stores = kept;
            (sources, names) = self.checked(input, plan, source)?;
            program = check(&sources, &names);
        }
        let program = program?;
        let all = program.warnings.iter().filter(|x| x.is_of_a_run());
        let warnings = crate::reports(
            &sources,
            &program,
            all.collect::<Vec<&Diagnostic>>(),
            &names,
        );
        let root = self.root.display().to_string();
        let setting = Setting {
            names: &names,
            paths: &names,
            root: &root,
            manifest: None,
        };
        let (_, built) = made(&sources, program, setting)?;
        if !warnings.is_empty() {
            let above = |n: u32| self.files.get(&n).map_or(0, |x| x.above);
            let text = explain::reports(&warnings, &module(number));
            self.say(&explain::checked(&text, number, source, &above));
        }
        let mut files = Vec::new();
        for x in &built.files {
            let held = ::std::fs::read(&*x.source);
            let held = held.map_err(|e| Failed::Ran(format!("{}: {e}", x.source)))?;
            files.push((x.sum.to_string(), held));
        }
        let own = [(number, source.above)];
        let above = self.files.iter().map(|(&n, x)| (n, x.above)).chain(own);
        let above: Vec<_> = above
            .map(|(n, x)| (format!("{}.nomi", module(n)), x))
            .collect();
        let retired = self.retire(plan);
        let instead = |link: &str| instead(&retired, link);
        let given = Given {
            files,
            instead: &instead,
            replaces: !plan.retires.is_empty(),
            boots: plan.boot.is_some(),
            above: &above,
        };
        let ran = self.engine.run(&built.image, given);
        match ran {
            Ok(None) => {
                self.retired = retired;
                let unkept = |x: &Store| {
                    let put = file::put(x.id);
                    built.gaps.iter().any(|y| y.name.ends_with(&put))
                };
                let gone = plan.stores.extract_if(.., |x| unkept(x));
                notes.extend(gone.map(|x| (x.name, UNCARRIED)));
                notes.sort();
                Ok(notes)
            }
            Ok(Some(report)) => Err(Failed::Ran(report)),
            Err(outcome) => {
                let why = outcome.end().1.unwrap_or_default();
                let gaps = built
                    .gaps
                    .iter()
                    .map(|x| format!("; {}: {}", x.what, x.why.0));
                Err(Failed::Ran(why + &gaps.collect::<String>()))
            }
        }
    }

    /// The program of the input's file as `plan` has it, whose text goes to
    /// `source`.
    fn checked(
        &self,
        input: &Input,
        plan: &Plan,
        source: &mut Source,
    ) -> Result<(Sources, BTreeMap<FileId, String>), Failed> {
        *source = Source::of(input, plan);
        let mut sources = self.std.clone();
        sources.takes_part_of_std = true;
        load::describe_own(&mut sources, self.root.clone());
        let boot = plan.boot.map(module);
        sources.read_as_one(plan.in_scope(), boot.as_deref());
        let mut names = BTreeMap::new();
        let own = (&plan.number, &source.text);
        let earlier = self.files.iter().map(|(n, x)| (n, &x.text));
        for (&n, text) in earlier.chain([own]) {
            let name = format!("{}.nomi", module(n));
            let file = sources.add("", &module(n), text).map_err(|why| {
                let all = load::every_error(text, why.at(Pos::default()));
                let all = all.iter().map(|x| Report::of_syntax(&name, text, x));
                Failed::Checked(all.collect())
            })?;
            names.insert(file, name);
            sources.entry = Some(file);
        }
        Ok((sources, names))
    }

    /// What of the session is in force for `input`: the declarations and the
    /// names that it does not declare again.
    fn plan(&self, input: &mut Input, number: u32) -> Plan {
        let in_force = |key: &str| self.decls.iter().rev().find(|x| x.key == key);
        for x in &mut input.decls {
            let old = in_force(&x.key);
            let is_type = matches!(x.kind, Kind::Type);
            x.is_held = is_type && old.is_some_and(|old| old.flat == x.flat);
        }
        let own: BTreeSet<String> = input
            .decls
            .iter()
            .filter(|x| matches!(x.kind, Kind::Type) && !x.is_held)
            .map(|x| x.name.clone())
            .collect();
        for x in &mut input.decls {
            // The version of the type that the input means by its name.
            if let Some(ty) = &x.receiver {
                x.of_file = match own.contains(ty) {
                    true => Some(number),
                    false => in_force(&format!("type {ty}")).map(|x| x.file),
                };
            }
        }
        let mut plan = Plan {
            number,
            ..Plan::default()
        };
        let is_again = |old: &Decl| {
            let mut all = input.decls.iter().filter(|x| !x.is_held);
            all.any(|x| x.key == old.key && (old.kind == Kind::Type || x.of_file == old.of_file))
        };
        for old in &self.decls {
            match is_again(old) {
                true if matches!(old.kind, Kind::Impl) => plan.replaced.push(old.clone()),
                true => {}
                // A phrase whose name is now a function's.
                false if old.kind == Kind::Value && input.functions.contains(&old.name) => {}
                false => plan.decls.push(old.clone()),
            }
        }
        for x in input.decls.iter().filter(|x| matches!(x.kind, Kind::Impl)) {
            let mut old: Vec<u32> = plan.replaced.iter().map(|x| x.file).collect();
            // The impl that the compiler made where the type is.
            let made = x.of_file.filter(|&n| n != number && !x.is_inherent);
            old.extend(made);
            plan.retires.extend(old.into_iter().map(|from| Retired {
                from,
                to: number,
                path: x.path(),
            }));
        }
        let visible = self.visible.iter();
        let visible = visible.filter(|x| !input.functions.contains(x.0));
        plan.visible = visible.map(|(name, x)| (name.clone(), x.clone())).collect();
        if let Some(Meaning::Declared(file)) = plan.visible.get("boot") {
            plan.boot = Some(*file);
        }
        plan
    }

    /// The impls that are gone once the input ran.
    fn retire(&self, plan: &Plan) -> Vec<Retired> {
        let again = |x: &Retired| {
            let mut all = plan.retires.iter();
            let now = all.find(|y| y.path == x.path && y.from == x.to);
            now.map_or(x.to, |y| y.to)
        };
        let old = self.retired.iter().map(|x| Retired {
            to: again(x),
            from: x.from,
            path: x.path.clone(),
        });
        let new = plan.retires.iter().map(|x| Retired {
            path: x.path.clone(),
            ..*x
        });
        old.chain(new).collect()
    }

    /// Has what the input made be the session's.
    fn commit(&mut self, input: Input, plan: Plan, source: Source, number: u32) {
        self.decls = plan.decls;
        self.visible = plan.visible;
        let declares = !input.decls.is_empty();
        for mut x in input.decls {
            if x.is_held {
                continue;
            }
            (x.file, x.line) = (number, source.lines.get(&x.first).copied().unwrap_or(0));
            match x.kind {
                Kind::Function => {
                    self.visible.insert(x.name, Meaning::Declared(number));
                }
                _ => self.decls.push(x),
            }
        }
        for x in &input.bound {
            self.visible.remove(x);
        }
        for x in plan.stores {
            let value = Meaning::Value { id: x.id, ty: x.ty };
            self.visible.insert(x.name, value);
        }
        if declares {
            let file = File {
                text: source.text,
                imports: source.imports,
                above: source.above,
            };
            self.files.insert(number, file);
        }
        // What nothing in force needs is gone.
        let decls = self.decls.iter().filter(|x| x.kind != Kind::Import);
        let mut work: Vec<u32> = decls.map(|x| x.file).collect();
        for x in self.visible.values() {
            match x {
                Meaning::Declared(file) => work.push(*file),
                Meaning::Value { ty, .. } => work.extend(file::files_in(ty)),
            }
        }
        let mut live = BTreeSet::new();
        while let Some(n) = work.pop() {
            if live.insert(n) {
                work.extend(self.files.get(&n).iter().flat_map(|x| &x.imports));
            }
        }
        self.files.retain(|n, _| live.contains(n));
    }
}

fn is(program: &Program, ty: TypeId, item: Item) -> bool {
    let named = program.types.as_named(ty);
    named.is_some_and(|x| program.known.is(x.0, item))
}

/// The functions that may stand in the place of the one that `link` names: the
/// one of its name in the impl that took the place of its own.
fn instead(retired: &[Retired], link: &str) -> Vec<String> {
    let found = retired.iter().rev().find_map(|x| {
        let rest = link.strip_prefix(&format!("{}.{}[", module(x.from), x.path))?;
        Some(format!("{}.{}[{rest}", module(x.to), x.path))
    });
    found.into_iter().collect()
}

impl File {
    /// Blanks the lines of `of`, so that every other keeps its number.
    fn cut(&mut self, of: &Decl) {
        let first = of.line as usize;
        let last = first + of.text.matches('\n').count();
        let lines = self.text.split('\n').enumerate();
        let lines = lines.map(|(i, x)| match (first..=last).contains(&(i + 1)) {
            true => "",
            false => x,
        });
        self.text = lines.collect::<Vec<_>>().join("\n");
    }
}
