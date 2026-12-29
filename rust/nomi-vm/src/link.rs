//! A function's linked code: its blocks as the machine steps them.
//!
//! Linking settles what does not change between two runs of an instruction:
//! the function a call reaches, a constant's value, how a construction builds
//! its record, and where each operand stands. An operand is still a [`Temp`]
//! in linked code, and says one of three things ([`Operand`]): a constant of
//! the function's, a cell of its frame, or a cell that nothing reads after.
//!
//! An instruction that only gives a value another name is not stepped. What
//! reads the name reads the constant or the cell it names (`fold.rs`). Then
//! each operand that is the last read of its cell is marked (`live.rs`). A
//! comparison or a match that only the block's branch reads is not stepped
//! either: the branch asks it ([`Test`]).
//!
//! In a program that is debugged (`debug.rs`) each instruction is stepped and
//! each temporary has a cell. The last reads are marked, and a step before one
//! keeps the value that it takes for the debugger to show. Another step stands
//! before each statement.
//!
//! A function links when it first runs. An instruction the engine does not
//! run links to the reason, and the run stops when it reaches it, so a
//! program that never does runs to its end.

use nomi_image::{
    Arith, Assert, AssertBinding, AssertStage, Block, BlockId, Call, CalleeForm, Compare, Concat,
    Const, ConstKind, Ctl, CtlPart, CtlRead, Func, FuncId, FuncValue, Instr, Iter, Match, Pos,
    Proj, ProjKind, Ref, RefKind, Render, RenderKind, StoreKind, Subtests, SymbolId, Temp, Term,
    Todo, Try, ValKind,
};
use nomi_num::{Decimal, Int};
use nomi_rt::{
    short_type_name, Halt, Handle, Impure, List, Opaque, Record, RecordKind, Shared, Str, TypeDesc,
    Value, Values,
};

use crate::again::{self, Move};
use crate::arith::Quick;
use crate::compare;
use crate::debug;
use crate::fold::Folding;
use crate::function;
use crate::intrinsics::{self, Intrinsic, BLOCK_END};
use crate::live;
use crate::make::Plan;
use crate::parts::{Pattern, Projection};
use crate::program::Program;
use crate::render::Parts;
use crate::tail::Transfers;
use crate::world::EmbeddedFile;

/// One function's linked code.
pub(crate) struct Code {
    /// How many cells a frame has: one that nothing reads, then one for each
    /// parameter, then the others.
    pub(crate) cells: usize,
    pub(crate) params: usize,
    pub(crate) frees: Frees,
    pub(crate) constants: Vec<Value>,
    pub(crate) blocks: Vec<Steps>,
    /// It is a boot, whose deferred calls run when the program is over.
    pub(crate) boot: bool,
    /// It is the standard library's.
    pub(crate) stdlib: bool,
    /// Some path reads a cell that nothing on it wrote. The compiler makes no
    /// such function, and the cells of others hold anything when they start.
    pub(crate) reads_unwritten: bool,
    /// Where a debugger reads each temporary. Without one it is empty.
    pub(crate) seen: Vec<Seen>,
    /// The cell that has the app fields the function started with, when it
    /// replaces any and is debugged.
    pub(crate) app: Option<usize>,
}

/// Where a debugger reads a temporary.
pub(crate) struct Seen {
    pub(crate) operand: Temp,
    /// The cell that has its value from when a step takes it on.
    pub(crate) kept: Option<usize>,
}

/// The cells that a frame looks at when it ends, to free what they hold. A
/// cell of an Int, a Float, a Bool or a Byte is not among them: the next frame
/// to use it writes over what is there, and a big Int's digits are freed then.
pub(crate) struct Frees {
    pub(crate) params: Vec<u32>,
    pub(crate) others: Vec<u32>,
}

/// One block.
pub(crate) struct Steps {
    pub(crate) steps: Vec<Step>,
    pub(crate) exit: Exit,
    /// How many instructions the image's block has.
    len: u32,
}

pub(crate) struct Step {
    pub(crate) link: Link,
    /// The cell its answer goes to, or `Temp::NONE`.
    pub(crate) dst: Temp,
    /// Its place in the image's block.
    pub(crate) at: u32,
}

