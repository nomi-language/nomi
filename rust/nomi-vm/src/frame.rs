//! The frame stack. Everything a call in progress holds is here, so a part of
//! it may be put aside between any two steps and taken up again.
//!
//! That is how a walk stops at each element. A user type's `each_while?`
//! pushes its elements into a function, and the iteration that drives it
//! takes them one at a time. So the walk's frames are a [`Segment`] of their
//! own on top of the driving operation's, and a call of its `yield` takes the
//! segment off, whole, and hands it to that operation with the element.

use nomi_image::{FuncId, Pos, Temp};
use nomi_rt::{Halt, List, Record, Value, Vector};

use crate::assertion::{Trace, Verdict};
use crate::intrinsics::Intrinsic;
use crate::link::{Code, Operand};
use crate::make::wrong_kind;
use crate::native::Native;
use crate::scope::{Callee, Scope};

/// Tells the walks of one run apart.
pub(crate) type WalkId = u64;

#[derive(Default)]
pub(crate) struct Stack {
    /// The innermost segment, whose last frame is the one that runs.
    top: Segment,
    /// The segments below it, the outermost first.
    below: Vec<Segment>,
}

/// The frames of one walk, or those outside every walk.
#[derive(Default)]
struct Segment {
    /// The walk, or `None` for the outermost segment.
    walk: Option<WalkId>,
    /// Nothing wants the walk's next element, so its `yield` answers False.
    stopped: bool,
    /// A halt that is not the walk's own is leaving through the frames that
    /// wait for its `yield`.
    crossed: bool,
    frames: Vec<Frame>,
    /// Every Nomi frame's cells, the innermost frame's last. The arguments of
    /// a call that is to start stand after them, where its parameters' cells
    /// will be.
    cells: Vec<Option<Value>>,
}

/// A walk that gave an element and waits to hear whether to go on. Its own
/// segment is the first, and after it come those of the walks in progress
/// above it.
pub(crate) struct Paused(Vec<Segment>);

pub(crate) enum Frame {
    Nomi(Activation),
    /// A native operation waiting for the function above it to answer.
    Native(Box<dyn Native>),
}

/// One Nomi call in progress. It stands at the step it runs next, or at the
/// call whose answer it waits for.
pub(crate) struct Activation {
    pub(crate) func: FuncId,
    pub(crate) block: u32,
    pub(crate) index: u32,
    /// How many Nomi calls are in progress, this one counted.
    pub(crate) depth: u32,
    /// The line of the program's own call that a tail call from it into the
    /// standard library left no frame for. A fault that never leaves the
    /// library is placed there.
    pub(crate) entry_line: Option<i32>,
    /// The call is over but for what it deferred. `rest` says how it ends.
    pub(crate) leaving: bool,
    /// It is a test's body, or a row's of a `subtests` statement.
    pub(crate) test: bool,
    pub(crate) scope: Scope,
    /// What few calls hold.
    rest: Option<Box<Rest>>,
    /// Where its cells start.
    base: usize,
}

/// What a call holds that defers another or asserts.
#[derive(Default)]
pub(crate) struct Rest {
    /// What to call before it ends, the first to call last.
    pub(crate) deferred: Vec<Deferred>,
    /// The deferred call that ran last, and whether it is the end of a
    /// `concurrent` block.
    pub(crate) cleaning: (Pos, bool),
    /// It runs because the task was canceled, which does not stop it.
    pub(crate) shielded: bool,
    /// How a call that is leaving ends.
    pub(crate) end: Option<End>,
    /// What was observed for the next assertion's report.
    pub(crate) trace: Trace,
}

impl Activation {
    pub(crate) fn rest(&mut self) -> &mut Rest {
        self.rest.get_or_insert_default()
    }

    /// The deferred calls that are still to run.
    pub(crate) fn defers(&self) -> bool {
        let rest = self.rest.as_ref();
        rest.is_some_and(|rest| !rest.deferred.is_empty())
    }

    /// Whether the cancel of the task does not stop what it runs.
    pub(crate) fn shielded(&self) -> bool {
        self.scope.shielded || self.rest.as_ref().is_some_and(|rest| rest.shielded)
    }

    /// How it ends, once it is leaving.
    pub(crate) fn end(&self) -> Option<&End> {
        self.rest.as_ref()?.end.as_ref()
    }

