//! Records, each with its fields in the one piece of memory it takes.

use std::convert::Infallible;
use std::mem::ManuallyDrop;
use std::thread::LocalKey;

use crate::desc::{Layout, RecordKind, TypeDesc, VariantDesc, VariantShape};
use crate::spare::{spares, Spare, Spares};
use crate::value::{release_from, Str, Value};
use crate::{Shared, Values};

/// What a record value refers to. `F` is room for the fields, so that they
/// stand after the rest. In every size the rest is at the same place, so code
/// that reads a record of any size reads it the same way.
///
/// Only this type's own `drop` frees the fields, which is why Rust is told not
/// to: it would look at each of them again after.
#[repr(C)]
pub struct Stored<F: Room> {
    desc: Shared<TypeDesc>,
    tag: u32,
    /// How many fields there are. What is left of the room holds Unit.
    len: u32,
    room: ManuallyDrop<F>,
}

/// Room for so many values, or as many as there are.
pub trait Room: Sized + 'static {
    /// Room for `len` values, with Unit in each place.
    fn empty(len: usize) -> Self;
    fn all(&self) -> &[Value];
    fn all_to_change(&mut self) -> &mut [Value];
    /// Frees what is in it, and what memory it has of its own.
    fn free(&mut self);
}

impl<const N: usize> Room for [Value; N] {
    #[inline(always)]
    fn empty(_: usize) -> [Value; N] {
        [const { Value::Unit }; N]
    }

    #[inline(always)]
    fn all(&self) -> &[Value] {
        self
    }

    #[inline(always)]
    fn all_to_change(&mut self) -> &mut [Value] {
        self
    }

    #[inline(always)]
    fn free(&mut self) {
        if !self.iter().all(Value::is_plain) {
            release_from(self);
        }
    }
}

impl Room for Vec<Value> {
    fn empty(len: usize) -> Vec<Value> {
        vec![Value::Unit; len]
    }

    #[inline(always)]
    fn all(&self) -> &[Value] {
        self
    }

    #[inline(always)]
    fn all_to_change(&mut self) -> &mut [Value] {
        self
    }

    fn free(&mut self) {
        release_from(&mut std::mem::take(self));
    }
}

/// The variants of [`Value`] that are records, smallest first, and how many
/// fields each has room for. This is the one list of them: what follows is made
/// from it, and `Value::kind` does not compile while a variant is missing here.
macro_rules! sizes {
    ($use:ident!($($with:tt)*)) => {
        $crate::record::$use! {
            [Record2 2, Record4 4, Record8 8, Record16 16, Record32 32]
            $($with)*
        }
    };
}

/// The pattern of a record of any size.
macro_rules! pattern {
    ([$($name:ident $room:literal),*]) => {
        $($crate::Value::$name(_) |)* $crate::Value::RecordMany(_)
    };
}

/// `$then` of a record of any size, or `$else` of another value.
macro_rules! of_any_size {
    ([$($name:ident $room:literal),*] $value:expr, $record:ident => $then:expr, $else:expr) => {
        match $value {
            $(Value::$name($record) => $then,)*
            Value::RecordMany($record) => $then,
            _ => $else,
        }
    };
}

/// The body of a function that answers the record of `$shape` with the fields
/// that `$next` answers.
macro_rules! build {
    ([$($name:ident $room:literal),*] $shape:expr, $next:expr) => {{
        let len = $shape.len();
        $(
            if len <= $room {
                return $shape.filled($next).map(Value::$name);
            }
        )*
        $shape.filled($next).map(Value::RecordMany)
    }};
}

/// Where a thread keeps its spare records of each size.
macro_rules! kept {
    ([$($name:ident $room:literal),*]) => {
        $(impl Spare for Stored<[Value; $room]> {
            #[inline(always)]
            fn spares() -> Option<&'static LocalKey<Spares<Self>>> {
                spares!(Stored<[Value; $room]>)
            }
        })*
    };
}

