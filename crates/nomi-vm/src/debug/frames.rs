//! What a stopped program looks like: the calls of each task, and the names
//! that each call can read.

use nomi_image::{BlockId, Func, FuncId, Instr, Pos, Temp, Var};
use nomi_rt::{Shared, Value};

use super::inspect::Inspected;
use super::marks::{base, shown_name};
use crate::frame::{Activation, Seen, Stack};
use crate::intrinsics::BLOCK_END;
use crate::link::{destination, Operand};
use crate::machine::{instruction, site};
use crate::program::Program;
use crate::scope::Scope;
use crate::task::{Wait, What};

/// A place in a program's source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub file: String,
    pub line: i32,
    pub col: i32,
    pub end_line: i32,
    pub end_col: i32,
}

impl Position {
    pub(crate) fn of(program: &Program, pos: Pos) -> Position {
        Position {
            file: program.str(pos.file).to_string(),
            line: pos.line,
            col: pos.col,
            end_line: pos.end_line,
            end_col: pos.end_col,
        }
    }

    /// The last part of its file's path.
    pub fn file_name(&self) -> &str {
        base(&self.file)
    }
}

/// One frame of a task's stack.
#[derive(Clone, Debug)]
pub struct StackFrame {
    pub id: FrameId,
    pub name: String,
    pub pos: Position,
    /// A tail call left no frame for the function that made this call.
    pub replaced: bool,
    /// It is the engine's own operation, such as `Iter.map`, that called the
    /// frame above it or that the task waits in. It has no names.
    pub native: bool,
}

/// Names a frame until the program goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameId {
    pub(crate) thread: u32,
    pub(crate) at: usize,
    /// How many times the program had gone on.
    pub(crate) stops: u64,
}

impl FrameId {
    /// The thread that it is of.
    pub fn thread(self) -> u32 {
        self.thread
    }
}

/// A name that a frame can read.
#[derive(Clone, Debug)]
pub struct Variable {
    pub name: String,
    /// Its type as Nomi writes it.
    pub ty: String,
    pub value: Inspected,
    /// What to show in the place of the value's own text.
    pub text: Option<String>,
    /// Where it is bound, when that is known.
    pub bound: Option<Position>,
}

/// A name and its type, as Nomi writes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Typed {
    pub name: String,
    pub ty: String,
}

/// Where a function stands: an instruction of a block of the image.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Point {
    pub(crate) pos: Pos,
    pub(crate) block: u32,
    pub(crate) index: u32,
}

impl Point {
    /// Where a call stands that waits for an answer, or has its turn next.
    pub(crate) fn of(program: &Program, at: &Activation) -> Point {
        Point {
            pos: site(program, at),
            block: at.block,
            index: instruction(program, at),
        }
    }
}

/// One frame of a stack, as far as it is looked at.
pub(crate) enum Shown<'a> {
    Call {
        at: &'a Activation,
        cells: &'a [Option<Value>],
        scope: Option<&'a Scope>,
        point: Point,
    },
    Native {
        name: String,
        pos: Pos,
    },
}

/// What the innermost frame of a stack is doing.
pub(crate) enum Doing<'a> {
    /// The debugger stopped it here.
    Stopped(Point),
    Waits(&'a Wait),
    /// It has its turn later.
    Later,
}

