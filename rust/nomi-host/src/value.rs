//! Between a host function's own types and [`Value`]: [`Arg`] reads an
//! argument and [`Answer`] makes the result.

use std::cmp::Ordering;

use nomi_num::{Decimal, Int, RoundingMode};
use nomi_rt::{
    Bytes, Halt, List, Prelude, Record, Shared, Str, TypeDesc, Value, VariantDesc, ORDERING,
};

use crate::normalize::Form;

const CODEPOINT: &str = "code_points.Codepoint";

/// What a host function takes as one argument. `read` answers `None` for a
/// value of another type.
pub(crate) trait Arg<'a>: Sized {
    fn read(value: &'a Value) -> Option<Self>;
}

/// Reads an argument that is one kind of [`Value`].
macro_rules! arg {
    ($type:ty, $pattern:pat => $value:expr) => {
        impl<'a> Arg<'a> for $type {
            fn read(value: &'a Value) -> Option<Self> {
                match value {
                    $pattern => Some($value),
                    _ => None,
                }
            }
        }
    };
}

arg!(&'a Int, Value::Int(n) => n);
arg!(f64, Value::Float(x) => *x);
arg!(u8, Value::Byte(b) => *b);
arg!(&'a Decimal, Value::Decimal(d) => d);
arg!(&'a str, Value::String(s) => s);
arg!(&'a [u8], Value::Bytes(b) => b);

/// A `Codepoint`, which wraps its number.
impl<'a> Arg<'a> for char {
    fn read(value: &'a Value) -> Option<char> {
        let record = value.as_record()?;
        match record.fields() {
            [Value::Int(n)] if *record.desc().name == *CODEPOINT => {
                nomi_text::codepoint::from_int(n.as_i64()?)
            }
            _ => None,
        }
    }
}

impl<'a> Arg<'a> for RoundingMode {
    fn read(value: &'a Value) -> Option<RoundingMode> {
        let name = value.as_variant()?.variant_of("decimal.RoundingMode")?;
        RoundingMode::ALL
            .into_iter()
            .find(|mode| mode.to_string() == name)
    }
}

impl<'a> Arg<'a> for Form {
    fn read(value: &'a Value) -> Option<Form> {
        match value.as_variant()?.variant_of("strings.NormalForm")? {
            "NFC" => Some(Form::Nfc),
            "NFD" => Some(Form::Nfd),
            "NFKC" => Some(Form::Nfkc),
            "NFKD" => Some(Form::Nfkd),
            _ => None,
        }
    }
}

impl<'a, T: Arg<'a>> Arg<'a> for Vec<T> {
    fn read(value: &'a Value) -> Option<Vec<T>> {
        value.as_list()?.iter().map(T::read).collect()
    }
}

/// What a host function answers.
pub(crate) trait Answer {
    fn answer(self) -> Value;
}

macro_rules! answer {
    ($($type:ty, $value:pat => $answer:expr;)*) => {
        $(impl Answer for $type {
            fn answer(self) -> Value {
                let $value = self;
                $answer
            }
        })*
    };
}

answer! {
    bool, b => Value::Bool(b);
    Int, n => Value::Int(n);
    i64, n => Value::Int(n.into());
    // No length is past i64.
    usize, n => Value::Int((n as u64).into());
    f64, x => Value::Float(x);
    u8, b => Value::Byte(b);
    Decimal, d => Value::Decimal(Shared::new(d));
    String, s => Value::string(s);
    &str, s => Value::string(s);
    Bytes, b => Value::Bytes(b);
    char, c => shapes(|s| record(&s.codepoint, vec![i64::from(u32::from(c)).answer()]));
    Ordering, order => shapes(|s| {
        let tag = match order {
            Ordering::Less => 0,
            Ordering::Equal => 1,
            Ordering::Greater => 2,
        };
        Record::variant(s.ordering.clone(), tag, vec![]).map_or(Value::Unit, Value::from)
    });
}

impl<T: Answer> Answer for Option<T> {
    fn answer(self) -> Value {
        let value = self.map(T::answer);
        shapes(|s| s.prelude.option(value))
    }
}

/// A `List`.
impl<T: Answer> Answer for Vec<T> {
    fn answer(self) -> Value {
        Value::List(List::onto(self.into_iter().map(T::answer), List::EMPTY))
    }
}

impl<A: Answer, B: Answer> Answer for (A, B) {
    fn answer(self) -> Value {
        let fields = vec![self.0.answer(), self.1.answer()];
        shapes(|s| record(&s.pair, fields))
    }
}

/// A Nomi `Result`, which is an answer and no fault.
pub(crate) struct Tried<T>(pub(crate) Result<T, &'static str>);

impl<T: Answer> Answer for Tried<T> {
    fn answer(self) -> Value {
        match self.0 {
            Ok(value) => {
                let value = value.answer();
                shapes(|s| s.prelude.ok(value))
            }
            Err(error) => shapes(|s| s.prelude.err(Value::string(error))),
        }
    }
}

/// How a host function ends: with an answer, or with an answer or a fault.
pub(crate) trait Outcome {
    fn outcome(self) -> Result<Value, Halt>;
}

impl<T: Answer> Outcome for T {
    fn outcome(self) -> Result<Value, Halt> {
        Ok(self.answer())
    }
}

impl<T: Answer, E: Into<Halt>> Outcome for Result<T, E> {
    fn outcome(self) -> Result<Value, Halt> {
        self.map(T::answer).map_err(E::into)
    }
}

/// What the records a host function answers are.
struct Shapes {
    prelude: Prelude,
    ordering: Shared<TypeDesc>,
    codepoint: Shared<TypeDesc>,
    pair: Shared<TypeDesc>,
}

impl Default for Shapes {
    fn default() -> Shapes {
        let orders = ["Less", "Equal", "Greater"].map(|name| VariantDesc::bare(name.into()));
        let ordering = TypeDesc::enumeration(ORDERING.into(), Str::default(), orders.into());
        let codepoint = TypeDesc::distinct(CODEPOINT.into(), Str::default(), false);
        Shapes {
            prelude: Prelude::default(),
            ordering: Shared::new(ordering),
            codepoint: Shared::new(codepoint),
            pair: Shared::new(TypeDesc::tuple(2)),
        }
    }
}

thread_local! {
    static SHAPES: Shapes = Shapes::default();
}

fn shapes<R>(answer: impl FnOnce(&Shapes) -> R) -> R {
    SHAPES.with(answer)
}

/// Every descriptor above has as many fields as its callers give it.
fn record(desc: &Shared<TypeDesc>, fields: Vec<Value>) -> Value {
    Record::new(desc.clone(), fields).map_or(Value::Unit, Value::from)
}

#[cfg(test)]
mod tests {
    use nomi_rt::OPTION;

    use super::*;

    #[test]
    fn every_record_answered_is_its_variant() {
        let name = |value: Value, of: &str| {
            let record = value.as_variant().cloned();
            record.and_then(|r| r.variant_of(of).map(str::to_owned))
        };
        assert_eq!(
            name(Ordering::Less.answer(), ORDERING).as_deref(),
            Some("Less")
        );
        assert_eq!(name(Some('a').answer(), OPTION).as_deref(), Some("Some"));
        assert_eq!(char::read(&'é'.answer()), Some('é'));
    }
}
