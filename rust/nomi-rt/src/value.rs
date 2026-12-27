//! The closed set of values.

use std::borrow::Borrow;
use std::fmt;
use std::ops::Deref;

use nomi_num::{Decimal, Int};

use crate::desc::{Layout, RecordKind, TypeDesc, VariantDesc, VariantShape};
use crate::list::List;
use crate::map::Map;
use crate::vector::Vector;
use crate::Shared;

/// A Nomi value.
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
    /// A host's value of the type named here, which a program holds and
    /// cannot look into.
    Handle(Str),
}

/// Text, which is UTF-8.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Str(Shared<str>);

impl Default for Str {
    fn default() -> Str {
        "".into()
    }
}

impl From<&str> for Str {
    fn from(text: &str) -> Str {
        Str(text.into())
    }
}

impl From<String> for Str {
    fn from(text: String) -> Str {
        Str(text.into())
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
pub struct Bytes(Shared<[u8]>);

impl From<&[u8]> for Bytes {
    fn from(octets: &[u8]) -> Bytes {
        Bytes(octets.into())
    }
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

/// A function value. Only the engine that made one can call it.
#[derive(Default)]
pub struct Function {
    /// The engine's own name for the body.
    pub body: u32,
    /// How many arguments a call gives it.
    pub arity: usize,
    /// The body takes the function value itself after its arguments. The
    /// value cannot hold itself, so the call gives it.
    pub recursive: bool,
    /// What the body takes last.
    pub captures: Vec<Value>,
    /// The app fields its body reads, when it keeps the ones in force where
    /// it was made.
    pub app: Option<Shared<Record>>,
}

/// A struct, anonymous record, tuple, variant, distinct or box.
///
/// A record always fits its descriptor: [`Record::new`] and
/// [`Record::variant`] make no other.
pub struct Record {
    desc: Shared<TypeDesc>,
    tag: usize,
    fields: Vec<Value>,
}

impl Record {
    /// A record that is no enum's, from one value for each field, or `None`
    /// when they do not fit `desc`.
    pub fn new(desc: Shared<TypeDesc>, fields: Vec<Value>) -> Option<Record> {
        let fits = desc.kind != RecordKind::Enum && desc.layout.fields.len() == fields.len();
        fits.then_some(Record {
            desc,
            tag: 0,
            fields,
        })
    }

    /// The variant `tag` of an enum, or `None` when `desc` has no such
    /// variant or it carries another number of fields.
    pub fn variant(desc: Shared<TypeDesc>, tag: usize, fields: Vec<Value>) -> Option<Record> {
        let fits = desc
            .variants
            .get(tag)
            .is_some_and(|v| v.layout.fields.len() == fields.len());
        fits.then_some(Record { desc, tag, fields })
    }

    pub fn desc(&self) -> &TypeDesc {
        &self.desc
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

    /// A copy with some fields replaced. An index past the last field is
    /// ignored.
    pub fn with(&self, changes: impl IntoIterator<Item = (usize, Value)>) -> Record {
        let mut fields = self.fields.clone();
        for (i, value) in changes {
            if let Some(field) = fields.get_mut(i) {
                *field = value;
            }
        }
        Record {
            desc: self.desc.clone(),
            tag: self.tag,
            fields,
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

    /// Whether dropping this value would free others with it.
    pub(crate) fn owns_more(&self) -> bool {
        match self {
            Value::List(xs) => xs.is_last_holder(),
            Value::Vector(xs) => xs.is_last_holder(),
            Value::Map(m) => m.is_last_holder(),
            Value::Record(r) => Shared::strong_count(r) == 1 && !r.fields.is_empty(),
            Value::Function(f) => Shared::strong_count(f) == 1 && f.holds_values(),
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
            Value::Handle(name) => write!(f, "<handle {}>", name.deref()),
            _ => write!(f, "<{}>", self.kind()),
        }
    }
}

/// Frees values one at a time. Left to itself Rust frees a nested value
/// inside the call that frees its holder, and a list of a million elements
/// would take a million nested calls.
pub(crate) fn release(mut pending: Vec<Value>) {
    while let Some(value) = pending.pop() {
        match value {
            Value::List(xs) => {
                if let Some((head, tail)) = xs.into_last_cell() {
                    pending.push(head);
                    pending.push(Value::List(tail));
                }
            }
            Value::Vector(xs) => pending.extend(xs.into_last_items().unwrap_or_default()),
            Value::Map(m) => pending.extend(m.into_last_parts().unwrap_or_default()),
            Value::Record(r) => {
                if let Some(mut r) = Shared::into_inner(r) {
                    pending.append(&mut r.fields);
                }
            }
            Value::Function(f) => {
                if let Some(mut f) = Shared::into_inner(f) {
                    pending.append(&mut f.take_values());
                }
            }
            _ => {}
        }
    }
}

impl Function {
    fn holds_values(&self) -> bool {
        self.app.is_some() || !self.captures.is_empty()
    }

    fn take_values(&mut self) -> Vec<Value> {
        let mut values = std::mem::take(&mut self.captures);
        values.extend(self.app.take().map(Value::Record));
        values
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        if self.holds_values() {
            release(self.take_values());
        }
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        if self.fields.iter().any(Value::owns_more) {
            release(std::mem::take(&mut self.fields));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let p = p.expect("two fields fit");
        let q = p.with([(1, Value::Int(5i64.into()))]);
        assert_eq!(format!("{:?}", q.field_named("y")), "Some(5)");
        assert_eq!(format!("{:?}", p.field_named("y")), "Some(2)");
        assert!(q.field_named("z").is_none());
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
            wrap.captures.push(value);
            value = Value::Function(Shared::new(wrap));
        }
        drop(value);
    }
}