pub(crate) use {build, kept, of_any_size, pattern, sizes};

sizes!(kept!());

/// One with a second piece of memory is not kept.
impl Spare for Stored<Vec<Value>> {
    fn spares() -> Option<&'static LocalKey<Spares<Self>>> {
        None
    }
}

impl<F: Room> Stored<F> {
    /// The fields, without the room that is left.
    #[inline(always)]
    fn fields(&self) -> &[Value] {
        self.room.all().get(..self.len as usize).unwrap_or_default()
    }

    #[inline(always)]
    fn fields_to_change(&mut self) -> &mut [Value] {
        let fields = self.room.all_to_change().get_mut(..self.len as usize);
        fields.unwrap_or_default()
    }

    #[inline(always)]
    fn seen(&self) -> Record<'_> {
        Record {
            desc: &self.desc,
            tag: self.tag,
            fields: self.fields(),
        }
    }
}

impl<F: Room> Stored<F>
where
    Stored<F>: Spare,
{
    /// Another record with the same fields.
    fn copied(&self) -> Shared<Stored<F>> {
        let shape = Shape {
            desc: self.desc.clone(),
            tag: self.tag,
            len: self.len,
        };
        let fields = self.fields();
        let next = |at: usize| Ok::<_, Infallible>(fields[at].another());
        match shape.filled(next) {
            Ok(copy) => copy,
            Err(never) => match never {},
        }
    }

    /// Lets go of a record. When nothing else holds it, `take` is given its
    /// fields, to take out what has to be freed.
    #[inline(always)]
    pub(crate) fn let_go(mut this: Shared<Stored<F>>, take: impl FnOnce(&mut [Value])) {
        if Shared::strong_count(&this) > 1 {
            return;
        }
        if let Some(last) = Shared::get_mut(&mut this) {
            take(last.fields_to_change());
            Spare::keep(this);
        }
    }

    /// Lets go of a record, and answers its field at `at`.
    #[inline(always)]
    fn into_field(this: Shared<Stored<F>>, at: usize) -> Option<Value> {
        if Shared::strong_count(&this) > 1 {
            return this.fields().get(at).map(Value::another);
        }
        let mut field = None;
        Stored::let_go(this, |fields| {
            field = fields.get_mut(at).map(std::mem::take);
            release_from(fields);
        });
        field
    }
}

impl<F: Room> Drop for Stored<F> {
    #[inline(always)]
    fn drop(&mut self) {
        self.room.free();
    }
}

/// A record's descriptor and tag, and so how many fields it has. Only a shape
/// makes a record, so each one fits its descriptor.
#[derive(Clone)]
pub struct Shape {
    desc: Shared<TypeDesc>,
    tag: u32,
    len: u32,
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
        let len = u32::try_from(layout.fields.len()).ok()?;
        let tag = u32::try_from(tag).ok()?;
        Some(Shape { desc, tag, len })
    }

    pub fn desc(&self) -> &TypeDesc {
        &self.desc
    }

    /// How many fields a record of it has.
    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A record of this shape, whose fields `next` answers in order, by their
    /// places.
    #[inline(always)]
    pub fn make<E>(&self, next: impl FnMut(usize) -> Result<Value, E>) -> Result<Value, E> {
        sizes!(build!(self, next))
    }

    /// The field at `at` of a record of this shape, or `None` for another
    /// value. `None` says only that its descriptor is another one.
    #[inline(always)]
    pub fn field<'a>(&self, value: &'a Value, at: usize) -> Option<&'a Value> {
        sizes!(of_any_size!(
            value,
            r => match Shared::ptr_eq(&r.desc, &self.desc) && r.tag == self.tag {
                true => r.room.all().get(at),
                false => None,
            },
            None
        ))
    }

    /// A record of this shape in one piece of memory with this room.
    #[inline(always)]
    fn filled<F: Room, E>(
        &self,
        mut next: impl FnMut(usize) -> Result<Value, E>,
    ) -> Result<Shared<Stored<F>>, E>
    where
        Stored<F>: Spare,
    {
        let new = || Stored {
            desc: self.desc.clone(),
            tag: self.tag,
            len: self.len,
            room: ManuallyDrop::new(F::empty(self.len())),
        };
        Stored::filled(new, |stored| {
            // A spare one is often of the same type.
            if !Shared::ptr_eq(&stored.desc, &self.desc) {
                stored.desc = self.desc.clone();
            }
            stored.tag = self.tag;
            stored.len = self.len;
            for (at, place) in stored.fields_to_change().iter_mut().enumerate() {
                std::mem::replace(place, next(at)?).free();
            }
            Ok(())
        })
    }
}

