//! What a record's fields are: `rt.TypeDesc` without its storage layout.

use std::sync::OnceLock;

use crate::{Shared, Str};

/// The most slots a tuple has whose descriptor is shared.
const SHARED_TUPLES: usize = 8;

/// Which family of composite a record is. It decides equality and every
/// rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    /// `Point{x: 1}`
    Struct,
    /// `{x: 1}`, its fields sorted by name.
    Anon,
    /// `(1, "a")`
    Tuple,
    /// A variant of a named enum.
    Enum,
    /// `Id(5)`, or a marker with no field.
    Distinct,
    /// A value held as an interface whose own run-time type does not name
    /// its impls. The descriptor's name is the static type it was held at,
    /// and the one field is the value.
    Boxed,
}

/// How a variant carries its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariantShape {
    /// `Dot`
    Bare,
    /// `Circle(5)`
    Positional,
    /// `Rect{w: 1, h: 2}`
    Fields,
    /// An `embeds` variant: its one field is the value.
    Embedded,
}

/// Field names in order. A positional field's name is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub fields: Vec<Str>,
}

impl Layout {
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| **f == *name)
    }

    /// [`Layout::index_of`], for a caller that expects to find the name at
    /// `near`, where it is one look. A name of the program's own is one
    /// string wherever it stands.
    #[inline(always)]
    pub fn find(&self, name: &Str, near: usize) -> Option<usize> {
        match self.fields.get(near) {
            Some(field) if field.same(name) => Some(near),
            _ => self.index_of(name),
        }
    }

    /// One field with no name.
    pub fn positional() -> Layout {
        Layout {
            fields: vec![Str::default()],
        }
    }
}

#[derive(Clone, Debug)]
pub struct VariantDesc {
    pub name: Str,
    pub shape: VariantShape,
    /// The payload is written as a tuple of its parts, and renders as those
    /// parts: `Node(Leaf, Leaf)`.
    pub spread: bool,
    pub layout: Layout,
    /// For a variant with named fields, the struct its whole payload reads
    /// as, which is named after the variant.
    pub payload: Option<Shared<TypeDesc>>,
}

impl VariantDesc {
    pub fn bare(name: Str) -> VariantDesc {
        VariantDesc::new(name, VariantShape::Bare, Layout::default())
    }

    pub fn positional(name: Str, spread: bool) -> VariantDesc {
        VariantDesc {
            spread,
            ..VariantDesc::new(name, VariantShape::Positional, Layout::positional())
        }
    }

    pub fn embedded(name: Str) -> VariantDesc {
        VariantDesc::new(name, VariantShape::Embedded, Layout::positional())
    }

    pub fn fields(name: Str, layout: Layout) -> VariantDesc {
        let payload = TypeDesc::structure(name.clone(), Str::default(), layout.clone());
        VariantDesc {
            payload: Some(Shared::new(payload)),
            ..VariantDesc::new(name, VariantShape::Fields, layout)
        }
    }

    fn new(name: Str, shape: VariantShape, layout: Layout) -> VariantDesc {
        VariantDesc {
            name,
            shape,
            spread: false,
            layout,
            payload: None,
        }
    }
}

/// A record's identity and layout.
///
/// Two values of one Nomi type can carry two descriptors (a generic enum
/// built at two payload types), so nothing compares descriptors by address
/// except as a faster way to the same answer.
#[derive(Clone, Debug)]
pub struct TypeDesc {
    pub kind: RecordKind,
    /// The name qualified by the declaring module, `shapes.Point`. A tuple
    /// and an anonymous record have none.
    pub name: Str,
    /// Which instance of a generic type this is, `main.Box<Int>`, or "".
    /// Only the choice of an impl reads it.
    pub inst: Str,
    /// The name as the declaration wrote it, which is what prints.
    pub short: Str,
    /// Every kind's fields but an enum's.
    pub layout: Layout,
    /// An enum's variants. A record's tag indexes them.
    pub variants: Vec<VariantDesc>,
    /// A distinct's inner type is written as a tuple of its parts, and
    /// renders as those parts: `Coord(3, 4)`.
    pub spread: bool,
}

