//! The closed set of values.

use std::borrow::Borrow;
use std::fmt;
use std::ops::Deref;
use std::sync::LazyLock;

use nomi_num::{Decimal, Int};

use crate::desc::RecordKind;
use crate::handle::Handle;
use crate::list::List;
use crate::map::Map;
use crate::record::{sizes, Record, Stored};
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
    // A struct, anonymous record, tuple, variant, distinct or box, which
    // [`Value::as_record`] reads. A std Set and a std Range are records too
    // ([`crate::Prelude`]). There is a kind for each size of room a record has
    // for its fields, which is how it is one piece of memory.
    Record2(Shared<Stored<[Value; 2]>>),
    Record4(Shared<Stored<[Value; 4]>>),
    Record8(Shared<Stored<[Value; 8]>>),
    Record16(Shared<Stored<[Value; 16]>>),
    Record32(Shared<Stored<[Value; 32]>>),
    /// A record of more fields, which are a second piece.
    RecordMany(Shared<Stored<Vec<Value>>>),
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
    pub(crate) fn is(&self, other: &Str) -> bool {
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
    /// It is the function `func`, and runs as the region `at` of the function
    /// that made the value, which alone can call it.
    Region {
        func: u32,
        at: u32,
    },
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
    /// The application struct whose fields its body reads, when it keeps the
    /// one in force where it was made.
    pub app: Option<Shared<Value>>,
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

    /// The struct of the declared type `name`, a qualified name.
    pub fn as_struct(&self, name: &str) -> Option<Record<'_>> {
        self.as_record()
            .filter(|r| r.desc().kind == RecordKind::Struct && *r.desc().name == *name)
    }

    /// The record of an enum's variant.
    pub fn as_variant(&self) -> Option<Record<'_>> {
        self.as_record()
            .filter(|r| r.desc().kind == RecordKind::Enum)
    }

    /// The value a box holds, or the value itself.
    pub fn unboxed(&self) -> &Value {
        let boxed = self
            .as_record()
            .filter(|r| r.desc().kind == RecordKind::Boxed);
        boxed.and_then(|r| r.fields().first()).unwrap_or(self)
    }

    pub fn is_boxed(&self) -> bool {
        self.as_record()
            .is_some_and(|r| r.desc().kind == RecordKind::Boxed)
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
            sizes!(pattern!()) => match self.as_record().map(|r| r.desc().kind) {
                Some(RecordKind::Struct) => "struct",
                Some(RecordKind::Anon) => "anonymous record",
                Some(RecordKind::Tuple) => "tuple",
                Some(RecordKind::Enum) => "variant",
                Some(RecordKind::Distinct) => "distinct",
                Some(RecordKind::Boxed) => "box",
                None => "record",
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
    /// function to find out that there is nothing to free. What memory it was
    /// alone to hold serves again (`spare.rs`).
    #[inline(always)]
    pub fn free(self) {
        match self.is_plain() {
            true => std::mem::forget(self),
            false => self.let_go(),
        }
    }

    fn let_go(self) {
        match self {
            Value::List(xs) if xs.is_last_holder() => release_all(Stack::of(Value::List(xs))),
            record => sizes!(of_any_size!(record, r => Stored::let_go(r, release_from), {})),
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
            Value::Function(f) => Shared::strong_count(f) == 1 && f.holds_values(),
            Value::Seq(s) => Shared::strong_count(s) == 1,
            Value::Handle(h) => h.is_last_holder(),
            _ => self.is_last_of_fields(),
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
            Value::Handle(handle) => write!(f, "{handle:?}"),
            _ => match self.as_record() {
                Some(r) => write!(f, "<{} {}>", self.kind(), &*r.desc().name),
                None => write!(f, "<{}>", self.kind()),
            },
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
            record => sizes!(of_any_size!(
                record,
                r => Stored::let_go(r, |fields| keep_all(&mut left, fields)),
                {}
            )),
        }
    }
}

/// Frees the fields of a record that nothing holds.
pub(crate) fn release_from(fields: &mut [Value]) {
    let mut left = Stack::default();
    keep_all(&mut left, fields);
    if !left.is_empty() {
        release_all(left);
    }
}

/// [`add`] of a record's fields, which have Unit in their place after.
#[inline(always)]
fn keep_all(left: &mut Stack<Value>, fields: &mut [Value]) {
    for field in fields {
        if !field.is_plain() {
            keep(left, std::mem::take(field));
        }
    }
}

/// Frees those that hold nothing more, and leaves the others for later.
#[inline(always)]
fn add(left: &mut Stack<Value>, values: Values) {
    values.each(|value| keep(left, value));
}

#[inline(always)]
fn keep(left: &mut Stack<Value>, value: Value) {
    match value.owns_more() {
        true => left.push(value),
        false => value.free(),
    }
}

impl Function {
    fn holds_values(&self) -> bool {
        self.app.is_some() || !self.captures.is_empty()
    }

    /// What it captured, and the app fields it keeps.
    fn take_values(&mut self) -> [Values; 2] {
        let app = self.app.take().and_then(Shared::into_inner);
        let app = app.map(|app| [app].into());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TypeDesc;

    #[test]
    fn a_value_takes_two_words() {
        assert_eq!(size_of::<Value>(), 16);
        assert_eq!(size_of::<Option<Value>>(), size_of::<Value>());
    }

    #[test]
    fn a_deep_value_is_freed_without_deep_calls() {
        for fields in [1, 32, 33] {
            let desc = TypeDesc::tuple(fields);
            let mut value = Value::Unit;
            for _ in 0..1_000_000 {
                let mut all = vec![Value::Unit; fields];
                all[fields / 2] = value;
                value = Record::new(desc.clone(), all).expect("the fields fit");
            }
            drop(value);
        }
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            let mut wrap = Function::default();
            wrap.captures = [value].into();
            value = Value::Function(Shared::new(wrap));
        }
        drop(value);
    }
}
