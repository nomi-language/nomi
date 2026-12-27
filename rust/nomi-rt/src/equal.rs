//! Equality: `rt.Keys.Equal` as a resumable walk.
//!
//! A NaN equals a NaN, `-0.0` equals `0.0`, a Decimal compares by its value,
//! and a type is told by its short name. A function equals nothing, itself
//! included, so no two values are equal because they are one allocation.

use nomi_num::float;

use crate::desc::{RecordKind, VariantShape};
use crate::{Halt, List, Record, Step, Value};

/// The program's own `Equatable` impls.
pub trait EqualHooks {
    /// A function the engine can call.
    type Body;

    /// The impl that compares values of `record`'s type, when the program
    /// wrote one. A box is asked about by its own name.
    fn equal_body(&self, record: &Record) -> Result<Option<Self::Body>, Halt>;
}

/// The impls of a program that wrote none.
impl EqualHooks for () {
    type Body = std::convert::Infallible;

    fn equal_body(&self, _: &Record) -> Result<Option<Self::Body>, Halt> {
        Ok(None)
    }
}

/// One comparison in progress.
pub struct Equality {
    /// What must still be equal, the next pair last.
    pending: Vec<Pending>,
}

enum Pending {
    Values(Value, Value),
    /// The rest of two lists of one length.
    Lists(List, List),
    /// The pairs before this one being equal, the values are not.
    Unequal,
}

impl Equality {
    pub fn new(a: Value, b: Value) -> Equality {
        Equality {
            pending: vec![Pending::Values(a, b)],
        }
    }

    /// Goes on until the answer is known or an impl must run. `answer` is
    /// what the impl the last step asked for answered.
    pub fn step<H: EqualHooks>(
        &mut self,
        hooks: &H,
        answer: Option<bool>,
    ) -> Result<Step<bool, H::Body>, Halt> {
        if answer == Some(false) {
            return Ok(Step::Done(false));
        }
        while let Some(next) = self.pending.pop() {
            let equal = match next {
                Pending::Unequal => false,
                Pending::Lists(a, b) => self.lists(&a, &b),
                Pending::Values(a, b) if a.is_boxed() || b.is_boxed() => {
                    // Two boxes are equal when they held one static type and
                    // their values are. A box and a value that is none held
                    // two different types.
                    if !(a.is_boxed() && b.is_boxed() && one_type(&a, &b)) {
                        false
                    } else if let Some(body) = body(hooks, &a, &b)? {
                        return Ok(ask(body, &a, &b));
                    } else {
                        self.push(a.unboxed(), b.unboxed())
                    }
                }
                Pending::Values(a, b) => {
                    let (a, b) = (embedded(&a), embedded(&b));
                    if let Some(body) = body(hooks, a, b)? {
                        return Ok(ask(body, a, b));
                    }
                    self.values(a, b)?
                }
            };
            if !equal {
                return Ok(Step::Done(false));
            }
        }
        Ok(Step::Done(true))
    }

    fn push(&mut self, a: &Value, b: &Value) -> bool {
        self.pending.push(Pending::Values(a.clone(), b.clone()));
        true
    }