/// How a block ends.
pub(crate) enum Exit {
    Jump(BlockId),
    /// Goes to the first on True and to the second on False.
    Branch(Test, BlockId, BlockId),
    /// Returns the value, or Unit without one.
    Return(Option<Temp>, Ctl),
    Missing,
}

/// What a branch asks.
pub(crate) enum Test {
    /// Whether the operand is True.
    Is(Temp),
    /// Whether the comparison holds, which calls no function to tell.
    Compare(Compare),
    Match(Box<Pattern>),
}

/// Where an operand stands.
pub(crate) enum Operand {
    Constant(usize),
    Cell(usize),
    /// A cell that nothing reads after this.
    Last(usize),
}

const CONSTANT: u32 = 1 << 31;
const LAST: u32 = 1 << 30;

/// An operand no frame has, for a temporary the image does not declare.
pub(crate) const NOWHERE: Temp = Temp(LAST - 1);

impl Operand {
    #[inline(always)]
    pub(crate) fn of(temp: Temp) -> Operand {
        let at = (temp.0 & !(CONSTANT | LAST)) as usize;
        match temp.0 {
            n if n & CONSTANT != 0 => Operand::Constant(at),
            n if n & LAST != 0 => Operand::Last(at),
            _ => Operand::Cell(at),
        }
    }

    pub(crate) fn constant(at: usize) -> Temp {
        Temp(at as u32 | CONSTANT)
    }

    /// The last read of the cell that `temp` names.
    pub(crate) fn last(temp: Temp) -> Temp {
        Temp(temp.0 | LAST)
    }
}

/// What a call reaches.
pub(crate) enum Target {
    Direct(FuncId),
    /// The function its receiver selects.
    Dispatched,
    /// The function value it names.
    Indirect,
    /// The engine itself.
    Native(Intrinsic),
}

/// A call, which replaces the frame when `tail` is set.
pub(crate) struct Calling {
    pub(crate) target: Target,
    pub(crate) call: Call,
    pub(crate) tail: bool,
    /// What it moves when it is a function's own call of itself, and replaces
    /// the frame.
    pub(crate) again: Option<Box<[Move]>>,
}

/// A `defer`.
pub(crate) struct Deferring {
    pub(crate) id: i64,
    pub(crate) on_error: bool,
    /// It is the end of a `concurrent` block.
    pub(crate) block: bool,
    pub(crate) calling: Calling,
}

/// One instruction. The machine matches on this and on nothing of the
/// image's.
pub(crate) enum Link {
    Value(Value),
    /// The operand itself.
    Move(Temp),
    Arith(Quick, Arith),
    Compare(Compare),
    Not(Temp),
    Concat(Box<[Temp]>),
    /// With its subject's static type.
    Match(Box<Pattern>),
    /// With whether it is the last read of a field that an update replaces.
    Proj(Box<Projection>, bool),
    Make(Box<Plan>),
    Function(Box<FuncValue>),
    /// A function as a value that keeps the app fields in force.
    Keeping(FuncId),
    Call(Box<Calling>),
    Defer(Box<Deferring>),
    /// Ends the scope of the `defer` of this number.
    RunDefer(i64),
    Iter(Box<Iter>),
    CtlRead(Temp, CtlPart),
    Render(Temp, Shared<Parts>),
    /// A module-level binding, by its place among the program's.
    Binding(usize, Pos),
    /// Reads the app field of this name.
    AppField(Str),
    /// Replaces it.
    Replace(Str, Temp),
    /// Saves the app fields.
    Save,
    /// Goes back to the ones saved.
    Restore(Temp),
    Embedded(Box<EmbeddedFile>),
    Try(Try),
    Record(Temp),
    Assert(Box<Assert>),
    Subtests(Box<Subtests>),
    NoMatch,
    Todo(Box<Todo>),
    Unreachable(Str),
    /// The run stops here.
    Stop(Box<Halt>),
    /// A statement starts here, the one of this number in the program. Only a
    /// program that is debugged has this step and the next three.
    Mark(u32),
    /// The next step takes the value out of this cell, or a part out of the
    /// value.
    Keep(Temp),
    /// The step before made this value of a pipeline's stage.
    Tap(Temp),
    /// `main` is about to return this.
    Leaves(Temp),
}

