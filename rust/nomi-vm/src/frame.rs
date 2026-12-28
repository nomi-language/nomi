//! The frame stack. Everything a call in progress holds is here, so a part of
//! it may be put aside between any two steps and taken up again.
//!
//! That is how a walk stops at each element. A user type's `each_while?`
//! pushes its elements into a function, and the iteration that drives it
//! takes them one at a time. So the walk's frames are a [`Segment`] of their
//! own on top of the driving operation's, and a call of its `yield` takes the
//! segment off, whole, and hands it to that operation with the element.

use nomi_image::{FuncId, Pos, Temp};
use nomi_rt::{Halt, List, Value, Vector};

use crate::assertion::{Trace, Verdict};
use crate::intrinsics::Intrinsic;
use crate::link::Code;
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
    /// What each Nomi frame holds beside its cells, the innermost frame's
    /// last.
    contexts: Vec<Context>,
    /// Every Nomi frame's cells, the innermost frame's last.
    cells: Vec<Option<Value>>,
}

/// A walk that gave an element and waits to hear whether to go on, with the
/// walks in progress above it.
pub(crate) struct Paused {
    walk: Segment,
    above: Vec<Segment>,
}

pub(crate) enum Frame {
    Nomi(Activation),
    /// A native operation waiting for the function above it to answer.
    Native(Box<dyn Native>),
}

/// One Nomi call in progress. It stands at the instruction it runs next, or
/// at the call whose answer it waits for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Activation {
    pub(crate) func: FuncId,
    pub(crate) block: usize,
    pub(crate) index: usize,
    /// How many Nomi calls are in progress, this one counted.
    pub(crate) depth: u32,
    /// The line of the program's own call that a tail call from it into the
    /// standard library left no frame for. A fault that never leaves the
    /// library is placed there.
    pub(crate) entry_line: Option<i32>,
    /// The call is over but for what it deferred. Its context says how it
    /// ends.
    pub(crate) leaving: bool,
    /// It is a test's body, or a row's of a `subtests` statement.
    pub(crate) test: bool,
    /// Where its cells start.
    base: usize,
    /// How many it has.
    temps: usize,
}

/// What one Nomi call holds beside its temporaries.
pub(crate) struct Context {
    pub(crate) scope: Scope,
    /// What to call before it ends, the first to call last.
    pub(crate) deferred: Vec<Deferred>,
    /// The deferred call that ran last, and whether it is the end of a
    /// `concurrent` block.
    pub(crate) cleaning: (Pos, bool),
    /// It runs because the task was canceled, which does not stop it.
    pub(crate) shielded: bool,
    /// How a call that is leaving ends.
    pub(crate) end: End,
    /// What was observed for the next assertion's report.
    pub(crate) trace: Trace,
}

/// How a call ends.
pub(crate) enum End {
    Return(Value),
    /// With a fault, or because its task was canceled.
    Failed(Halt),
    /// Another call takes its place.
    Tail(Callee, Vec<Value>),
    /// A test's body does not get to its end.
    Verdict(Verdict),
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

    /// The innermost Nomi call, which a native operation above it serves.
    pub(crate) fn activation(&self) -> Option<&Activation> {
        let mut frames = self.segments().flat_map(|s| s.frames.iter().rev());
        frames.find_map(|frame| match frame {
            Frame::Nomi(at) => Some(at),
            Frame::Native(_) => None,
        })
    }

    /// What that call holds.
    pub(crate) fn context(&mut self) -> Option<&mut Context> {
        let below = self.below.iter_mut().rev();
        let mut segments = std::iter::once(&mut self.top).chain(below);
        segments.find_map(|s| s.contexts.last_mut())
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.segments().map(|s| s.frames.len()).sum()
    }

    /// Starts a walk: the next frames are its own.
    pub(crate) fn walk(&mut self, walk: WalkId) {
        let mut segment = Segment::default();
        segment.walk = Some(walk);
        self.below.push(std::mem::replace(&mut self.top, segment));
    }

    /// Takes a walk in progress off the stack, or answers `None` when it is
    /// stopped.
    pub(crate) fn pause(&mut self, walk: WalkId) -> Result<Option<Paused>, Halt> {
        let Some(above) = self.segments().position(|s| s.walk == Some(walk)) else {
            return Err(Halt::unsupported("a yield outside its walk"));
        };
        let mut above = self.below.split_off(self.below.len() - above);
        let walk = (!above.is_empty()).then(|| above.remove(0));
        if walk.as_ref().unwrap_or(&self.top).stopped {
            self.below.extend(walk);
            self.below.append(&mut above);
            return Ok(None);
        }
        // The outermost segment is no walk's, so one is below this one.
        let below = self.below.pop().unwrap_or_default();
        let top = std::mem::replace(&mut self.top, below);
        Ok(Some(match walk {
            None => Paused { walk: top, above },
            Some(walk) => {
                above.push(top);
                Paused { walk, above }
            }
        }))
    }