    /// Whether two values can be equal, leaving their parts pending.
    fn values(&mut self, a: &Value, b: &Value) -> Result<bool, Halt> {
        Ok(match (a, b) {
            (Value::Unit, Value::Unit) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => float::eq(*a, *b),
            (Value::Byte(a), Value::Byte(b)) => a == b,
            (Value::Decimal(a), Value::Decimal(b)) => a.equals(b)?,
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Bytes(a), Value::Bytes(b)) => a == b,
            (Value::List(a), Value::List(b)) => a.len() == b.len() && self.lists(a, b),
            (Value::Record(a), Value::Record(b)) => self.records(a, b),
            _ => false,
        })
    }

    fn lists(&mut self, a: &List, b: &List) -> bool {
        if let (Some(x), Some(y), Some(a), Some(b)) = (a.first(), b.first(), a.rest(), b.rest()) {
            self.pending.push(Pending::Lists(a.clone(), b.clone()));
            self.push(x, y);
        }
        true
    }

    fn records(&mut self, a: &Record, b: &Record) -> bool {
        let (ad, bd) = (a.desc(), b.desc());
        if family(ad.kind) != family(bd.kind) || ad.short != bd.short {
            return false;
        }
        let (Some(av), Some(bv)) = (a.variant_desc(), b.variant_desc()) else {
            return match ad.kind {
                RecordKind::Tuple | RecordKind::Distinct => self.in_order(a, b),
                _ => self.by_name(a, b),
            };
        };
        if av.name != bv.name {
            return false;
        }
        match (av.shape, bv.shape) {
            (VariantShape::Bare, _) | (_, VariantShape::Bare) => av.shape == bv.shape,
            (VariantShape::Fields, VariantShape::Fields) => self.by_name(a, b),
            (VariantShape::Fields, _) => match (a.payload_struct(), b.payload()) {
                (Some(a), Some(b)) => self.push(&a.into(), b),
                _ => false,
            },
            (_, VariantShape::Fields) => match (a.payload(), b.payload_struct()) {
                (Some(a), Some(b)) => self.push(a, &b.into()),
                _ => false,
            },
            _ => self.in_order(a, b),
        }
    }

    fn in_order(&mut self, a: &Record, b: &Record) -> bool {
        let (af, bf) = (a.fields(), b.fields());
        if af.len() != bf.len() {
            return false;
        }
        for (a, b) in af.iter().zip(bf).rev() {
            self.push(a, b);
        }
        true
    }

    /// Fields compare by name, whatever order each value keeps them in.
    fn by_name(&mut self, a: &Record, b: &Record) -> bool {
        let names = &a.layout().fields;
        if *names == b.layout().fields {
            return self.in_order(a, b);
        }
        if a.fields().len() != b.fields().len() {
            return false;
        }
        let pairs = names.iter().zip(a.fields());
        for (name, a) in pairs.rev() {
            match b.field_named(name) {
                Some(b) => {
                    self.push(a, b);
                }
                None => self.pending.push(Pending::Unequal),
            }
        }
        true
    }
}

/// The impl that decides a pair: the one for the first value's type, when
/// both are of it.
fn body<H: EqualHooks>(hooks: &H, a: &Value, b: &Value) -> Result<Option<H::Body>, Halt> {
    match a.as_record() {
        Some(record) if one_type(a, b) => hooks.equal_body(record),
        _ => Ok(None),
    }
}

fn ask<F>(body: F, a: &Value, b: &Value) -> Step<bool, F> {
    Step::Call(body, vec![a.unboxed().clone(), b.unboxed().clone()])
}

fn one_type(a: &Value, b: &Value) -> bool {
    match (a.as_record(), b.as_record()) {
        (Some(a), Some(b)) => a.desc().name == b.desc().name,
        _ => false,
    }
}

/// The value an `embeds` variant carries, or the value itself.
fn embedded(value: &Value) -> &Value {
    let payload = |record: &Record| {
        let shape = record.variant_desc()?.shape;
        (shape == VariantShape::Embedded).then_some(())
    };
    match value {
        Value::Record(r) if payload(r).is_some() => r.payload().unwrap_or(value),
        _ => value,
    }
}

