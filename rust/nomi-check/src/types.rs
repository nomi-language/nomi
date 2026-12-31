//! Types.
//!
//! A type is interned: [`Types`] holds each one once, and a [`TypeId`] is the
//! whole type. A declared type is its declaration and its arguments, with
//! nothing of what the declaration holds. So a type needs no declaration to
//! be finished before it can be named, two mutually recursive types are two
//! plain entries, and comparing types is comparing numbers. What a
//! declaration holds is in [`crate::program::Program::meanings`].
//!
//! A type may hold inference variables. A variable is only a number here;
//! what it stands for is in an [`crate::infer::Infer`].

use std::sync::Arc;

use nomi_syntax::token::Pos;

use crate::arena::{Arena, DeclId, FileId, Id, ParamId, TypeId, VarId};
use crate::names::Name;
use crate::table::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    /// No type: what a refused annotation gives, so that nothing more is
    /// reported about it.
    Unknown,
    /// Every declared type: a struct, an enum, a `type`, a subtype, a host
    /// type or an interface. `Int`, `List` and `Bool` are declared too, in
    /// std. A generic type without arguments is the declaration itself.
    Named(DeclId, Box<[TypeId]>),
    Tuple(Box<[TypeId]>),
    /// `{name: Type}`, in the order written. Records with the same fields in
    /// another order are the same type to unification.
    Record(Box<[(Name, TypeId)]>),
    Func(FuncType),
    Param(ParamId),
    Var(VarId),
    /// `Partial<T>`
    Partial(TypeId),
    /// `Add and Display`: interfaces, sorted.
    Conjunction(Box<[TypeId]>),
    /// `PositiveInt and Port`: subtypes, sorted.
    Intersection(Box<[TypeId]>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FuncType {
    pub params: Box<[TypeId]>,
    pub ret: TypeId,
    /// How many parameters have a default.
    pub defaults: u32,
    /// What the function's `where` asks of type parameters, its own or its
    /// impl's.
    pub wheres: Box<[(ParamId, Box<[TypeId]>)]>,
}

/// A type parameter. Two functions that both write `<T>` have two.
#[derive(Clone, Debug)]
pub struct Param {
    pub name: Name,
    pub file: FileId,
    /// Where the declaration writes it.
    pub pos: Pos,
    /// The interfaces it implements, from `<T: A>` and from `where`.
    pub bounds: Vec<TypeId>,
    /// The bounds as the declaration spells them, for messages.
    pub written: Vec<Box<str>>,
    pub default: Option<TypeId>,
    /// The parameter this one stands in for while a call solves it. No
    /// declaration has such a one.
    pub twin_of: Option<ParamId>,
}

/// What a type holds, so that a walk can stop early.
#[derive(Clone, Copy, Default)]
struct Holds {
    vars: bool,
    params: bool,
}

#[derive(Clone, Default)]
pub struct Types {
    kinds: Vec<Arc<TypeKind>>,
    holds: Vec<Holds>,
    index: HashMap<Arc<TypeKind>, TypeId>,
    pub params: Arena<ParamId, Param>,
}

impl Types {
    pub fn kind(&self, ty: TypeId) -> &TypeKind {
        &self.kinds[ty.index()]
    }

    pub fn intern(&mut self, kind: TypeKind) -> TypeId {
        if let Some(&ty) = self.index.get(&kind) {
            return ty;
        }
        let mut holds = Holds {
            vars: matches!(kind, TypeKind::Var(_)),
            params: matches!(kind, TypeKind::Param(_)),
        };
        each_part(&kind, &mut |part| {
            holds.vars |= self.holds[part.index()].vars;
            holds.params |= self.holds[part.index()].params;
        });
        let ty = TypeId::new(self.kinds.len());
        let kind = Arc::new(kind);
        self.kinds.push(Arc::clone(&kind));
        self.holds.push(holds);
        self.index.insert(kind, ty);
        ty
    }

    pub fn unknown(&mut self) -> TypeId {
        self.intern(TypeKind::Unknown)
    }

    pub fn named(&mut self, decl: DeclId, args: &[TypeId]) -> TypeId {
        self.intern(TypeKind::Named(decl, args.into()))
    }

    pub fn param(&mut self, param: ParamId) -> TypeId {
        self.intern(TypeKind::Param(param))
    }

    pub fn params_of(&mut self, params: &[ParamId]) -> Vec<TypeId> {
        params.iter().map(|&p| self.param(p)).collect()
    }

    pub fn tuple(&mut self, items: &[TypeId]) -> TypeId {
        self.intern(TypeKind::Tuple(items.into()))
    }

    pub fn func(&mut self, params: &[TypeId], ret: TypeId) -> TypeId {
        self.intern(TypeKind::Func(FuncType {
            params: params.into(),
            ret,
            defaults: 0,
            wheres: Box::default(),
        }))
    }

    pub fn has_vars(&self, ty: TypeId) -> bool {
        self.holds[ty.index()].vars
    }

    pub fn has_params(&self, ty: TypeId) -> bool {
        self.holds[ty.index()].params
    }

    /// The declaration and the arguments of a declared type.
    pub fn as_named(&self, ty: TypeId) -> Option<(DeclId, &[TypeId])> {
        match self.kind(ty) {
            TypeKind::Named(decl, args) => Some((*decl, args)),
            _ => None,
        }
    }

    pub fn as_func(&self, ty: TypeId) -> Option<&FuncType> {
        match self.kind(ty) {
            TypeKind::Func(f) => Some(f),
            _ => None,
        }
    }

    /// `ty` with each part `change` answers for in place of that part, and
    /// the parts of the others changed in turn.
    pub fn map(
        &mut self,
        ty: TypeId,
        change: &mut dyn FnMut(&mut Types, TypeId) -> Option<TypeId>,
    ) -> TypeId {
        if let Some(changed) = change(self, ty) {
            return changed;
        }
        let kind = Arc::clone(&self.kinds[ty.index()]);
        let mut all = |types: &mut Types, items: &[TypeId]| -> Box<[TypeId]> {
            items.iter().map(|&x| types.map(x, change)).collect()
        };
        let new = match &*kind {
            TypeKind::Unknown | TypeKind::Param(_) | TypeKind::Var(_) => return ty,
            TypeKind::Named(_, args) if args.is_empty() => return ty,
            TypeKind::Named(decl, args) => TypeKind::Named(*decl, all(self, args)),
            TypeKind::Tuple(items) => TypeKind::Tuple(all(self, items)),
            TypeKind::Conjunction(items) => TypeKind::Conjunction(all(self, items)),
            TypeKind::Intersection(items) => TypeKind::Intersection(all(self, items)),
            TypeKind::Partial(inner) => TypeKind::Partial(all(self, &[*inner])[0]),
            TypeKind::Record(fields) => TypeKind::Record(
                fields
                    .iter()
                    .map(|&(name, x)| (name, all(self, &[x])[0]))
                    .collect(),
            ),
            TypeKind::Func(f) => TypeKind::Func(FuncType {
                params: all(self, &f.params),
                ret: all(self, &[f.ret])[0],
                defaults: f.defaults,
                wheres: f
                    .wheres
                    .iter()
                    .map(|(param, bounds)| (*param, all(self, bounds)))
                    .collect(),
            }),
        };
        self.intern(new)
    }

    /// Whether `param` is a part of `ty`.
    pub fn mentions(&mut self, ty: TypeId, param: ParamId) -> bool {
        let mut found = false;
        self.map(ty, &mut |types, part| {
            found |= matches!(types.kind(part), TypeKind::Param(x) if *x == param);
            (found || !types.has_params(part)).then_some(part)
        });
        found
    }

    /// `ty` with `args` in place of `params`.
    pub fn substitute(&mut self, ty: TypeId, params: &[ParamId], args: &[TypeId]) -> TypeId {
        if params.is_empty() {
            return ty;
        }
        self.map(ty, &mut |types, part| {
            if !types.has_params(part) {
                return Some(part);
            }
            match types.kind(part) {
                TypeKind::Param(p) => {
                    let at = params.iter().position(|q| q == p)?;
                    args.get(at).copied()
                }
                _ => None,
            }
        })
    }

    /// Calls `visit` with `ty` and every type inside it.
    pub fn walk(&self, ty: TypeId, visit: &mut dyn FnMut(&TypeKind)) {
        let kind = self.kind(ty);
        visit(kind);
        each_part(kind, &mut |part| self.walk(part, visit));
    }
}

/// Calls `visit` with each type `kind` holds, in the order written.
pub fn each_part(kind: &TypeKind, visit: &mut dyn FnMut(TypeId)) {
    match kind {
        TypeKind::Unknown | TypeKind::Param(_) | TypeKind::Var(_) => {}
        TypeKind::Named(_, items)
        | TypeKind::Tuple(items)
        | TypeKind::Conjunction(items)
        | TypeKind::Intersection(items) => items.iter().copied().for_each(visit),
        TypeKind::Partial(inner) => visit(*inner),
        TypeKind::Record(fields) => fields.iter().for_each(|f| visit(f.1)),
        TypeKind::Func(f) => {
            f.params.iter().copied().for_each(&mut *visit);
            visit(f.ret);
            for (_, bounds) in &f.wheres {
                bounds.iter().copied().for_each(&mut *visit);
            }
        }
    }
}
