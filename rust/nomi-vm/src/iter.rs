//! The `Iter` instruction (internal/vm/iter.go).
//!
//! A source or a stage answers a sequence and runs nothing. A terminal is a
//! native operation, [`Drive`]: it asks what the sequence says of itself
//! (`known.rs`), runs it (`pipeline.rs`) and makes its answer of the elements
//! (`terminal.rs`).

use nomi_image::{FuncId, Iter, IterDomain, IterOp};
use nomi_rt::{members, Elements, Fault, Halt, List, Seq, SeqKind, Shared, Step, Value, Values};

use crate::frame::{Paused, Temps};
use crate::known::{pipeline, Known};
use crate::native::{Answer, Cx, Native, Next};
use crate::pipeline::{Out, Pipeline};
use crate::program::Program;
use crate::scope::Callee;
use crate::sort::Sorting;
use crate::terminal::{Made, Terminal, Took};

/// What an operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    /// Sees a collection as a sequence, which its domain says how.
    View,
    /// Answers a sequence.
    Makes(SeqKind),
    /// Runs one. One that takes every element never ends when the sequence
    /// does not.
    TakesAll,
    /// Takes every element unless its function can break.
    TakesAllUnlessBroken,
    MayStop,
    /// Asks the sequence and runs nothing.
    Asks,
}

/// What a collection or a user's type is seen as a sequence by, which a program
/// has no name for.
pub(crate) const VIEW: &str = "(source view)";

/// Every operation, by the name a program calls it.
pub(crate) fn operation(op: IterOp) -> (&'static str, Does) {
    use Does::{Asks, Makes, MayStop, TakesAll, TakesAllUnlessBroken, View};
    match op {
        IterOp::View => (VIEW, View),
        IterOp::From => ("from", Makes(SeqKind::From)),
        IterOp::Repeat => ("repeat", Makes(SeqKind::Repeat)),
        IterOp::Iterate => ("iterate", Makes(SeqKind::Iterate)),
        IterOp::Graphemes => ("graphemes", Makes(SeqKind::Graphemes)),
        IterOp::Map => ("map", Makes(SeqKind::Map)),
        IterOp::Filter => ("filter", Makes(SeqKind::Filter)),
        IterOp::Take => ("take", Makes(SeqKind::Take)),
        IterOp::TakeWhile => ("take_while", Makes(SeqKind::TakeWhile)),
        IterOp::DropWhile => ("drop_while", Makes(SeqKind::DropWhile)),
        IterOp::Drop => ("drop", Makes(SeqKind::Drop)),
        IterOp::WithIndex => ("with_index", Makes(SeqKind::WithIndex)),
        IterOp::Cycle => ("cycle", Makes(SeqKind::Cycle)),
        IterOp::Concat => ("concat", Makes(SeqKind::Concat)),
        IterOp::Chunks => ("chunks", Makes(SeqKind::Chunks)),
        IterOp::Windows => ("windows", Makes(SeqKind::Windows)),
        IterOp::ChunkBy => ("chunk_by", Makes(SeqKind::ChunkBy)),
        IterOp::FlatMap | IterOp::FlatMapList => ("flat_map", Makes(SeqKind::FlatMap)),
        IterOp::Zip => ("zip", Makes(SeqKind::Zip)),
        IterOp::Scan => ("scan", Makes(SeqKind::Scan)),
        IterOp::ToList => ("to_list", TakesAll),
        IterOp::Count => ("count", TakesAll),
        IterOp::Last => ("last", TakesAll),
        IterOp::ToSet => ("to_set", TakesAll),
        IterOp::ToVector => ("to_vector", TakesAll),
        IterOp::ToMap => ("to_map", TakesAll),
        IterOp::GroupBy => ("group_by", TakesAll),
        IterOp::Reverse => ("reverse", TakesAll),
        IterOp::Join => ("join", TakesAll),
        IterOp::Partition => ("partition", TakesAll),
        IterOp::Sort => ("sort", TakesAll),
        IterOp::SortWith => ("sort_with", TakesAll),
        IterOp::SortBy => ("sort_by", TakesAll),
        IterOp::Each => ("each", TakesAllUnlessBroken),
        IterOp::Reduce => ("reduce", TakesAllUnlessBroken),
        IterOp::MapReduce => ("map_reduce", TakesAllUnlessBroken),
        IterOp::Empty => ("empty?", MayStop),
        IterOp::First => ("first", MayStop),
        IterOp::Get => ("get", MayStop),
        IterOp::Any => ("any_match?", MayStop),
        IterOp::All => ("all_match?", MayStop),
        IterOp::Find => ("find", MayStop),
        IterOp::EachWhile => ("each_while?", MayStop),
        IterOp::KnownCount => ("known_count", Asks),
        IterOp::Infinite => ("infinite?", Asks),
    }
}

