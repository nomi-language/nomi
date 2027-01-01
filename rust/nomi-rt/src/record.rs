//! Records, each with its fields in the one piece of memory it takes.

use std::mem::ManuallyDrop;

use crate::desc::{Layout, RecordKind, TypeDesc, VariantDesc, VariantShape};
use crate::value::{release_from, Str, Value};
use crate::{Shared, Values};

/// What a record value refers to. `F` is the fields themselves, so that they
/// stand after the rest. In every size the rest is at the same place, so code
/// that reads a record of any size reads it the same way.
///
/// Only this type's own `drop` frees the fields, which is why Rust is told not
/// to: it would look at each of them again after.
#[repr(C)]
pub struct Stored<F: Fields> {
    desc: Shared<TypeDesc>,
    tag: usize,
    fields: ManuallyDrop<F>,
}

/// The fields of a record of one size, or of any size too large to have one of
/// its own.
pub trait Fields {
    fn all(&self) -> &[Value];
    fn all_to_change(&mut self) -> &mut [Value];
    fn another(&self) -> Self;
    /// Frees the fields, and what memory they have of their own.
    fn free(&mut self);
}

impl<const N: usize> Fields for [Value; N] {
    #[inline(always)]
    fn all(&self) -> &[Value] {
        self
    }

    #[inline(always)]
    fn all_to_change(&mut self) -> &mut [Value] {
        self
    }

    #[inline(always)]
    fn another(&self) -> [Value; N] {
        self.each_ref().map(Value::another)
    }

    #[inline(always)]
    fn free(&mut self) {
        if !self.iter().all(Value::is_plain) {
            release_from(self);
        }
    }
}

impl Fields for Vec<Value> {
    #[inline(always)]
    fn all(&self) -> &[Value] {
        self
    }

    #[inline(always)]
    fn all_to_change(&mut self) -> &mut [Value] {
        self
    }

    fn another(&self) -> Vec<Value> {
        self.clone()
    }

    fn free(&mut self) {
        release_from(&mut std::mem::take(self));
    }
}

/// The variants of [`Value`] that are records of one size, smallest first:
/// how many fields each has, their names, and the last of these. This is the
/// one list of them: what follows is made from it, and `Value::kind` does not
/// compile while a variant is missing here.
macro_rules! sizes {
    ($use:ident!($($with:tt)*)) => {
        $crate::record::$use! {
            [
                Record1 1 [a] a,
                Record2 2 [a b] b,
                Record3 3 [a b c] c,
                Record4 4 [a b c d] d,
                Record5 5 [a b c d e] e,
                Record6 6 [a b c d e f] f,
                Record7 7 [a b c d e f g] g,
                Record8 8 [a b c d e f g h] h,
            ]
            $($with)*
        }
    };
}

/// The pattern of a record of any size.
macro_rules! pattern {
    ([$($name:ident $len:literal [$($field:ident)*] $last:ident,)*]) => {
        $crate::Value::Record0(_) $(| $crate::Value::$name(_))* | $crate::Value::RecordMany(_)
    };
}

/// `$then` of a record of any size, or `$else` of another value.
macro_rules! of_any_size {
    ([$($name:ident $len:literal [$($field:ident)*] $last:ident,)*]
        $value:expr, $record:ident => $then:expr, $else:expr) => {
        match $value {
            Value::Record0($record) => $then,
            $(Value::$name($record) => $then,)*
            Value::RecordMany($record) => $then,
            _ => $else,
        }
    };
}

/// The body of a function that answers the record of `$shape` with the fields
/// that `$next` answers. Each of the first few fields is asked for in one
/// place, whatever the record's size.
macro_rules! build {
    ([$($name:ident $len:literal [$($field:ident)*] $last:ident,)*] $shape:expr, $next:expr) => {{
        if $shape.len == 0 {
            return Ok(Value::Record0(Shared::new($shape.stored([]))));
        }
        $(
            let $last = $next($len - 1)?;
            if $shape.len == $len {
                return Ok(Value::$name(Shared::new($shape.stored([$($field),*]))));
            }
        )*
        let mut fields = Vec::with_capacity($shape.len);
        fields.extend([$($last),*]);
        for at in fields.len()..$shape.len {
            fields.push($next(at)?);
        }
        Ok(Value::RecordMany(Shared::new($shape.stored(fields))))
    }};
}

pub(crate) use {build, of_any_size, pattern, sizes};