impl Code {
    pub(crate) fn link(program: &Program, id: FuncId) -> Result<Code, Halt> {
        let func = &program.image[id];
        let transfers = Transfers::new(func);
        let marks = program.all_marks().map(|marks| marks.first(id));
        let block = |(b, block): (usize, &Block)| {
            let step = |(i, instr): (usize, &Instr)| {
                let tail = |call: &Call| transfers.at(call, BlockId(b as u32), i);
                let link = link(program, func, instr, tail)
                    .unwrap_or_else(|halt| Some(Link::Stop(Box::new(halt))));
                Some(Step {
                    link: link?,
                    dst: destination(instr),
                    at: i as u32,
                })
            };
            let steps = block.instrs.iter().enumerate().filter_map(step);
            Steps {
                steps: match marks {
                    Some(first) => debug::marked(program, id, first, BlockId(b as u32), steps),
                    None => steps.collect(),
                },
                exit: match block.term.as_ref() {
                    Some(Term::Jump(jump)) => Exit::Jump(jump.target),
                    Some(Term::Branch(b)) => Exit::Branch(Test::Is(b.cond), b.if_true, b.if_false),
                    Some(Term::Return(ret)) => {
                        Exit::Return(ret.has_val.then_some(ret.val), ret.ctl)
                    }
                    None => Exit::Missing,
                },
                len: block.instrs.len() as u32,
            }
        };
        let blocks = func.blocks.iter().enumerate().map(block).collect();
        let types = func.types.iter();
        let types = types.map(|&ty| (only_value(program, ty), is_scalar(program, ty)));
        let params: Vec<Temp> = func.params.iter().map(|p| p.temp).collect();
        let mut folding = Folding::new(types.collect(), &params, blocks, marks.is_some());
        let mut seen = Vec::new();
        if marks.is_some() {
            seen.extend((0..folding.temps()).map(|temp| folding.operand(Temp(temp as u32))));
        }
        let mut code = folding.fold();
        code.boot = program.is_boot(id);
        code.stdlib = func.pos.stdlib;
        if marks.is_some() {
            live::mark(program, &mut code.blocks, code.cells, true);
            debug::keep(program, func, &mut code, seen);
            return Ok(code);
        }
        if func.blocks.iter().all(|block| block.fault.is_none()) {
            let needed = live::mark(program, &mut code.blocks, code.cells, false);
            code.reads_unwritten = needed.into_iter().any(|cell| cell > code.params);
            code.blocks.iter_mut().for_each(Steps::ask_at_the_end);
            code.settle_loops(id);
        }
        Ok(code)
    }

    /// Settles what each call moves by which the function `id`, this one,
    /// starts again.
    fn settle_loops(&mut self, id: FuncId) {
        for step in self.blocks.iter_mut().flat_map(|block| &mut block.steps) {
            let Link::Call(calling) = &mut step.link else {
                continue;
            };
            let itself = matches!(calling.target, Target::Direct(func) if func == id);
            let fits = calling.call.args.len() == self.params;
            if itself && calling.tail && fits && !self.reads_unwritten {
                calling.again = Some(again::moves(&calling.call.args));
            }
        }
    }

    /// The place in the image's block of a step, or of the block's end.
    pub(crate) fn place(&self, block: u32, index: u32) -> u32 {
        let Some(steps) = self.blocks.get(block as usize) else {
            return 0;
        };
        let step = steps.steps.get(index as usize);
        step.map_or(steps.len, |step| step.at)
    }
}

impl Steps {
    /// Has the branch ask what the last step asks, when nothing else reads
    /// that step's answer.
    fn ask_at_the_end(&mut self) {
        let Exit::Branch(test, ..) = &mut self.exit else {
            return;
        };
        let answer = match test {
            Test::Is(cond) => match Operand::of(*cond) {
                Operand::Last(at) => Temp(at as u32),
                _ => return,
            },
            _ => return,
        };
        let asks = self.steps.pop_if(|step| {
            step.dst == answer
                && match &step.link {
                    Link::Compare(c) => compare::is_settled(c),
                    Link::Match(_) => true,
                    _ => false,
                }
        });
        match asks.map(|step| step.link) {
            Some(Link::Compare(c)) => *test = Test::Compare(c),
            Some(Link::Match(m)) => *test = Test::Match(m),
            _ => {}
        }
    }
}