/// The frames of a stack, the innermost first.
pub(crate) fn shown<'a>(program: &Program, stack: &'a Stack, doing: &Doing<'_>) -> Vec<Shown<'a>> {
    let mut shown: Vec<Shown<'a>> = Vec::new();
    // The name of the operation that called the frame shown last, or the
    // empty name for one that the instruction below it tells.
    let mut native: Option<String> = None;
    for seen in stack.seen() {
        let (at, cells, scope) = match seen {
            Seen::Native(op) => {
                native = Some(
                    op.called()
                        .map(|op| format!("Iter.{op}"))
                        .unwrap_or_default(),
                );
                continue;
            }
            Seen::Walk => {
                native = Some(format!("Iter.{}", crate::iter::VIEW));
                continue;
            }
            Seen::Nomi(at, cells, scope) => (at, cells, scope),
        };
        let point = match (doing, shown.is_empty()) {
            (Doing::Stopped(point), true) => *point,
            _ => Point::of(program, at),
        };
        let below = program.instr(at.func, point.block, point.index);
        let called = native.take().and_then(|name| match name.is_empty() {
            true => below.and_then(|instr| operation(program, instr)),
            false => Some(name),
        });
        // What a stopped call was doing itself is no frame of its own.
        let name = match (doing, shown.is_empty()) {
            (Doing::Waits(wait), true) => called.or_else(|| match wait.what {
                What::Block => Some(BLOCK_END.to_owned()),
                _ => below.and_then(|instr| operation(program, instr)),
            }),
            (_, true) => None,
            _ => called,
        };
        if let Some(name) = name {
            let pos = point.pos;
            shown.push(Shown::Native { name, pos });
        }
        shown.push(Shown::Call {
            at,
            cells,
            scope,
            point,
        });
    }
    shown
}

/// What a stack calls the work of an instruction that called a function, or
/// `None` for one that shows no frame of its own.
fn operation(program: &Program, instr: &Instr) -> Option<String> {
    match instr {
        Instr::Iter(n) => Some(format!("Iter.{}", crate::iter::operation(n.op).0)),
        Instr::Call(call) if call.crosses => Some(program.symbol(call.callee?).to_string()),
        Instr::Subtests(_) => Some("subtests".to_owned()),
        _ => None,
    }
}

impl Shown<'_> {
    pub(crate) fn frame(&self, program: &Program, id: FrameId) -> StackFrame {
        match self {
            Shown::Call { at, point, .. } => StackFrame {
                id,
                name: shown_name(program, at.called(program)),
                pos: Position::of(program, point.pos),
                replaced: at.replaced,
                native: false,
            },
            Shown::Native { name, pos } => StackFrame {
                id,
                name: name.clone(),
                pos: Position::of(program, *pos),
                replaced: false,
                native: true,
            },
        }
    }
}

/// Which temporaries of a function have a value wherever control can come from.
pub(crate) struct Defined {
    /// By block: those that do where it starts.
    starts: Vec<Vec<bool>>,
}

impl Defined {
    pub(crate) fn of(func: &Func) -> Defined {
        let temps = func.next.0 as usize + 1;
        let none = || vec![false; temps];
        let mut starts: Vec<Option<Vec<bool>>> = vec![None; func.blocks.len()];
        let mut entry = none();
        let write = |set: &mut Vec<bool>, temp: Temp| {
            if let Some(is) = set.get_mut(temp.0 as usize).filter(|_| temp != Temp::NONE) {
                *is = true;
            }
        };
        func.params.iter().for_each(|p| write(&mut entry, p.temp));
        // What calls a region writes its parameters first.
        let given = |to: BlockId| {
            let regions = func.regions.iter().filter(move |region| region.first == to);
            regions.flat_map(|region| region.params.iter().copied())
        };
        let mut pending = Vec::new();
        if let Some(first) = starts.first_mut() {
            *first = Some(entry);
            pending.push(0);
        }
        while let Some(at) = pending.pop() {
            let (Some(block), Some(Some(start))) = (func.blocks.get(at), starts.get(at)) else {
                continue;
            };
            let start = start.clone();
            let mut end = start.clone();
            block
                .instrs
                .iter()
                .for_each(|i| write(&mut end, destination(i)));
            let next = func.after(BlockId(at as u32)).into_iter().map(|to| {
                let mut set = end.clone();
                given(to).for_each(|param| write(&mut set, param));
                (to, set)
            });
            let faults = block.fault.iter().map(|edge| (edge.block, start.clone()));
            for (to, set) in next.chain(faults) {
                let Some(known) = starts.get_mut(to.0 as usize) else {
                    continue;
                };
                let both = match known {
                    Some(known) => known.iter().zip(set).map(|(a, b)| *a && b).collect(),
                    None => set,
                };
                if known.as_ref() != Some(&both) {
                    *known = Some(both);
                    pending.push(to.0 as usize);
                }
            }
        }
        Defined {
            starts: starts.into_iter().map(Option::unwrap_or_default).collect(),
        }
    }

