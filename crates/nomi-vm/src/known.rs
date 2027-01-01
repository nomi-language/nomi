//! What a sequence says of itself before it runs: which source makes it
//! endless, and how many elements it has.

use nomi_num::Int;
use nomi_rt::{short_type_name, Halt, RecordKind, Seq, SeqKind, Shared, Stack, Step, Value};

use crate::intrinsics::Apply;
use crate::native::{Cx, Native};
use crate::range::{option, Count, Moves, Range};
use crate::scope::Callee;

/// One question in progress. Its answer is `None` where nothing says.
pub(crate) struct Known {
    /// What is still to ask, and what to make of an answer.
    pending: Stack<Pending>,
    answer: Option<Value>,
    /// The program's own function that answers next.
    asked: Option<(Box<dyn Native>, Reads)>,
}

enum Pending {
    /// The name of the source that makes this sequence endless.
    Endless(Value),
    /// How many elements this sequence has, as an Int of 64 bits.
    Count(Value),
    /// Without an answer, whether this sequence is endless.
    Or(Value),
    /// Both must be endless. The first names them.
    And(Value),
    Named(Value),
    /// A cycle of a source that is not empty is endless.
    Cycle(Value),
    CycleOf,
    /// So many elements, or as many as this sequence has when it has fewer.
    Take(Int, Value),
    AtMost(Int),
}

/// How the program's answer is read.
enum Reads {
    /// True names this source.
    Name(Value),
    /// An Option of a count.
    Count,
}

impl Known {
    pub(crate) fn endless(seq: Value) -> Known {
        Known::new(Pending::Endless(seq))
    }

    pub(crate) fn count(seq: Value) -> Known {
        Known::new(Pending::Count(seq))
    }

    fn new(first: Pending) -> Known {
        Known {
            pending: Stack::of(first),
            answer: None,
            asked: None,
        }
    }

    pub(crate) fn step(
        &mut self,
        cx: &mut Cx<'_>,
        mut answer: Option<Value>,
    ) -> Result<Step<Option<Value>, Callee>, Halt> {
        loop {
            if let Some((mut op, reads)) = self.asked.take() {
                match op.resume(cx, answer.take())? {
                    Step::Done(said) => self.answer = reads.of(&said)?,
                    Step::Call(callee, args) => {
                        self.asked = Some((op, reads));
                        return Ok(Step::Call(callee, args));
                    }
                }
            }
            let Some(next) = self.pending.pop() else {
                return Ok(Step::Done(self.answer.take()));
            };
            let before = self.answer.take();
            match (next, before) {
                (Pending::Endless(seq), _) => self.ask_endless(pipeline(&seq)?)?,
                (Pending::Count(seq), _) => self.ask_count(pipeline(&seq)?)?,
                (Pending::Or(seq), None) => self.pending.push(Pending::Endless(seq)),
                (Pending::And(seq), Some(name)) => {
                    self.pending.push(Pending::Named(name));
                    self.pending.push(Pending::Endless(seq));
                }
                (Pending::Named(name), Some(_)) => self.answer = Some(name),
                (Pending::Cycle(seq), None) => {
                    self.pending.push(Pending::CycleOf);
                    self.pending.push(Pending::Count(seq));
                }
                (Pending::CycleOf, Some(Value::Int(n))) if n > Int::ZERO => {
                    self.answer = Some(Value::string("Iter.cycle"));
                }
                (Pending::Take(n, _), Some(_)) => self.answer = Some(Value::Int(n)),
                (Pending::Take(n, seq), None) => {
                    self.pending.push(Pending::AtMost(n));
                    self.pending.push(Pending::Count(seq));
                }
                (Pending::AtMost(most), Some(Value::Int(n))) => {
                    self.answer = Some(Value::Int(n.min(most)));
                }
                (Pending::Or(_) | Pending::Cycle(_), name) => self.answer = name,
                (Pending::And(_) | Pending::Named(_), None) => {}
                (Pending::CycleOf | Pending::AtMost(_), _) => {}
            }
        }
    }