/// How each domain is seen as a sequence, or `None` for one that is a
/// sequence or has none.
fn view(over: IterDomain) -> Option<SeqKind> {
    match over {
        IterDomain::Nothing | IterDomain::Seq => None,
        IterDomain::List | IterDomain::EmptyList | IterDomain::Vector => Some(SeqKind::Elements),
        IterDomain::Map => Some(SeqKind::Entries),
        IterDomain::Set => Some(SeqKind::Members),
        IterDomain::Bytes => Some(SeqKind::Octets),
        IterDomain::Range => Some(SeqKind::Range),
        IterDomain::IntRange => Some(SeqKind::IntRange),
        IterDomain::CodepointRange => Some(SeqKind::CodepointRange),
        IterDomain::UserImpl => Some(SeqKind::User),
    }
}

/// How many elements a List, a Vector, a Map or a Set has.
pub(crate) fn length(value: &Value) -> Option<usize> {
    match value {
        Value::Map(map) => Some(map.len()),
        Value::Record(set) => members(set).map(|items| items.len()),
        items => Elements::of(items).map(|items| items.len()),
    }
}

pub(crate) fn sequence(kind: SeqKind, signals: bool, operands: Values) -> Value {
    Value::Seq(Shared::new(Seq {
        kind,
        signals,
        operands,
    }))
}

/// Runs one instruction of the function `caller`.
pub(crate) fn run(
    cx: &mut Cx<'_>,
    n: &Iter,
    temps: &mut Temps<'_>,
    caller: FuncId,
) -> Result<Answer, Halt> {
    let mut operands = temps.all(&n.args)?;
    let (_, does) = operation(n.op);
    let malformed = || Halt::malformed(format!("iter {:?} over {:?}", n.op, n.over));
    match does {
        Does::View => {
            let kind = view(n.over).ok_or_else(malformed)?;
            return Ok(Answer::Value(sequence(kind, false, operands)));
        }
        Does::Makes(kind) => return Ok(Answer::Value(sequence(kind, n.sig, operands))),
        _ => {}
    }
    let (seq, operands) = operands.split_first_mut().ok_or_else(malformed)?;
    if n.over != IterDomain::Seq {
        // `count` and `known_count` read the length of a collection.
        let count = length(seq).ok_or_else(malformed)?;
        let count = Value::Int((count as i64).into());
        return match n.op {
            IterOp::Count => Ok(Answer::Value(count)),
            IterOp::KnownCount => Ok(Answer::Value(cx.program.prelude.option(Some(count)))),
            _ => Err(malformed()),
        };
    }
    pipeline(seq)?;
    let terminal = match does {
        Does::Asks => None,
        _ => Some(Terminal::new(n.op, n.sig, operands)?),
    };
    let phase = match does {
        Does::Asks if n.op == IterOp::KnownCount => Phase::Counting(Known::count(seq.clone())),
        Does::MayStop => Phase::Running,
        Does::TakesAllUnlessBroken if n.sig => Phase::Running,
        _ => Phase::Ending(Known::endless(seq.clone())),
    };
    cx.start(Drive {
        op: n.op,
        named_by: n.pos.stdlib.then_some(caller),
        seq: seq.clone(),
        run: Pipeline::new(seq.clone()),
        terminal,
        phase,
    })
}