    pub(crate) fn before(&self, func: &Func, point: Point, temp: Temp) -> bool {
        let at_start = self.starts.get(point.block as usize);
        let at_start = at_start.and_then(|set| set.get(temp.0 as usize));
        let block = func.blocks.get(point.block as usize);
        let before = block.map_or(&[][..], |b| &b.instrs);
        let before = &before[..before.len().min(point.index as usize)];
        temp != Temp::NONE
            && (at_start == Some(&true) || before.iter().any(|i| destination(i) == temp))
    }
}

/// How a name reads whose value was too large to keep.
pub(super) const GIVEN_AWAY: &str =
    "not kept: it holds a large Map, which its last use changed or passed on";

/// The value of a temporary in a call, when it has one. The value that stands
/// for one that was given away is `Skip` (`kept` in `debug.rs`).
pub(crate) fn read<'a>(
    program: &'a Program,
    func: FuncId,
    cells: &'a [Option<Value>],
    temp: Temp,
) -> Option<&'a Value> {
    let code = program.code(func).ok()?;
    let read = code.seen.get(temp.0 as usize)?;
    let at = match Operand::of(read.operand) {
        Operand::Constant(at) => return code.constants.get(at),
        Operand::Cell(at) | Operand::Last(at) => at,
        // A function that is debugged has none.
        Operand::Field(_) => return None,
    };
    let cell = |at: usize| cells.get(at)?.as_ref();
    let kept = read.kept.and_then(cell);
    kept.filter(|value| matches!(value, Value::Skip))
        .or(cell(at))
        .or(kept)
}

/// The names of a function that hold at `pos`, and are as `is_set` says. Of two
/// bindings of one name it is the inner one.
pub(super) fn visible(func: &Func, pos: Pos, is_set: impl Fn(&Var) -> bool) -> Vec<&Var> {
    let mut bound: Vec<&Var> = Vec::new();
    for var in func.vars.iter() {
        let (at, scope) = ((pos.line, pos.col), &var.scope);
        let start = (scope.line, scope.col);
        if start > at || at > (scope.end_line, scope.end_col) || !is_set(var) {
            continue;
        }
        match bound.iter_mut().find(|x| x.name == var.name) {
            Some(inner) if start > (inner.scope.line, inner.scope.col) => *inner = var,
            Some(_) => {}
            None => bound.push(var),
        }
    }
    bound
}

/// The names that a call can read where it stands, in the order they were
/// bound. Of two bindings of one name it reads the inner one.
pub(crate) fn variables(
    program: &Shared<Program>,
    defined: &Defined,
    at: &Activation,
    cells: &[Option<Value>],
    point: Point,
) -> Vec<Variable> {
    let holds = &program.image[at.func];
    let is_set = |var: &Var| defined.before(holds, point, var.temp);
    let mut bound = visible(&program.image[at.called(program)], point.pos, is_set);
    bound.sort_by_key(|var| (var.scope.line, var.scope.col, program.str(var.name)));
    let shown = bound.into_iter().filter_map(|var| {
        let value = read(program, at.func, cells, var.temp)?;
        let (value, text) = match value {
            Value::Skip => (&Value::Unit, Some(GIVEN_AWAY.to_owned())),
            value => (value, None),
        };
        Some(Variable {
            name: program.str(var.name).to_string(),
            ty: program.str(var.ty).to_string(),
            value: Inspected::new(program, value),
            text,
            bound: (var.decl.line > 0).then(|| Position::of(program, var.decl)),
        })
    });
    shown.collect()
}
