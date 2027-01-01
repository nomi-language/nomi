//! The closed set of values.

use std::borrow::Borrow;
use std::fmt;
use std::ops::Deref;
use std::sync::LazyLock;

use nomi_num::{Decimal, Int};

use crate::desc::{Layout, RecordKind, TypeDesc, VariantDesc, VariantShape};
use crate::handle::Handle;
use crate::list::List;
use crate::map::Map;
use crate::seq::Seq;
use crate::stack::Stack;
use crate::values::Values;
use crate::vector::Vector;
use crate::Shared;

/// A Nomi value, which takes two words: which kind it is, and a number or a
/// pointer. Every step of a program moves some, and two words move in
/// registers, so a kind that needs more keeps it behind its pointer.
#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Unit,
    Bool(bool),
    Int(Int),
    Float(f64),
    Byte(u8),
    Decimal(Shared<Decimal>),
    String(Str),
    Bytes(Bytes),
    List(List),
    Vector(Vector),
    Map(Map),
    /// A std Set and a std Range are records too ([`crate::Prelude`]).
    Record(Shared<Record>),
    Function(Shared<Function>),
    /// An `Iter<T>` whose elements are made when something asks for them.
    Seq(Shared<Seq>),
    /// What a callback answered that has no answer for its element
    /// (`continue`). Only the iteration that calls one reads this and `Stop`.
    Skip,
    /// What a callback answered that wants no element after this one: a
    /// `break v`, or a `break` with no answer.
    Stop(Option<Shared<Value>>),
    /// A thing of the host's, which a program holds and cannot look into.
    Handle(Handle),
}

/// Text, which is UTF-8.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Str(Shared<String>);

impl Str {
    /// Whether both are references to one string.
    #[inline(always)]
    pub(crate) fn same(&self, other: &Str) -> bool {
        Shared::ptr_eq(&self.0, &other.0)
    }

    /// `==`, which takes one look when both are references to one string.
    #[inline(always)]
    fn is(&self, other: &Str) -> bool {
        self.same(other) || **self == **other
    }
}

impl Default for Str {
    fn default() -> Str {
        String::new().into()
    }
}

/// The texts of one ASCII character. A walk over a text gives one for most
/// of its characters, and so has no memory to take or to free for them.
static ONES: LazyLock<[Str; 128]> =
    LazyLock::new(|| std::array::from_fn(|octet| Str(Shared::new(char::from(octet as u8).into()))));

impl From<&str> for Str {
    #[inline]
    fn from(text: &str) -> Str {
        let one = match text.as_bytes() {
            [octet] => ONES.get(usize::from(*octet)),
            _ => None,
        };
        match one {
            Some(one) => one.clone(),
            None => text.to_owned().into(),
        }
    }
}

impl From<String> for Str {
    fn from(text: String) -> Str {
        Str(Shared::new(text))
    }
}

impl Deref for Str {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Str {
    fn borrow(&self) -> &str {
        self
    }
}

impl fmt::Debug for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

/// Octets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bytes(Shared<Box<[u8]>>);

impl From<&[u8]> for Bytes {
    fn from(octets: &[u8]) -> Bytes {
        Bytes(Shared::new(octets.into()))
    }
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

/// What a function value runs, by the engine's own names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Func(u32),
    /// It is the `yield` of one walk: it gives its argument to whatever
    /// drives the walk.
    Yield(u64),
}

impl Default for Body {
    fn default() -> Body {
        Body::Func(0)
    }
}

/// A function value. Only the engine that made one can call it.
#[derive(Default)]
pub struct Function {
    pub body: Body,
    /// How many arguments a call gives it.
    pub arity: usize,
    /// The body takes the function value itself after its arguments. The
    /// value cannot hold itself, so the call gives it.
    pub recursive: bool,
    /// What the body takes last.
    pub captures: Values,
    /// The app fields its body reads, when it keeps the ones in force where
    /// it was made.
    pub app: Option<Shared<Record>>,
}

/// A struct, anonymous record, tuple, variant, distinct or box.
///
/// A record always fits its descriptor: [`Record::new`] and
/// [`Record::variant`] make no other.
#[derive(Clone)]
pub struct Record {
    desc: Shared<TypeDesc>,
    tag: usize,
    fields: Values,
}

impl Record {
    /// A record that is no enum's, from one value for each field, or `None`
    /// when they do not fit `desc`.
    pub fn new(desc: Shared<TypeDesc>, fields: impl Into<Values>) -> Option<Record> {
        let fields = fields.into();
        let fits = desc.kind != RecordKind::Enum && desc.layout.fields.len() == fields.len();
        fits.then_some(Record {
            desc,
            tag: 0,
            fields,
        })
    }

