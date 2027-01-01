//! Equality, as a resumable walk.
//!
//! A NaN equals a NaN, `-0.0` equals `0.0`, a Decimal compares by its value,
//! and a type is told by its short name. A function equals nothing, itself
//! included, so no two values are equal because they are one allocation.

use nomi_num::float;

use crate::desc::{RecordKind, VariantShape};
use crate::stack::Stack;
use crate::{Elements, Halt, KeyHooks, Map, Record, Step, Value};

/// One comparison in progress.
pub struct Equality {
    /// What must still be equal, the next pair last.
    pending: Stack<Pending>,
}

enum Pending {
    Values(Value, Value),
    /// The rest of two sequences of one length.
    Elements(Elements, Elements),
    /// The entries of the first map from this position on, each of which the
    /// second must have.
    Entries(Map, Map, usize),
    /// The entry of the first map at `at` and that of the second at `other`,
    /// whose keys are being compared. Where they are not equal, another key
    /// of the second map can be.
    Entry {
        a: Map,
        b: Map,
        at: usize,
        other: usize,
    },
    /// The pairs before this one being equal, the values are not.
    Unequal,
}

impl Equality {
    pub fn new(a: Value, b: Value) -> Equality {
        Equality {
            pending: Stack::of(Pending::Values(a, b)),
        }
    }