impl Exit {
    /// Gives `see` the operands that the end of the block reads.
    pub(crate) fn operands(&mut self, see: &mut impl FnMut(&mut Temp)) {
        match self {
            Exit::Branch(Test::Is(cond), _, _) => see(cond),
            Exit::Branch(Test::Compare(c), _, _) => compared(c, see),
            Exit::Branch(Test::Match(m), _, _) => matched(&mut m.question, see),
            Exit::Return(Some(value), _) => see(value),
            Exit::Return(None, _) | Exit::Jump(_) | Exit::Missing => {}
        }
    }

    pub(crate) fn targets(&mut self) -> impl Iterator<Item = &mut BlockId> {
        let (first, second) = match self {
            Exit::Jump(to) => (Some(to), None),
            Exit::Branch(_, yes, no) => (Some(yes), Some(no)),
            Exit::Return(..) | Exit::Missing => (None, None),
        };
        first.into_iter().chain(second)
    }
}

impl Calling {
    fn operands(&mut self, see: &mut impl FnMut(&mut Temp)) {
        let Call {
            pos: _,
            dst: _,
            form: _,
            callee: _,
            func,
            key_at: _,
            args,
            tail: _,
            crosses: _,
        } = &mut self.call;
        each(args, see);
        if let Target::Indirect = self.target {
            see(func);
        }
    }
}

/// Gives `see` each operand of a list, and keeps what it makes of them.
fn each(operands: &mut nomi_image::List<Temp>, see: &mut impl FnMut(&mut Temp)) {
    let mut seen = operands.to_vec();
    seen.iter_mut().for_each(see);
    *operands = seen.into();
}

fn compared(compare: &mut Compare, see: &mut impl FnMut(&mut Temp)) {
    let Compare {
        pos: _,
        dst: _,
        op: _,
        shape: _,
        lhs,
        rhs,
        rank,
    } = compare;
    see(lhs);
    if !*rank {
        see(rhs);
    }
}

fn matched(question: &mut Match, see: &mut impl FnMut(&mut Temp)) {
    let Match {
        pos: _,
        dst: _,
        subj,
        arg,
        kind: _,
        sym: _,
        text: _,
        idx: _,
        embeds: _,
    } = question;
    [subj, arg].into_iter().for_each(see);
}

impl Link {
    /// Whether nothing of the function runs after it.
    pub(crate) fn ends_the_run(&self) -> bool {
        matches!(
            self,
            Link::NoMatch | Link::Todo(_) | Link::Unreachable(_) | Link::Stop(_)
        )
    }

    /// The record that it takes a field out of.
    pub(crate) fn takes_part_of(&self) -> Option<Temp> {
        match self {
            Link::Proj(reading, true) => Some(reading.proj.subj),
            _ => None,
        }
    }

    /// What it makes a tuple of.
    pub(crate) fn slots(&self) -> Option<&[Temp]> {
        match self {
            Link::Make(plan) => match &**plan {
                Plan::Record { desc, fields, .. } if desc.kind == RecordKind::Tuple => Some(fields),
                _ => None,
            },
            _ => None,
        }
    }

    /// The tuple it reads a slot of, and which slot.
    pub(crate) fn slot_of(&self) -> Option<(Temp, usize)> {
        match self {
            Link::Proj(reading, _) if reading.proj.kind == ProjKind::Slot => {
                Some((reading.proj.subj, reading.proj.idx.try_into().ok()?))
            }
            _ => None,
        }
    }