    fn ask_endless(&mut self, seq: &Seq) -> Result<(), Halt> {
        let first = || seq.operands.first().cloned().unwrap_or_default();
        let second = || seq.operands.get(1).cloned().unwrap_or_default();
        self.answer = match seq.kind {
            // A callback that can break may end any of these.
            _ if seq.signals => None,
            SeqKind::From => Some(Value::string("Iter.from")),
            SeqKind::Repeat => Some(Value::string("Iter.repeat")),
            SeqKind::Iterate => Some(Value::string("Iter.iterate")),
            SeqKind::Range | SeqKind::IntRange | SeqKind::CodepointRange => {
                let endless = Range::of(&first())?.stop.is_none();
                endless.then(|| Value::string("Range.from"))
            }
            SeqKind::StepBy => {
                let range = Range::of(&first())?;
                if let ([_, by, compare, step], None) = (&seq.operands[..], range.stop) {
                    let [by, compare, step] = [by, compare, step].map(Value::clone);
                    let moves = Moves {
                        start: range.start,
                        by,
                        compare,
                        step,
                        stepped: false,
                    };
                    let name = Value::string("Range.step_by");
                    self.asked = Some((Box::new(moves), Reads::Name(name)));
                }
                None
            }
            SeqKind::User => {
                if let Some(infinite) = seq.operands.get(3) {
                    let first = first();
                    let name = Value::string(type_name(&first).unwrap_or("Iter.infinite?"));
                    self.ask(infinite, first, Reads::Name(name));
                }
                None
            }
            SeqKind::Map
            | SeqKind::Filter
            | SeqKind::DropWhile
            | SeqKind::Drop
            | SeqKind::WithIndex
            | SeqKind::Chunks
            | SeqKind::Windows
            | SeqKind::ChunkBy
            | SeqKind::FlatMap
            | SeqKind::Scan => {
                self.pending.push(Pending::Endless(first()));
                None
            }
            SeqKind::Cycle => {
                self.pending.push(Pending::Cycle(first()));
                self.pending.push(Pending::Endless(first()));
                None
            }
            SeqKind::Concat => {
                self.pending.push(Pending::Or(second()));
                self.pending.push(Pending::Endless(first()));
                None
            }
            SeqKind::Zip => {
                self.pending.push(Pending::And(second()));
                self.pending.push(Pending::Endless(first()));
                None
            }
            SeqKind::Take
            | SeqKind::TakeWhile
            | SeqKind::Elements
            | SeqKind::Entries
            | SeqKind::Members
            | SeqKind::Octets
            | SeqKind::Graphemes => None,
        };
        Ok(())
    }

    fn ask_count(&mut self, seq: &Seq) -> Result<(), Halt> {
        let first = seq.operands.first().cloned().unwrap_or_default();
        let int = |n: usize| Value::Int((n as i64).into());
        self.answer = match (seq.kind, seq.operands.get(1..).unwrap_or_default()) {
            (SeqKind::Elements | SeqKind::Entries | SeqKind::Members, _) => {
                crate::iter::length(&first).map(int)
            }
            (SeqKind::IntRange, _) => small(Range::of(&first)?.ints()),
            (SeqKind::CodepointRange, _) => small(Range::of(&first)?.codepoints()),
            (SeqKind::Range, [compare, _, distance]) => {
                let count = Count {
                    range: Range::of(&first)?,
                    comparator: compare.clone(),
                    distance: distance.clone(),
                    compared: false,
                };
                self.asked = Some((Box::new(count), Reads::Count));
                None
            }
            (SeqKind::User, [_, count, ..]) if !matches!(count, Value::Unit) => {
                self.ask(count, first, Reads::Count);
                None
            }
            (SeqKind::Take, [Value::Int(n)]) => {
                let n = Int::from(n.saturated().max(0));
                self.pending.push(Pending::Take(n, first.clone()));
                self.pending.push(Pending::Endless(first));
                None
            }
            _ => None,
        };
        Ok(())
    }

    fn ask(&mut self, function: &Value, argument: Value, reads: Reads) {
        let asked = Apply {
            function: function.clone(),
            argument,
            then: |_, answer| answer,
            failed: None,
        };
        self.asked = Some((Box::new(asked), reads));
    }
}

impl Reads {
    fn of(self, said: &Value) -> Result<Option<Value>, Halt> {
        let read = match self {
            Reads::Name(name) => said.as_bool().map(|endless| endless.then_some(name)),
            Reads::Count => match option(said) {
                Some(None) => Some(None),
                Some(Some(Value::Int(n))) => Some(small(Some(n))),
                _ => None,
            },
        };
        read.ok_or_else(|| Halt::malformed(format!("a sequence said {said:?} of itself")))
    }
}

/// A count that fits 64 bits. No run reaches the end of any other.
fn small(count: Option<Int>) -> Option<Value> {
    count.filter(|n| n.as_i64().is_some()).map(Value::Int)
}

pub(crate) fn pipeline(value: &Value) -> Result<&Shared<Seq>, Halt> {
    match value {
        Value::Seq(seq) => Ok(seq),
        other => Err(no_sequence(other)),
    }
}

pub(crate) fn into_pipeline(value: Value) -> Result<Shared<Seq>, Halt> {
    match value {
        Value::Seq(seq) => Ok(seq),
        other => Err(no_sequence(&other)),
    }
}

fn no_sequence(value: &Value) -> Halt {
    Halt::malformed(format!("{value:?} where a sequence belongs"))
}

/// What a trap calls a source of a type of its own.
fn type_name(source: &Value) -> Option<&str> {
    match source {
        Value::Int(_) => Some("Int"),
        Value::Float(_) => Some("Float"),
        Value::Bool(_) => Some("Bool"),
        Value::String(_) => Some("String"),
        value => {
            let desc = value.as_record()?.desc();
            matches!(desc.kind, RecordKind::Struct | RecordKind::Distinct)
                .then(|| short_type_name(&desc.name))
        }
    }
}
