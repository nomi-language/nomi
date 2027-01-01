//! What a Nomi type is in the image: the value type a temporary holds, the
//! coarse shape an instruction names, and the spelling a slot and a debugger
//! show.
//!
//! Every type here is a plain one ([`crate::input::Tables::plain`]): no
//! subtype and no parameter of the function being built is left in it.

use nomi_image::{Field as LayoutField, *};

use crate::input::{Payload, Shape, Str, Tables, Ty, Type, TypeDecl};
use crate::lower::Builder;
use crate::names;

/// The last part of a module's origin, which its types are named under.
pub fn short(module: &str) -> &str {
    module.rsplit('/').next().unwrap_or(module)
}

/// The enums a program writes without a module, and whose spelling shows
/// their arguments in a slot.
pub fn prelude(decl: &TypeDecl) -> bool {
    matches!(&*decl.module, "std/option" | "std/results")
}

impl Builder<'_> {
    /// The symbol of a declared type.
    pub fn type_sym(&mut self, decl: crate::input::TypeId) -> SymbolId {
        let decl = self.tables.decl(decl);
        // The marker a time limit answers with is of the module that names it.
        let module = match (&*decl.module, &*decl.path) {
            ("std/tasks", "TimedOut") => self.tables.file(self.file).module.clone(),
            _ => decl.module.clone(),
        };
        let name = format!("{}.{}", short(&module), decl.path);
        self.pool.plain(&decl.module, &name)
    }

    /// What the machine finds an impl for a value of `ty` by: its type's
    /// name, and the instance of a generic one the program declares.
    pub fn instance_key(&mut self, ty: Ty) -> (String, String) {
        let kind = self.tables.kind(ty);
        let Type::Named(decl, args) = &*kind else {
            let name = match &*kind {
                Type::Range(_) => "ranges.Range".into(),
                // One of the language's has no module.
                _ => spelled(self.tables, ty, true),
            };
            return (name, String::new());
        };
        let decl = self.tables.decl(*decl);
        let name = format!("{}.{}", short(&decl.module), decl.path);
        if args.is_empty() || names::shared(&decl.module) {
            return (name, String::new());
        }
        let val = self.val(ty);
        let instance = crate::text::instance_key(&self.pool.image, val);
        (name, instance.unwrap_or_default())
    }

    pub fn field_sym(&mut self, decl: crate::input::TypeId, field: &str) -> SymbolId {
        let decl = self.tables.decl(decl);
        self.pool
            .plain(&format!("{}.{}", decl.module, decl.path), field)
    }

    /// The value type of `ty`. A declared type is in the table before its
    /// parts are worked out, so one that holds itself ends.
    pub fn val(&mut self, ty: Ty) -> ValTypeId {
        if let Some(&id) = self.vals.get(&ty) {
            return id;
        }
        let kind = self.tables.kind(ty);
        if matches!(&*kind, Type::Bytes | Type::Byte) {
            self.instances.push(ty);
        }
        let composite = |b: &mut Self, kind: ValKind, parts: &[Ty]| {
            let parts = parts.iter().map(|&t| b.val(t)).collect();
            b.pool.val_type(kind, None, parts, Vec::new(), None).0
        };
        let id = match &*kind {
            Type::Unit => ValTypeId::UNIT,
            Type::Never => ValTypeId::NEVER,
            Type::Bool => ValTypeId::BOOL,
            Type::Int => ValTypeId::INT,
            Type::Float => ValTypeId::FLOAT,
            Type::Byte => ValTypeId::BYTE,
            Type::String => ValTypeId::STRING,
            Type::Bytes => ValTypeId::BYTES,
            Type::Decimal => ValTypeId::DECIMAL,
            Type::Param(_) | Type::Open | Type::Meet(_) => ValTypeId::ANY,
            Type::Both(_) => {
                let sym = self.pool.plain("dyn", &spelled(self.tables, ty, false));
                self.pool
                    .val_type(ValKind::Iface, Some(sym), Vec::new(), Vec::new(), None)
                    .0
            }
            Type::List(t) => composite(self, ValKind::List, &[*t]),
            Type::Map(k, v) => composite(self, ValKind::Map, &[*k, *v]),
            Type::Set(t) => composite(self, ValKind::Set, &[*t]),
            Type::Vector(t) => composite(self, ValKind::Vector, &[*t]),
            Type::Range(t) => composite(self, ValKind::Range, &[*t]),
            Type::Seq(t) => composite(self, ValKind::Seq, &[*t]),
            Type::Tuple(parts) => composite(self, ValKind::Tuple, parts),
            Type::Record(fields) => {
                let names = fields.iter().map(|(n, _)| self.pool.str(n)).collect();
                let parts = fields.iter().map(|&(_, t)| self.val(t)).collect();
                self.pool
                    .val_type(ValKind::Record, None, parts, names, None)
                    .0
            }
            Type::Func(params, result) => {
                let parts = params.iter().map(|&t| self.val(t)).collect();
                let result = self.val(*result);
                self.pool
                    .val_type(ValKind::Func, None, parts, Vec::new(), Some(result))
                    .0
            }
            Type::Dyn(decl, args) => {
                let decl = self.tables.decl(*decl);
                let sym = self.pool.plain(&format!("dyn {}", decl.module), &decl.name);
                let parts = args.iter().map(|&t| self.val(t)).collect();
                self.pool
                    .val_type(ValKind::Iface, Some(sym), parts, Vec::new(), None)
                    .0
            }
            Type::Named(decl, args) => return self.nominal(ty, *decl, args),
        };
        self.vals.insert(ty, id);
        id
    }

    fn nominal(&mut self, ty: Ty, id: crate::input::TypeId, args: &[Ty]) -> ValTypeId {
        let decl = self.tables.decl(id);
        let sym = Some(self.type_sym(id));
        let inside = self.tables.args_of(id, args);
        // What a type that holds itself has at the place it holds itself.
        self.vals.insert(ty, ValTypeId::ANY);
        let own: &[Ty] = match decl.shape {
            Shape::Host if names::phantom(&decl) => &[],
            _ => args,
        };
        let mut parts: Vec<ValTypeId> = own.iter().map(|&t| self.val(t)).collect();
        let at = |b: &Self, t: Ty| b.tables.plain(b.tables.substitute(t, &inside));
        let spread = matches!(decl.shape, Shape::Wrapper { spread: true, .. });
        let kind = match &decl.shape {
            Shape::Struct(_) => ValKind::Struct,
            Shape::Enum(_) => ValKind::Enum,
            Shape::Wrapper { inner, .. } => {
                if let Some(inner) = inner {
                    let inner = at(self, *inner);
                    parts.insert(0, self.val(inner));
                }
                ValKind::Distinct
            }
            _ => ValKind::Handle,
        };
        let (made, new) = self.pool.val_type(kind, sym, parts, Vec::new(), None);
        self.pool.image.val_types[made.0 as usize].spread = spread;
        self.vals.insert(ty, made);
        self.instances.push(ty);
        if !new {
            return made;
        }
        let field = |b: &mut Self, name: &str, t: Ty| {
            let t = at(b, t);
            LayoutField {
                name: b.pool.str(name),
                ty: b.val(t),
            }
        };
        let layout = match &decl.shape {
            Shape::Struct(fields) => {
                let fields: Vec<_> = fields.iter().map(|f| field(self, &f.name, f.ty)).collect();
                Layout {
                    fields: List::from(fields),
                    variants: List::NIL,
                }
            }
            Shape::Enum(variants) => {
                let variants: Vec<_> = variants
                    .iter()
                    .map(|v| {
                        let (form, fields, spread) = match &v.payload {
                            Payload::None => (VariantForm::Bare, Vec::new(), false),
                            Payload::Value { ty, spread, .. } => {
                                (VariantForm::Positional, vec![field(self, "", *ty)], *spread)
                            }
                            Payload::Fields(fields) => {
                                let fields = fields.iter().map(|f| field(self, &f.name, f.ty));
                                (VariantForm::Fields, fields.collect(), false)
                            }
                            Payload::Embedded(ty) => {
                                (VariantForm::Embedded, vec![field(self, "", *ty)], false)
                            }
                        };
                        let fields = match fields.is_empty() {
                            true => List::NIL,
                            false => List::from(fields),
                        };
                        nomi_image::Variant {
                            name: self.pool.str(&v.name),
                            form,
                            fields,
                            spread,
                        }
                    })
                    .collect();
                Layout {
                    fields: List::NIL,
                    variants: List::from(variants),
                }
            }
            _ => return made,
        };
        self.pool.image.val_types[made.0 as usize].layout = Some(layout);
        made
    }

    /// The shape of a value of `ty`, `Unknown` where the machine learns
    /// nothing from it.
    pub fn shape(&self, ty: Ty) -> ValShape {
        match &*self.tables.kind(ty) {
            Type::Unit => ValShape::Unit,
            Type::Bool => ValShape::Bool,
            Type::Int => ValShape::Int,
            Type::Float => ValShape::Float,
            Type::String => ValShape::String,
            Type::Decimal => ValShape::Decimal,
            Type::Func(..) => ValShape::Func,
            Type::Tuple(_) => ValShape::Tuple,
            Type::Record(_) => ValShape::Struct,
            Type::List(_) | Type::Map(..) => ValShape::Container,
            Type::Named(decl, args) => {
                let decl = self.tables.decl(*decl);
                match decl.shape {
                    Shape::Struct(_) if !args.is_empty() && names::shared(&decl.module) => {
                        ValShape::Unknown
                    }
                    Shape::Struct(_) => ValShape::Struct,
                    Shape::Enum(_) => ValShape::Variant,
                    Shape::Wrapper { .. } => ValShape::Distinct,
                    _ => ValShape::Unknown,
                }
            }
            _ => ValShape::Unknown,
        }
    }

    /// The type a slot of `ty` names.
    pub fn slot_type(&mut self, ty: Ty) -> nomi_image::TypeId {
        let form = match &*self.tables.kind(ty) {
            Type::Dyn(..) | Type::Both(_) => TypeForm::Existential,
            _ => TypeForm::Concrete,
        };
        let name = spelled(self.tables, ty, false);
        let val = self.val(ty);
        self.pool.slot_type(&name, form, val)
    }
}

