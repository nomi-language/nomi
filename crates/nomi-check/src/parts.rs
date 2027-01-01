//! What a type's values are made of, and which types have equality.

use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ImplId, TypeId};
use crate::known::Item;
use crate::lack::{Lack, OwnEquality};
use crate::program::{DeclKind, ImplOrigin, Meaning, Program, Shape, TypeDecl, Variant};
use crate::types::{each_part, TypeKind};

/// One part of a declared type, where the declaration writes it.
pub(crate) struct Part {
    /// The field, the variant, or `inner`, as `Circle.radius` or `Pair[1]`.
    pub name: String,
    pub pos: Pos,
    pub ty: TypeId,
}

/// What a declared type's own impl of `Equatable` or `Hashable` answers by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Own {
    /// It has none, and every part is compared.
    Nothing,
    /// A `derive`, which compares the type's arguments.
    Shape,
    /// Functions of the host, which compare the type's arguments.
    Host,
    /// A function with a body, whatever the parts are.
    Body,
}

impl Program {
    /// Whether a value of `ty` may have a name that ends in `?`: a `Bool`, a
    /// function that returns one, or one whose type is not known.
    pub(crate) fn may_answer(&self, ty: TypeId) -> bool {
        let held = self.types.as_func(ty).map_or(ty, |x| x.ret);
        match self.types.kind(held) {
            TypeKind::Var(_) | TypeKind::Unknown => true,
            TypeKind::Named(decl, _) => self.known.is(*decl, Item::Bool),
            _ => false,
        }
    }

    /// Every part of the declared type `ty`, with its arguments in them, in
    /// the order of the text.
    pub(crate) fn parts_of(&mut self, ty: TypeId) -> Vec<Part> {
        let Some((decl, args)) = self.types.as_named(ty) else {
            return Vec::new();
        };
        let args = args.to_vec();
        let Some(TypeDecl { params, shape }) = self.type_decl(decl).cloned() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut put = |name: String, pos: Pos, ty: TypeId| out.push(Part { name, pos, ty });
        match shape {
            Shape::Struct { fields, .. } => {
                for x in fields {
                    put(self.text(x.name).to_string(), x.pos, x.ty);
                }
            }
            Shape::Enum { variants } => {
                for decl in variants {
                    let Meaning::Variant(of) = self.meaning(decl).clone() else {
                        continue;
                    };
                    let pos = self.decls[decl].pos;
                    let name = self.text(self.decls[decl].name).to_string();
                    let Variant { data, fields, .. } = of;
                    for x in fields {
                        put(format!("{name}.{}", self.text(x.name)), x.pos, x.ty);
                    }
                    if let Some(ty) = data {
                        self.each_written(&name, ty, of.written_as_parts, &mut |x, ty| {
                            put(x, pos, ty)
                        });
                    }
                }
            }
            Shape::Distinct {
                inner: Some(ty),
                written_as_parts,
                ..
            } => {
                let pos = self.decls[decl].pos;
                self.each_written("inner", ty, written_as_parts, &mut |x, ty| put(x, pos, ty));
            }
            _ => {}
        }
        for part in &mut out {
            part.ty = self.types.substitute(part.ty, &params, &args);
        }
        out
    }

    /// Calls `put` with `ty`, or with each of several values written as one.
    fn each_written(
        &self,
        name: &str,
        ty: TypeId,
        as_parts: bool,
        put: &mut dyn FnMut(String, TypeId),
    ) {
        match self.types.kind(ty) {
            TypeKind::Tuple(items) if as_parts => {
                for (i, &item) in items.iter().enumerate() {
                    put(format!("{name}[{i}]"), item);
                }
            }
            _ => put(name.to_string(), ty),
        }
    }

    /// Whether `ty` is made of a type that was refused.
    pub(crate) fn holds_unknown(&mut self, ty: TypeId) -> bool {
        self.finds_unknown(ty, &mut Vec::new(), &mut Vec::new())
    }

