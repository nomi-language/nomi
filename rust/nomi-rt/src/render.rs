//! Rendering: `rt.shapeText`, the structural Display and Debug, as a
//! resumable walk.
//!
//! A value reads as the literal that builds it. The two renderings are one
//! walk with different leaves: a String raw or quoted, a Decimal `1.50` or
//! `1.50d`.

use std::fmt::Write as _;

use nomi_num::float;

use crate::desc::{short_type_name, RecordKind, VariantDesc, VariantShape};
use crate::{string_literal, Halt, List, Record, Step, Str, Value};

/// The name a Bytes value's impls are recorded under.
pub const BYTES: &str = "bytes.Bytes";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaves {
    Display,
    Debug,
}

/// How a rendering descends from a value to one of its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// A List's element.
    Elem,
    /// A tuple's slot.
    Slot(usize),
    /// A struct's or an anonymous record's field.
    Field(&'a str),
    /// A variant's payload, or the named one of its fields.
    Payload {
        variant: &'a str,
        field: Option<&'a str>,
    },
    /// A distinct's inner value.
    Inner,
}

/// The program's own `Display` or `Debug` impls.
///
/// A value of an `embeds` enum is its embedded value at run time, and only
/// the position it sits at says which of the two types' impls renders it. So
/// each value is asked about with an `At`, which the hooks carry from a value
/// to its parts.
pub trait RenderHooks {
    /// A position in the rendered value.
    type At: Clone;
    /// A function the engine can call.
    type Body;

    /// The position of `part` of the value at `at`.
    fn part(&self, at: &Self::At, part: Part<'_>) -> Self::At;

    /// The impl that renders `value` at `at`, or `None` when it renders by
    /// its shape. A box is asked about first, then what it holds.
    fn body(&self, value: &Value, at: &Self::At) -> Result<Option<Self::Body>, Halt>;
}

/// The impls of a program that wrote none.
impl RenderHooks for () {
    type At = ();
    type Body = std::convert::Infallible;

    fn part(&self, _: &(), _: Part<'_>) {}

    fn body(&self, _: &Value, _: &()) -> Result<Option<Self::Body>, Halt> {
        Ok(None)
    }
}

/// One rendering in progress.
pub struct Rendering<At> {
    leaves: Leaves,
    out: String,
    /// What is still to write, the next piece last.
    pending: Vec<Pending<At>>,
}

enum Pending<At> {
    Text(&'static str),
    /// A field's name and the `: ` after it.
    Label(Str),
    Value(Value, At),
    /// The rest of a list after an element: `, ` before each and `]` last.
    Rest(List, At),
}

impl<At: Clone> Rendering<At> {
    pub fn new(leaves: Leaves, value: Value, at: At) -> Rendering<At> {
        Rendering {
            leaves,
            out: String::new(),
            pending: vec![Pending::Value(value, at)],
        }
    }

    /// Goes on until the text is whole or an impl must run. `answer` is the
    /// text the impl the last step asked for answered.
    pub fn step<H: RenderHooks<At = At>>(
        &mut self,
        hooks: &H,
        answer: Option<&str>,
    ) -> Result<Step<Str, H::Body>, Halt> {
        self.out.push_str(answer.unwrap_or_default());
        while let Some(next) = self.pending.pop() {
            match next {
                Pending::Text(text) => self.out.push_str(text),
                Pending::Label(name) => {
                    self.out.push_str(&name);
                    self.out.push_str(": ");
                }
                Pending::Rest(rest, at) => match (rest.first(), rest.rest()) {
                    (Some(first), Some(rest)) => {
                        self.out.push_str(", ");
                        self.pending.push(Pending::Rest(rest.clone(), at.clone()));
                        self.pending.push(Pending::Value(first.clone(), at));
                    }
                    _ => self.out.push(']'),
                },
                Pending::Value(value, at) => {
                    let mut body = hooks.body(&value, &at)?;
                    if body.is_none() && value.is_boxed() {
                        body = hooks.body(value.unboxed(), &at)?;
                    }
                    if let Some(body) = body {
                        return Ok(Step::Call(body, vec![value.unboxed().clone()]));
                    }
                    self.shape(hooks, value.unboxed(), &at)?;
                }
            }
        }
        Ok(Step::Done(std::mem::take(&mut self.out).into()))
    }