/// A struct, anonymous record, tuple, variant, distinct or box, as it is read
/// off the [`Value`] that it is.
#[derive(Clone, Copy)]
pub struct Record<'a> {
    desc: &'a Shared<TypeDesc>,
    tag: u32,
    fields: &'a [Value],
}

impl<'a> Record<'a> {
    /// A record that is no enum's, from one value for each field, or `None`
    /// when they do not fit `desc`. The answer is the value, since a `Record`
    /// only reads one.
    #[allow(clippy::new_ret_no_self)]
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
        let fits = shape.len() == fields.len();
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
        self.desc.variants.get(self.tag as usize)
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
                Some(v) if v.name.is(variant) => self.tag as usize == near,
                _ => variants
                    .get(self.tag as usize)
                    .is_some_and(|v| v.name.is(variant)),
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
        sizes!(of_any_size!(
            value,
            r => {
                if Shared::strong_count(r) > 1 {
                    *r = r.copied();
                }
                let r = Shared::get_mut(r)?;
                let fields = r.room.all_to_change().get_mut(..r.len as usize)?;
                Some((layout(&r.desc, r.tag), fields))
            },
            None
        ))
    }

    /// The field at `at` of a record that nothing else holds, which has Unit
    /// in its place from here on. `None` when something else does.
    #[inline(always)]
    pub fn take(value: &mut Value, at: usize) -> Option<Value> {
        // Asking whether a record is its own costs more than this look, which
        // says for most of those that are not.
        sizes!(of_any_size!(
            value,
            r => match Shared::strong_count(r) {
                1 => Shared::get_mut(r)?.fields_to_change().get_mut(at).map(std::mem::take),
                _ => None,
            },
            None
        ))
    }

    /// The field at `at`, moved out of a record that nothing else holds.
    #[inline(always)]
    pub fn into_field(value: Value, at: usize) -> Option<Value> {
        sizes!(of_any_size!(value, r => Stored::into_field(r, at), None))
    }
}

fn layout(desc: &TypeDesc, tag: u32) -> &Layout {
    desc.variants
        .get(tag as usize)
        .map_or(&desc.layout, |v| &v.layout)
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
            r => Shared::strong_count(r) == 1 && r.len > 0,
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

    /// Records of up to so many fields are tried: each room, full and not,
    /// and more than the largest holds.
    const SIZES: usize = 34;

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
        assert_eq!(size_of::<Stored<[Value; 2]>>(), 16 + 32);
        assert_eq!(size_of::<Stored<[Value; 32]>>(), 16 + 512);
        for fields in 0..=SIZES {
            let value = counted(fields);
            let room = sizes!(of_any_size!(&value, r => r.room.all().len(), 0));
            let is_apart = matches!(value, Value::RecordMany(_));
            assert_eq!(is_apart, fields > 32, "{fields}");
            let wanted = match is_apart {
                true => fields,
                false => fields.max(2).next_power_of_two(),
            };
            assert_eq!(room, wanted, "{fields}");
        }
    }

    #[test]
    fn a_record_of_any_size_reads_and_changes_alike() {
        for fields in 0..=SIZES {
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
        for fields in 1..=SIZES {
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