impl<F: Fields> Stored<F> {
    #[inline(always)]
    fn seen(&self) -> Record<'_> {
        Record {
            desc: &self.desc,
            tag: self.tag,
            fields: self.fields.all(),
        }
    }

    #[inline(always)]
    fn to_change(&mut self) -> Changing<'_> {
        Changing {
            desc: &self.desc,
            tag: self.tag,
            fields: self.fields.all_to_change(),
        }
    }

    /// The fields of a record that nothing holds, for what frees them.
    #[inline(always)]
    pub(crate) fn fields_to_free(&mut self) -> &mut [Value] {
        self.fields.all_to_change()
    }

    /// The field at `at`, out of a record that nothing holds.
    #[inline(always)]
    fn into_field(mut self, at: usize) -> Option<Value> {
        self.fields.all_to_change().get_mut(at).map(std::mem::take)
    }
}

impl<F: Fields> Clone for Stored<F> {
    #[inline(always)]
    fn clone(&self) -> Stored<F> {
        Stored {
            desc: self.desc.clone(),
            tag: self.tag,
            fields: ManuallyDrop::new(self.fields.another()),
        }
    }
}

impl<F: Fields> Drop for Stored<F> {
    #[inline(always)]
    fn drop(&mut self) {
        self.fields.free();
    }
}

/// A record's descriptor and tag, and so how many fields it has. Only a shape
/// makes a record, so each one fits its descriptor.
#[derive(Clone)]
pub struct Shape {
    desc: Shared<TypeDesc>,
    tag: usize,
    len: usize,
}

impl Shape {
    /// The shape of a variant `tag` of an enum, or of a record that is no
    /// enum's, whose tag is 0. `None` when `desc` has no such variant.
    pub fn new(desc: Shared<TypeDesc>, tag: usize) -> Option<Shape> {
        let layout = match desc.kind {
            RecordKind::Enum => &desc.variants.get(tag)?.layout,
            _ if tag == 0 => &desc.layout,
            _ => return None,
        };
        let len = layout.fields.len();
        Some(Shape { desc, tag, len })
    }

    pub fn desc(&self) -> &TypeDesc {
        &self.desc
    }

    /// How many fields a record of it has.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A record of this shape, whose fields `next` answers in order, by their
    /// places.
    #[inline(always)]
    pub fn make<E>(&self, mut next: impl FnMut(usize) -> Result<Value, E>) -> Result<Value, E> {
        sizes!(build!(self, next))
    }

    #[inline(always)]
    fn stored<F: Fields>(&self, fields: F) -> Stored<F> {
        Stored {
            desc: self.desc.clone(),
            tag: self.tag,
            fields: ManuallyDrop::new(fields),
        }
    }
}

/// A struct, anonymous record, tuple, variant, distinct or box, as it is read
/// off the [`Value`] that it is.
#[derive(Clone, Copy)]
pub struct Record<'a> {
    desc: &'a Shared<TypeDesc>,
    tag: usize,
    fields: &'a [Value],
}

/// A record that nothing else holds, or a copy of one.
struct Changing<'a> {
    desc: &'a TypeDesc,
    tag: usize,
    fields: &'a mut [Value],
}

impl<'a> Record<'a> {
    /// A record that is no enum's, from one value for each field, or `None`
    /// when they do not fit `desc`.
    pub fn new(desc: Shared<TypeDesc>, fields: impl Into<Values>) -> Option<Value> {
        match desc.kind {
            RecordKind::Enum => None,
            _ => Record::of(Shape::new(desc, 0)?, fields.into()),
        }
    }

    /// The variant `tag` of an enum, or `None` when `desc` has no such
    /// variant or it carries another number of fields.
    pub fn variant(desc: Shared<TypeDesc>, tag: usize, fields: impl Into<Values>) -> Option<Value> {
        match desc.kind {
            RecordKind::Enum => Record::of(Shape::new(desc, tag)?, fields.into()),
            _ => None,
        }
    }

    fn of(shape: Shape, fields: Values) -> Option<Value> {
        let fits = shape.len == fields.len();
        let mut fields = fields.into_iter();
        let made = fits.then(|| shape.make(|_| fields.next().ok_or(())));
        made?.ok()
    }

