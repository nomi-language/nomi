//! A function's linked code: its blocks as the machine steps them.
//!
//! Linking settles what does not change between two runs of an instruction:
//! the function a call reaches, a constant's value, how a construction builds
//! its record, and where each operand stands. An operand is still a [`Temp`]
//! in linked code, and says one of four things ([`Operand`]): a constant of
//! the function's, a cell of its frame, a cell that nothing reads after, or a
//! field of a record (`fields.rs`).
//!
//! An instruction that only gives a value another name is not stepped. What
//! reads the name reads the constant or the cell it names (`fold.rs`). Then
//! each operand that is the last read of its cell is marked (`live.rs`). A
//! comparison or a match that only the block's branch reads is not stepped
//! either: the branch asks it ([`Test`]). So is the answer of a search that
//! only the branch asks about: the cell has what was found, or nothing, and
//! no Option is made ([`Search`]).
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
    Const, ConstKind, Ctl, CtlPart, CtlRead, Func, FuncId, FuncValue, Instr, Iter, Match,
    MatchKind, Pos, Proj, ProjKind, Ref, RefKind, Render, RenderKind, StoreKind, Subtests,
    SymbolId, Temp, Term, Todo, Try, ValKind,
};
use nomi_num::{Decimal, Int};
use nomi_rt::{
    short_type_name, Halt, Handle, List, Opaque, Record, RecordKind, Shared, Str, TypeDesc, Value,
    Values, OPTION,
};

use crate::again::Again;
use crate::arith::Quick;
use crate::compare;
use crate::debug;
use crate::ends;
use crate::fields;
use crate::fold::Folding;
use crate::frame::Temps;
use crate::function;
use crate::intrinsics::{self, read_with, Finds, Intrinsic, BLOCK_END};
use crate::live;
use crate::make::Plan;
use crate::parts::{Pattern, Projection};
use crate::profile;
use crate::program::Program;
use crate::region::{Flow, Inlined};
use crate::render::Parts;
use crate::tail::Transfers;
use crate::world::EmbeddedFile;

/// One function's linked code.
pub(crate) struct Code {
    /// How many cells a frame has: one that nothing reads, then one for each
    /// parameter, then the others.
    pub(crate) cells: usize,
    pub(crate) params: usize,
    /// The cells of a type that has something to free. Those of an Int, a
    /// Float, a Bool or a Byte are not among them: the next frame to use one
    /// writes over what is there, and a big Int's digits are freed then.
    pub(crate) owns: Vec<u32>,
    pub(crate) constants: Vec<Value>,
    /// The fields that its operands read where they stand.
    pub(crate) fields: Vec<Projection>,
    pub(crate) blocks: Vec<Steps>,
    /// By their places in the image's list.
    pub(crate) regions: Vec<Inlined>,
    /// It is a boot, whose deferred calls run when the program is over.
    pub(crate) boot: bool,
    /// It is none of the program's own code: the standard library's, or what
    /// calls a `host fn` that the host answers. A fault in it is reported
    /// where the program calls it.
    pub(crate) outside: bool,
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
    /// Returns the value, or Unit without one, and frees what these cells
    /// hold (`ends.rs`).
    Return(Option<Temp>, Ctl, Box<[u32]>),
    /// The same of a region.
    Yields(Option<Temp>, Ctl, Box<[u32]>),
    Missing,
}

/// What a branch asks.
pub(crate) enum Test {
    /// Whether the operand is True.
    Is(Temp),
    /// Whether the comparison holds, which calls no function to tell.
    Compare(Compare),
    Match(Box<Pattern>),
    /// Whether the search that wrote this cell, or left it empty, found
    /// something.
    Found(Temp),
}

/// A search whose answer the end of its block asks for and nothing else
/// reads but for what was found. Its cell has that, or nothing, so no Option
/// is made.
pub(crate) struct Search {
    pub(crate) finds: Finds,
    pub(crate) args: Box<[Temp]>,
}

impl Search {
    /// Runs it for the cell `dst`. It is a function of its own so that the
    /// step loop has no more to keep in registers.
    #[inline(never)]
    pub(crate) fn run(&self, temps: &mut Temps<'_>, dst: Temp) -> Result<(), Halt> {
        let found = match self.finds {
            Finds::Reads(reads) => {
                let found = read_with(reads, &self.args, |&arg| temps.get(arg));
                self.args.iter().for_each(|&arg| temps.end(arg));
                found
            }
            Finds::Takes(takes) => takes(temps.all(&self.args)?),
        };
        temps.hold(dst, found?)
    }
}