    /// The scope a call made from it is made from.
    pub(crate) fn caller(&self) -> Scope {
        self.scope.clone().shielded_when(self.shielded())
    }
}

/// How a call ends.
pub(crate) enum End {
    Return(Value),
    /// With a fault, or because its task was canceled.
    Failed(Halt),
    /// Another call takes its place. Its arguments stand on the cells, from
    /// here on.
    Tail(Callee, usize),
    /// A test's body does not get to its end.
    Verdict(Verdict),
}

/// The start of a function whose arguments stand on the cells.
pub(crate) struct Entry {
    pub(crate) func: FuncId,
    /// Where its cells start.
    pub(crate) base: usize,
    pub(crate) depth: u32,
    pub(crate) entry_line: Option<i32>,
    pub(crate) test: bool,
}

/// A call whose operands are read.
pub(crate) enum Ready {
    Nomi(Callee, Vec<Value>),
    /// One the engine answers itself.
    Native(Intrinsic, Pos, Vec<Value>),
}

/// A call a `defer` registered (internal/vm/defer.go).
pub(crate) struct Deferred {
    pub(crate) id: i64,
    pub(crate) pos: Pos,
    /// It ends a `concurrent` block, whose failure is a task's.
    pub(crate) block: bool,
    /// It runs only when the function ends in an error.
    pub(crate) on_error: bool,
    pub(crate) call: Ready,
}

impl Stack {
    /// The innermost frame.
    pub(crate) fn top(&mut self) -> Option<&mut Frame> {
        self.top.frames.last_mut()
    }

    /// The segments, the innermost first.
    fn segments(&self) -> impl Iterator<Item = &Segment> {
        std::iter::once(&self.top).chain(self.below.iter().rev())
    }

    /// The innermost frame, when it is a Nomi call's.
    pub(crate) fn nomi(&mut self) -> Option<&mut Activation> {
        match self.top() {
            Some(Frame::Nomi(at)) => Some(at),
            _ => None,
        }
    }

    /// The innermost Nomi call, which a native operation above it serves.
    pub(crate) fn caller(&mut self) -> Option<&mut Activation> {
        let below = self.below.iter_mut().rev();
        let segments = std::iter::once(&mut self.top).chain(below);
        let mut frames = segments.flat_map(|s| s.frames.iter_mut().rev());
        frames.find_map(|frame| match frame {
            Frame::Nomi(at) => Some(at),
            Frame::Native(_) => None,
        })
    }