    pub fn desc(self) -> &'a TypeDesc {
        self.desc
    }

    /// Whether it is of this shape. False says only that its descriptor is
    /// another one.
    #[inline(always)]
    pub fn is_of(self, shape: &Shape) -> bool {
        Shared::ptr_eq(self.desc, &shape.desc) && self.tag == shape.tag
    }

    /// Whether both are references to one record.
    pub fn same(self, other: Record<'_>) -> bool {
        std::ptr::eq(self.desc, other.desc)
    }

    #[inline(always)]
    pub fn fields(self) -> &'a [Value] {
        self.fields
    }

    /// The variant this is of, or `None` for a record that is no enum's.
    pub fn variant_desc(self) -> Option<&'a VariantDesc> {
        self.desc.variants.get(self.tag)
    }

    /// The variant's name when this is a variant of the enum `name`, a
    /// qualified name.
    pub fn variant_of(self, name: &str) -> Option<&'a str> {
        let variant = self.variant_desc()?;
        (*self.desc.name == *name).then_some(&*variant.name)
    }

    /// Whether this is the variant `variant` of the enum `of`, a qualified
    /// name. `near` is the tag the caller expects that variant to have, and
    /// where it does, its name says what this one is not.
    #[inline(always)]
    pub fn is_variant(self, of: &Str, variant: &Str, near: usize) -> bool {
        let variants = &self.desc.variants;
        self.desc.name.is(of)
            && match variants.get(near) {
                Some(v) if v.name.is(variant) => self.tag == near,
                _ => variants.get(self.tag).is_some_and(|v| v.name.is(variant)),
            }
    }

    /// The names of the fields this value holds.
    pub fn layout(self) -> &'a Layout {
        layout(self.desc, self.tag)
    }

    pub fn field_named(self, name: &str) -> Option<&'a Value> {
        self.fields.get(self.layout().index_of(name)?)
    }

    /// The one payload of a positional or embedded variant.
    pub fn payload(self) -> Option<&'a Value> {
        match self.variant_desc()?.shape {
            VariantShape::Positional | VariantShape::Embedded => self.fields.first(),
            VariantShape::Bare | VariantShape::Fields => None,
        }
    }

    /// The whole payload of a variant with named fields, as the struct named
    /// after the variant.
    pub fn payload_struct(self) -> Option<Value> {
        let desc = self.variant_desc()?.payload.clone()?;
        Record::new(desc, self.fields.to_vec())
    }

    /// The fields to change in place, and their names, or `None` for a value
    /// that is no record. One that something else holds is copied first.
    #[inline(always)]
    pub fn to_change(value: &mut Value) -> Option<(&Layout, &mut [Value])> {
        let record = sizes!(of_any_size!(value, r => Shared::make_mut(r).to_change(), return None));
        Some((layout(record.desc, record.tag), record.fields))
    }

    /// The field at `at` of a record that nothing else holds, which has Unit
    /// in its place from here on. `None` when something else does.
    #[inline(always)]
    pub fn take(value: &mut Value, at: usize) -> Option<Value> {
        // Asking whether a record is its own costs more than this look, which
        // says for most of those that are not.
        let record = sizes!(of_any_size!(
            value,
            r => match Shared::strong_count(r) {
                1 => Shared::get_mut(r)?.to_change(),
                _ => return None,
            },
            return None
        ));
        record.fields.get_mut(at).map(std::mem::take)
    }

    /// The field at `at`, moved out of a record that nothing else holds.
    #[inline(always)]
    pub fn into_field(value: Value, at: usize) -> Option<Value> {
        sizes!(of_any_size!(
            value,
            r => match Shared::strong_count(&r) {
                1 => Shared::into_inner(r)?.into_field(at),
                _ => r.fields.all().get(at).map(Value::another),
            },
            None
        ))
    }
}

fn layout(desc: &TypeDesc, tag: usize) -> &Layout {
    desc.variants.get(tag).map_or(&desc.layout, |v| &v.layout)
}