/// The type of a variable, as a debugger shows it in a file of `module`. A
/// generic type of another module of the program is shown without its
/// arguments, but for one of the module the program starts in where std has
/// a value of it.
pub fn shown_type(t: &Tables, ty: Ty, module: &str, entry: &str) -> String {
    let kept = |decl: &TypeDecl, _| {
        let own = &*decl.module == module || module.starts_with("std/") && &*decl.module == entry;
        let own = own && !matches!(decl.shape, Shape::Interface);
        !names::phantom(decl) && (prelude(decl) || names::shared(&decl.module) || own)
    };
    spell(t, ty, &kept, false)
}

/// The type as Nomi writes it. A slot leaves out the arguments of a generic
/// type declared in the program, which a debugger's variable shows
/// (`args`).
pub fn spelled(t: &Tables, ty: Ty, args: bool) -> String {
    let kept = |d: &TypeDecl, _| {
        let task = &*d.module == "std/tasks" && matches!(&*d.name, "Task" | "Outcome");
        !names::phantom(d) && (prelude(d) || names::shared(&d.module) || task)
    };
    spell(t, ty, &|decl, held| args || kept(decl, held), false)
}

/// The type as a trace shows it in what `module` declares: the arguments of a
/// generic type another module declares are left out, but for the language's,
/// and so are those of one a List or another of the language's types holds.
pub fn named_in(t: &Tables, ty: Ty, module: &str) -> String {
    let kept = |d: &TypeDecl, held: bool| {
        let own = &*d.module == module && !held;
        !names::phantom(d) && (prelude(d) || names::shared(&d.module) || own)
    };
    spell(t, ty, &kept, false)
}

