//! Between a host function's own types and [`Value`]: [`Arg`] reads an
//! argument and [`Answer`] makes the result.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use nomi_num::{Decimal, Int, RoundingMode};
use nomi_rt::{
    Bytes, Halt, Handle, Layout, List, Opaque, Prelude, Record, Shared, Str, TypeDesc, Value,
    VariantDesc, OPTION,
};
use nomi_text::normalize::Form;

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

arg!(bool, Value::Bool(b) => *b);
arg!(&'a Int, Value::Int(n) => n);
arg!(f64, Value::Float(x) => *x);
arg!(u8, Value::Byte(b) => *b);
arg!(&'a Decimal, Value::Decimal(d) => d);
arg!(&'a str, Value::String(s) => s);
arg!(&'a Str, Value::String(s) => s);
arg!(&'a [u8], Value::Bytes(b) => b);

/// Any value, for a function that reads it itself.
impl<'a> Arg<'a> for &'a Value {
    fn read(value: &'a Value) -> Option<&'a Value> {
        Some(value)
    }
}

/// What a handle is of.
impl<'a, T: Opaque> Arg<'a> for Shared<T> {
    fn read(value: &'a Value) -> Option<Shared<T>> {
        match value {
            Value::Handle(handle) => handle.get(),
            _ => None,
        }
    }
}

/// An `Int64`.
impl<'a> Arg<'a> for i64 {
    fn read(value: &'a Value) -> Option<i64> {
        <&Int>::read(value)?.as_i64()
    }
}

/// A subtype whose rule keeps it in 32 bits.
impl<'a> Arg<'a> for u32 {
    fn read(value: &'a Value) -> Option<u32> {
        i64::read(value)?.try_into().ok()
    }
}

/// A field of a struct named `name`.
pub(crate) fn field<'a, T: Arg<'a>>(value: &'a Value, name: &str, field: &str) -> Option<T> {
    T::read(value.as_struct(name)?.field_named(field)?)
}

/// What a distinct type named `name` wraps.
pub(crate) fn wrapped<'a, T: Arg<'a>>(value: &'a Value, name: &str) -> Option<T> {
    let record = value.as_record()?;
    match record.fields() {
        [inner] if *record.desc().name == *name => T::read(inner),
        _ => None,
    }
}

/// A `Codepoint`, which wraps its number.
impl<'a> Arg<'a> for char {
    fn read(value: &'a Value) -> Option<char> {
        nomi_text::codepoint::from_int(wrapped(value, CODEPOINT)?)
    }
}

/// A `Locale`, which wraps its tag.
pub(crate) struct Locale<'a>(pub(crate) &'a str);

impl<'a> Arg<'a> for Locale<'a> {
    fn read(value: &'a Value) -> Option<Locale<'a>> {
        wrapped(value, "locale.Locale").map(Locale)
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

/// An `Option`.
impl<'a, T: Arg<'a>> Arg<'a> for Option<T> {
    fn read(value: &'a Value) -> Option<Option<T>> {
        let record = value.as_variant()?;
        match (record.variant_of(OPTION)?, record.fields()) {
            ("Some", [inner]) => T::read(inner).map(Some),
            ("None", _) => Some(None),
            _ => None,
        }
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
    (), () => Value::Unit;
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
    char, c => record(&SHAPES.codepoint, vec![i64::from(u32::from(c)).answer()]);
    Ordering, order => SHAPES.prelude.ordering(order);
}

impl<T: Answer> Answer for Option<T> {
    fn answer(self) -> Value {
        let value = self.map(T::answer);
        SHAPES.prelude.option(value)
    }
}

/// A `List`.
impl<T: Answer> Answer for Vec<T> {
    fn answer(self) -> Value {
        Value::List(List::onto(self.into_iter().map(T::answer), List::EMPTY))
    }
}

/// A tuple.
macro_rules! tuple {
    ($($type:ident $at:tt),+) => {
        impl<$($type: Answer),+> Answer for ($($type,)+) {
            fn answer(self) -> Value {
                let fields = vec![$(self.$at.answer()),+];
                record(&SHAPES.tuples[fields.len()], fields)
            }
        }
    };
}

tuple!(A 0, B 1);
tuple!(A 0, B 1, C 2);
tuple!(A 0, B 1, C 2, D 3);
tuple!(A 0, B 1, C 2, D 3, E 4);
tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);

/// A handle of this.
impl<T: Opaque> Answer for Shared<T> {
    fn answer(self) -> Value {
        Value::Handle(Handle::new(self))
    }
}

/// A value made already.
impl Answer for Value {
    fn answer(self) -> Value {
        self
    }
}

/// A struct of std with these fields, in the order it declares them.
pub(crate) fn structure<const N: usize>(name: &'static str, fields: [(&str, Value); N]) -> Value {
    let desc = SHAPES.named(name, || {
        let layout = layout(fields.iter().map(|&(field, _)| field));
        TypeDesc::structure(name.into(), Str::default(), layout)
    });
    record(&desc, fields.into_iter().map(|(_, value)| value).collect())
}

/// A value of the distinct type of std with this name.
pub(crate) fn distinct(name: &'static str, inner: Value) -> Value {
    let desc = || TypeDesc::distinct(name.into(), Str::default(), false);
    record(&SHAPES.named(name, desc), vec![inner])
}

/// An enum of std. Each variant has its fields' names, and [`CARRIES`] when it
/// carries one value without a name.
pub(crate) struct Enum {
    pub(crate) name: &'static str,
    pub(crate) variants: &'static [(&'static str, &'static [&'static str])],
}

pub(crate) const CARRIES: &[&str] = &[""];

impl Enum {
    /// The variant with this name, of these fields.
    pub(crate) fn make(&self, variant: &str, fields: Vec<Value>) -> Value {
        let desc = SHAPES.named(self.name, || {
            let variants = self.variants.iter().map(|&(name, fields)| match fields {
                [] => VariantDesc::bare(name.into()),
                [""] => VariantDesc::positional(name.into(), false),
                _ => VariantDesc::fields(name.into(), layout(fields.iter().copied())),
            });
            TypeDesc::enumeration(self.name.into(), Str::default(), variants.collect())
        });
        let made = desc.variant_index(variant);
        let made = made.and_then(|tag| Record::variant(desc, tag, fields));
        made.map_or(Value::Unit, Value::from)
    }
}

fn layout<'a>(fields: impl Iterator<Item = &'a str>) -> Layout {
    Layout {
        fields: fields.map(Str::from).collect(),
    }
}

/// A Nomi `Result`, which is an answer and no fault.
pub(crate) struct Tried<T, E = &'static str>(pub(crate) Result<T, E>);

impl<T: Answer, E: Answer> Answer for Tried<T, E> {
    fn answer(self) -> Value {
        match self.0 {
            Ok(value) => {
                let value = value.answer();
                SHAPES.prelude.ok(value)
            }
            Err(error) => {
                let error = error.answer();
                SHAPES.prelude.err(error)
            }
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

/// How many slots the longest tuple a host function answers has.
const LONGEST_TUPLE: usize = 8;

/// What the records a host function answers are. Every thread shares them.
struct Shapes {
    prelude: Prelude,
    codepoint: Shared<TypeDesc>,
    /// Those of tuples, by length.
    tuples: [Shared<TypeDesc>; LONGEST_TUPLE + 1],
    /// The other types of std, by name.
    named: Mutex<BTreeMap<&'static str, Shared<TypeDesc>>>,
}

impl Shapes {
    fn named(&self, name: &'static str, make: impl FnOnce() -> TypeDesc) -> Shared<TypeDesc> {
        // Nothing that holds the lock can leave the map half changed.
        let mut named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
        let desc = named.entry(name).or_insert_with(|| Shared::new(make()));
        desc.clone()
    }
}

impl Default for Shapes {
    fn default() -> Shapes {
        let codepoint = TypeDesc::distinct(CODEPOINT.into(), Str::default(), false);
        Shapes {
            prelude: Prelude::default(),
            codepoint: Shared::new(codepoint),
            tuples: std::array::from_fn(|n| Shared::new(TypeDesc::tuple(n))),
            named: Mutex::default(),
        }
    }
}

static SHAPES: LazyLock<Shapes> = LazyLock::new(Shapes::default);

/// Every descriptor above has as many fields as its callers give it.
fn record(desc: &Shared<TypeDesc>, fields: Vec<Value>) -> Value {
    Record::new(desc.clone(), fields).map_or(Value::Unit, Value::from)
}

#[cfg(test)]
mod tests {
    use nomi_rt::ORDERING;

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