impl Value {
    /// The struct, anonymous record, tuple, variant, distinct or box that it
    /// is.
    #[inline(always)]
    pub fn as_record(&self) -> Option<Record<'_>> {
        sizes!(of_any_size!(self, r => Some(r.seen()), None))
    }

    /// Whether it is a record that nothing else holds and that has fields.
    #[inline(always)]
    pub(crate) fn is_last_of_fields(&self) -> bool {
        sizes!(of_any_size!(
            self,
            r => Shared::strong_count(r) == 1 && !r.fields.all().is_empty(),
            false
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(n: usize) -> Value {
        Value::Int((n as i64).into())
    }

    /// A tuple of 0, 1, 2 and so on.
    fn counted(fields: usize) -> Value {
        let all: Vec<_> = (0..fields).map(int).collect();
        Record::new(TypeDesc::tuple(fields), all).expect("the fields fit")
    }

    fn shown(value: &Value) -> String {
        format!("{:?}", value.as_record().expect("a record").fields())
    }

    /// Where the fields of a record are.
    fn at(value: &Value) -> *const Value {
        value.as_record().expect("a record").fields().as_ptr()
    }

    #[test]
    fn a_record_is_its_fields_and_two_words() {
        assert_eq!(size_of::<Stored<[Value; 0]>>(), 16);
        assert_eq!(size_of::<Stored<[Value; 2]>>(), 16 + 32);
        assert_eq!(size_of::<Stored<[Value; 8]>>(), 16 + 128);
        for fields in 0..12 {
            let is_apart = matches!(counted(fields), Value::RecordMany(_));
            assert_eq!(is_apart, fields > 8, "{fields}");
        }
    }

    #[test]
    fn a_record_of_any_size_reads_and_changes_alike() {
        for fields in 0..12 {
            let all = || (0..fields).map(int).collect::<Vec<_>>();
            let mut own = counted(fields);
            assert_eq!(shown(&own), format!("{:?}", all()));
            assert!(Record::take(&mut own, fields).is_none());
            assert!(Record::into_field(own.clone(), fields).is_none());
            for place in 0..fields {
                let was = at(&own);
                let (_, to) = Record::to_change(&mut own).expect("a record");
                to[place] = int(100);
                assert_eq!(at(&own), was);

                let mut other = own.clone();
                assert!(Record::take(&mut other, place).is_none());
                let (_, to) = Record::to_change(&mut other).expect("a record");
                to[place] = int(place);
                assert_ne!(at(&other), was);
                let changed = Record::into_field(own.clone(), place);
                assert_eq!(format!("{changed:?}"), "Some(100)");
                own = other;
                assert_eq!(shown(&own), format!("{:?}", all()));

                let taken = Record::take(&mut own, place);
                assert_eq!(format!("{taken:?}"), format!("Some({place})"));
                assert!(matches!(
                    own.as_record().unwrap().fields()[place],
                    Value::Unit
                ));
                let (_, to) = Record::to_change(&mut own).expect("a record");
                to[place] = int(place);
                let moved = Record::into_field(counted(fields), place);
                assert_eq!(format!("{moved:?}"), format!("Some({place})"));
            }
        }
    }

    #[test]
    fn a_record_frees_each_field_once() {
        let text = Shared::new(Value::Unit);
        let held = || Value::Stop(Some(text.clone()));
        for fields in 1..12 {
            let desc = TypeDesc::tuple(fields);
            let made = |desc| Record::new(desc, vec![held(); fields]).expect("the fields fit");
            let one = made(desc.clone());
            assert_eq!(Shared::strong_count(&text), 1 + fields);
            let mut two = one.clone();
            Record::to_change(&mut two);
            assert_eq!(Shared::strong_count(&text), 1 + 2 * fields);
            drop(one);
            assert_eq!(Shared::strong_count(&text), 1 + fields);
            let field = Record::into_field(two, fields - 1);
            assert_eq!(Shared::strong_count(&text), 2);
            drop(field);
            // The holder of a record frees it, and what it holds, one at a time.
            drop(Record::new(TypeDesc::tuple(1), [made(desc.clone())]));
            assert_eq!(Shared::strong_count(&text), 1);
            let shape = Shape::new(desc, 0).expect("a tuple");
            let stops = |at| match at + 1 == fields {
                true => Err(at),
                false => Ok(held()),
            };
            assert_eq!(shape.make(stops).err(), Some(fields - 1));
            assert_eq!(Shared::strong_count(&text), 1);
        }
    }

    #[test]
    fn a_record_fits_its_descriptor() {
        let point = TypeDesc::structure(
            "m.Point".into(),
            Str::default(),
            Layout {
                fields: vec!["x".into(), "y".into()],
            },
        );
        let point = Shared::new(point);
        assert!(Record::new(point.clone(), vec![Value::Unit]).is_none());
        assert!(Record::variant(point.clone(), 0, vec![]).is_none());
        assert!(Record::variant(point.clone(), 0, [int(1), int(2)]).is_none());
        assert!(Shape::new(point.clone(), 1).is_none());
        let p = Record::new(point, [int(1), int(2)]).expect("two fields fit");
        let p = p.as_record().expect("a record");
        assert_eq!(format!("{:?}", p.field_named("y")), "Some(2)");
        assert!(p.field_named("z").is_none());

        let bare = VariantDesc::bare("A".into());
        let shape = TypeDesc::enumeration("m.E".into(), Str::default(), vec![bare]);
        let shape = Shared::new(shape);
        assert!(Record::new(shape.clone(), vec![]).is_none());
        assert!(Record::variant(shape.clone(), 1, vec![]).is_none());
        assert!(Record::variant(shape, 0, vec![]).is_some());
    }
}
