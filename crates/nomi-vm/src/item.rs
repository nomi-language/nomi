//! An element of an iteration, on its way from the stage that makes it to what
//! takes it.
//!
//! `Iter.with_index`, `Iter.zip` and the entries of a Map make a tuple of two
//! for each element, and the function that takes it mostly reads its parts at
//! once. So the element is the parts, and only what needs the tuple makes it.
//! A region that reads the parts alone is given each in a cell of its own
//! (nomi-image crate doc, "Regions").

use nomi_rt::{tuple, Halt, Record, RecordKind, Value};

use crate::function;
use crate::native::Cx;

#[derive(Clone)]
pub(crate) enum Item {
    Whole(Value),
    /// The parts of a tuple of two.
    Pair([Value; 2]),
}

impl Default for Item {
    fn default() -> Item {
        Item::Whole(Value::Unit)
    }
}

impl Item {
    /// The element as one value.
    #[inline(always)]
    pub(crate) fn whole(self) -> Value {
        match self {
            Item::Whole(value) => value,
            Item::Pair(parts) => tuple(parts),
        }
    }

    /// The parts of an element that is a tuple of two. They are moved out of
    /// one that nothing else holds.
    #[inline(always)]
    pub(crate) fn parts(self) -> Result<[Value; 2], Halt> {
        match self {
            Item::Whole(value) => apart(value),
            Item::Pair(parts) => Ok(parts),
        }
    }

    /// The element as `function` takes it after `before` other arguments.
    #[inline(always)]
    fn given_to(self, function: &Value, before: usize) -> Item {
        match self {
            Item::Pair(parts) if !takes_parts(function, before) => Item::Whole(tuple(parts)),
            item => item,
        }
    }
}

impl Cx<'_> {
    /// Notes the element that a stage gives, until what takes it does. It is
    /// moved once however many stages pass it on.
    #[inline(always)]
    pub(crate) fn gives(&mut self, item: Item) {
        let none = std::mem::replace(&mut self.item, item);
        // Rust would call a function to free it.
        debug_assert!(matches!(none, Item::Whole(Value::Unit)));
        std::mem::forget(none);
    }

    /// Takes that element.
    #[inline(always)]
    pub(crate) fn item(&mut self) -> Item {
        std::mem::take(&mut self.item)
    }

    /// Asks for a call of a function value that is given the element after
    /// these.
    #[inline]
    pub(crate) fn asks_of<const N: usize>(
        &mut self,
        function: &Value,
        before: [Value; N],
    ) -> Result<(), Halt> {
        let item = self.item().given_to(function, N);
        self.passes(function, before, item)
    }

    /// The same for a function that says what becomes of the element, which
    /// `held` keeps until then. A tuple that is made for the function is the one
    /// that `held` has.
    #[inline]
    pub(crate) fn asks_about(&mut self, function: &Value, held: &mut Item) -> Result<(), Halt> {
        let item = self.item().given_to(function, 0);
        *held = item.clone();
        self.passes(function, [], item)
    }

    #[inline(always)]
    fn passes<const N: usize>(
        &mut self,
        function: &Value,
        before: [Value; N],
        item: Item,
    ) -> Result<(), Halt> {
        let runs = function::runs(function)?;
        let mut args = self.args(before);
        match item {
            Item::Whole(value) => args.push(value),
            Item::Pair(parts) => args.extend(parts),
        }
        self.asks(runs.into(), args);
        Ok(())
    }
}

/// Whether what a function value runs has a parameter for each part of its last
/// argument, of which it has `before` others.
#[inline(always)]
fn takes_parts(function: &Value, before: usize) -> bool {
    matches!(function, Value::Function(f) if f.arity == before + 2)
}

/// The two parts of a pair, moved out of one that nothing else holds.
fn apart(mut value: Value) -> Result<[Value; 2], Halt> {
    let record = value.as_record();
    let record = record.filter(|r| r.desc().kind == RecordKind::Tuple);
    if record.is_none_or(|r| r.fields().len() != 2) {
        return Err(Halt::malformed(format!("{value:?} where a pair belongs")));
    }
    let first = Record::take(&mut value, 0);
    let first = first.or_else(|| value.as_record()?.fields().first().cloned());
    match (first, Record::into_field(value, 1)) {
        (Some(first), Some(second)) => Ok([first, second]),
        _ => Err(Halt::malformed("a pair without its parts")),
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::FuncId;

    use super::*;

    fn ints<const N: usize>(items: [i64; N]) -> [Value; N] {
        items.map(|n| Value::Int(n.into()))
    }

    /// A function that takes the parts is given them, and another the tuple,
    /// whatever comes before.
    #[test]
    fn only_a_function_that_takes_the_parts_is_given_them() {
        let pair = || Item::Pair(ints([1, 2]));
        for before in 0..3 {
            for (arity, apart) in [(before + 1, false), (before + 2, true)] {
                let function = function::region(FuncId(0), 0, arity);
                let given = pair().given_to(&function, before);
                assert_eq!(matches!(given, Item::Pair(_)), apart, "{before} {arity}");
                assert_eq!(format!("{:?}", given.parts().unwrap()), "[1, 2]");
            }
        }
    }

    /// The parts of a tuple that something else holds are copied, and it stays
    /// whole.
    #[test]
    fn a_tuple_comes_apart() {
        let whole = tuple(ints([1, 2]));
        let parts = Item::Whole(whole.clone()).parts().unwrap();
        assert_eq!(format!("{parts:?}"), "[1, 2]");
        let fields = whole.as_record().unwrap().fields();
        assert_eq!(format!("{fields:?}"), "[1, 2]");
        let three = tuple(ints([1, 2, 3]));
        assert!(Item::Whole(three).parts().is_err());
        assert!(Item::Whole(Value::Unit).parts().is_err());
    }
}