    /// Gives `see` each operand the instruction reads, in the order that
    /// running it reads them. The patterns name every field, so that one more
    /// in the image does not go unread here.
    pub(crate) fn operands(&mut self, see: &mut impl FnMut(&mut Temp)) {
        match self {
            Link::Move(src)
            | Link::Not(src)
            | Link::CtlRead(src, _)
            | Link::Render(src, _)
            | Link::Replace(_, src)
            | Link::Restore(src)
            | Link::Keep(src)
            | Link::Tap(src)
            | Link::Leaves(src)
            | Link::Record(src) => see(src),
            Link::Arith(
                _,
                Arith {
                    pos: _,
                    dst: _,
                    lhs,
                    rhs,
                    op: _,
                    dom: _,
                    over: _,
                },
            ) => [lhs, rhs].into_iter().for_each(see),
            Link::Compare(c) => compared(c, see),
            Link::Concat(parts) => parts.iter_mut().for_each(see),
            Link::Match(m) => matched(&mut m.question, see),
            Link::Proj(reading, _) => {
                let Proj {
                    pos: _,
                    dst: _,
                    subj,
                    kind: _,
                    sym: _,
                    text: _,
                    idx: _,
                    shape: _,
                    field: _,
                    embeds: _,
                    drop: _,
                } = &mut reading.proj;
                see(subj);
            }
            Link::Make(plan) => plan.operands(see),
            Link::Function(function) => {
                let FuncValue {
                    pos: _,
                    dst: _,
                    body: _,
                    self_capture: _,
                    keeps: _,
                    captures,
                } = &mut **function;
                each(captures, see);
            }
            Link::Call(calling) => calling.operands(see),
            Link::Defer(defer) => defer.calling.operands(see),
            Link::Iter(iter) => {
                let Iter {
                    pos: _,
                    dst: _,
                    op: _,
                    over: _,
                    sig: _,
                    args,
                } = &mut **iter;
                each(args, see);
            }
            Link::Try(Try {
                pos: _,
                src,
                text: _,
            }) => see(src),
            Link::Assert(assert) => {
                let Assert {
                    pos: _,
                    dst: _,
                    subj,
                    kw: _,
                    text: _,
                    mismatch: _,
                    answer,
                    binding,
                } = &mut **assert;
                [subj, answer].into_iter().for_each(&mut *see);
                if let Some(AssertBinding {
                    name: _,
                    expr: _,
                    val,
                    stages,
                }) = binding
                {
                    see(val);
                    let mut seen = stages.to_vec();
                    for AssertStage { text: _, val } in &mut seen {
                        see(val);
                    }
                    *stages = seen.into();
                }
            }
            Link::Subtests(subtests) => {
                let Subtests {
                    pos: _,
                    rows,
                    row,
                    text: _,
                    name,
                    name_line: _,
                    name_text: _,
                } = &mut **subtests;
                [row, name, rows].into_iter().for_each(see);
            }
            Link::Value(_)
            | Link::Keeping(_)
            | Link::RunDefer(_)
            | Link::Binding(..)
            | Link::AppField(_)
            | Link::Save
            | Link::Embedded(_)
            | Link::NoMatch
            | Link::Todo(_)
            | Link::Unreachable(_)
            | Link::Mark(_)
            | Link::Stop(_) => {}
        }
    }
}

/// The value of a type that has one (`boxNone` in internal/vm/values.go).
fn only_value(program: &Program, ty: Option<nomi_image::ValTypeId>) -> Option<Value> {
    let ty = &program.image[ty?];
    match ty.kind {
        ValKind::Unit => Some(Value::Unit),
        ValKind::Distinct if ty.elems.is_empty() => marker(program, ty.sym?).ok(),
        _ => None,
    }
}

/// Whether a value of the type is all in the cell it is in, or is an Int.
pub(crate) fn is_scalar(program: &Program, ty: Option<nomi_image::ValTypeId>) -> bool {
    ty.is_some_and(|ty| {
        matches!(
            program.image[ty].kind,
            ValKind::Unit | ValKind::Bool | ValKind::Int | ValKind::Float | ValKind::Byte
        )
    })
}