impl TypeDesc {
    pub fn structure(name: Str, inst: Str, layout: Layout) -> TypeDesc {
        TypeDesc::new(RecordKind::Struct, name, inst, layout)
    }

    /// An anonymous record's fields are kept sorted by name.
    pub fn anonymous(mut fields: Vec<Str>) -> TypeDesc {
        fields.sort();
        let none = Str::default();
        TypeDesc::new(RecordKind::Anon, none.clone(), none, Layout { fields })
    }

    /// A tuple's descriptor says no more than how many slots it has, so all
    /// the tuples of a size up to [`SHARED_TUPLES`] have one.
    pub fn tuple(arity: usize) -> Shared<TypeDesc> {
        static SHARED: [OnceLock<Shared<TypeDesc>>; SHARED_TUPLES + 1] =
            [const { OnceLock::new() }; SHARED_TUPLES + 1];
        let new = || {
            let none = Str::default();
            let fields = vec![none.clone(); arity];
            let layout = Layout { fields };
            Shared::new(TypeDesc::new(RecordKind::Tuple, none.clone(), none, layout))
        };
        match SHARED.get(arity) {
            Some(desc) => desc.get_or_init(new).clone(),
            None => new(),
        }
    }

    pub fn enumeration(name: Str, inst: Str, variants: Vec<VariantDesc>) -> TypeDesc {
        TypeDesc {
            variants,
            ..TypeDesc::new(RecordKind::Enum, name, inst, Layout::default())
        }
    }

    pub fn distinct(name: Str, inst: Str, spread: bool) -> TypeDesc {
        TypeDesc {
            spread,
            ..TypeDesc::new(RecordKind::Distinct, name, inst, Layout::positional())
        }
    }

    /// A distinct type with no inner type, which has one value.
    pub fn marker(name: Str) -> TypeDesc {
        TypeDesc::new(
            RecordKind::Distinct,
            name,
            Str::default(),
            Layout::default(),
        )
    }

    pub fn boxed(name: Str) -> TypeDesc {
        TypeDesc {
            short: name.clone(),
            ..TypeDesc::new(
                RecordKind::Boxed,
                name,
                Str::default(),
                Layout::positional(),
            )
        }
    }

    fn new(kind: RecordKind, name: Str, inst: Str, layout: Layout) -> TypeDesc {
        TypeDesc {
            kind,
            short: short_type_name(&name).into(),
            name,
            inst,
            layout,
            variants: Vec::new(),
            spread: false,
        }
    }

    pub fn variant_index(&self, name: &str) -> Option<usize> {
        self.variants.iter().position(|v| *v.name == *name)
    }
}

/// A run-time type name without its module: the leading segments that do not
/// start with an upper-case letter. `json.Json.DecodeError` is
/// `Json.DecodeError`. A second type of one name in a file, as a block may
/// declare, is `Point#2`, and is `Point` too.
pub fn short_type_name(mut name: &str) -> &str {
    while !name.starts_with(char::is_uppercase) {
        match name.split_once('.') {
            Some((_, rest)) => name = rest,
            None => break,
        }
    }
    name.split_once('#').map_or(name, |x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_name_drops_the_module_and_the_count() {
        for (name, short) in [
            ("shapes.Point", "Point"),
            ("json.Json.DecodeError", "Json.DecodeError"),
            ("Json.DecodeError", "Json.DecodeError"),
            ("a.b.C", "C"),
            ("lower", "lower"),
            ("shapes.Point#2", "Point"),
            ("", ""),
        ] {
            assert_eq!(short_type_name(name), short);
        }
    }

    #[test]
    fn an_anonymous_records_fields_are_sorted() {
        let desc = TypeDesc::anonymous(vec!["y".into(), "x".into()]);
        assert_eq!(desc.layout.fields, [Str::from("x"), Str::from("y")]);
    }
    #[test]
    fn the_tuples_of_a_size_have_one_descriptor() {
        for arity in 0..=SHARED_TUPLES + 1 {
            let [one, other] = [0; 2].map(|_| TypeDesc::tuple(arity));
            assert_eq!(one.layout.fields.len(), arity);
            assert_eq!(Shared::ptr_eq(&one, &other), arity <= SHARED_TUPLES);
        }
    }
}