/// A named struct and an anonymous record can be equal: only their names
/// tell them apart.
fn family(kind: RecordKind) -> RecordKind {
    match kind {
        RecordKind::Anon => RecordKind::Struct,
        kind => kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layout, Prelude, Shared, Str, TypeDesc, VariantDesc};

    fn int(n: i64) -> Value {
        Value::Int(n.into())
    }

    fn equal(a: &Value, b: &Value) -> bool {
        match Equality::new(a.clone(), b.clone()).step(&(), None) {
            Ok(Step::Done(equal)) => equal,
            other => panic!("no hook was given, and got {other:?}"),
        }
    }

    fn structure(name: &str, fields: &[(&str, Value)]) -> Value {
        let layout = Layout {
            fields: fields.iter().map(|f| f.0.into()).collect(),
        };
        let desc = TypeDesc::structure(name.into(), Str::default(), layout);
        let values = fields.iter().map(|f| f.1.clone()).collect();
        Record::new(Shared::new(desc), values).unwrap().into()
    }

    #[test]
    fn scalars_compare_by_value() {
        assert!(equal(&Value::Float(f64::NAN), &Value::Float(f64::NAN)));
        assert!(equal(&Value::Float(-0.0), &Value::Float(0.0)));
        assert!(!equal(&int(1), &Value::Float(1.0)));
        assert!(equal(&Value::string("a"), &Value::string("a")));
    }

    #[test]
    fn structs_compare_by_short_name_and_field_name() {
        let a = structure("a.P", &[("x", int(1)), ("y", int(2))]);
        assert!(equal(
            &a,
            &structure("b.P", &[("y", int(2)), ("x", int(1))])
        ));
        assert!(!equal(
            &a,
            &structure("a.Q", &[("x", int(1)), ("y", int(2))])
        ));
        assert!(!equal(
            &a,
            &structure("a.P", &[("x", int(1)), ("z", int(2))])
        ));
        assert!(!equal(&a, &structure("a.P", &[("x", int(1))])));
    }

    #[test]
    fn a_function_equals_nothing() {
        let f = Value::Function(Shared::new(crate::Function { body: 1 }));
        assert!(!equal(&f, &f));
        let held = structure("a.P", &[("f", f)]);
        assert!(!equal(&held, &held));
    }

    #[test]
    fn a_variant_with_fields_equals_its_struct_payload() {
        let layout = Layout {
            fields: vec!["w".into()],
        };
        let of = |variant, field| {
            let desc = TypeDesc::enumeration("m.Shape".into(), Str::default(), vec![variant]);
            Value::from(Record::variant(Shared::new(desc), 0, vec![field]).unwrap())
        };
        let fields = of(VariantDesc::fields("Rect".into(), layout), int(1));
        let payload = structure("m.Rect", &[("w", int(1))]);
        let positional = of(
            VariantDesc::positional("Rect".into(), false),
            payload.clone(),
        );
        let embedded = of(VariantDesc::embedded("Rect".into()), payload.clone());
        assert!(equal(&fields, &positional));
        assert!(equal(&positional, &fields));
        assert!(equal(&embedded, &payload));
        assert!(!equal(&fields, &payload));
    }

    #[test]
    fn long_lists_compare_without_deep_calls() {
        let ones = |n| Value::List(List::onto((0..n).map(|_| int(1)), List::EMPTY));
        assert!(equal(&ones(300_000), &ones(300_000)));
        assert!(!equal(&ones(300_000), &ones(300_001)));
    }

    #[test]
    fn an_impl_is_asked_and_its_answer_goes_on() {
        struct Own;
        impl EqualHooks for Own {
            type Body = &'static str;
            fn equal_body(&self, record: &Record) -> Result<Option<&'static str>, Halt> {
                Ok((*record.desc().name == *"m.Id").then_some("equal"))
            }
        }
        let id = |n| structure("m.Id", &[("n", int(n))]);
        let prelude = Prelude::default();
        let list = |last| {
            let items = [prelude.option(Some(id(1))), prelude.option(Some(id(last)))];
            Value::List(List::onto(items, List::EMPTY))
        };
        let mut walk = Equality::new(list(2), list(3));
        let args = match walk.step(&Own, None) {
            Ok(Step::Call("equal", args)) => args,
            other => panic!("want a call, got {other:?}"),
        };
        assert!(equal(&args[0], &id(1)) && equal(&args[1], &id(1)));
        assert!(matches!(walk.step(&Own, Some(true)), Ok(Step::Call(_, _))));
        assert!(matches!(
            walk.step(&Own, Some(false)),
            Ok(Step::Done(false))
        ));
    }
}
