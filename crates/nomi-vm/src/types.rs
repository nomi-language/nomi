//! The image's value types as run-time descriptors.

use std::collections::HashMap;
use std::sync::OnceLock;

use nomi_image::{Image, ValKind, ValType, ValTypeId, VariantForm};
use nomi_rt::{Halt, Layout, Shared, Str, TypeDesc, VariantDesc};

/// How deep the arguments of a type may nest in its instance's name: deeper
/// than those of the largest type that the builder lowers (`MOST_TYPES` in
/// nomi-build). An image whose types hold themselves stops here.
const MAX_NESTING: usize = 300;

/// How long an instance's name may be, for the same reason.
const MAX_NAME: usize = 1 << 20;

pub(crate) struct Types {
    /// The name of each generic instance, `main.Box<Int>`, else "".
    instances: Vec<Str>,
    /// What the values of each composite type are made with.
    descs: Vec<Option<Shared<TypeDesc>>>,
    /// Each type by the name that a value of it, or a box of one, has.
    named: OnceLock<HashMap<Str, ValTypeId>>,
}

impl Types {
    pub(crate) fn new(image: &Image, strings: &[Str]) -> Result<Types, Halt> {
        let source = Source { image, strings };
        let mut types = Types {
            instances: Vec::with_capacity(image.val_types.len()),
            descs: Vec::with_capacity(image.val_types.len()),
            named: OnceLock::new(),
        };
        for ty in &image.val_types {
            let instance = source.instance(ty)?;
            let desc = source.desc(ty, &instance);
            types.instances.push(instance);
            types.descs.push(desc);
        }
        Ok(types)
    }

    pub(crate) fn instance(&self, ty: ValTypeId) -> &Str {
        &self.instances[ty.0 as usize]
    }

    /// The type that a value, or a box of one, is known by as `name`.
    pub(crate) fn named(&self, image: &Image, strings: &[Str], name: &str) -> Option<ValTypeId> {
        let source = Source { image, strings };
        let named = self.named.get_or_init(|| {
            let mut named = HashMap::new();
            for (i, ty) in (0..).zip(&image.val_types) {
                let id = ValTypeId(i);
                let mut text = String::new();
                if source.write(&mut text, id, 0).is_ok() {
                    named.entry(text.into()).or_insert(id);
                }
                let declared = match &**self.instance(id) {
                    "" => source.name(ty),
                    instance => Some(instance.into()),
                };
                if let Some(name) = declared {
                    named.entry(name).or_insert(id);
                }
            }
            named
        });
        named.get(name).copied()
    }

    pub(crate) fn desc(&self, ty: ValTypeId) -> Option<&Shared<TypeDesc>> {
        self.descs[ty.0 as usize].as_ref()
    }
}

struct Source<'a> {
    image: &'a Image,
    strings: &'a [Str],
}