    /// The variant `tag` of an enum, or `None` when `desc` has no such
    /// variant or it carries another number of fields.
    pub fn variant(
        desc: Shared<TypeDesc>,
        tag: usize,
        fields: impl Into<Values>,
    ) -> Option<Record> {
        let fields = fields.into();
        let fits = desc
            .variants
            .get(tag)
            .is_some_and(|v| v.layout.fields.len() == fields.len());
        fits.then_some(Record { desc, tag, fields })
    }

    pub fn desc(&self) -> &TypeDesc {
        &self.desc
    }

    /// Whether it is a variant `tag` of the type that `desc` describes, or a
    /// record of it, whose tag is 0. False says only that its descriptor is
    /// another one.
    #[inline(always)]
    pub fn is_of(&self, desc: &Shared<TypeDesc>, tag: usize) -> bool {
        Shared::ptr_eq(&self.desc, desc) && self.tag == tag
    }

    pub fn fields(&self) -> &[Value] {
        &self.fields
    }

    /// The variant this is of, or `None` for a record that is no enum's.
    pub fn variant_desc(&self) -> Option<&VariantDesc> {
        self.desc.variants.get(self.tag)
    }

    /// The variant's name when this is a variant of the enum `name`, a
    /// qualified name.
    pub fn variant_of(&self, name: &str) -> Option<&str> {
        let variant = self.variant_desc()?;
        (*self.desc.name == *name).then_some(&variant.name)
    }

    /// Whether this is the variant `variant` of the enum `of`, a qualified
    /// name. `near` is the tag the caller expects that variant to have, and
    /// where it does, its name says what this one is not.
    #[inline(always)]
    pub fn is_variant(&self, of: &Str, variant: &Str, near: usize) -> bool {
        let variants = &self.desc.variants;
        self.desc.name.is(of)
            && match variants.get(near) {
                Some(v) if v.name.is(variant) => self.tag == near,
                _ => variants.get(self.tag).is_some_and(|v| v.name.is(variant)),
            }
    }

    /// The names of the fields this value holds.
    pub fn layout(&self) -> &Layout {
        self.variant_desc().map_or(&self.desc.layout, |v| &v.layout)
    }

    pub fn field_named(&self, name: &str) -> Option<&Value> {
        self.fields.get(self.layout().index_of(name)?)
    }

    /// The one payload of a positional or embedded variant.
    pub fn payload(&self) -> Option<&Value> {
        match self.variant_desc()?.shape {
            VariantShape::Positional | VariantShape::Embedded => self.fields.first(),
            VariantShape::Bare | VariantShape::Fields => None,
        }
    }

    /// The whole payload of a variant with named fields, as the struct named
    /// after the variant.
    pub fn payload_struct(&self) -> Option<Record> {
        let desc = self.variant_desc()?.payload.clone()?;
        Record::new(desc, self.fields.clone())
    }

    /// The fields to change in place, and their names. A record that
    /// something else holds is copied first.
    #[inline(always)]
    pub fn to_change(this: &mut Shared<Record>) -> (&Layout, &mut [Value]) {
        let Record { desc, tag, fields } = Shared::make_mut(this);
        let variant = desc.variants.get(*tag);
        (variant.map_or(&desc.layout, |v| &v.layout), fields)
    }

    /// The field at `at` of a record that nothing else holds, which has Unit
    /// in its place from here on. `None` when something else does.
    pub fn take(this: &mut Shared<Record>, at: usize) -> Option<Value> {
        let record = Shared::get_mut(this)?;
        record.fields.get_mut(at).map(std::mem::take)
    }