/// Links one instruction, or answers `None` for one that does nothing.
fn link(
    program: &Program,
    func: &Func,
    instr: &Instr,
    tail: impl Fn(&Call) -> bool,
) -> Result<Option<Link>, Halt> {
    Ok(Some(match instr {
        Instr::Slot(_) => return Ok(None),
        Instr::Const(c) => constant(program, c)?,
        Instr::Copy(copy) => Link::Move(copy.src),
        Instr::Bind(bind) => Link::Move(bind.src),
        Instr::Ref(r) => reference(program, func, r)?,
        Instr::Arith(a) => Link::Arith(Quick::of(a), a.clone()),
        Instr::Compare(c) => Link::Compare(c.clone()),
        Instr::Not(not) => Link::Not(not.val),
        Instr::Concat(Concat { parts, .. }) => Link::Concat(parts.to_vec().into()),
        Instr::Match(m) => Link::Match(Box::new(Pattern::new(program, func, m))),
        Instr::Proj(proj) => Link::Proj(Box::new(Projection::new(program, func, proj)), false),
        Instr::Make(make) => match Plan::new(program, func, make)? {
            Plan::Value(value) => Link::Value(value),
            Plan::Itself(operand) => Link::Move(operand),
            plan => Link::Make(Box::new(plan)),
        },
        Instr::FuncValue(function) => Link::Function(Box::new(function.clone())),
        Instr::Call(call) => Link::Call(Box::new(Calling {
            target: target(program, func, call)?,
            call: call.clone(),
            tail: tail(call),
            again: None,
        })),
        Instr::Defer(defer) => Link::Defer(Box::new(Deferring {
            id: defer.id,
            on_error: defer.on_error,
            block: defer
                .call
                .callee
                .is_some_and(|sym| **program.symbol(sym) == *BLOCK_END),
            calling: Calling {
                target: target(program, func, &defer.call)?,
                call: defer.call.clone(),
                tail: false,
                again: None,
            },
        })),
        Instr::RunDefer(run) => Link::RunDefer(run.id),
        Instr::Iter(iter) => Link::Iter(Box::new(iter.clone())),
        Instr::CtlRead(CtlRead { src, part, .. }) => Link::CtlRead(*src, *part),
        Instr::Store(store) => match store.kind {
            StoreKind::AppField => Link::Replace(app_field(program, store.sym), store.src),
            StoreKind::Scope => Link::Restore(store.src),
        },
        Instr::Render(render) => rendering(program, func, render)?,
        Instr::Try(t) => Link::Try(t.clone()),
        Instr::Record(record) => Link::Record(record.val),
        Instr::Assert(assert) => Link::Assert(Box::new(assert.clone())),
        Instr::Subtests(subtests) => Link::Subtests(Box::new(subtests.clone())),
        Instr::NoMatch(_) => Link::NoMatch,
        Instr::Todo(todo) => Link::Todo(Box::new(todo.clone())),
        Instr::Unreachable(u) => Link::Unreachable(program.str(u.reason).clone()),
    }))
}

/// Where an instruction writes its answer.
pub(crate) fn destination(instr: &Instr) -> Temp {
    macro_rules! dst {
        ($($kind:ident)*; none: $($none:ident)*) => {
            match instr {
                $(Instr::$kind(i) => i.dst,)*
                $(Instr::$none(_))|* => Temp::NONE,
            }
        };
    }
    dst!(Arith Call Concat FuncValue Assert Iter Compare Const Bind Match Not Proj Make Ref Copy
         Render Todo CtlRead Unreachable;
         none: Defer RunDefer Record NoMatch Slot Store Try Subtests)
}

fn constant(program: &Program, c: &Const) -> Result<Link, Halt> {
    let text = program.str(c.text);
    Ok(Link::Value(match c.kind {
        ConstKind::Unit => Value::Unit,
        ConstKind::Bool => Value::Bool(c.num != 0),
        ConstKind::Int => match &**program.str(c.big) {
            "" => Value::Int(c.num.into()),
            digits => match Int::parse(digits) {
                Some(n) => Value::Int(n),
                None => return Err(Halt::malformed(format!("Int constant {digits}"))),
            },
        },
        ConstKind::Float => Value::Float(c.flt),
        ConstKind::Byte => match u8::try_from(c.num) {
            Ok(b) => Value::Byte(b),
            Err(_) => return Err(Halt::malformed(format!("Byte constant {}", c.num))),
        },
        ConstKind::Decimal => match Decimal::parse_lexeme(text) {
            Some(d) => Value::Decimal(Shared::new(d)),
            None => return Err(Halt::malformed(format!("Decimal constant {}", &**text))),
        },
        ConstKind::String => Value::String(text.clone()),
        ConstKind::EmptyList => Value::List(List::EMPTY),
        ConstKind::Marker => match c.typ {
            Some(sym) => marker(program, sym)?,
            None => return Err(Halt::malformed("a marker of no type")),
        },
        ConstKind::Embedded => {
            return Ok(Link::Embedded(Box::new(EmbeddedFile {
                path: text.clone(),
                size: c.num,
                sum: c
                    .sum
                    .map(|sum| program.str(sum).clone())
                    .unwrap_or_default(),
            })));
        }
    }))
}

