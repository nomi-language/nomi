//! The calls of a statement that a step can go into, and a step that ends when
//! one of them starts.

use std::collections::{HashMap, HashSet};

use nomi_image::{CalleeForm, Func, FuncId, FuncValue, Instr, Pos, RefKind, StmtKind, Temp, Term};
use nomi_rt::{Body, Value};

use super::frames::{read, Defined, Point, Position};
use super::marks::{shown_name, source_name, Mark};
use crate::frame::{Activation, Seen, Stack};
use crate::iter::operation;
use crate::program::Program;

/// A call that the statement a program is stopped at makes.
#[derive(Clone, Debug)]
pub struct StepTarget {
    pub id: TargetId,
    /// The function's name, or a callback with what it is passed to:
    /// `Iter.map(fn n -> ...) callback`.
    pub label: String,
    /// Where the call, or the callback, is written.
    pub pos: Position,
}

/// Names a target until the program goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetId {
    pub(super) thread: u32,
    pub(super) at: usize,
    pub(super) stops: u64,
}

pub(super) struct Target {
    pub(super) label: String,
    pub(super) pos: Pos,
    funcs: HashSet<FuncId>,
    /// Which call of them it is, of those that the statement's function makes
    /// and that are not inside another.
    nth: usize,
}

/// A step into a target in progress.
pub(super) struct Entering {
    target: Target,
    /// How many calls were in progress.
    depth: usize,
    /// How many calls of its functions have started.
    seen: usize,
    /// The call that the step started in is over.
    left: bool,
}

/// What the lookup of the targets of one statement reads.
pub(super) struct Looking<'a> {
    pub(super) program: &'a Program,
    pub(super) defined: &'a Defined,
    /// A step does not end in the standard library.
    pub(super) skips_library: bool,
    pub(super) at: &'a Activation,
    pub(super) cells: &'a [Option<Value>],
    pub(super) point: Point,
}

struct Site {
    at: usize,
    label: String,
    pos: Pos,
    funcs: HashSet<FuncId>,
}