    /// The field at `at`, moved out of a record that nothing else holds.
    pub fn into_field(mut self: Shared<Record>, at: usize) -> Option<Value> {
        match Shared::get_mut(&mut self) {
            Some(record) => record.fields.get_mut(at).map(std::mem::take),
            None => self.fields.get(at).cloned(),
        }
    }
}

impl From<Record> for Value {
    fn from(record: Record) -> Value {
        Value::Record(Shared::new(record))
    }
}

impl Value {
    pub fn string(text: impl Into<Str>) -> Value {
        Value::String(text.into())
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&Str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&List> {
        match self {
            Value::List(xs) => Some(xs),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&Map> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_record(&self) -> Option<&Shared<Record>> {
        match self {
            Value::Record(r) => Some(r),
            _ => None,
        }
    }

    /// The struct of the declared type `name`, a qualified name.
    pub fn as_struct(&self, name: &str) -> Option<&Shared<Record>> {
        self.as_record()
            .filter(|r| r.desc.kind == RecordKind::Struct && *r.desc.name == *name)
    }

    /// The record of an enum's variant.
    pub fn as_variant(&self) -> Option<&Shared<Record>> {
        self.as_record().filter(|r| r.desc.kind == RecordKind::Enum)
    }

    /// The value a box holds, or the value itself.
    pub fn unboxed(&self) -> &Value {
        match self {
            Value::Record(r) if r.desc.kind == RecordKind::Boxed => {
                r.fields.first().unwrap_or(self)
            }
            _ => self,
        }
    }

    pub fn is_boxed(&self) -> bool {
        self.as_record()
            .is_some_and(|r| r.desc.kind == RecordKind::Boxed)
    }

    /// What kind of value this is, for a message about a malformed image.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Unit => "Unit",
            Value::Bool(_) => "Bool",
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Byte(_) => "Byte",
            Value::Decimal(_) => "Decimal",
            Value::String(_) => "String",
            Value::Bytes(_) => "Bytes",
            Value::List(_) => "List",
            Value::Vector(_) => "Vector",
            Value::Map(_) => "Map",
            Value::Function(_) => "function",
            Value::Seq(_) => "sequence",
            Value::Skip | Value::Stop(_) => "control signal",
            Value::Handle(_) => "handle",
            Value::Record(r) => match r.desc.kind {
                RecordKind::Struct => "struct",
                RecordKind::Anon => "anonymous record",
                RecordKind::Tuple => "tuple",
                RecordKind::Enum => "variant",
                RecordKind::Distinct => "distinct",
                RecordKind::Boxed => "box",
            },
        }
    }

    /// Whether it is all in its two words: there is nothing to free, and
    /// no count to change, with it.
    #[inline(always)]
    pub fn is_plain(&self) -> bool {
        match self {
            Value::Unit | Value::Bool(_) | Value::Float(_) | Value::Byte(_) => true,
            Value::Int(n) => n.is_small(),
            _ => false,
        }
    }

    /// `clone`, with the values that are plain copied where it is called.
    #[inline(always)]
    pub fn another(&self) -> Value {
        match self {
            Value::Unit => Value::Unit,
            Value::Bool(b) => Value::Bool(*b),
            Value::Float(x) => Value::Float(*x),
            Value::Int(n) => match n.as_i64() {
                Some(n) => Value::Int(n.into()),
                None => self.clone(),
            },
            _ => self.clone(),
        }
    }

    /// Drops it, and a plain value where this is called: Rust otherwise calls a
    /// function to find out that there is nothing to free.
    #[inline(always)]
    pub fn free(self) {
        match self.is_plain() {
            true => std::mem::forget(self),
            false => drop(self),
        }
    }

    /// Whether dropping this value would free others with it.
    #[inline(always)]
    pub(crate) fn owns_more(&self) -> bool {
        !self.is_plain() && self.holds_others()
    }

    fn holds_others(&self) -> bool {
        match self {
            Value::List(xs) => xs.is_last_holder(),
            Value::Vector(xs) => xs.is_last_holder(),
            Value::Map(m) => m.is_last_holder(),
            Value::Record(r) => Shared::strong_count(r) == 1 && !r.fields.is_empty(),
            Value::Function(f) => Shared::strong_count(f) == 1 && f.holds_values(),
            Value::Seq(s) => Shared::strong_count(s) == 1,
            Value::Handle(h) => h.is_last_holder(),
            _ => false,
        }
    }
}

/// Scalars show their value and everything else its kind, so that printing
/// one never walks it.
impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::String(s) => write!(f, "{s:?}"),
            Value::Record(r) => write!(f, "<{} {}>", self.kind(), r.desc.name.deref()),
            Value::Handle(handle) => write!(f, "{handle:?}"),
            _ => write!(f, "<{}>", self.kind()),
        }
    }
}

/// Frees values one at a time. Left to itself Rust frees a nested value
/// inside the call that frees its holder, and a list of a million elements
/// would take a million nested calls.
#[inline]
pub(crate) fn release(values: impl Into<Values>) {
    let mut left = Stack::default();
    add(&mut left, values.into());
    if !left.is_empty() {
        release_all(left);
    }
}