    /// Puts a walk back on the stack, to go on.
    pub(crate) fn resume(&mut self, paused: Paused) {
        let Paused { walk, above } = paused;
        for segment in std::iter::once(walk).chain(above) {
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

    /// Starts a call, with its arguments in its parameters' cells.
    pub(crate) fn enter(
        &mut self,
        func: FuncId,
        code: &Code,
        args: Vec<Value>,
        depth: u32,
        entry_line: Option<i32>,
        scope: Scope,
    ) -> Result<(), Halt> {
        if args.len() != code.params.len() {
            let (given, taken) = (args.len(), code.params.len());
            return Err(Halt::malformed(format!(
                "{given} arguments for a function of {taken} parameters"
            )));
        }
        let at = Activation {
            func,
            block: 0,
            index: 0,
            depth,
            entry_line,
            leaving: false,
            test: false,
            base: self.top.cells.len(),
            temps: code.temps.len(),
        };
        self.top.cells.extend_from_slice(&code.temps);
        self.top.frames.push(Frame::Nomi(at));
        self.top.contexts.push(Context {
            scope,
            deferred: Vec::new(),
            cleaning: (Pos::default(), false),
            shielded: false,
            end: End::Return(Value::Unit),
            trace: Trace::default(),
        });
        for (&param, arg) in code.params.iter().zip(args) {
            self.write(&at, param, arg)?;
        }
        Ok(())
    }

    /// Puts a native operation above the call it serves.
    pub(crate) fn wait(&mut self, op: Box<dyn Native>) {
        self.top.frames.push(Frame::Native(op));
    }

    /// Takes the innermost frame away for another call to stand in its place.
    pub(crate) fn vacate(&mut self) {
        if let Some(Frame::Nomi(at)) = self.top.frames.pop() {
            self.top.cells.truncate(at.base);
            self.top.contexts.pop();
        }
    }

    /// Ends the innermost frame, and with the last of a walk's the walk.
    pub(crate) fn pop(&mut self) {
        self.vacate();
        if self.top.frames.is_empty() {
            if let Some(below) = self.below.pop() {
                self.top = below;
            }
        }
    }

    pub(crate) fn temps(&self, at: &Activation) -> Temps<'_> {
        Temps(&self.top.cells[at.base..at.base + at.temps])
    }

    /// Writes a temporary of `at`. `Temp::NONE` is an answer nothing reads.
    pub(crate) fn write(&mut self, at: &Activation, temp: Temp, value: Value) -> Result<(), Halt> {
        if temp == Temp::NONE {
            return Ok(());
        }
        let cells = &mut self.top.cells[at.base..at.base + at.temps];
        match cells.get_mut(temp.0 as usize) {
            Some(cell) => {
                *cell = Some(value);
                Ok(())
            }
            None => Err(Halt::malformed(format!("no temporary t{}", temp.0))),
        }
    }
}

impl Paused {
    /// This walk, which is not to give another element.
    pub(crate) fn stopped(mut self) -> Paused {
        self.walk.stopped = true;
        self
    }

    /// This walk, for a fault that is not its own to leave through.
    pub(crate) fn crossed(mut self) -> Paused {
        self.above.last_mut().unwrap_or(&mut self.walk).crossed = true;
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
            pending.append(&mut paused.walk.paused());
            for segment in &mut paused.above {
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

/// One call's temporaries, to read.
#[derive(Clone, Copy)]
pub(crate) struct Temps<'a>(&'a [Option<Value>]);

impl<'a> Temps<'a> {
    pub(crate) fn get(self, temp: Temp) -> Result<&'a Value, Halt> {
        let cell = self.0.get(temp.0 as usize).and_then(Option::as_ref);
        cell.ok_or_else(|| Halt::malformed(format!("t{} is read before it is written", temp.0)))
    }

    pub(crate) fn all(self, temps: &[Temp]) -> Result<Vec<Value>, Halt> {
        temps.iter().map(|&t| self.get(t).cloned()).collect()
    }

    pub(crate) fn list(self, temp: Temp) -> Result<&'a List, Halt> {
        let value = self.get(temp)?;
        let wrong = || Halt::malformed(format!("{value:?} where a List belongs"));
        value.as_list().ok_or_else(wrong)
    }

    pub(crate) fn vector(self, temp: Temp) -> Result<&'a Vector, Halt> {
        match self.get(temp)? {
            Value::Vector(xs) => Ok(xs),
            value => Err(Halt::malformed(format!("{value:?} where a Vector belongs"))),
        }
    }

    pub(crate) fn bool(self, temp: Temp) -> Result<bool, Halt> {
        let value = self.get(temp)?;
        let wrong = || Halt::malformed(format!("{value:?} where a Bool belongs"));
        value.as_bool().ok_or_else(wrong)
    }
}