/// Gives each element of `seq` to a terminal that answers for itself how the
/// run ends.
pub(crate) fn drive(cx: &mut Cx<'_>, seq: &Value, terminal: Terminal) -> Result<Answer, Halt> {
    pipeline(seq)?;
    cx.start(Drive {
        op: IterOp::Each,
        named_by: None,
        seq: seq.clone(),
        run: Pipeline::new(seq.clone()),
        terminal: Some(terminal),
        phase: Phase::Running,
    })
}

/// What a trap calls the operation a program called: the std function that
/// runs it, or its own name.
fn name(program: &Program, op: IterOp, named_by: Option<FuncId>) -> String {
    let sym = named_by.and_then(|func| program.image[func].sym);
    if let Some(imp) = sym.and_then(|sym| program.image[sym].imp.as_ref()) {
        // Source code names a generic type without its arguments.
        let ty = program.str(imp.ty).split('<').next().unwrap_or_default();
        return format!("{ty}.{}", &**program.str(imp.func));
    }
    match op {
        IterOp::Join => "String.join".to_owned(),
        op => format!("Iter.{}", operation(op).0),
    }
}

/// A terminal in progress.
struct Drive {
    op: IterOp,
    /// The standard library's function that runs it, which names it.
    named_by: Option<FuncId>,
    seq: Value,
    run: Pipeline,
    /// `None` for one that only asks.
    terminal: Option<Terminal>,
    phase: Phase,
}

enum Phase {
    /// Asks whether the sequence is endless.
    Ending(Known),
    /// Asks how many elements it has.
    Counting(Known),
    /// The run goes on, or is still to start.
    Running,
    /// The terminal's function runs.
    Taking,
    /// The terminal has enough, and the run is ending.
    Stopping,
    Sorting(Box<Sorting>),
}

impl Drive {
    fn start(&mut self, cx: &mut Cx<'_>) -> Result<Next, Halt> {
        self.phase = Phase::Running;
        if self.terminal.as_ref().is_some_and(Terminal::is_settled) {
            return self.over(cx, None);
        }
        let out = self.run.ask(cx)?;
        self.go(cx, out)
    }

    fn go(&mut self, cx: &mut Cx<'_>, mut out: Out) -> Result<Next, Halt> {
        loop {
            let item = match out {
                Out::Call(callee, args) => return Ok(Step::Call(callee, args)),
                Out::End(end) => {
                    let stopped = matches!(self.phase, Phase::Stopping);
                    return self.over(cx, (!stopped).then_some(end));
                }
                Out::Item(item) => item,
            };
            let took = self.terminal()?.item(cx, item)?;
            out = match self.took(cx, took)? {
                Step::Done(out) => out,
                Step::Call(callee, args) => return Ok(Step::Call(callee, args)),
            };
        }
    }

    /// Goes on with what the terminal came to after its function.
    fn taken(&mut self, cx: &mut Cx<'_>, took: Took) -> Result<Next, Halt> {
        match self.took(cx, took)? {
            Step::Done(out) => self.go(cx, out),
            Step::Call(callee, args) => Ok(Step::Call(callee, args)),
        }
    }

    /// Goes on with what the terminal came to with an element.
    fn took(&mut self, cx: &mut Cx<'_>, took: Took) -> Result<Step<Out, Callee>, Halt> {
        Ok(match took {
            Took::More => {
                self.phase = Phase::Running;
                Step::Done(self.run.ask(cx)?)
            }
            Took::Enough => {
                self.phase = Phase::Stopping;
                Step::Done(self.run.stop(cx)?)
            }
            Took::Call(callee, args) => {
                self.phase = Phase::Taking;
                Step::Call(callee, args)
            }
        })
    }

    fn terminal(&mut self) -> Result<&mut Terminal, Halt> {
        let none = || Halt::malformed("a run with no terminal");
        self.terminal.as_mut().ok_or_else(none)
    }