    /// The innermost frame, when it is a Nomi call's, and its cells.
    #[inline(always)]
    pub(crate) fn running(&mut self) -> Option<(&mut Activation, &mut [Option<Value>])> {
        let Segment { frames, cells, .. } = &mut self.top;
        match frames.last_mut() {
            Some(Frame::Nomi(at)) => {
                let cells = &mut cells[at.base..];
                Some((at, cells))
            }
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.segments().map(|s| s.frames.len()).sum()
    }

    /// Starts a walk: the next frames are its own, and so are the cells from
    /// `base` on.
    pub(crate) fn walk(&mut self, walk: WalkId, base: usize) {
        let mut segment = Segment::default();
        segment.walk = Some(walk);
        segment.cells = self.top.cells.split_off(base);
        self.below.push(std::mem::replace(&mut self.top, segment));
    }

    /// Takes a walk in progress off the stack, or answers `None` when it is
    /// stopped.
    pub(crate) fn pause(&mut self, walk: WalkId) -> Result<Option<Paused>, Halt> {
        let above = self.segments().position(|s| s.walk == Some(walk));
        let above = above.ok_or_else(|| Halt::unsupported("a yield outside its walk"))?;
        let mut walk = self.below.split_off(self.below.len() - above);
        if walk.first().unwrap_or(&self.top).stopped {
            self.below.append(&mut walk);
            return Ok(None);
        }
        // The outermost segment is no walk's, so one is below this one.
        let below = self.below.pop().unwrap_or_default();
        walk.push(std::mem::replace(&mut self.top, below));
        Ok(Some(Paused(walk)))
    }

    /// Puts a walk back on the stack, to go on.
    pub(crate) fn resume(&mut self, paused: Paused) {
        for segment in paused.0 {
            self.below.push(std::mem::replace(&mut self.top, segment));
        }
    }

    /// Whether the fault that is leaving is crossing the innermost frame.
    pub(crate) fn crossed(&self) -> bool {
        self.top.crossed
    }

    /// The fault that crosses the innermost segment is its own from here on.
    pub(crate) fn uncross(&mut self) {
        self.top.crossed = false;
    }

    /// Reads the operands of a call that the innermost frame makes, and puts
    /// them on the cells as its arguments. Answers where its cells start.
    pub(crate) fn pass(&mut self, constants: &[Value], operands: &[Temp]) -> Result<usize, Halt> {
        let base = self.open();
        for &operand in operands {
            let from = match self.top.frames.last() {
                Some(Frame::Nomi(at)) => at.base,
                _ => base,
            };
            let cells = &mut self.top.cells[from..];
            let argument = Temps { cells, constants }.take(operand)?;
            self.top.cells.push(Some(argument));
        }
        Ok(base)
    }

    /// Starts the cells of a call. Its arguments are put after them.
    pub(crate) fn open(&mut self) -> usize {
        let base = self.top.cells.len();
        self.top.cells.push(None);
        base
    }

    pub(crate) fn give(&mut self, arguments: impl IntoIterator<Item = Value>) {
        self.top.cells.extend(arguments.into_iter().map(Some));
    }

    /// The arguments of the call whose cells start at `base`.
    pub(crate) fn arguments(&mut self, base: usize) -> &mut [Option<Value>] {
        self.top.cells.get_mut(base + 1..).unwrap_or_default()
    }

    /// Takes them off the cells.
    pub(crate) fn take_arguments(&mut self, base: usize) -> Vec<Value> {
        let arguments = self.top.cells.drain(base..);
        arguments.skip(1).flatten().collect()
    }

    /// Takes the one argument there is off the cells, or Unit for none.
    pub(crate) fn argument(&mut self, base: usize) -> Value {
        let cells = &mut self.top.cells;
        let argument = (cells.len() > base + 1).then(|| cells.pop().flatten());
        cells.truncate(base);
        argument.flatten().unwrap_or_default()
    }

    /// Starts a call whose arguments stand on the cells.
    pub(crate) fn enter(&mut self, entry: Entry, code: &Code, scope: Scope) -> Result<(), Halt> {
        let base = entry.base;
        let given = self.arguments(base).len();
        if given != code.params {
            let taken = code.params;
            return Err(Halt::malformed(format!(
                "{given} arguments for a function of {taken} parameters"
            )));
        }
        self.top.cells.resize_with(base + code.cells, || None);
        self.top.frames.push(Frame::Nomi(Activation {
            func: entry.func,
            block: 0,
            index: 0,
            depth: entry.depth,
            entry_line: entry.entry_line,
            leaving: false,
            test: entry.test,
            scope,
            rest: None,
            base,
        }));
        Ok(())
    }

    /// Puts a native operation above the call it serves.
    pub(crate) fn wait(&mut self, op: Box<dyn Native>) {
        self.top.frames.push(Frame::Native(op));
    }

    /// Takes the innermost frame away for another call, whose cells start at
    /// `base`, to stand in its place. Answers where they start then.
    pub(crate) fn vacate(&mut self, base: usize) -> usize {
        match self.top.frames.pop() {
            Some(Frame::Nomi(at)) => {
                self.top.cells.drain(at.base..base);
                at.base
            }
            _ => base,
        }
    }

    /// Ends the innermost frame, and with the last of a walk's the walk.
    pub(crate) fn pop(&mut self) {
        if let Some(Frame::Nomi(at)) = self.top.frames.pop() {
            self.top.cells.truncate(at.base);
        }
        if self.top.frames.is_empty() {
            if let Some(below) = self.below.pop() {
                self.top = below;
            }
        }
    }
}

impl Paused {
    /// This walk, which is not to give another element.
    pub(crate) fn stopped(mut self) -> Paused {
        if let Some(walk) = self.0.first_mut() {
            walk.stopped = true;
        }
        self
    }