/// Where an operand stands.
pub(crate) enum Operand {
    Constant(usize),
    Cell(usize),
    /// A cell that nothing reads after this.
    Last(usize),
    /// A field of a record that another operand names, by its place among
    /// [`Code::fields`].
    Field(usize),
}

const CONSTANT: u32 = 1 << 31;
const LAST: u32 = 1 << 30;

/// An operand no frame has, for a temporary the image does not declare.
pub(crate) const NOWHERE: Temp = Temp(LAST - 1);

impl Operand {
    #[inline(always)]
    pub(crate) fn of(temp: Temp) -> Operand {
        let at = (temp.0 & !(CONSTANT | LAST)) as usize;
        match (temp.0 & CONSTANT != 0, temp.0 & LAST != 0) {
            (false, false) => Operand::Cell(at),
            (false, true) => Operand::Last(at),
            (true, false) => Operand::Constant(at),
            (true, true) => Operand::Field(at),
        }
    }

    pub(crate) fn constant(at: usize) -> Temp {
        Temp(at as u32 | CONSTANT)
    }

    pub(crate) fn field(at: usize) -> Temp {
        Temp(at as u32 | CONSTANT | LAST)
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
    /// The cells that hold something to free when it replaces the frame
    /// (`ends.rs`).
    pub(crate) frees: Box<[u32]>,
    /// What it does when it is a function's own call of itself, and replaces
    /// the frame.
    pub(crate) again: Option<Again>,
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
    Search(Box<Search>),
    Defer(Box<Deferring>),
    /// Ends the scope of the `defer` of this number. The call returns the
    /// operand there, if it is one.
    RunDefer(i64, Temp),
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
        let marks = program.all_marks();
        let block = |(b, block): (usize, &Block)| {
            let region = func.region_of(BlockId(b as u32));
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
                    Some(marks) => debug::marked(program, marks, id, BlockId(b as u32), steps),
                    None => steps.collect(),
                },
                exit: match block.term.as_ref() {
                    Some(Term::Jump(jump)) => Exit::Jump(jump.target),
                    Some(Term::Branch(b)) => Exit::Branch(Test::Is(b.cond), b.if_true, b.if_false),
                    Some(Term::Return(ret)) => {
                        let value = ret.has_val.then_some(ret.val);
                        match region {
                            Some(_) => Exit::Yields(value, ret.ctl, Box::default()),
                            None => Exit::Return(value, ret.ctl, Box::default()),
                        }
                    }
                    None => Exit::Missing,
                },
                len: block.instrs.len() as u32,
            }
        };
        let mut blocks: Vec<Steps> = func.blocks.iter().enumerate().map(block).collect();
        if marks.is_none() && program.profile.is_none() && program.kept.is_none() {
            search_in_place(program, &mut blocks, func.types.len());
        }
        let types = func.types.iter();
        let types = types.map(|&ty| (only_value(program, ty), is_scalar(program, ty)));
        let params: Vec<Temp> = func.params.iter().map(|p| p.temp).collect();
        let given = func
            .regions
            .iter()
            .flat_map(|x| x.params.to_vec())
            .collect();
        let whole = marks.is_some();
        let mut folding = Folding::new(types.collect(), &params, given, blocks, whole);
        let mut seen = Vec::new();
        if marks.is_some() {
            seen.extend((0..folding.temps()).map(|temp| folding.operand(Temp(temp as u32))));
        }
        let regions = func.regions.iter();
        let regions = regions.map(|x| Inlined::new(x, |temp| folding.operand(temp)));
        let regions = regions.collect();
        let mut code = folding.fold();
        code.regions = regions;
        let flow = Flow::new(func, &mut code);
        code.boot = program.is_boot(id);
        code.outside = func.pos.stdlib || is_answered(program, func);
        if marks.is_some() {
            live::mark(program, &mut code, &flow, true);
            debug::keep(program, func, &mut code, seen);
            ends::settle(&mut code, &flow);
            return Ok(code);
        }
        let faults = func.blocks.iter().any(|block| block.fault.is_some());
        if !faults && !program.copies {
            let needed = live::mark(program, &mut code, &flow, false);
            code.reads_unwritten = needed.into_iter().any(|cell| cell > code.params);
            code.blocks.iter_mut().for_each(Steps::ask_at_the_end);
            fields::settle(&mut code, id);
            ends::settle(&mut code, &flow);
            code.settle_loops(id);
        } else {
            ends::settle(&mut code, &flow);
        }
        Ok(code)
    }

    /// Settles what each call moves by which the function `id`, this one,
    /// starts again. A region's call of it starts another.
    fn settle_loops(&mut self, id: FuncId) {
        let regions = &self.regions;
        let blocks = self.blocks.iter_mut().zip(0..);
        let own = blocks.filter(|(_, at)| !regions.iter().any(|x| x.holds(*at)));
        for step in own.flat_map(|(block, _)| &mut block.steps) {
            let Link::Call(calling) = &mut step.link else {
                continue;
            };
            let itself = matches!(calling.target, Target::Direct(func) if func == id);
            let fits = calling.call.args.len() == self.params;
            if itself && calling.tail && fits && !self.reads_unwritten {
                let again = Again::new(&calling.call.args, &calling.frees);
                calling.again = Some(again);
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

/// Makes a [`Search`] of each call that looks for something, when the end of
/// its block asks whether it found any and what else reads its answer reads
/// only that. `must Vector.get(v, i)` is one.
fn search_in_place(program: &Program, blocks: &mut [Steps], temps: usize) {
    // The answer of the call that a block's end asks about.
    let asked = |block: &Steps| {
        let Exit::Branch(Test::Is(holds), ..) = &block.exit else {
            return None;
        };
        let [.., call, question] = &block.steps[..] else {
            return None;
        };
        let (Link::Call(calling), Link::Match(m)) = (&call.link, &question.link) else {
            return None;
        };
        let m = &m.question;
        let same = question.dst == *holds && m.subj == call.dst;
        let some = m.kind == MatchKind::Variant
            && **program.str(m.text) == *"Some"
            && m.sym.is_some_and(|sym| **program.symbol(sym) == *OPTION);
        let native = matches!(calling.target, Target::Native(_));
        let name = program.symbol(calling.call.callee.filter(|_| native && same && some)?);
        Some((call.dst, *holds, intrinsics::finds(name)?))
    };
    let mut asked: Vec<_> = blocks.iter().map(asked).collect();
    if asked.iter().all(Option::is_none) {
        return;
    }
    let payload_of = |link: &Link| match link {
        Link::Proj(reading, _) => {
            let proj = &reading.proj;
            let whole = proj.idx == 0 && program.str(proj.field).is_empty();
            (whole && proj.kind == ProjKind::Payload).then_some(proj.subj)
        }
        _ => None,
    };
    // How often each temporary is written, and read but for what was found.
    let (mut writes, mut reads) = (vec![0; temps], vec![0; temps]);
    let count = |of: &mut Vec<usize>, temp: Temp| {
        if let Some(count) = of.get_mut(temp.0 as usize) {
            *count += 1;
        }
    };
    for block in &mut *blocks {
        for step in &mut block.steps {
            count(&mut writes, step.dst);
            if payload_of(&step.link).is_none() {
                step.link.operands(&mut |temp| count(&mut reads, *temp));
            }
        }
        block.exit.operands(&mut |temp| count(&mut reads, *temp));
    }
    let once = |of: &[usize], temp: Temp| of.get(temp.0 as usize) == Some(&1);
    for (block, asked) in blocks.iter_mut().zip(&mut asked) {
        let once = |temp| once(&writes, temp) && once(&reads, temp);
        *asked = asked.take_if(|(answer, holds, _)| once(*answer) && once(*holds));
        let (Some((answer, _, finds)), Exit::Branch(test, ..)) = (asked, &mut block.exit) else {
            continue;
        };
        block.steps.pop();
        if let Some(step) = block.steps.last_mut() {
            if let Link::Call(calling) = &step.link {
                let args = calling.call.args.to_vec().into();
                let finds = *finds;
                step.link = Link::Search(Box::new(Search { finds, args }));
                *test = Test::Found(*answer);
            }
        }
    }
    let found = |temp| asked.iter().flatten().any(|(answer, ..)| *answer == temp);
    for step in blocks.iter_mut().flat_map(|block| &mut block.steps) {
        if let Some(answer) = payload_of(&step.link).filter(|&temp| found(temp)) {
            step.link = Link::Move(answer);
        }
    }
}

impl Exit {
    /// Gives `see` the operands that the end of the block reads.
    pub(crate) fn operands(&mut self, see: &mut impl FnMut(&mut Temp)) {
        match self {
            Exit::Branch(Test::Is(cond) | Test::Found(cond), _, _) => see(cond),
            Exit::Branch(Test::Compare(c), _, _) => compared(c, see),
            Exit::Branch(Test::Match(m), _, _) => matched(&mut m.question, see),
            Exit::Return(Some(value), ..) | Exit::Yields(Some(value), ..) => see(value),
            Exit::Return(None, ..) | Exit::Yields(None, ..) | Exit::Jump(_) | Exit::Missing => {}
        }
    }

    pub(crate) fn targets(&mut self) -> impl Iterator<Item = &mut BlockId> {
        let (first, second) = match self {
            Exit::Jump(to) => (Some(to), None),
            Exit::Branch(_, yes, no) => (Some(yes), Some(no)),
            Exit::Return(..) | Exit::Yields(..) | Exit::Missing => (None, None),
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

    /// Whether the function may end at it with an answer, as a `try` does.
    pub(crate) fn may_leave(&self) -> bool {
        matches!(self, Link::Try(_) | Link::Assert(_) | Link::Subtests(_))
    }

    /// Whether running it takes each operand out of a cell that nothing reads
    /// after. One that does not only looks at some of them, and what it looked
    /// at stays in its cell.
    pub(crate) fn takes(&self) -> bool {
        match self {
            Link::Move(_)
            | Link::Proj(..)
            | Link::Make(_)
            | Link::Function(_)
            | Link::Call(_)
            | Link::Search(_)
            | Link::Defer(_)
            | Link::Iter(_)
            | Link::Replace(..) => true,
            Link::Value(_)
            | Link::Arith(..)
            | Link::Compare(_)
            | Link::Not(_)
            | Link::Concat(_)
            | Link::Match(_)
            | Link::Keeping(_)
            | Link::RunDefer(..)
            | Link::CtlRead(..)
            | Link::Render(..)
            | Link::Binding(..)
            | Link::AppField(_)
            | Link::Save
            | Link::Restore(_)
            | Link::Embedded(_)
            | Link::Try(_)
            | Link::Record(_)
            | Link::Assert(_)
            | Link::Subtests(_)
            | Link::NoMatch
            | Link::Todo(_)
            | Link::Unreachable(_)
            | Link::Stop(_)
            | Link::Mark(_)
            | Link::Keep(_)
            | Link::Tap(_)
            | Link::Leaves(_) => false,
        }
    }

    /// The record that it takes a field out of.
    pub(crate) fn takes_part_of(&self) -> Option<Temp> {
        match self {
            Link::Proj(reading, true) => Some(reading.proj.subj),
            _ => None,
        }
    }

    /// The record that it reads a field of and leaves as it is, when the
    /// record's static type settles which field that is.
    pub(crate) fn reads_field_of(&self) -> Option<Temp> {
        match self {
            Link::Proj(reading, false) if reading.is_settled() => {
                let subject = reading.proj.subj;
                let stays = !matches!(Operand::of(subject), Operand::Last(_));
                stays.then_some(subject)
            }
            _ => None,
        }
    }

    /// What it makes a tuple of.
    pub(crate) fn slots(&self) -> Option<&[Temp]> {
        match self {
            Link::Make(plan) => match &**plan {
                Plan::Record { shape, fields } if shape.desc().kind == RecordKind::Tuple => {
                    Some(fields)
                }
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
            | Link::RunDefer(_, src)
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
            Link::Search(search) => search.args.iter_mut().for_each(see),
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

/// The value of a type that has one.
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
        Instr::FuncValue(function) => {
            let mut regions = func.regions.iter();
            match regions.position(|region| region.func == function.body) {
                Some(at) => {
                    let arity = func.regions[at].params.len();
                    Link::Value(function::region(function.body, at, arity))
                }
                None if program.image[function.body].blocks.is_empty() => {
                    return Err(Halt::malformed("a region's value outside its function"))
                }
                None => Link::Function(Box::new(function.clone())),
            }
        }
        Instr::Call(call) => Link::Call(Box::new(Calling {
            target: target(program, call)?,
            call: call.clone(),
            tail: tail(call),
            frees: Box::default(),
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
                target: target(program, &defer.call)?,
                call: defer.call.clone(),
                tail: false,
                frees: Box::default(),
                again: None,
            },
        })),
        Instr::RunDefer(run) => Link::RunDefer(run.id, run.val),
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
    marker.ok_or_else(|| Halt::malformed("a marker with fields"))
}

fn target(program: &Program, call: &Call) -> Result<Target, Halt> {
    let sym = match (call.form, call.callee) {
        (CalleeForm::Indirect, _) => return Ok(Target::Indirect),
        (_, None) => return Err(Halt::malformed("a call of nothing")),
        (_, Some(sym)) => sym,
    };
    if call.crosses {
        let name = program.symbol(sym);
        let kept = program.kept.as_ref().and_then(|x| x.answers(name));
        let native = match kept.or_else(|| program.answers.get(&**name).cloned()) {
            Some(native) => native,
            None => intrinsics::find(name)?,
        };
        return Ok(Target::Native(
            match (program.all_marks(), &program.profile) {
                (Some(_), _) => debug::recorded(name, native),
                (None, Some(_)) => profile::measured(name, native),
                (None, None) => native,
            },
        ));
    }
    match call.form {
        CalleeForm::Direct => program.resolve(sym).map(Target::Direct),
        _ => Ok(Target::Dispatched),
    }
}

/// Whether `func` is what calls a `host fn` of the program's own that its host
/// answers.
fn is_answered(program: &Program, func: &Func) -> bool {
    let mut instrs = func.blocks.iter().flat_map(|x| &*x.instrs);
    !program.answers.is_empty()
        && instrs.any(|x| match x {
            Instr::Call(call) if call.crosses => {
                let name = call.callee.map(|sym| &**program.symbol(sym));
                name.is_some_and(|x| program.answers.contains_key(x))
            }
            _ => false,
        })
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

/// A `Type<T>`: which type it names.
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
        RefKind::AppField => Ok(Link::AppField(app_field(program, r.sym))),
        RefKind::Scope => Ok(Link::Save),
        RefKind::TypeWitness => {
            let witness = Handle::new(Shared::new(Witness::of(program.symbol(r.sym))));
            Ok(Link::Value(Value::Handle(witness)))
        }
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{MakeKind, ProjKind, Temp};

    use crate::testing::{operands, Build};

    #[test]
    fn a_search_makes_no_option_when_only_what_it_found_is_read() {
        let mut b = Build::new();
        let [found, kept] = ["found", "kept"].map(|name| b.symbol(name));
        let [found, kept] = [(found, false), (kept, true)].map(|(name, reads_whole)| {
            b.func(name, 2, false, |f| {
                let answer = f.intrinsic("Vector.get", &[Temp(1), Temp(2)]);
                let is_some = f.is_some(answer);
                let none = f.branch(is_some);
                let item = f.proj(ProjKind::Payload, answer, "Some", 0);
                f.ret(item);
                f.otherwise(none);
                match reads_whole {
                    true => f.ret(answer),
                    false => f.unit(),
                }
            })
        });
        let program = b.program();
        assert_eq!(operands(&program, found)[..2], ["1! 2! 3 3", "3!"]);
        assert_eq!(operands(&program, kept)[..2], ["1! 2! 3 3 0", "3! 5 5!"]);
    }

    #[test]
    fn a_search_that_finds_nothing_leaves_its_cell_empty() {
        let b = Build::new();
        let printed = b.printed(|f| {
            let seven = f.int(7);
            let items = f.collection(MakeKind::Vector, &[seven]);
            for at in [0, 1] {
                let at = f.int(at);
                let answer = f.intrinsic("Vector.get", &[items, at]);
                let is_some = f.is_some(answer);
                let none = f.branch(is_some);
                let item = f.proj(ProjKind::Payload, answer, "Some", 0);
                let one = f.int(1);
                let next = f.arith(nomi_image::ArithOp::Add, item, one);
                let text = f.display(next, &[]);
                f.intrinsic("io.print", &[text]);
                let after = f.again();
                f.otherwise(none);
                let text = f.text("nothing");
                f.intrinsic("io.print", &[text]);
                f.jump(after);
                f.otherwise(after);
            }
        });
        assert_eq!(printed, "8\nnothing\n");
    }
}