impl Looking<'_> {
    /// Whether a step can end in a function.
    fn is_one(&self, func: FuncId) -> bool {
        let has_statement = |marks: &super::Marks| !marks.of_function(func).is_empty();
        self.may_end_in(func) && self.program.all_marks().is_some_and(has_statement)
    }

    fn may_end_in(&self, func: FuncId) -> bool {
        !(self.skips_library && self.program.image[func].pos.stdlib)
    }

    /// The targets, in the order they are entered.
    pub(super) fn targets(&self) -> Vec<Target> {
        let mut sites = self.sites();
        sites.sort_by_key(|site| site.at);
        let mut targets: Vec<Target> = Vec::new();
        let mut labels: HashMap<String, usize> = HashMap::new();
        for site in sites {
            let same = labels.entry(site.label.clone()).or_default();
            *same += 1;
            let label = match *same {
                1 => site.label,
                n => format!("{} (call {n})", site.label),
            };
            let before = targets.iter().filter(|t| !t.funcs.is_disjoint(&site.funcs));
            let nth = 1 + before.count();
            targets.push(Target {
                label,
                pos: site.pos,
                funcs: site.funcs,
                nth,
            });
        }
        targets
    }

    fn sites(&self) -> Vec<Site> {
        let program = self.program;
        let func = &program.image[self.at.func];
        let vars = &program.image[self.at.called(program)].vars;
        let instrs = statement(func, self.point);
        let mut sites = Vec::new();
        let mut site = |at: usize, label: String, pos: Pos, funcs: HashSet<FuncId>| {
            let site = Site {
                at,
                label,
                pos,
                funcs,
            };
            sites.push(site);
        };
        for (i, instr) in instrs.iter().enumerate() {
            match instr {
                Instr::Call(call) if is_written(call.pos) => match (call.form, call.callee) {
                    (CalleeForm::Direct, Some(sym)) if !call.crosses => {
                        let callee = program.resolve(sym).ok().filter(|&f| self.is_one(f));
                        if let Some(callee) = callee {
                            let name = shown_name(program, callee);
                            site(i, name, call.pos, HashSet::from([callee]));
                        }
                    }
                    (CalleeForm::Dispatched, Some(sym)) => {
                        let impls = program.image.modules.iter().flat_map(|m| m.impls.iter());
                        let impls = impls.filter(|imp| imp.method == sym);
                        let impls = impls.filter_map(|imp| program.resolve(imp.func).ok());
                        let funcs: HashSet<FuncId> = impls.filter(|&f| self.is_one(f)).collect();
                        if !funcs.is_empty() {
                            site(i, program.symbol(sym).to_string(), call.pos, funcs);
                        }
                    }
                    (CalleeForm::Indirect, _) => {
                        let is_made_here =
                            |i: &&Instr| matches!(i, Instr::FuncValue(f) if f.dst == call.func);
                        if instrs.iter().any(is_made_here) {
                            continue;
                        }
                        let body = self.function(func, call.func);
                        if let Some(body) = body.filter(|&f| self.is_one(f)) {
                            let named = vars.iter().rfind(|var| var.temp == call.func);
                            let label = named.map(|var| program.str(var.name).to_string());
                            let label = label.unwrap_or_else(|| shown_name(program, body));
                            site(i, label, call.pos, HashSet::from([body]));
                        }
                    }
                    _ => {}
                },
                Instr::FuncValue(f) if is_written(f.pos) && self.may_end_in(f.body) => {
                    let text = lambda(program, f);
                    for (at, label) in self.passed(&instrs, f.dst, &text) {
                        site(at, label, f.pos, HashSet::from([f.body]));
                    }
                }
                Instr::Ref(r) if is_written(r.pos) && r.kind == RefKind::Func => {
                    let body = program.resolve(r.sym).ok().filter(|&f| self.is_one(f));
                    let Some(body) = body else {
                        continue;
                    };
                    let text = shown_name(program, body);
                    for (at, label) in self.passed(&instrs, r.dst, &text) {
                        site(at, label, r.pos, HashSet::from([body]));
                    }
                }
                _ => {}
            }
        }
        sites
    }

    /// The function that a function value runs, when it is made already.
    fn function(&self, func: &Func, temp: Temp) -> Option<FuncId> {
        let is_made = self.defined.before(func, self.point, temp);
        match read(self.program, self.at.func, self.cells, temp).filter(|_| is_made)? {
            Value::Function(f) => match f.body {
                Body::Func(body) | Body::Region { func: body, .. } => Some(FuncId(body)),
                Body::Yield(_) => None,
            },
            _ => None,
        }
    }

    /// Where a function value goes: the instructions that take it, each with
    /// how a target names it there.
    fn passed(&self, instrs: &[&Instr], value: Temp, text: &str) -> Vec<(usize, String)> {
        let mut passed = Vec::new();
        let mut names = vec![value];
        let mut known = HashSet::from([value]);
        while let Some(name) = names.pop() {
            for (at, instr) in instrs.iter().enumerate() {
                let what = match instr {
                    Instr::Copy(copy) if copy.src == name => {
                        if known.insert(copy.dst) {
                            names.push(copy.dst);
                        }
                        continue;
                    }
                    Instr::Iter(iter) if iter.args.contains(&name) => {
                        format!("Iter.{}", operation(iter.op).0)
                    }
                    Instr::Call(call) => {
                        let is_called = call.form == CalleeForm::Indirect && call.func == name;
                        if is_called && name == value {
                            passed.push((at, text.to_owned()));
                            continue;
                        }
                        if !is_called && !call.args.contains(&name) {
                            continue;
                        }
                        let program = self.program;
                        match (call.form, call.callee) {
                            (CalleeForm::Indirect, _) | (_, None) => "call".to_owned(),
                            (CalleeForm::Direct, Some(sym)) if !call.crosses => {
                                match program.resolve(sym) {
                                    Ok(callee) => source_name(program, callee),
                                    Err(_) => program.symbol(sym).to_string(),
                                }
                            }
                            (_, Some(sym)) => program.symbol(sym).to_string(),
                        }
                    }
                    _ => continue,
                };
                passed.push((at, format!("{what}({text}) callback")));
            }
        }
        passed
    }
}