    /// Goes on until the answer is known or an impl must run. `answer` is
    /// what the impl the last step asked for answered.
    pub fn step<H: KeyHooks>(
        &mut self,
        hooks: &H,
        answer: Option<Value>,
    ) -> Result<Step<bool, H::Body>, Halt> {
        match answer {
            Some(Value::Bool(false)) if !self.next_key() => return Ok(Step::Done(false)),
            None | Some(Value::Bool(_)) => {}
            Some(other) => {
                let what = format!("an Equatable impl answered {other:?}");
                return Err(Halt::malformed(what));
            }
        }
        while let Some(next) = self.pending.pop() {
            let equal = match next {
                Pending::Unequal => false,
                Pending::Elements(a, b) => self.elements(a, b),
                Pending::Entries(a, b, at) => match a.hash_at(at) {
                    Some(hash) => {
                        let other = b.last_of(hash);
                        self.keys(a, b, at, other)
                    }
                    None => true,
                },
                Pending::Entry { a, b, at, other } => {
                    let values = a.entry(at).zip(b.entry(other));
                    let values = values.map(|((_, v), (_, w))| (v.clone(), w.clone()));
                    self.pending.push(Pending::Entries(a, b, at + 1));
                    values.is_some_and(|(v, w)| self.push(&v, &w))
                }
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
            if !equal && !self.next_key() {
                return Ok(Step::Done(false));
            }
        }
        Ok(Step::Done(true))
    }

    fn push(&mut self, a: &Value, b: &Value) -> bool {
        self.pending.push(Pending::Values(a.clone(), b.clone()));
        true
    }

    /// Compares the key of `a` at `at` with that of `b` at `other`.
    fn keys(&mut self, a: Map, b: Map, at: usize, other: Option<usize>) -> bool {
        let keys = other.and_then(|other| {
            let (sought, held) = (a.entry(at)?.0, b.entry(other)?.0);
            Some((other, held.clone(), sought.clone()))
        });
        let Some((other, held, sought)) = keys else {
            return false;
        };
        self.pending.push(Pending::Entry { a, b, at, other });
        self.push(&held, &sought)
    }

    /// After two unequal values, goes back to the last pair of keys that
    /// they were compared for and on to the next key it could be. Answers
    /// whether there was one.
    fn next_key(&mut self) -> bool {
        while let Some(next) = self.pending.pop() {
            if let Pending::Entry { a, b, at, other } = next {
                let before = b.before(other);
                if self.keys(a, b, at, before) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether two values can be equal, leaving their parts pending.
    fn values(&mut self, a: &Value, b: &Value) -> Result<bool, Halt> {
        if let Some(equal) = equal_scalars(a, b) {
            return Ok(equal);
        }
        Ok(match (a, b) {
            (Value::Decimal(a), Value::Decimal(b)) => a.equals(b)?,
            (Value::List(a), Value::List(b)) => {
                let [x, y] = [a, b].map(|xs| Elements::List(xs.clone()));
                a.len() == b.len() && self.elements(x, y)
            }
            (Value::Vector(a), Value::Vector(b)) => {
                let [x, y] = [a, b].map(|xs| Elements::Vector(xs.clone(), 0));
                a.len() == b.len() && self.elements(x, y)
            }
            (Value::Map(a), Value::Map(b)) => {
                self.pending.push(Pending::Entries(a.clone(), b.clone(), 0));
                a.len() == b.len()
            }
            (Value::Handle(a), Value::Handle(b)) => match (a.key(), b.key()) {
                (Some(x), Some(y)) => a.type_name() == b.type_name() && self.push(&x, &y),
                _ => a.same(b),
            },
            _ => match (a.as_record(), b.as_record()) {
                (Some(a), Some(b)) => self.records(a, b),
                _ => false,
            },
        })
    }

    fn elements(&mut self, mut a: Elements, mut b: Elements) -> bool {
        if let (Some(x), Some(y)) = (a.next(), b.next()) {
            self.pending.push(Pending::Elements(a, b));
            self.push(&x, &y);
        }
        true
    }

    fn records(&mut self, a: Record, b: Record) -> bool {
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
                (Some(a), Some(b)) => self.push(&a, b),
                _ => false,
            },
            (_, VariantShape::Fields) => match (a.payload(), b.payload_struct()) {
                (Some(a), Some(b)) => self.push(a, &b),
                _ => false,
            },
            _ => self.in_order(a, b),
        }
    }

    fn in_order(&mut self, a: Record, b: Record) -> bool {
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
    fn by_name(&mut self, a: Record, b: Record) -> bool {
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

/// Whether two values with no parts are equal, or `None` when one of them has
/// some, or a Decimal's digits.
#[inline(always)]
pub fn equal_scalars(a: &Value, b: &Value) -> Option<bool> {
    Some(match (a, b) {
        (Value::Unit, Value::Unit) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => float::eq(*a, *b),
        (Value::Byte(a), Value::Byte(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Bytes(a), Value::Bytes(b)) => a == b,
        _ => return None,
    })
}

/// The impl that decides a pair: the one for the first value's type, when
/// both are of it.
fn body<H: KeyHooks>(hooks: &H, a: &Value, b: &Value) -> Result<Option<H::Body>, Halt> {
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
pub(crate) fn embedded(value: &Value) -> &Value {
    let embeds = |record: &Record| {
        let variant = record.variant_desc();
        variant.is_some_and(|v| v.shape == VariantShape::Embedded)
    };
    let holder = value.as_record().filter(embeds);
    holder.and_then(Record::payload).unwrap_or(value)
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
    use crate::{Find, Layout, List, Prelude, Shared, Str, TypeDesc, VariantDesc};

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
        let values: Vec<_> = fields.iter().map(|f| f.1.clone()).collect();
        Record::new(Shared::new(desc), values).unwrap()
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
        let f = Value::Function(Shared::new(crate::Function::default()));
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
            Record::variant(Shared::new(desc), 0, vec![field]).unwrap()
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
    fn maps_compare_by_entry_and_not_by_order() {
        let key = nomi_text::hash::HashKey::from_seed(1, 2);
        let map = |entries: &[(i64, i64)]| {
            let put = |map, &(k, v): &(i64, i64)| {
                let mut find = Find::new(key, map, int(k));
                match find.step(&(), None) {
                    Ok(Step::Done(found)) => find.put(found, int(v)),
                    other => panic!("no hook was given, and got {other:?}"),
                }
            };
            Value::Map(entries.iter().fold(Map::default(), put))
        };
        let a = map(&[(1, 10), (2, 20)]);
        assert!(equal(&a, &map(&[(2, 20), (1, 10)])));
        assert!(!equal(&a, &map(&[(2, 20), (1, 11)])));
        assert!(!equal(&a, &map(&[(2, 20), (3, 10)])));
        assert!(!equal(&a, &map(&[(1, 10)])));
        assert!(equal(&map(&[]), &map(&[])));
        let vector = |items: &[i64]| {
            let items: Vec<Value> = items.iter().map(|&n| int(n)).collect();
            Value::Vector(items.into())
        };
        assert!(equal(&vector(&[1, 2]), &vector(&[1, 2])));
        assert!(!equal(&vector(&[1, 2]), &vector(&[1, 3])));
        assert!(!equal(&vector(&[]), &Value::List(List::EMPTY)));
    }

    /// Two keys of one hash, in either order, find each other. A map is
    /// itself a key here, so the search for one key runs inside another's.
    #[test]
    fn keys_of_one_hash_are_each_tried() {
        let map = |entries: Vec<(Value, i64)>| {
            let mut map = Map::default();
            for (k, v) in entries {
                map.put(None, 7, k, int(v));
            }
            Value::Map(map)
        };
        let inner = |a, b| map(vec![(int(a), 0), (int(b), 0)]);
        let a = map(vec![(inner(1, 2), 1), (inner(1, 3), 2), (inner(4, 1), 3)]);
        let b = map(vec![(inner(1, 4), 3), (inner(3, 1), 2), (inner(2, 1), 1)]);
        assert!(equal(&a, &b));
        let c = map(vec![(inner(1, 4), 3), (inner(3, 1), 1), (inner(2, 1), 2)]);
        assert!(!equal(&a, &c));
    }

    #[test]
    fn an_impl_is_asked_and_its_answer_goes_on() {
        struct Own;
        impl KeyHooks for Own {
            type Body = &'static str;
            fn hash_body(&self, _: Record) -> Result<Option<&'static str>, Halt> {
                Ok(None)
            }
            fn equal_body(&self, record: Record) -> Result<Option<&'static str>, Halt> {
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
        assert!(matches!(
            walk.step(&Own, Some(Value::Bool(true))),
            Ok(Step::Call(_, _))
        ));
        assert!(matches!(
            walk.step(&Own, Some(Value::Bool(false))),
            Ok(Step::Done(false))
        ));
    }
}
