//! The frame stack. Everything a call in progress holds is here, so a part of
//! it may be put aside between any two steps and taken up again.
//!
//! That is how a walk stops at each element. A user type's `each_while?`
//! pushes its elements into a function, and the iteration that drives it
//! takes them one at a time. So the walk's frames are a [`Segment`] of their
//! own on top of the driving operation's, and a call of its `yield` takes the
//! segment off, whole, and hands it to that operation with the element.

use nomi_image::{FuncId, Pos, Temp};
use nomi_rt::{Halt, List, Record, Shared, Value, Values, Vector};

use crate::again::Again;
use crate::assertion::{Trace, Verdict};
use crate::intrinsics::Intrinsic;
use crate::link::{Code, Operand};
use crate::machine::fails;
use crate::make::wrong_kind;
use crate::native::Native;
use crate::parts::Projection;
use crate::program::Program;
use crate::region::Inlined;
use crate::scope::{Callee, Scope, Scopes};

/// One frame of a stack that a debugger looks at.
pub(crate) enum Seen<'a> {
    /// A call, its cells and its app fields.
    Nomi(&'a Activation, &'a [Option<Value>], Option<&'a Scope>),
    Native(&'a dyn Native),
    /// The frames before this were a paused walk's, down to where the last
    /// operation started it.
    Walk,
}

/// What is still to be seen of a stack.
enum Looks<'a> {
    Segment(&'a Segment),
    Frame(Seen<'a>),
    Op(&'a dyn Native),
}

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
    frames: Frames,
    /// What its calls have of the app fields. The first call of a segment
    /// has its own.
    scopes: Scopes,
    /// Every Nomi frame's cells, the innermost frame's last. The arguments of
    /// a call that is to start stand after them, where its parameters' cells
    /// will be.
    cells: Vec<Option<Value>>,
    /// How many of the cells are in use. Those after them hold nothing that
    /// has to be freed but an Int's digits, so a frame starts without a write
    /// to its cells and ends with a look at those that can hold more
    /// (`ends.rs`).
    used: usize,
}

/// Writes a cell.
#[inline(always)]
pub(crate) fn put(cell: &mut Option<Value>, value: Value) {
    if let Some(old) = cell.replace(value) {
        old.free();
    }
}

/// Frees what the cells hold.
#[inline(always)]
fn clear(cells: &mut [Option<Value>]) {
    for cell in cells {
        if matches!(cell, Some(value) if !value.is_plain()) {
            if let Some(value) = cell.take() {
                value.free();
            }
        }
    }
}

/// Frees what these of the cells hold.
#[inline(always)]
pub(crate) fn clear_at(cells: &mut [Option<Value>], at: &[u32]) {
    for &at in at {
        if let Some(cell) = cells.get_mut(at as usize) {
            clear(std::slice::from_mut(cell));
        }
    }
}

/// Whether the cells hold nothing that a frame must free when it ends.
fn is_left(cells: &[Option<Value>]) -> bool {
    let rests = |value: &Value| value.is_plain() || matches!(value, Value::Int(_));
    cells.iter().flatten().all(rests)
}

/// A walk that gave an element and waits to hear whether to go on. Its own
/// segment is the first, and after it come those of the walks in progress
/// above it.
pub(crate) struct Paused(Vec<Segment>);

/// Frames that stand on each other, the innermost last. A call's place stays
/// when it ends, so the next one writes its frame there, and neither moves a
/// frame.
#[derive(Default)]
struct Frames {
    /// Those past `used` are of calls that have ended, and hold nothing that
    /// has to be freed.
    places: Vec<Frame>,
    used: usize,
}

impl std::ops::Deref for Frames {
    type Target = [Frame];

    #[inline(always)]
    fn deref(&self) -> &[Frame] {
        &self.places[..self.used]
    }
}

impl std::ops::DerefMut for Frames {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [Frame] {
        &mut self.places[..self.used]
    }
}

impl Frames {
    #[inline(always)]
    fn push(&mut self, frame: Frame) {
        match self.places.get_mut(self.used) {
            // It holds nothing. Rust would call a function to find that out.
            Some(place) => {
                let ended = std::mem::replace(place, frame);
                debug_assert!(matches!(&ended, Frame::Nomi(at) if at.rest.is_none()));
                std::mem::forget(ended);
            }
            None => self.places.push(frame),
        }
        self.used += 1;
    }

    /// Ends the innermost frame. Answers whether it was a call that had its
    /// own app fields.
    #[inline(always)]
    fn end(&mut self) -> bool {
        let Some(Frame::Nomi(at)) = self.last_mut() else {
            // An operation, which is freed here with all it still holds.
            self.used = self.used.saturating_sub(1);
            self.places.truncate(self.used);
            return false;
        };
        let scoped = at.scoped;
        if let Some(rest) = at.rest.take() {
            drop(rest);
        }
        self.used -= 1;
        scoped
    }
}

pub(crate) enum Frame {
    Nomi(Activation),
    /// A native operation waiting for the function above it to answer.
    Native(Box<dyn Native>),
}

/// One Nomi call in progress. It stands at the step it runs next, or at the
/// call whose answer it waits for.
pub(crate) struct Activation {
    /// The function whose blocks it runs.
    pub(crate) func: FuncId,
    /// The region of those that it runs, when what was called is one. Its cells
    /// are then those of the call of `func` below it.
    pub(crate) region: Option<usize>,
    pub(crate) block: u32,
    pub(crate) index: u32,
    /// How many Nomi calls are in progress, this one counted.
    pub(crate) depth: u32,
    /// The program's own function that a tail call from it into the standard
    /// library left no frame for, and the line of that call. A fault that never
    /// leaves the library is placed there.
    pub(crate) entered: Option<(FuncId, i32)>,
    /// The call is over but for what it deferred. `rest` says how it ends.
    pub(crate) leaving: bool,
    /// It is a test's body, or a row's of a `subtests` statement.
    pub(crate) test: bool,
    /// A tail call left no frame for its caller.
    pub(crate) replaced: bool,
    /// It has come to its first statement, in a program that is debugged.
    pub(crate) begun: bool,
    /// It has app fields of its own, not its caller's.
    pub(crate) scoped: bool,
    /// It is part of a deferred call, so the cancel of its task does not stop
    /// it.
    shield: bool,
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
    /// A deferred call runs, which the cancel of the task does not stop.
    pub(crate) shielded: bool,
    /// How a call that is leaving ends.
    pub(crate) end: Option<End>,
    /// What was observed for the next assertion's report.
    pub(crate) trace: Trace,
}

impl Activation {
    /// The function that was called.
    pub(crate) fn called(&self, program: &Program) -> FuncId {
        let regions = &program.image[self.func].regions;
        let region = self.region.and_then(|at| regions.get(at));
        region.map_or(self.func, |region| region.func)
    }

    pub(crate) fn rest(&mut self) -> &mut Rest {
        self.rest.get_or_insert_default()
    }

    #[inline(always)]
    pub(crate) fn as_caller(&self) -> Caller {
        Caller {
            base: self.base,
            depth: self.depth,
            test: self.test,
            defers: self.defers(),
            shielded: self.shielded(),
        }
    }

    /// Whether it has deferred calls that are still to run.
    pub(crate) fn defers(&self) -> bool {
        let rest = self.rest.as_ref();
        rest.is_some_and(|rest| !rest.deferred.is_empty())
    }

    /// Whether it may start again in its own frame: it holds nothing but its
    /// cells, and no caller hears how it ends but by its answer.
    #[inline(always)]
    pub(crate) fn is_plain(&self) -> bool {
        self.rest.is_none() && !self.test
    }

    /// Whether the cancel of the task does not stop what it runs.
    pub(crate) fn shielded(&self) -> bool {
        self.shield || self.rest.as_ref().is_some_and(|rest| rest.shielded)
    }

    /// Ends the shield of the deferred call that ran last. Answers whether it
    /// had one: a cancel that came meanwhile stops the task now.
    pub(crate) fn unshield(&mut self) -> bool {
        std::mem::take(&mut self.rest().shielded)
    }

    /// How it ends, once it is leaving.
    pub(crate) fn end(&self) -> Option<&End> {
        self.rest.as_ref()?.end.as_ref()
    }

    /// Turns into a call that it makes last. Its cells and its app fields are
    /// the caller's to change.
    #[inline(always)]
    pub(crate) fn become_call(&mut self, func: FuncId, entered: Option<(FuncId, i32)>) {
        self.shield = self.shielded();
        self.func = func;
        self.region = None;
        self.block = 0;
        self.index = 0;
        self.entered = entered;
        self.leaving = false;
        self.replaced = true;
        self.begun = false;
        self.rest = None;
    }

    /// Goes back to the start of its function, its block `first`, for a
    /// debugger. Its cells and its app fields are the caller's to change.
    pub(crate) fn start_again(&mut self, first: u32) {
        self.block = first;
        self.index = 0;
        self.leaving = false;
        self.begun = false;
        self.rest = None;
    }

    /// The deferred call that ran last, and whether it ended a `concurrent`
    /// block.
    pub(crate) fn cleaning(&self) -> (Pos, bool) {
        let rest = self.rest.as_ref();
        rest.map_or_else(Default::default, |rest| rest.cleaning)
    }
}

/// What a call needs to know of the one that makes it, read once.
#[derive(Clone, Copy)]
pub(crate) struct Caller {
    /// Where its cells start.
    pub(crate) base: usize,
    pub(crate) depth: u32,
    pub(crate) test: bool,
    pub(crate) defers: bool,
    pub(crate) shielded: bool,
}

/// How a call ends.
pub(crate) enum End {
    Return(Value),
    /// With a fault, or because its task was canceled.
    Failed(Halt),
    /// A call of this function takes its place. The arguments stand on the
    /// cells, from here on.
    Tail(Function, usize),
    /// A test's body does not get to its end.
    Verdict(Verdict),
}

impl End {
    /// Whether the call ends in an error.
    pub(crate) fn fails(&self) -> bool {
        match self {
            End::Return(value) => fails(value),
            End::Failed(_) | End::Verdict(_) => true,
            End::Tail(..) => false,
        }
    }
}

/// A function of the program's that is called, and the app fields that the
/// function value it was called by kept, unless the call has those anyway.
pub(crate) struct Function {
    pub(crate) func: FuncId,
    pub(crate) kept: Option<Shared<Value>>,
}

impl Function {
    pub(crate) fn of(func: FuncId) -> Function {
        Function { func, kept: None }
    }
}

/// The start of a function whose arguments stand on the cells.
pub(crate) struct Entry {
    pub(crate) func: FuncId,
    /// The region of `func` that it is, and where the cells start of the call
    /// of `func` that it is in.
    pub(crate) region: Option<(usize, usize)>,
    /// Where the arguments stand, and its cells start when it is no region.
    pub(crate) base: usize,
    pub(crate) depth: u32,
    pub(crate) test: bool,
    pub(crate) shielded: bool,
}

/// A call whose operands are read.
pub(crate) enum Ready {
    Nomi(Callee, Vec<Value>),
    /// One the engine answers itself.
    Native(Intrinsic, Pos, Values),
}

/// A call a `defer` registered.
pub(crate) struct Deferred {
    pub(crate) id: i64,
    pub(crate) pos: Pos,
    /// It ends a `concurrent` block, whose failure is a task's.
    pub(crate) block: bool,
    /// It runs only when the function ends in an error.
    pub(crate) on_error: bool,
    pub(crate) call: Ready,
}

impl Deferred {
    /// Whether it runs at an end of its scope, or drops: `fails` says whether
    /// that is an end of the call in an error.
    pub(crate) fn runs(&self, fails: bool) -> bool {
        fails || !self.on_error
    }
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

    /// The innermost frame, when it is a Nomi call's, its cells and the scopes
    /// of which the last is its own or its caller's.
    #[inline(always)]
    pub(crate) fn running(
        &mut self,
    ) -> Option<(&mut Activation, &mut [Option<Value>], &mut Scopes)> {
        let Segment {
            frames,
            scopes,
            cells,
            used,
            ..
        } = &mut self.top;
        match frames.last_mut() {
            Some(Frame::Nomi(at)) => {
                let cells = &mut cells[at.base..*used];
                Some((at, cells, scopes))
            }
            _ => None,
        }
    }

    /// What the innermost Nomi call has of the app fields.
    pub(crate) fn scope(&self) -> Option<&Scope> {
        self.segments().find_map(|s| s.scopes.innermost())
    }

    /// The call that an operation on top of the stack serves, when nothing
    /// stands between them but other operations.
    pub(crate) fn served(&self) -> Option<&Activation> {
        self.top.frames.iter().rev().find_map(|frame| match frame {
            Frame::Nomi(at) => Some(at),
            Frame::Native(_) => None,
        })
    }

    /// Whether a call that starts now may have its caller's app fields: the
    /// caller stands in the same segment.
    #[inline(always)]
    pub(crate) fn has_scope(&self) -> bool {
        self.top.scopes.innermost().is_some()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.segments().map(|s| s.frames.len()).sum()
    }

    /// The frames as a debugger shows them, the innermost first. The walks an
    /// operation has paused stand below it: they gave it the elements that the
    /// function above it is called with.
    pub(crate) fn seen(&self) -> Vec<Seen<'_>> {
        let mut seen = Vec::new();
        let mut left: Vec<Looks<'_>> = self.below.iter().map(Looks::Segment).collect();
        left.push(Looks::Segment(&self.top));
        while let Some(next) = left.pop() {
            match next {
                Looks::Segment(segment) => {
                    let mut end = segment.used;
                    let mut scope = segment.scopes.by_call();
                    let mut frames = Vec::new();
                    for frame in segment.frames.iter().rev() {
                        frames.push(match frame {
                            Frame::Nomi(at) => {
                                let cells = segment.cells.get(at.base..end).unwrap_or_default();
                                // A region's are those of the call it is in.
                                if at.region.is_none() {
                                    end = at.base;
                                }
                                Looks::Frame(Seen::Nomi(at, cells, scope(at.scoped)))
                            }
                            Frame::Native(op) => Looks::Op(&**op),
                        });
                    }
                    left.extend(frames.into_iter().rev());
                }
                Looks::Frame(frame) => seen.push(frame),
                Looks::Op(op) => {
                    seen.push(Seen::Native(op));
                    for walk in op.walks() {
                        left.push(Looks::Frame(Seen::Walk));
                        left.extend(walk.0.iter().map(Looks::Segment));
                    }
                }
            }
        }
        seen
    }

    /// How many Nomi calls are in progress, those of paused walks counted.
    pub(crate) fn depth(&self) -> usize {
        let is_call = |seen: &&Seen<'_>| matches!(seen, Seen::Nomi(..));
        self.seen().iter().filter(is_call).count()
    }

    /// Whether they are at most so many, which most often the innermost
    /// denies at once.
    pub(crate) fn is_within(&self, most: usize) -> bool {
        let mut frames = self.segments().flat_map(|s| s.frames.iter().rev());
        let innermost = frames.find_map(|frame| match frame {
            Frame::Nomi(at) => Some(at.depth as usize),
            Frame::Native(_) => None,
        });
        innermost.is_none_or(|depth| depth <= most) && self.depth() <= most
    }

    /// Whether so many calls stand on top, with no operation between them.
    pub(crate) fn ends_in_calls(&self, count: usize) -> bool {
        let frames = &self.top.frames;
        let last = frames.len().checked_sub(count).map(|at| &frames[at..]);
        last.is_some_and(|last| last.iter().all(|f| matches!(f, Frame::Nomi(_))))
    }

    /// Starts a walk: the next frames are its own, and so are the cells from
    /// `base` on.
    pub(crate) fn walk(&mut self, walk: WalkId, base: usize) {
        let mut segment = Segment::default();
        segment.walk = Some(walk);
        let cells = &mut self.top.cells[base..self.top.used];
        segment.cells = cells.iter_mut().map(Option::take).collect();
        segment.used = segment.cells.len();
        self.top.used = base;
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

    /// The cells of the innermost Nomi call, which start at `base`.
    #[inline(always)]
    pub(crate) fn cells(&mut self, base: usize) -> &mut [Option<Value>] {
        &mut self.top.cells[base..self.top.used]
    }

    /// Reads the operands of a call that the innermost frame makes, whose
    /// cells start at `own`, and puts them on the cells as its arguments.
    /// Answers where its cells start.
    #[inline(always)]
    pub(crate) fn pass(
        &mut self,
        own: usize,
        code: &Code,
        operands: &[Temp],
    ) -> Result<usize, Halt> {
        let base = self.top.used;
        self.top.extend(1 + operands.len());
        let (below, arguments) = self.top.cells.split_at_mut(base + 1);
        let cells = &mut below[own..];
        let mut temps = code.temps(cells);
        for (cell, &operand) in arguments.iter_mut().zip(operands) {
            put(cell, temps.take(operand)?);
        }
        Ok(base)
    }

    /// Starts the cells of a call, with the arguments moved out of the list.
    /// Answers where they start.
    #[inline(always)]
    pub(crate) fn start(&mut self, arguments: &mut Vec<Value>) -> usize {
        let base = self.top.used;
        self.top.extend(1 + arguments.len());
        while let Some(argument) = arguments.pop() {
            put(&mut self.top.cells[base + 1 + arguments.len()], argument);
        }
        base
    }

    #[inline(always)]
    pub(crate) fn give(&mut self, arguments: impl IntoIterator<Item = Value>) {
        for argument in arguments {
            self.top.extend(1);
            put(&mut self.top.cells[self.top.used - 1], argument);
        }
    }

    /// The arguments of the call whose cells start at `base`.
    #[inline(always)]
    pub(crate) fn arguments(&mut self, base: usize) -> &mut [Option<Value>] {
        let Segment { cells, used, .. } = &mut self.top;
        cells.get_mut(base + 1..*used).unwrap_or_default()
    }

    /// Takes them off the cells.
    pub(crate) fn take_arguments(&mut self, base: usize) -> Vec<Value> {
        let arguments = self.arguments(base).iter_mut();
        let arguments = arguments.filter_map(Option::take).collect();
        self.top.used = base;
        arguments
    }

    /// Takes the one argument there is off the cells, or Unit for none.
    pub(crate) fn argument(&mut self, base: usize) -> Value {
        let arguments = self.arguments(base);
        let argument = arguments.last_mut().and_then(Option::take);
        clear(arguments);
        self.top.used = base;
        argument.unwrap_or_default()
    }

    /// Starts a call whose arguments stand on the cells. It has its caller's
    /// app fields without a scope of its own.
    #[inline(always)]
    pub(crate) fn enter(
        &mut self,
        entry: Entry,
        code: &Code,
        scope: Option<Scope>,
    ) -> Result<(), Halt> {
        let (base, block) = match entry.region {
            None => {
                self.top.start(entry.base, code)?;
                (entry.base, 0)
            }
            Some((region, own)) => {
                let region = code.regions.get(region);
                let region = region.ok_or_else(|| Halt::malformed("a region of no function"))?;
                self.top.hand(entry.base, own, region)?;
                (own, region.first.0)
            }
        };
        let scoped = self.top.scopes.add(scope);
        self.top.frames.push(Frame::Nomi(Activation {
            func: entry.func,
            region: entry.region.map(|(region, _)| region),
            block,
            index: 0,
            depth: entry.depth,
            entered: None,
            leaving: false,
            test: entry.test,
            replaced: false,
            begun: false,
            scoped,
            shield: entry.shielded,
            rest: None,
            base,
        }));
        Ok(())
    }

    /// Puts a native operation above the call it serves.
    pub(crate) fn wait(&mut self, op: Box<dyn Native>) {
        self.top.frames.push(Frame::Native(op));
    }

    /// Puts the cells of a call of `code`, which start at `base`, in the place
    /// of the innermost frame's, and frees what that one's hold: at most
    /// `frees` of them hold anything, when it is known. The cells of a
    /// `region` stay, since they are another call's.
    #[inline(always)]
    pub(crate) fn vacate(
        &mut self,
        base: usize,
        frees: Option<&[u32]>,
        region: Option<&Inlined>,
        code: &Code,
    ) -> Result<(), Halt> {
        let Some(Frame::Nomi(at)) = self.top.frames.last_mut() else {
            return Err(Halt::malformed("a call that nothing makes"));
        };
        let start = at.base;
        if let Some(region) = region {
            at.base = base;
            let cells = &mut self.top.cells[start..base];
            clear_at(cells, frees.unwrap_or(&region.cells));
            return self.top.start(base, code);
        }
        let Segment { cells, used, .. } = &mut self.top;
        let cells = &mut cells[start..*used];
        let moved = base - start;
        match frees {
            Some(frees) => clear_at(cells, frees),
            None => clear(&mut cells[..moved]),
        }
        debug_assert!(is_left(&cells[..moved]));
        for at in moved + 1..cells.len() {
            cells.swap(at - moved, at);
        }
        *used -= moved;
        self.top.start(start, code)
    }

    /// Ends the innermost frame as [`Stack::pop`] does. Its cells start at
    /// `base`, and only `frees` of them can hold something to free.
    #[inline(always)]
    pub(crate) fn leave(&mut self, base: usize, frees: &[u32]) {
        let cells = self.cells(base);
        clear_at(cells, frees);
        debug_assert!(is_left(cells));
        self.top.used = base;
        self.end();
    }

    /// The operation that called the region whose frame is the innermost, when
    /// that frame can be the next call's as well: it holds nothing of its own.
    #[inline(always)]
    pub(crate) fn caller_of_region(&mut self) -> Option<&mut dyn Native> {
        let [.., Frame::Native(op), Frame::Nomi(at)] = &mut *self.top.frames else {
            return None;
        };
        let holds = at.rest.is_some() || at.scoped || at.test;
        (!holds).then_some(&mut **op)
    }

    /// Has the innermost frame, which is a region's, start the region `next`
    /// of the same function with these arguments, as a call of it would.
    #[inline(always)]
    pub(crate) fn start_region(
        &mut self,
        next: usize,
        region: &Inlined,
        arguments: &mut Vec<Value>,
    ) -> Result<(), Halt> {
        let Some((at, cells, _)) = self.running() else {
            return Err(Halt::malformed("a region that nothing calls"));
        };
        region.give(cells, arguments.len(), || arguments.pop())?;
        at.region = Some(next);
        at.block = region.first.0;
        at.index = 0;
        at.begun = false;
        Ok(())
    }

    /// Ends the innermost frame, and with the last of a walk's the walk.
    pub(crate) fn pop(&mut self, program: &Program) {
        if let Some(Frame::Nomi(at)) = self.top.frames.last() {
            let cells = &mut self.top.cells[at.base..self.top.used];
            match at.region {
                None => {
                    clear(cells);
                    self.top.used = at.base;
                }
                Some(region) => {
                    let code = program.code(at.func).ok();
                    let region = code.and_then(|code| code.regions.get(region));
                    clear_at(cells, region.map_or(&[], |region| &region.cells));
                }
            }
        }
        self.end();
    }

    /// Takes away the innermost frame, whose cells are gone, and goes back to
    /// the segment below once the innermost has no frame.
    #[inline(always)]
    pub(crate) fn end(&mut self) {
        let scoped = self.top.frames.end();
        self.top.scopes.end(scoped);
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
    /// Takes so many more cells into use, which hold nothing that has to be
    /// freed.
    #[inline(always)]
    fn extend(&mut self, more: usize) {
        self.used += more;
        if self.used > self.cells.len() {
            self.grow();
        }
    }

    /// Takes the cells of a call of this function into use. They start at
    /// `base`, and its arguments stand on them.
    #[inline(always)]
    fn start(&mut self, base: usize, code: &Code) -> Result<(), Halt> {
        let given = self.used - base - 1;
        if given != code.params {
            let taken = code.params;
            return Err(Halt::malformed(format!(
                "{given} arguments for a function of {taken} parameters"
            )));
        }
        // The cells after the parameters'.
        let rest = self.used;
        self.extend(code.cells - given - 1);
        if code.reads_unwritten {
            for cell in &mut self.cells[rest..self.used] {
                *cell = None;
            }
        }
        Ok(())
    }

    /// Gives the arguments that stand on the cells from `base` on to these
    /// cells of the frame whose cells start at `own`.
    #[inline(always)]
    fn hand(&mut self, base: usize, own: usize, region: &Inlined) -> Result<(), Halt> {
        let (cells, arguments) = self.cells[own..self.used].split_at_mut(base + 1 - own);
        let mut left = arguments.iter_mut();
        region.give(cells, left.len(), || left.next_back()?.take())?;
        self.used = base;
        Ok(())
    }

    #[cold]
    fn grow(&mut self) {
        let room = self.used.next_power_of_two().max(64);
        self.cells.resize_with(room, || None);
    }

    fn paused(&mut self) -> Vec<Paused> {
        let mut paused = Vec::new();
        for frame in self.frames.iter_mut() {
            if let Frame::Native(op) = frame {
                paused.append(&mut op.paused());
            }
        }
        paused
    }
}

/// One call's cells, and its function's constants and the fields that it reads:
/// what its operands name.
pub(crate) struct Temps<'a> {
    cells: &'a mut [Option<Value>],
    constants: &'a [Value],
    fields: &'a [Projection],
}

impl Code {
    /// What its operands name in a call that has these cells.
    #[inline(always)]
    pub(crate) fn temps<'a>(&'a self, cells: &'a mut [Option<Value>]) -> Temps<'a> {
        Temps {
            cells,
            constants: &self.constants,
            fields: &self.fields,
        }
    }
}

pub(crate) fn unwritten() -> Halt {
    Halt::malformed("a temporary is read before it is written")
}

impl Temps<'_> {
    #[inline(always)]
    pub(crate) fn get(&self, operand: Temp) -> Result<&Value, Halt> {
        self.peek(operand).ok_or_else(unwritten)
    }

    /// The operand's value, or `None` for one that has none.
    #[inline(always)]
    pub(crate) fn peek(&self, operand: Temp) -> Option<&Value> {
        match Operand::of(operand) {
            Operand::Constant(at) => self.constants.get(at),
            Operand::Cell(at) | Operand::Last(at) => self.cells.get(at)?.as_ref(),
            Operand::Field(at) => self.part(at),
        }
    }

    /// A field where it stands, by its place among the function's.
    fn part(&self, at: usize) -> Option<&Value> {
        let reading = self.fields.get(at)?;
        reading.of(self.peek(reading.proj.subj)?)
    }

    /// Gives the parameters the values that the function calls itself with,
    /// and frees what its other cells hold.
    #[inline(always)]
    pub(crate) fn again(&mut self, again: &Again) -> Result<(), Halt> {
        for m in &again.moves {
            let value = self.take(m.from)?;
            if let Some(cell) = self.cells.get_mut(m.to as usize) {
                put(cell, value);
            }
        }
        clear_at(self.cells, &again.frees);
        Ok(())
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
            _ => self.get(operand).map(Value::another),
        }
    }

    /// Frees the operand's value when nothing reads its cell after the step
    /// that looked at it.
    #[inline(always)]
    pub(crate) fn end(&mut self, operand: Temp) {
        if let Operand::Last(at) = Operand::of(operand) {
            if let Some(value) = self.cells.get_mut(at).and_then(Option::take) {
                value.free();
            }
        }
    }

    /// The field at `at` of the record the operand is. When nothing else holds
    /// the record, it is moved out at the record's last use, and when it
    /// `takes` the field, which nothing reads there again.
    #[inline(always)]
    pub(crate) fn field(&mut self, operand: Temp, at: usize, takes: bool) -> Option<Value> {
        match Operand::of(operand) {
            Operand::Last(cell) => {
                let record = self.cells.get_mut(cell)?.take()?;
                return Record::into_field(record, at);
            }
            Operand::Cell(cell) if takes => {
                let record = self.cells.get_mut(cell)?.as_mut()?;
                if let Some(field) = Record::take(record, at) {
                    return Some(field);
                }
            }
            _ => {}
        }
        let record = self.peek(operand)?.as_record()?;
        record.fields().get(at).map(Value::another)
    }

    /// The element at `at` of the List the operand is. At the List's last use
    /// it is moved out when nothing else holds the List.
    #[inline(always)]
    pub(crate) fn elem(&mut self, operand: Temp, at: usize) -> Option<Value> {
        match Operand::of(operand) {
            Operand::Last(_) => self.skipped(operand, at)?.pop(),
            _ => self
                .peek(operand)?
                .as_list()?
                .skip(at)?
                .first()
                .map(Value::another),
        }
    }

    /// The List that the operand is, from position `from` on. At its last use
    /// the cells before that are freed.
    #[inline(always)]
    pub(crate) fn rest(&mut self, operand: Temp, from: usize) -> Option<Value> {
        let rest = match Operand::of(operand) {
            Operand::Last(_) => self.skipped(operand, from)?,
            _ => self.peek(operand)?.as_list()?.skip(from)?.clone(),
        };
        Some(Value::List(rest))
    }

    /// Takes the List out of the operand's cell, from position `n` on.
    #[inline(always)]
    fn skipped(&mut self, operand: Temp, n: usize) -> Option<List> {
        match self.take(operand).ok()? {
            Value::List(xs) => xs.into_skipped(n),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn all(&mut self, operands: &[Temp]) -> Result<Values, Halt> {
        Values::build(operands.len(), |at| self.take(operands[at]))
    }

    /// Writes a step's answer. `Temp::NONE` is one that nothing reads.
    #[inline(always)]
    pub(crate) fn write(&mut self, dst: Temp, value: Value) -> Result<(), Halt> {
        if dst == Temp::NONE {
            return Ok(());
        }
        match self.cells.get_mut(dst.0 as usize) {
            Some(cell) => {
                put(cell, value);
                Ok(())
            }
            None => Err(Halt::malformed("a temporary the function does not have")),
        }
    }

    /// Writes what a search found, or leaves the cell empty.
    pub(crate) fn hold(&mut self, dst: Temp, found: Option<Value>) -> Result<(), Halt> {
        match (found, self.cells.get_mut(dst.0 as usize)) {
            (Some(value), _) => self.write(dst, value),
            (None, Some(cell)) => {
                *cell = None;
                Ok(())
            }
            (None, None) => Err(Halt::malformed("a search that answers nothing")),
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