fn release_all(mut left: Stack<Value>) {
    while let Some(value) = left.pop() {
        match value {
            Value::List(mut xs) => {
                while let Some((head, tail)) = xs.into_last_cell() {
                    if head.owns_more() {
                        // The head goes first, so that no more wait than the
                        // value is deep.
                        left.push(Value::List(tail));
                        left.push(head);
                        break;
                    }
                    head.free();
                    xs = tail;
                }
            }
            Value::Vector(xs) => add(&mut left, xs.into_last_items().unwrap_or_default().into()),
            Value::Map(m) => add(&mut left, m.into_last_parts().unwrap_or_default().into()),
            Value::Record(r) => {
                if let Some(mut r) = Shared::into_inner(r) {
                    add(&mut left, std::mem::take(&mut r.fields));
                }
            }
            Value::Function(f) => {
                if let Some(mut f) = Shared::into_inner(f) {
                    let [captures, app] = f.take_values();
                    add(&mut left, captures);
                    add(&mut left, app);
                }
            }
            Value::Seq(s) => {
                if let Some(mut s) = Shared::into_inner(s) {
                    add(&mut left, std::mem::take(&mut s.operands));
                }
            }
            Value::Handle(h) => add(&mut left, h.into_last_values().into()),
            _ => {}
        }
    }
}

/// Frees those that hold nothing more, and leaves the others for later.
#[inline(always)]
fn add(left: &mut Stack<Value>, values: Values) {
    values.each(|value| match value.owns_more() {
        true => left.push(value),
        false => value.free(),
    });
}

impl Function {
    fn holds_values(&self) -> bool {
        self.app.is_some() || !self.captures.is_empty()
    }

    /// What it captured, and the app fields it keeps.
    fn take_values(&mut self) -> [Values; 2] {
        let app = self.app.take().map(|app| [Value::Record(app)].into());
        [std::mem::take(&mut self.captures), app.unwrap_or_default()]
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        if self.holds_values() {
            let [captures, app] = self.take_values();
            release(captures);
            release(app);
        }
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        if !self.fields.is_empty() {
            release(std::mem::take(&mut self.fields));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_takes_two_words() {
        assert_eq!(size_of::<Value>(), 16);
        assert_eq!(size_of::<Option<Value>>(), size_of::<Value>());
    }

    #[test]
    fn a_record_fits_its_descriptor() {
        let point = Shared::new(TypeDesc::structure(
            "m.Point".into(),
            Str::default(),
            Layout {
                fields: vec!["x".into(), "y".into()],
            },
        ));
        assert!(Record::new(point.clone(), vec![Value::Unit]).is_none());
        assert!(Record::variant(point.clone(), 0, vec![]).is_none());
        let p = Record::new(
            point,
            vec![Value::Int(1i64.into()), Value::Int(2i64.into())],
        );
        let p = Shared::new(p.expect("two fields fit"));
        let to_five = |p: &mut Shared<Record>| {
            Record::to_change(p).1[1] = Value::Int(5i64.into());
        };
        let mut q = p.clone();
        to_five(&mut q);
        assert_eq!(format!("{:?}", q.field_named("y")), "Some(5)");
        assert_eq!(format!("{:?}", p.field_named("y")), "Some(2)");
        assert!(q.field_named("z").is_none());
        assert_eq!(format!("{:?}", p.clone().into_field(1)), "Some(2)");
        assert_eq!(format!("{:?}", p.field_named("y")), "Some(2)");
        let at = Shared::as_ptr(&p);
        let mut p = p;
        to_five(&mut p);
        assert_eq!(Shared::as_ptr(&p), at);
        assert_eq!(format!("{:?}", p.clone().into_field(1)), "Some(5)");
        assert!(p.into_field(2).is_none());
    }

    #[test]
    fn a_field_is_taken_only_from_a_record_with_one_holder() {
        let mut p = Shared::new(
            Record::new(
                TypeDesc::tuple(2),
                [1i64, 2].map(|n| Value::Int(n.into())).to_vec(),
            )
            .unwrap(),
        );
        let other = p.clone();
        assert!(Record::take(&mut p, 0).is_none());
        assert_eq!(format!("{:?}", other.fields()), "[1, 2]");
        drop(other);
        assert_eq!(format!("{:?}", Record::take(&mut p, 0)), "Some(1)");
        assert_eq!(format!("{:?}", p.fields()), "[<Unit>, 2]");
        assert!(Record::take(&mut p, 2).is_none());
    }

    #[test]
    fn a_deep_value_is_freed_without_deep_calls() {
        let desc = Shared::new(TypeDesc::distinct("m.Wrap".into(), Str::default(), false));
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            value = Record::new(desc.clone(), vec![value])
                .expect("one field fits")
                .into();
        }
        drop(value);
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            let mut wrap = Function::default();
            wrap.captures = [value].into();
            value = Value::Function(Shared::new(wrap));
        }
        drop(value);
    }
}