    /// `seen` are the types that were looked at, and `opened` the declared
    /// ones whose parts were.
    fn finds_unknown(
        &mut self,
        ty: TypeId,
        seen: &mut Vec<TypeId>,
        opened: &mut Vec<DeclId>,
    ) -> bool {
        if seen.contains(&ty) {
            return false;
        }
        seen.push(ty);
        let mut parts = Vec::new();
        each_part(self.types.kind(ty), &mut |x| parts.push(x));
        if self.is_subtype(ty) {
            let base = self.subtype_base(ty);
            if self.is_subtype(base) {
                return true;
            }
            parts.push(base);
        }
        if let Some((decl, _)) = self.types.as_named(ty) {
            let shape = self.type_decl(decl).map(|x| &x.shape);
            if matches!(shape, None | Some(Shape::Unknown)) {
                return true;
            }
            if !opened.contains(&decl) {
                opened.push(decl);
                parts.extend(self.parts_of(ty).iter().map(|x| x.ty));
            }
        }
        *self.types.kind(ty) == TypeKind::Unknown
            || parts
                .into_iter()
                .any(|x| self.finds_unknown(x, seen, opened))
    }

    /// Whether `id` answers by the type's shape and so asks the interface of
    /// the type's arguments: a derive, or functions of the host alone.
    pub(crate) fn answers_by_parts(&self, id: ImplId) -> bool {
        let of = &self.impls[id];
        let host = |&x: &DeclId| self.decls[x].kind == DeclKind::HostFunction;
        match of.origin {
            ImplOrigin::Derive => self.derives_by_shape(id),
            _ => !of.items.is_empty() && of.items.iter().all(host),
        }
    }

    /// Whether `id` is a derive whose functions the runtime works out from the
    /// type's shape, and no text writes them.
    pub(crate) fn derives_by_shape(&self, id: ImplId) -> bool {
        let of = &self.impls[id];
        let item = of.interface.and_then(|x| self.known.item(x));
        of.origin == ImplOrigin::Derive
            && matches!(
                item,
                Some(Item::Equatable | Item::Hashable | Item::Display | Item::Debug)
            )
    }

    /// Whether `decl` has a function of its own that says what is equal.
    pub(crate) fn says_equality(&self, decl: DeclId) -> bool {
        self.own(decl, Item::Equatable) == Own::Body
    }

    fn own(&self, decl: DeclId, item: Item) -> Own {
        let interface = self.known.get(item);
        let ids = interface.and_then(|x| self.answers.get(&(decl, x)));
        let ids = ids.map_or(&[][..], |x| x);
        match ids {
            [] => Own::Nothing,
            [id] if self.impls[*id].origin == ImplOrigin::Derive => Own::Shape,
            [id] if self.answers_by_parts(*id) => Own::Host,
            ids if ids.iter().any(|&x| self.answers_by_parts(x)) => Own::Shape,
            _ => Own::Body,
        }
    }

    /// Whether a value of the host type `decl` is a handle to something that
    /// runs or that is outside the program: std's, unless its values can be
    /// compared.
    fn is_handle(&self, decl: DeclId) -> bool {
        let is_host = matches!(self.type_decl(decl).map(|x| &x.shape), Some(Shape::Host));
        let of_std = self.files[self.decls[decl].file].module.starts_with("std/");
        let is_value = matches!(self.known.item(decl), Some(Item::Regex | Item::Type));
        is_host && of_std && !is_value && self.own(decl, Item::Equatable) == Own::Nothing
    }

    /// The first part of `ty` that has no equality: a function, an `Iter` or
    /// a handle. `within` is whether a type that writes no `Equatable` is
    /// looked into, and not only its arguments.
    pub(crate) fn without_equality(&mut self, ty: TypeId, within: bool) -> Option<TypeId> {
        self.unlike(ty, Item::Equatable, within, &mut Vec::new())
    }

    /// The first part of `ty` that a hash cannot stand for: one without
    /// equality, or one with an `Equatable` of its own and no `Hashable`
    /// that agrees with it.
    pub(crate) fn without_hash(&mut self, ty: TypeId, within: bool) -> Option<TypeId> {
        if let Some(part) = self.without_equality(ty, within) {
            return Some(part);
        }
        let part = self.unlike(ty, Item::Hashable, true, &mut Vec::new())?;
        // One without equality is said as `within` has it.
        (within || self.without_equality(part, true).is_none()).then_some(part)
    }