fn is_written(pos: Pos) -> bool {
    pos.line > 0 && !pos.synth
}

/// A lambda as a target names it, or the name of a `fn` inside a function.
fn lambda(program: &Program, f: &FuncValue) -> String {
    let body = &program.image[f.body];
    if &**program.func_name(f.body) != "lambda" {
        return shown_name(program, f.body);
    }
    let taken = f.captures.len() + usize::from(f.self_capture);
    let params = &body.params[..body.params.len().saturating_sub(taken)];
    let names = params.iter().map(|param| {
        let named = body.vars.iter().find(|var| var.temp == param.temp);
        named.map_or("_".to_owned(), |var| program.str(var.name).to_string())
    });
    match names.collect::<Vec<_>>().join(", ") {
        names if names.is_empty() => "fn -> ...".to_owned(),
        names => format!("fn {names} -> ..."),
    }
}

/// The instructions from a place up to the next statement, wherever control
/// goes. A stage of a pipeline is no statement of its own.
fn statement(func: &Func, point: Point) -> Vec<&Instr> {
    let mut found = Vec::new();
    let mut seen = HashSet::from([point.block]);
    let mut pending = vec![(point.block, point.index)];
    while let Some((id, from)) = pending.pop() {
        let Some(block) = func.blocks.get(id as usize) else {
            continue;
        };
        let is_first = (id, from) == (point.block, point.index) && found.is_empty();
        let ends = block.stmts.iter().filter(|mark| {
            let is_later = mark.index > from || (mark.index == from && !is_first);
            is_later && mark.kind != StmtKind::Stage
        });
        let end = ends.map(|mark| mark.index as usize).min();
        let to = end.unwrap_or(block.instrs.len());
        found.extend(block.instrs.iter().take(to).skip(from as usize));
        if end.is_some() {
            continue;
        }
        let next = match &block.term {
            Some(Term::Jump(jump)) => vec![jump.target],
            // The first is looked at first.
            Some(Term::Branch(branch)) => vec![branch.if_false, branch.if_true],
            _ => Vec::new(),
        };
        pending.extend(
            next.into_iter()
                .map(|b| (b.0, 0))
                .filter(|b| seen.insert(b.0)),
        );
    }
    found
}

impl Entering {
    pub(super) fn new(target: Target, depth: usize) -> Entering {
        Entering {
            target,
            depth,
            seen: 0,
            left: false,
        }
    }

    /// Whether the step ends at a statement, and what is to be said when the
    /// target was not entered. `entered` says that the statement is its call's
    /// first.
    pub(super) fn ends(
        &mut self,
        program: &Program,
        mark: &Mark,
        entered: bool,
        skipped: bool,
        stack: &Stack,
    ) -> Option<String> {
        let seen = stack.seen();
        let calls = seen.iter().filter_map(|seen| match seen {
            Seen::Nomi(at, ..) => Some(*at),
            _ => None,
        });
        let calls: Vec<&Activation> = calls.collect();
        let depth = calls.len();
        // A call in the place of the one that the step started in.
        let replaces = calls.first().is_some_and(|at| at.replaced);
        let replaced = entered && depth == self.depth && replaces && !self.left;
        let below = depth > self.depth && !self.left && {
            let between = &calls[1..depth - self.depth];
            !between
                .iter()
                .any(|at| self.target.funcs.contains(&at.called(program)))
        };
        if entered && self.target.funcs.contains(&mark.func) && (replaced || below) {
            self.seen += 1;
            return (self.seen == self.target.nth).then(String::new);
        }
        if (depth <= self.depth && mark.kind != StmtKind::Stage) || replaced {
            if skipped {
                self.left |= entered || depth < self.depth;
                return None;
            }
            return Some(format!(
                "Step into {}: the statement finished without entering it, so the step stopped \
                 at the next statement.",
                self.target.label
            ));
        }
        None
    }
}