    /// Writes a value by its shape, leaving its parts pending.
    fn shape<H: RenderHooks<At = At>>(
        &mut self,
        hooks: &H,
        value: &Value,
        at: &At,
    ) -> Result<(), Halt> {
        // Writing to a String does not fail.
        let _ = match value {
            Value::Unit => write!(self.out, "Unit"),
            Value::Bool(true) => write!(self.out, "True"),
            Value::Bool(false) => write!(self.out, "False"),
            Value::Int(n) => write!(self.out, "{n}"),
            Value::Float(x) => write!(self.out, "{}", float::format_float(*x)),
            Value::Byte(b) => write!(self.out, "{b}"),
            Value::Bytes(octets) => write!(self.out, "{}", bytes_text(octets)),
            Value::Function(_) => write!(self.out, "<function>"),
            Value::Decimal(d) => match self.leaves {
                Leaves::Display => write!(self.out, "{d}"),
                Leaves::Debug => write!(self.out, "{}", d.inspect()),
            },
            Value::String(s) => match self.leaves {
                Leaves::Display => write!(self.out, "{}", &**s),
                Leaves::Debug => write!(self.out, "{}", string_literal(s)?),
            },
            Value::List(xs) => {
                self.out.push('[');
                match (xs.first(), xs.rest()) {
                    (Some(first), Some(rest)) => {
                        let at = hooks.part(at, Part::Elem);
                        self.pending.push(Pending::Rest(rest.clone(), at.clone()));
                        self.pending.push(Pending::Value(first.clone(), at));
                    }
                    _ => self.out.push(']'),
                }
                Ok(())
            }
            Value::Record(r) => return self.record(hooks, r, at),
        };
        Ok(())
    }

    fn record<H: RenderHooks<At = At>>(
        &mut self,
        hooks: &H,
        r: &Record,
        at: &At,
    ) -> Result<(), Halt> {
        let desc = r.desc();
        if let Some(v) = r.variant_desc() {
            self.variant(hooks, r, v, at);
            return Ok(());
        }
        match desc.kind {
            RecordKind::Tuple => self.slots(hooks, r, at),
            RecordKind::Distinct => {
                self.out.push_str(&desc.short);
                if let Some(inner) = r.fields().first() {
                    self.call(hooks, inner, desc.spread, hooks.part(at, Part::Inner));
                }
            }
            // A Set is its members, which a Map holds.
            _ if *desc.name == *"sets.Set" => return Err(Halt::unsupported("render Set")),
            _ => {
                self.out.push_str(&desc.short);
                self.named(r, |name| hooks.part(at, Part::Field(name)));
            }
        }
        Ok(())
    }

    fn variant<H: RenderHooks<At = At>>(
        &mut self,
        hooks: &H,
        r: &Record,
        v: &VariantDesc,
        at: &At,
    ) {
        let part = |field: Option<&str>| {
            let variant = &v.name;
            hooks.part(at, Part::Payload { variant, field })
        };
        match (v.shape, r.payload()) {
            (VariantShape::Embedded, Some(payload)) => {
                self.pending
                    .push(Pending::Value(payload.clone(), part(None)));
            }
            (VariantShape::Fields, _) => {
                self.out.push_str(short_type_name(&v.name));
                self.named(r, |name| part(Some(name)));
            }
            (_, Some(payload)) => {
                self.out.push_str(&v.name);
                self.call(hooks, payload, v.spread, part(None));
            }
            (_, None) => self.out.push_str(&v.name),
        }
    }

    /// The arguments of a declared type's call form. A payload written as a
    /// tuple of its parts is those parts.
    fn call<H: RenderHooks<At = At>>(&mut self, hooks: &H, payload: &Value, spread: bool, at: At) {
        match payload {
            Value::Record(t) if spread && t.desc().kind == RecordKind::Tuple => {
                self.slots(hooks, t, &at);
            }
            _ => {
                self.out.push('(');
                self.pending.push(Pending::Text(")"));
                self.pending.push(Pending::Value(payload.clone(), at));
            }
        }
    }

    fn slots<H: RenderHooks<At = At>>(&mut self, hooks: &H, r: &Record, at: &At) {
        self.out.push('(');
        self.pending.push(Pending::Text(")"));
        for (i, field) in r.fields().iter().enumerate().rev() {
            let at = hooks.part(at, Part::Slot(i));
            self.pending.push(Pending::Value(field.clone(), at));
            if i > 0 {
                self.pending.push(Pending::Text(", "));
            }
        }
    }