    /// This walk, for a fault that is not its own to leave through.
    pub(crate) fn crossed(mut self) -> Paused {
        if let Some(innermost) = self.0.last_mut() {
            innermost.crossed = true;
        }
        self
    }
}

/// Frees the walks that operations in this segment have paused, and those
/// paused inside them, one at a time. Left to itself Rust would free each
/// inside the call that frees the one that holds it.
impl Drop for Segment {
    fn drop(&mut self) {
        let mut pending = self.paused();
        while let Some(mut paused) = pending.pop() {
            for segment in &mut paused.0 {
                pending.append(&mut segment.paused());
            }
        }
    }
}

impl Segment {
    fn paused(&mut self) -> Vec<Paused> {
        let mut paused = Vec::new();
        for frame in &mut self.frames {
            if let Frame::Native(op) = frame {
                paused.append(&mut op.paused());
            }
        }
        paused
    }
}

/// One call's cells and its function's constants: what its operands name.
pub(crate) struct Temps<'a> {
    pub(crate) cells: &'a mut [Option<Value>],
    pub(crate) constants: &'a [Value],
}

fn unwritten() -> Halt {
    Halt::malformed("a temporary is read before it is written")
}

impl Temps<'_> {
    #[inline(always)]
    pub(crate) fn get(&self, operand: Temp) -> Result<&Value, Halt> {
        let value = match Operand::of(operand) {
            Operand::Constant(at) => self.constants.get(at),
            Operand::Cell(at) | Operand::Last(at) => self.cells.get(at).and_then(Option::as_ref),
        };
        value.ok_or_else(unwritten)
    }

    /// The operand as a value of its own: out of its cell when nothing reads
    /// that after, and else another reference to it.
    #[inline(always)]
    pub(crate) fn take(&mut self, operand: Temp) -> Result<Value, Halt> {
        match Operand::of(operand) {
            Operand::Last(at) => {
                let cell = self.cells.get_mut(at);
                cell.and_then(Option::take).ok_or_else(unwritten)
            }
            _ => self.get(operand).cloned(),
        }
    }

    /// A field of the record the operand is, moved out of the record at the
    /// record's last use when nothing else holds it.
    pub(crate) fn field(&mut self, operand: Temp, at: usize) -> Result<Value, Halt> {
        let field = match Operand::of(operand) {
            Operand::Last(_) => match self.take(operand)? {
                Value::Record(record) => record.into_field(at),
                _ => None,
            },
            _ => {
                let record = self.get(operand)?.as_record();
                record.and_then(|record| record.fields().get(at).cloned())
            }
        };
        field.ok_or_else(|| Halt::malformed("a field that a record does not have"))
    }

    /// A field of the record the operand is, which nothing reads there again:
    /// moved out of the record when nothing else holds it.
    pub(crate) fn take_field(&mut self, operand: Temp, at: usize) -> Result<Value, Halt> {
        if let Operand::Cell(cell) = Operand::of(operand) {
            if let Some(Some(Value::Record(record))) = self.cells.get_mut(cell) {
                if let Some(field) = Record::take(record, at) {
                    return Ok(field);
                }
            }
        }
        self.field(operand, at)
    }

    pub(crate) fn all(&mut self, operands: &[Temp]) -> Result<Vec<Value>, Halt> {
        operands.iter().map(|&t| self.take(t)).collect()
    }

    /// Writes a step's answer. `Temp::NONE` is one that nothing reads.
    #[inline(always)]
    pub(crate) fn write(&mut self, dst: Temp, value: Value) -> Result<(), Halt> {
        if dst == Temp::NONE {
            return Ok(());
        }
        match self.cells.get_mut(dst.0 as usize) {
            Some(cell) => {
                *cell = Some(value);
                Ok(())
            }
            None => Err(Halt::malformed("a temporary the function does not have")),
        }
    }

    pub(crate) fn list(&self, operand: Temp) -> Result<&List, Halt> {
        match self.get(operand)? {
            Value::List(xs) => Ok(xs),
            value => Err(wrong_kind(value, "List")),
        }
    }

    pub(crate) fn vector(&self, operand: Temp) -> Result<&Vector, Halt> {
        match self.get(operand)? {
            Value::Vector(xs) => Ok(xs),
            value => Err(wrong_kind(value, "Vector")),
        }
    }

    #[inline(always)]
    pub(crate) fn bool(&self, operand: Temp) -> Result<bool, Halt> {
        match self.get(operand)? {
            Value::Bool(b) => Ok(*b),
            value => Err(wrong_kind(value, "Bool")),
        }
    }
}