/// The one value of a distinct type with no inner type.
pub(crate) fn marker(program: &Program, sym: nomi_image::SymbolId) -> Result<Value, Halt> {
    let desc = Shared::new(TypeDesc::marker(program.symbol(sym).clone()));
    let marker = Record::new(desc, Vec::new());
    marker
        .map(Value::from)
        .ok_or_else(|| Halt::malformed("a marker with fields"))
}

fn target(program: &Program, func: &Func, call: &Call) -> Result<Target, Halt> {
    let sym = match (call.form, call.callee) {
        (CalleeForm::Indirect, _) => return Ok(Target::Indirect),
        (_, None) => return Err(Halt::malformed("a call of nothing")),
        (_, Some(sym)) => sym,
    };
    if call.crosses {
        let name = program.symbol(sym);
        let native = intrinsics::find(name)?;
        if native.acts && program.only_values {
            return Err(Halt::Impure(Impure::Calls {
                func: program.str(func.name).to_string(),
                acts: name.to_string(),
            }));
        }
        return Ok(Target::Native(match program.all_marks() {
            Some(_) => debug::recorded(name, native.run),
            None => native.run,
        }));
    }
    match call.form {
        CalleeForm::Direct => program.resolve(sym).map(Target::Direct),
        _ => Ok(Target::Dispatched),
    }
}

/// The name of the app field a symbol stands for.
fn app_field(program: &Program, sym: SymbolId) -> Str {
    let name = program.symbol(sym);
    name.strip_prefix('$')
        .map_or_else(|| name.clone(), Str::from)
}

fn rendering(program: &Program, func: &Func, render: &Render) -> Result<Link, Halt> {
    match render.kind {
        RenderKind::Row => Err(Halt::unsupported("render Row")),
        _ => {
            let at = program.temp_type(func, render.src);
            let parts = Shared::new(Parts::new(program, render, at));
            Ok(Link::Render(render.src, parts))
        }
    }
}

/// A `Type<T>`: which type it names (rt/typewitness.go).
struct Witness {
    name: Str,
    text: String,
}

impl Witness {
    fn of(name: &Str) -> Witness {
        Witness {
            name: name.clone(),
            text: format!("Type<{}>", short_type_name(name)),
        }
    }
}

impl Opaque for Witness {
    fn type_name(&self) -> &str {
        "Type"
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn key(&self) -> Option<Value> {
        Some(Value::String(self.name.clone()))
    }
}

fn reference(program: &Program, func: &Func, r: &Ref) -> Result<Link, Halt> {
    match r.kind {
        RefKind::Func => {
            let body = program.resolve(r.sym)?;
            if r.keeps {
                return Ok(Link::Keeping(body));
            }
            function::value(program, body, false, Values::None, None).map(Link::Value)
        }
        RefKind::Once => program
            .binding(r.sym)
            .map(|binding| Link::Binding(binding, r.pos)),
        RefKind::Local => {
            let param = func.params.iter().find(|p| p.sym == r.sym);
            param.map(|p| Link::Move(p.temp)).ok_or_else(|| {
                let name = program.symbol(r.sym);
                Halt::malformed(format!("{} is no parameter", &**name))
            })
        }
        RefKind::AppField => {
            let field = app_field(program, r.sym);
            match program.only_values {
                true => Err(Halt::Impure(Impure::Reads(field.to_string()))),
                false => Ok(Link::AppField(field)),
            }
        }
        RefKind::Scope => Ok(Link::Save),
        RefKind::TypeWitness => {
            let witness = Handle::new(Shared::new(Witness::of(program.symbol(r.sym))));
            Ok(Link::Value(Value::Handle(witness)))
        }
    }
}
