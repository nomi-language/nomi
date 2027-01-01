//! What an `Iter<T>` is at run time: a [`Seq`], which says how elements are
//! made and makes none.

use crate::value::release;
use crate::{Shared, Value, Values};

/// A lazy sequence: a source, or a stage over other sequences, with the
/// operands it was made from. Nothing in it changes when it is run, so it can
/// be run again.
pub struct Seq {
    pub kind: SeqKind,
    /// The stage's function can answer [`Value::Skip`](crate::Value::Skip) or
    /// [`Value::Stop`](crate::Value::Stop).
    pub signals: bool,
    /// What `kind` lists, in that order.
    pub operands: Values,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqKind {
    // Views, whose first operand is the value seen as a sequence.
    /// The elements of a List or a Vector.
    Elements,
    /// The entries of a Map, each a pair.
    Entries,
    /// The members of a Set.
    Members,
    /// The octets of a Bytes.
    Octets,
    /// The elements of a Range, by its element's `compare` and `next`, and
    /// `steps_between` when it can say how many there are.
    Range,
    IntRange,
    CodepointRange,
    /// A value of a type with the program's own `impl Iter`, by its
    /// `each_while?`, then its `known_count` and `infinite?` when it has
    /// them. Unit stands for a `known_count` it does not have.
    User,

    // Other sources.
    /// An Int and each one after it.
    From,
    /// A value, again and again.
    Repeat,
    /// A value, then what a function answers for each one before.
    Iterate,
    /// A String's grapheme clusters.
    Graphemes,
    /// A Range, a step, its element's `compare`, and the function that takes
    /// one step from an element.
    StepBy,

    // Stages, whose first operand is the sequence they are over. A function
    // or a number is the second.
    Map,
    Filter,
    Take,
    TakeWhile,
    DropWhile,
    Drop,
    WithIndex,
    Cycle,
    /// The second operand is the sequence that comes after.
    Concat,
    Chunks,
    Windows,
    ChunkBy,
    FlatMap,
    /// The second operand is the sequence each element is paired with.
    Zip,
    /// The second operand is the first state and the third the function.
    Scan,
}

impl SeqKind {
    pub fn is_view(self) -> bool {
        matches!(
            self,
            SeqKind::Elements
                | SeqKind::Entries
                | SeqKind::Members
                | SeqKind::Octets
                | SeqKind::Range
                | SeqKind::IntRange
                | SeqKind::CodepointRange
                | SeqKind::User
        )
    }
}

impl Seq {
    /// What it is and its operands, moved out of one that nothing else holds.
    pub fn into_parts(seq: Shared<Seq>) -> (SeqKind, Values) {
        match Shared::try_unwrap(seq) {
            Ok(mut seq) => (seq.kind, std::mem::take(&mut seq.operands)),
            Err(seq) => (seq.kind, seq.operands.clone()),
        }
    }

    /// The value this is a view of. A view renders as that value.
    pub fn source(&self) -> Option<&Value> {
        self.operands.first().filter(|_| self.kind.is_view())
    }
}

impl Drop for Seq {
    fn drop(&mut self) {
        if !self.operands.is_empty() {
            release(std::mem::take(&mut self.operands));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_pipeline_is_freed_without_deep_calls() {
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            value = Value::Seq(Shared::new(Seq {
                kind: SeqKind::Drop,
                signals: false,
                operands: [value, Value::Unit].into(),
            }));
        }
        drop(value);
    }
}