    fn named(&mut self, r: &Record, at: impl Fn(&str) -> At) {
        self.out.push('{');
        self.pending.push(Pending::Text("}"));
        let names = &r.layout().fields;
        for (i, (name, field)) in names.iter().zip(r.fields()).enumerate().rev() {
            self.pending.push(Pending::Value(field.clone(), at(name)));
            self.pending.push(Pending::Label(name.clone()));
            if i > 0 {
                self.pending.push(Pending::Text(", "));
            }
        }
    }
}

/// `<<97, 98>>`
fn bytes_text(octets: &[u8]) -> String {
    let parts: Vec<String> = octets.iter().map(u8::to_string).collect();
    format!("<<{}>>", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layout, Prelude, Shared, TypeDesc};

    fn int(n: i64) -> Value {
        Value::Int(n.into())
    }

    fn text(leaves: Leaves, value: &Value) -> String {
        match Rendering::new(leaves, value.clone(), ()).step(&(), None) {
            Ok(Step::Done(text)) => text.to_string(),
            other => panic!("no hook was given, and got {other:?}"),
        }
    }

    fn record(desc: TypeDesc, fields: Vec<Value>) -> Value {
        Record::new(Shared::new(desc), fields).unwrap().into()
    }

    fn list(items: impl IntoIterator<Item = Value, IntoIter: DoubleEndedIterator>) -> Value {
        Value::List(List::onto(items, List::EMPTY))
    }

    fn fields(names: &[&str]) -> Layout {
        Layout {
            fields: names.iter().map(|n| (*n).into()).collect(),
        }
    }

    #[test]
    fn each_shape_reads_as_the_literal_that_builds_it() {
        let price = Value::Decimal(Shared::new(
            nomi_num::Decimal::parse_lexeme("1.50").unwrap(),
        ));
        let pair = || record(TypeDesc::tuple(2), vec![int(3), Value::string("a")]);
        let point = TypeDesc::structure("m.Point".into(), Str::default(), fields(&["y", "x"]));
        let anon = TypeDesc::anonymous(vec!["a".into(), "b".into()]);
        let distinct = |spread| TypeDesc::distinct("m.Coord".into(), Str::default(), spread);
        let cases = [
            (Value::Unit, "Unit", "Unit"),
            (Value::Bool(true), "True", "True"),
            (Value::Float(2.0), "2.0", "2.0"),
            (Value::Byte(7), "7", "7"),
            (Value::Bytes(b"ab"[..].into()), "<<97, 98>>", "<<97, 98>>"),
            (Value::Bytes(b""[..].into()), "<<>>", "<<>>"),
            (Value::string("hi"), "hi", "\"hi\""),
            (price, "1.50", "1.50d"),
            (list([]), "[]", "[]"),
            (list([int(1), int(2), int(3)]), "[1, 2, 3]", "[1, 2, 3]"),
            (pair(), "(3, a)", "(3, \"a\")"),
            (
                record(point, vec![int(2), int(1)]),
                "Point{y: 2, x: 1}",
                "Point{y: 2, x: 1}",
            ),
            (
                record(anon, vec![int(1), list([])]),
                "{a: 1, b: []}",
                "{a: 1, b: []}",
            ),
            (
                record(distinct(true), vec![pair()]),
                "Coord(3, a)",
                "Coord(3, \"a\")",
            ),
            (
                record(distinct(false), vec![pair()]),
                "Coord((3, a))",
                "Coord((3, \"a\"))",
            ),
            (
                record(TypeDesc::marker("m.Meters".into()), vec![]),
                "Meters",
                "Meters",
            ),
            (Prelude::default().option(None), "None", "None"),
            (
                Prelude::default().option(Some(Value::string("x"))),
                "Some(x)",
                "Some(\"x\")",
            ),
        ];
        for (value, display, debug) in cases {
            assert_eq!(text(Leaves::Display, &value), display);
            assert_eq!(text(Leaves::Debug, &value), debug);
        }
    }

    #[test]
    fn a_deep_value_renders_without_deep_calls() {
        let desc = Shared::new(TypeDesc::distinct("m.W".into(), Str::default(), false));
        let mut value = int(1);
        for _ in 0..200_000 {
            value = Record::new(desc.clone(), vec![value]).unwrap().into();
        }
        assert_eq!(text(Leaves::Debug, &value).len(), 200_000 * 3 + 1);
    }

    /// Owns `m.Id` everywhere but at a field named `raw`.
    struct Own;

    impl RenderHooks for Own {
        type At = bool;
        type Body = ();

        fn part(&self, at: &bool, part: Part<'_>) -> bool {
            *at || part == Part::Field("raw")
        }

        fn body(&self, value: &Value, raw: &bool) -> Result<Option<()>, Halt> {
            let owned = value.as_record().is_some_and(|r| *r.desc().name == *"m.Id");
            Ok((owned && !raw).then_some(()))
        }
    }

    #[test]
    fn an_impl_writes_its_part_and_the_walk_goes_on() {
        let id = |n| {
            let desc = TypeDesc::distinct("m.Id".into(), Str::default(), false);
            record(desc, vec![int(n)])
        };
        let holder =
            TypeDesc::structure("m.Holder".into(), Str::default(), fields(&["ids", "raw"]));
        let value = record(holder, vec![list([id(1), id(2)]), list([id(3)])]);
        let mut walk = Rendering::new(Leaves::Display, value, false);
        let mut asked = 0;
        let mut answer = None;
        let text = loop {
            match walk.step(&Own, answer.as_deref()) {
                Ok(Step::Done(text)) => break text,
                Ok(Step::Call((), args)) => {
                    asked += 1;
                    let inner = args[0].as_record().and_then(|r| r.fields().first());
                    answer = Some(format!("#{:?}", inner.unwrap()));
                }
                Err(halt) => panic!("{halt:?}"),
            }
        };
        assert_eq!(asked, 2);
        assert_eq!(&*text, "Holder{ids: [#1, #2], raw: [Id(3)]}");
    }
}