    fn over(&mut self, cx: &mut Cx<'_>, end: Option<bool>) -> Result<Next, Halt> {
        let terminal = self.terminal.take();
        let terminal = terminal.ok_or_else(|| Halt::malformed("a run that is over"))?;
        match terminal.over(cx, end)? {
            Made::Value(value) => Ok(Step::Done(value)),
            Made::Sort(sorting) => {
                self.phase = Phase::Sorting(sorting);
                self.resume(cx, None)
            }
        }
    }

    /// What the sequence said about its end.
    fn ending(&mut self, cx: &mut Cx<'_>, endless: Option<Value>) -> Result<Next, Halt> {
        if self.op == IterOp::Infinite {
            return Ok(Step::Done(Value::Bool(endless.is_some())));
        }
        if let Some(source) = endless {
            let terminal = name(cx.program, self.op, self.named_by);
            let source = source.as_str().map_or("", |s| s);
            return Err(Halt::Fault(Fault::new(format!(
                "`{terminal}` of an infinite iterator (`{source}`) never finishes; \
                 limit it with `Iter.take` or `Iter.take_while`"
            ))));
        }
        if self.op == IterOp::Count {
            self.phase = Phase::Counting(Known::count(self.seq.clone()));
            return self.resume(cx, None);
        }
        self.start(cx)
    }

    /// What it said about how many elements it has.
    fn counting(&mut self, cx: &mut Cx<'_>, count: Option<Value>) -> Result<Next, Halt> {
        match (self.op, count) {
            (IterOp::KnownCount, count) => Ok(Step::Done(cx.program.prelude.option(count))),
            (_, Some(count)) => Ok(Step::Done(count)),
            (_, None) => self.start(cx),
        }
    }
}

impl Native for Drive {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        match (&mut self.phase, answer) {
            (Phase::Ending(known), answer) => match known.step(cx, answer)? {
                Step::Call(callee, args) => Ok(Step::Call(callee, args)),
                Step::Done(endless) => self.ending(cx, endless),
            },
            (Phase::Counting(known), answer) => match known.step(cx, answer)? {
                Step::Call(callee, args) => Ok(Step::Call(callee, args)),
                Step::Done(count) => self.counting(cx, count),
            },
            (Phase::Sorting(sorting), answer) => Ok(match sorting.step(answer)? {
                Step::Call(callee, args) => Step::Call(callee, args),
                Step::Done(items) => Step::Done(Value::List(List::onto(items, List::EMPTY))),
            }),
            (Phase::Running, None) => self.start(cx),
            (Phase::Running | Phase::Stopping, answer) => {
                let out = self.run.answer(cx, answer.unwrap_or_default())?;
                self.go(cx, out)
            }
            (Phase::Taking, answer) => {
                let took = self.terminal()?.answer(cx, answer.unwrap_or_default())?;
                self.taken(cx, took)
            }
        }
    }

    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        let took = match &mut self.terminal {
            Some(terminal) => terminal.fail(cx, halt),
            None => Err(halt),
        };
        let halt = match took {
            Ok(took) => return self.taken(cx, took),
            Err(halt @ (Halt::Fault(_) | Halt::Canceled)) => halt,
            Err(halt) => return Err(halt),
        };
        let out = self.run.fail(cx, halt)?;
        // The walks that end now answer the run.
        self.phase = Phase::Stopping;
        self.go(cx, out)
    }

    fn element(&mut self, cx: &mut Cx<'_>, walk: Paused, item: Value) -> Result<Next, Halt> {
        let out = self.run.element(cx, walk, item)?;
        self.go(cx, out)
    }

    fn paused(&mut self) -> Vec<Paused> {
        self.run.paused()
    }

    fn walks(&self) -> Vec<&Paused> {
        self.run.walks()
    }

    fn called(&self) -> Option<&'static str> {
        match self.phase {
            Phase::Ending(_) | Phase::Counting(_) => Some(VIEW),
            Phase::Running | Phase::Stopping => self.run.called(),
            // The instruction names a table of subtests.
            Phase::Taking if matches!(self.terminal, Some(Terminal::Table(_))) => None,
            Phase::Taking | Phase::Sorting(_) => Some(operation(self.op).0),
        }
    }
}

#[cfg(test)]
mod tests;