/// `args`: whether a declared type's arguments are written, and those of one
/// that is `held` by one of the language's types.
fn spell(t: &Tables, ty: Ty, args: &dyn Fn(&TypeDecl, bool) -> bool, held: bool) -> String {
    let list = |items: &[Ty]| -> String {
        let items: Vec<_> = items.iter().map(|&i| spell(t, i, args, true)).collect();
        items.join(", ")
    };
    match &*t.kind(ty) {
        Type::Never => "Infallible".into(),
        Type::List(i) => format!("List<{}>", list(&[*i])),
        Type::Map(k, v) => format!("Map<{}>", list(&[*k, *v])),
        Type::Set(i) => format!("Set<{}>", list(&[*i])),
        Type::Vector(i) => format!("Vector<{}>", spelled(t, *i, false)),
        Type::Range(i) => format!("Range<{}>", list(&[*i])),
        Type::Seq(i) => format!("Iter<{}>", list(&[*i])),
        Type::Tuple(parts) => format!("({})", list(parts)),
        Type::Record(fields) => {
            let field = |(n, i): &(Str, Ty)| format!("{n}: {}", spell(t, *i, args, true));
            format!(
                "{{{}}}",
                fields.iter().map(field).collect::<Vec<_>>().join(", ")
            )
        }
        Type::Func(params, result) => {
            format!("({}) -> {}", list(params), spell(t, *result, args, true))
        }
        Type::Both(items) | Type::Meet(items) => {
            let items: Vec<_> = items.iter().map(|&i| spell(t, i, args, true)).collect();
            items.join(" and ")
        }
        Type::Named(decl, targs) => {
            let decl = t.decl(*decl);
            if targs.is_empty() || !args(&decl, held) {
                return decl.path.to_string();
            }
            let held = held || prelude(&decl);
            let targs = targs.iter().map(|&a| spell(t, a, args, held));
            format!("{}<{}>", decl.path, targs.collect::<Vec<_>>().join(", "))
        }
        Type::Dyn(decl, targs) => {
            let decl = t.decl(*decl);
            match targs.is_empty() || !args(&decl, held) {
                true => decl.name.to_string(),
                false => format!("{}<{}>", decl.name, list(targs)),
            }
        }
        Type::Param(name) => name.to_string(),
        Type::Open => "_".into(),
        scalar => format!("{scalar:?}"),
    }
}