    /// Whether `ty`, a declared type that nothing gives an impl of the
    /// interface `item`, has it by its shape.
    pub(crate) fn has_by_shape(&mut self, ty: TypeId, item: Option<Item>) -> bool {
        match item {
            Some(Item::Equatable) => self.without_equality(ty, true).is_none(),
            Some(Item::Hashable) => self.without_hash(ty, true).is_none(),
            Some(Item::Debug) => true,
            _ => false,
        }
    }

    /// The first `Set` or `Map` in `ty` whose element or key cannot be one.
    /// What a function takes or a value of an interface holds is built
    /// somewhere else.
    pub(crate) fn unkeyable(&mut self, ty: TypeId) -> Option<Lack> {
        let of = self.collection(ty);
        let apart = matches!(
            self.types.kind(of),
            TypeKind::Func(_) | TypeKind::Conjunction(_)
        );
        if apart || self.as_interface(of).is_some() {
            return None;
        }
        if self.is_std(of, Item::Set) || self.is_std(of, Item::Map) {
            let key = self.types.as_named(of)?.1.first().copied()?;
            if let Some(part) = self.without_equality(key, true) {
                let hash = None;
                return Some(Lack::Key {
                    of,
                    key,
                    part,
                    hash,
                });
            }
            if let Some(part) = self.without_hash(key, true) {
                let hash = Some(self.own_equality(part));
                return Some(Lack::Key {
                    of,
                    key,
                    part,
                    hash,
                });
            }
        }
        let mut parts = Vec::new();
        each_part(self.types.kind(ty), &mut |x| parts.push(x));
        parts.into_iter().find_map(|x| self.unkeyable(x))
    }

    /// What `ty` is over, through each subtype and each `type`.
    pub(crate) fn collection(&mut self, ty: TypeId) -> TypeId {
        let mut of = self.subtype_base(ty);
        while let Some(inner) = self.inner_of(of) {
            of = self.subtype_base(inner);
        }
        of
    }

    /// What `ty`, which writes an `Equatable` and no `Hashable`, has.
    pub(crate) fn own_equality(&self, ty: TypeId) -> OwnEquality {
        let named = self.types.as_named(ty);
        let own = named.map(|x| self.own(x.0, Item::Hashable));
        OwnEquality {
            derives_hash: own.is_some_and(|x| x != Own::Nothing),
        }
    }

    pub(crate) fn is_std(&self, ty: TypeId, item: Item) -> bool {
        let named = self.types.as_named(ty);
        named.is_some_and(|x| self.known.is(x.0, item))
    }

    fn unlike(
        &mut self,
        ty: TypeId,
        item: Item,
        within: bool,
        seen: &mut Vec<TypeId>,
    ) -> Option<TypeId> {
        if seen.contains(&ty) {
            return None;
        }
        seen.push(ty);
        let parts: Vec<TypeId> = match self.types.kind(ty) {
            TypeKind::Func(_) => return Some(ty),
            TypeKind::Tuple(items) => items.to_vec(),
            TypeKind::Record(fields) => fields.iter().map(|x| x.1).collect(),
            TypeKind::Intersection(_) => vec![self.subtype_base(ty)],
            TypeKind::Conjunction(items) => {
                let mut items = items.iter();
                let is_iter = items.any(|&x| self.is_iter(x));
                return is_iter.then_some(ty);
            }
            TypeKind::Named(decl, args) => {
                let (decl, args) = (*decl, args.to_vec());
                if self.is_iter(ty) || self.is_handle(decl) {
                    return Some(ty);
                }
                if self.is_subtype(ty) {
                    vec![self.subtype_base(ty)]
                } else {
                    let mut own = self.own(decl, item);
                    if item == Item::Hashable
                        && matches!(own, Own::Nothing | Own::Shape)
                        && self.own(decl, Item::Equatable) == Own::Body
                    {
                        return Some(ty);
                    }
                    if own == Own::Nothing && !within {
                        own = Own::Shape;
                    }
                    match own {
                        Own::Body => Vec::new(),
                        Own::Shape | Own::Host => args,
                        Own::Nothing => {
                            let parts = self.parts_of(ty);
                            args.into_iter().chain(parts.iter().map(|x| x.ty)).collect()
                        }
                    }
                }
            }
            _ => return None,
        };
        parts
            .into_iter()
            .find_map(|x| self.unlike(x, item, within, seen))
    }

    fn is_iter(&self, ty: TypeId) -> bool {
        self.is_std(ty, Item::Iter)
    }
}
