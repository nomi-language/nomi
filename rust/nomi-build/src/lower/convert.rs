//! Values given another type: a value seen as an interface, a collection
//! seen as a sequence, and one that never comes to be.

use nomi_image::*;

use super::{Builder, Def, Val};
use crate::body::Expr;
use crate::input::{gap, Point, Result, Shape, Ty, Type};

impl Builder<'_> {
    /// `v`, which nothing answers, as a value of `ty`.
    pub(super) fn never_as(&mut self, at: Point, v: Val, ty: Ty) -> Val {
        Val {
            steady: false,
            ..self.copy(at, Val { ty, ..v })
        }
    }

    /// The value `e` left, as a `ty`: the steps the checker wrote on it.
    pub(super) fn convert(&mut self, e: &Expr, v: Val, ty: Ty) -> Result<Val> {
        if v.ty == ty {
            return Ok(v);
        }
        let at = e.pos;
        let (have, want) = (self.tables.kind(v.ty), self.tables.kind(ty));
        let out = match (&*have, &*want) {
            (Type::Never, _) => self.never_as(at, v, ty),
            (_, Type::Seq(elem)) => self.view(at, v, *elem, ty)?,
            (_, Type::Dyn(..)) => self.as_interface(v, ty)?,
            (Type::Named(..), Type::Named(..)) => match self.embedding(v.ty, ty)? {
                Some(made) => self.embed(at, v, ty, made)?,
                None => return gap("a conversion between two declared types"),
            },
            _ => return gap("a conversion of a composite value"),
        };
        Ok(Val {
            steady: true,
            ..out
        })
    }

    fn view(&mut self, at: Point, v: Val, elem: Ty, ty: Ty) -> Result<Val> {
        let kind = self.tables.kind(v.ty);
        let (over, own) = match &*kind {
            Type::List(t) => (IterDomain::List, *t),
            Type::Set(t) => (IterDomain::Set, *t),
            Type::Vector(t) => (IterDomain::Vector, *t),
            Type::Bytes => (IterDomain::Bytes, self.tables.ty(Type::Byte)),
            Type::Map(k, x) => (
                IterDomain::Map,
                self.tables.ty(Type::Tuple([*k, *x].into())),
            ),
            Type::Range(t) if self.is(*t, &Type::Int) => (IterDomain::IntRange, *t),
            _ => return gap("a sequence of a type with its own `Iter`"),
        };
        if own != elem {
            return gap("a sequence whose elements are converted");
        }
        Ok(self.iter(at, IterOp::View, over, vec![v.t], ty))
    }

    pub(super) fn iter(
        &mut self,
        at: Point,
        op: IterOp,
        over: IterDomain,
        args: Vec<Temp>,
        ty: Ty,
    ) -> Val {
        let dst = self.temp(ty, Def::Other);
        let pos = self.pos(at);
        self.emit(Instr::Iter(Iter {
            pos,
            dst,
            op,
            over,
            sig: false,
            args: List::from(args),
        }));
        Val {
            t: dst,
            ty,
            steady: false,
        }
    }

    /// A scalar and a value of a declared type say themselves which type's
    /// impls they answer by. Another is held with its type beside it.
    fn as_interface(&mut self, v: Val, ty: Ty) -> Result<Val> {
        let kind = self.tables.kind(v.ty);
        match &*kind {
            Type::Int | Type::Float | Type::Bool | Type::String => Ok(Val { ty, ..v }),
            Type::Named(decl, _) => match self.tables.decl(*decl).shape {
                Shape::Struct(_) | Shape::Wrapper(_) => Ok(Val { ty, ..v }),
                Shape::Enum(ref variants) => {
                    let decl = self.tables.decl(*decl);
                    let embeds = variants
                        .iter()
                        .any(|v| matches!(v.payload, crate::input::Payload::Embedded(_)));
                    match embeds || matches!(&*decl.module, "std/option" | "std/results") {
                        true => gap("an interface value of an enum held with its type"),
                        false => Ok(Val { ty, ..v }),
                    }
                }
                _ => gap("an interface value of a host type"),
            },
            _ => gap("an interface value held with its type"),
        }
    }

    /// The variant of `ty` that embeds `from`.
    fn embedding(&self, from: Ty, ty: Ty) -> Result<Option<super::pattern::VariantOf>> {
        let Type::Named(decl, _) = &*self.tables.kind(ty) else {
            return Ok(None);
        };
        let Shape::Enum(variants) = &self.tables.decl(*decl).shape else {
            return Ok(None);
        };
        for v in variants {
            if let crate::input::Payload::Embedded(own) = v.payload {
                if self.part(ty, own) == from {
                    return self.variant_of(*decl, &v.name).map(Some);
                }
            }
        }
        Ok(None)
    }

    fn embed(&mut self, at: Point, v: Val, ty: Ty, of: super::pattern::VariantOf) -> Result<Val> {
        let v = self.settled(at, v);
        Ok(self.embed_make(at, ty, &of, v))
    }
}