impl Source<'_> {
    fn str(&self, id: nomi_image::StrId) -> Str {
        self.strings[id.0 as usize].clone()
    }

    fn name(&self, ty: &ValType) -> Option<Str> {
        ty.sym.map(|sym| self.str(self.image[sym].name))
    }

    fn desc(&self, ty: &ValType, instance: &Str) -> Option<Shared<TypeDesc>> {
        let inst = instance.clone();
        let layout = |fields: &[nomi_image::Field]| Layout {
            fields: fields.iter().map(|f| self.str(f.name)).collect(),
        };
        let desc = match ty.kind {
            ValKind::Struct => {
                let declared = ty.layout.as_ref()?;
                TypeDesc::structure(self.name(ty)?, inst, layout(&declared.fields))
            }
            ValKind::Enum => {
                let variant = |v: &nomi_image::Variant| {
                    let name = self.str(v.name);
                    match v.form {
                        VariantForm::Bare => VariantDesc::bare(name),
                        VariantForm::Positional => VariantDesc::positional(name, v.spread),
                        VariantForm::Embedded => VariantDesc::embedded(name),
                        VariantForm::Fields => VariantDesc::fields(name, layout(&v.fields)),
                    }
                };
                let variants = ty.layout.as_ref()?.variants.iter().map(variant).collect();
                TypeDesc::enumeration(self.name(ty)?, inst, variants)
            }
            ValKind::Distinct if ty.elems.is_empty() => TypeDesc::marker(self.name(ty)?),
            ValKind::Distinct => TypeDesc::distinct(self.name(ty)?, inst, ty.spread),
            ValKind::Tuple => return Some(TypeDesc::tuple(ty.elems.len())),
            ValKind::Record => {
                TypeDesc::anonymous(ty.names.iter().map(|&name| self.str(name)).collect())
            }
            _ => return None,
        };
        Some(Shared::new(desc))
    }

    /// What a generic type's values say they are an instance of, and "" for any
    /// other type.
    fn instance(&self, ty: &ValType) -> Result<Str, Halt> {
        let args = arguments(ty);
        if args.is_empty() || ty.sym.is_none() {
            return Ok(Str::default());
        }
        let mut out = String::new();
        self.applied(&mut out, ty, args, 0)?;
        Ok(out.into())
    }

    fn applied(
        &self,
        out: &mut String,
        ty: &ValType,
        args: &[ValTypeId],
        depth: usize,
    ) -> Result<(), Halt> {
        out.push_str(&self.name(ty).unwrap_or_default());
        match args {
            [] => Ok(()),
            args => self.list(out, "<", args, ">", depth),
        }
    }

    fn list(
        &self,
        out: &mut String,
        open: &str,
        types: &[ValTypeId],
        close: &str,
        depth: usize,
    ) -> Result<(), Halt> {
        out.push_str(open);
        for (i, &ty) in types.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            self.write(out, ty, depth)?;
        }
        out.push_str(close);
        Ok(())
    }

    /// The type as a message writes it.
    fn write(&self, out: &mut String, id: ValTypeId, depth: usize) -> Result<(), Halt> {
        if depth > MAX_NESTING || out.len() > MAX_NAME {
            return Err(Halt::malformed("a type's arguments do not end"));
        }
        let ty = &self.image[id];
        let depth = depth + 1;
        match ty.kind {
            ValKind::Struct | ValKind::Enum | ValKind::Handle => {
                self.applied(out, ty, &ty.elems, depth)
            }
            ValKind::Distinct => {
                self.applied(out, ty, arguments(ty), depth)?;
                match ty.elems.first() {
                    Some(&inner) => self.list(out, "(", &[inner], ")", depth),
                    None => Ok(()),
                }
            }
            ValKind::Iface => {
                out.push_str("dyn ");
                out.push_str(&self.name(ty).unwrap_or_default());
                Ok(())
            }
            ValKind::Tuple => self.list(out, "(", &ty.elems, ")", depth),
            ValKind::Record => {
                out.push('{');
                for (i, (&name, &elem)) in ty.names.iter().zip(ty.elems.iter()).enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&self.str(name));
                    out.push_str(": ");
                    self.write(out, elem, depth)?;
                }
                out.push('}');
                Ok(())
            }
            ValKind::Func => {
                self.list(out, "(", &ty.elems, ")", depth)?;
                out.push_str(" -> ");
                match ty.result {
                    Some(result) => self.write(out, result, depth),
                    None => Ok(()),
                }
            }
            _ => {
                out.push_str(kind_name(ty.kind));
                match &*ty.elems {
                    [] => Ok(()),
                    elems => self.list(out, "<", elems, ">", depth),
                }
            }
        }
    }
}

/// The type arguments of a nominal type.
fn arguments(ty: &ValType) -> &[ValTypeId] {
    match ty.kind {
        ValKind::Struct | ValKind::Enum => &ty.elems,
        ValKind::Distinct => ty.elems.get(1..).unwrap_or_default(),
        _ => &[],
    }
}

/// A kind as Nomi writes it.
fn kind_name(kind: ValKind) -> &'static str {
    match kind {
        ValKind::Any => "Any",
        ValKind::Unit => "Unit",
        ValKind::Bool => "Bool",
        ValKind::Int => "Int",
        ValKind::Float => "Float",
        ValKind::Byte => "Byte",
        ValKind::String => "String",
        ValKind::Bytes => "Bytes",
        ValKind::Decimal => "Decimal",
        ValKind::Struct => "Struct",
        ValKind::Enum => "Enum",
        ValKind::Distinct => "Distinct",
        ValKind::Tuple => "Tuple",
        ValKind::Record => "Record",
        ValKind::List => "List",
        ValKind::Set => "Set",
        ValKind::Vector => "Vector",
        ValKind::Map => "Map",
        ValKind::Range => "Range",
        ValKind::Seq => "Iter",
        ValKind::Func => "Func",
        ValKind::Iface => "Iface",
        ValKind::Handle => "Handle",
        ValKind::Never => "Infallible",
    }
}
