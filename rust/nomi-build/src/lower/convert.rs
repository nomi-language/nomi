//! Values given another type: a value seen as an interface, a collection
//! seen as a sequence, and one that never comes to be.

use nomi_image::*;

use super::pattern::VariantOf;
use super::{Builder, Def, Val};
use crate::body::Expr;
use crate::input::{gap, Payload, Point, Result, Shape, Ty, Type, TypeId};
use crate::names;
use crate::text::val_type;
use crate::valtype::{prelude, short};

impl Builder<'_> {
    /// `v`, which nothing answers, as a value of `ty`.
    pub(super) fn never_as(&mut self, at: Point, v: Val, ty: Ty) -> Val {
        Val {
            steady: false,
            ..self.copy(at, Val { ty, ..v })
        }
    }

    /// The value `e` left, as a `ty`.
    pub(super) fn convert(&mut self, e: &Expr, v: Val, ty: Ty) -> Result<Val> {
        let v = self.converted(e.pos, v, ty)?;
        self.saw(e, v);
        Ok(v)
    }

    /// `v` as a `ty`. The machine reads some values of one type as values of
    /// another as they are; the others are made again.
    pub(super) fn converted(&mut self, at: Point, v: Val, ty: Ty) -> Result<Val> {
        if v.ty == ty {
            return Ok(v);
        }
        if self.held_alike(v.ty, ty) {
            return Ok(Val { ty, ..v });
        }
        let out = self.other(at, v, ty)?;
        Ok(Val {
            ty,
            steady: true,
            ..out
        })
    }

    /// Whether the types differ only in what a host type is of, which no value
    /// of it says.
    fn held_alike(&self, have: Ty, want: Ty) -> bool {
        self.tables.unsaid(have) == self.tables.unsaid(want)
    }

    fn other(&mut self, at: Point, v: Val, ty: Ty) -> Result<Val> {
        let (have, want) = (self.tables.kind(v.ty), self.tables.kind(ty));
        if matches!(&*have, Type::Never) {
            return Ok(self.never_as(at, v, ty));
        }
        if matches!(&*want, Type::Unit) {
            return Ok(Val {
                steady: false,
                ..self.unit_const(at)
            });
        }
        if let Some(of) = self.embedding(v.ty, ty)? {
            return self.embed(at, v, ty, of);
        }
        if matches!(&*want, Type::Dyn(..) | Type::Both(_)) {
            if matches!(&*have, Type::Both(_)) {
                return Ok(self.relabel(at, v, ty));
            }
            return Ok(match self.boxed(v.ty, ty)? {
                Some(name) => {
                    let steady = matches!(self.def(v.t), Def::None | Def::Held | Def::Pure);
                    let typ = self.pool.plain("box", &name);
                    self.make(at, ty, steady, MakeKind::Existential, vec![v.t], |_, m| {
                        m.typ = Some(typ);
                    })
                }
                None => v,
            });
        }
        if let (Type::Record(a), Type::Record(b)) = (&*have, &*want) {
            let same = a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.0 == b.0);
            if same && self.all_same(a.iter().zip(b.iter()).map(|(a, b)| (a.1, b.1)), true)? {
                return Ok(v);
            }
        }
        if self.same_value(v.ty, ty)? {
            return Ok(self.relabel(at, v, ty));
        }
        // One of a variant alone, where what else it may be is ruled out.
        if let Some(of) = self.embedding(ty, v.ty)? {
            return Ok(self.payload_value(at, v, &of, None, ty));
        }
        match (&*have, &*want) {
            (Type::Func(..), Type::Func(..)) => self.widened(at, v, ty),
            (_, Type::Seq(elem)) => self.view(at, v, *elem),
            _ => self.rebuilt(at, v, ty),
        }
    }

    /// `v`, which is a `ty` as it is, noted as one.
    pub(super) fn relabel(&mut self, at: Point, v: Val, ty: Ty) -> Val {
        let t = self.temp(ty, Def::Other);
        self.copy_to(at, t, v.t);
        Val {
            t,
            ty,
            steady: true,
        }
    }

    /// The name a value of `have` is held with as one of the interface
    /// `want`, when it does not say itself whose functions it answers by.
    fn boxed(&mut self, have: Ty, want: Ty) -> Result<Option<String>> {
        if let Type::Both(all) = &*self.tables.kind(want) {
            for &one in all.iter() {
                if let Some(name) = self.boxed(have, one)? {
                    return Ok(Some(name));
                }
            }
            return Ok(None);
        }
        let Type::Dyn(interface, _) = &*self.tables.kind(want) else {
            return Ok(None);
        };
        let interface = self.tables.decl(*interface);
        let shown = matches!(&*interface.module, "std/display" | "std/debug");
        let here = &self.tables.file(self.file).module;
        if here.starts_with("std/") && (shown || names::shared(here)) {
            return Ok(None);
        }
        let kind = self.tables.kind(have);
        let boxes = match &*kind {
            Type::Dyn(..) | Type::Both(_) => false,
            Type::Int | Type::Float | Type::Bool | Type::String => false,
            Type::Decimal | Type::Byte => &*interface.name != "Display",
            Type::Tuple(_) | Type::Record(_) => match shown {
                true => self.holds_embedding(have, &mut Vec::new()),
                false => interface.module.starts_with("std/"),
            },
            Type::Named(decl, _) => {
                let decl = self.tables.decl(*decl);
                let std = names::shared(&decl.module);
                match &decl.shape {
                    Shape::Enum(_) if prelude(&decl) => true,
                    Shape::Enum(variants) => embeds(variants),
                    Shape::Host | Shape::Wrapper(_) if std && &*interface.name == "Display" => {
                        match self.checker.shown("Display", &[], "to_string", have) {
                            Ok(Some(of)) => self.tables.func(of.func).host,
                            _ => true,
                        }
                    }
                    Shape::Host | Shape::Wrapper(_) => std,
                    _ => false,
                }
            }
            _ => true,
        };
        if !boxes {
            return Ok(None);
        }
        if let Type::Named(decl, args) = &*kind {
            let own = self.tables.decl(*decl);
            if matches!(own.shape, Shape::Enum(_)) && !prelude(&own) {
                return Ok(Some(match args.is_empty() {
                    true => format!("{}.{}", short(&own.module), own.path),
                    false => self.instance_key(have).1,
                }));
            }
        }
        let val = self.val(have);
        Ok(match self.erased(val) {
            true => None,
            false => Some(val_type(&self.pool.image, Some(val))),
        })
    }

    /// Whether the type names one the machine knows nothing of.
    fn erased(&self, ty: ValTypeId) -> bool {
        let t = &self.pool.image[ty];
        t.kind == ValKind::Any
            || t.elems.iter().any(|&e| self.erased(e))
            || t.result.is_some_and(|r| self.erased(r))
    }

    /// Whether a value inside a `ty` is of an enum that embeds a type.
    fn holds_embedding(&self, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        if seen.contains(&ty) {
            return false;
        }
        seen.push(ty);
        let mut any = |parts: &[Ty]| parts.iter().any(|&p| self.holds_embedding(p, seen));
        match &*self.tables.kind(ty) {
            Type::Tuple(parts) => any(parts),
            Type::Record(fields) => fields.iter().any(|f| any(&[f.1])),
            Type::List(t) | Type::Set(t) | Type::Vector(t) | Type::Range(t) => any(&[*t]),
            Type::Map(k, v) => any(&[*k, *v]),
            Type::Named(decl, args) => match &self.tables.decl(*decl).shape {
                Shape::Enum(variants) => embeds(variants) || any(args),
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether every pair is of one type or, for `erased`, only of an
    /// interface and a type that says itself which one it is.
    fn all_same(&mut self, pairs: impl Iterator<Item = (Ty, Ty)>, erased: bool) -> Result<bool> {
        for (have, want) in pairs {
            let to_interface = matches!(&*self.tables.kind(want), Type::Dyn(..) | Type::Both(_));
            let same = match erased && !to_interface {
                true => self.held_alike(have, want),
                false => self.same_value(have, want)?,
            };
            if !same {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether every value of `have` is, as the machine holds it, one of
    /// `want`.
    fn same_value(&mut self, have: Ty, want: Ty) -> Result<bool> {
        if self.held_alike(have, want) {
            return Ok(true);
        }
        let (a, b) = (self.tables.kind(have), self.tables.kind(want));
        match (&*a, &*b) {
            (Type::Dyn(..), Type::Dyn(..) | Type::Both(_)) => Ok(false),
            (Type::Both(_), _) => Ok(true),
            (Type::Never | Type::Param(_), _) => Ok(false),
            (_, Type::Dyn(..) | Type::Both(_)) => {
                Ok(self.implements(have, want) && self.boxed(have, want)?.is_none())
            }
            (Type::List(a), Type::List(b))
            | (Type::Set(a), Type::Set(b))
            | (Type::Vector(a), Type::Vector(b))
            | (Type::Seq(a), Type::Seq(b)) => self.same_value(*a, *b),
            (Type::Map(a, x), Type::Map(b, y)) => {
                Ok(self.same_value(*a, *b)? && self.same_value(*x, *y)?)
            }
            (Type::Tuple(a), Type::Tuple(b)) => {
                let pairs = a.iter().copied().zip(b.iter().copied());
                Ok(a.len() == b.len() && self.all_same(pairs, false)?)
            }
            (Type::Record(a), Type::Record(b)) => {
                let names = a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.0 == b.0);
                let pairs = a.iter().zip(b.iter()).map(|(a, b)| (a.1, b.1));
                Ok(names && self.all_same(pairs, false)?)
            }
            (Type::Func(a, x), Type::Func(b, y)) => {
                let pairs = b.iter().copied().zip(a.iter().copied());
                let params = a.len() == b.len() && self.all_same(pairs, false)?;
                Ok(params && self.same_value(*x, *y)?)
            }
            (Type::Named(a, x), Type::Named(b, y)) => {
                let pairs = x.iter().copied().zip(y.iter().copied());
                Ok(a == b && prelude(&self.tables.decl(*a)) && self.all_same(pairs, false)?)
            }
            _ => Ok(false),
        }
    }

    /// Whether a value of `have` can be one of the interface `want`: not one
    /// that is a collection where another is meant.
    fn implements(&self, have: Ty, want: Ty) -> bool {
        let Type::Dyn(decl, _) = &*self.tables.kind(want) else {
            return true;
        };
        let decl = self.tables.decl(*decl);
        let func = matches!(&*self.tables.kind(have), Type::Func(..) | Type::Seq(_));
        !func || &*decl.name == "Debug"
    }

    /// `v` as a sequence of `elem`s.
    pub(super) fn view(&mut self, at: Point, v: Val, elem: Ty) -> Result<Val> {
        let own = self.element(v.ty)?;
        let is_seq = matches!(&*self.tables.kind(v.ty), Type::Seq(_));
        let interface = matches!(&*self.tables.kind(elem), Type::Dyn(..) | Type::Both(_));
        if own == elem || interface && !is_seq && self.boxed(own, elem)?.is_none() {
            return self.own_view(at, v, elem);
        }
        let f = self.adapter(at, own, elem)?;
        let seq = self.own_view(at, v, own)?;
        let ty = self.tables.ty(Type::Seq(elem));
        Ok(self.iter(at, IterOp::Map, IterDomain::Seq, vec![seq.t, f], ty))
    }

    // --- values made again -------------------------------------------------

    /// A function that takes a `have` and answers it as a `want`.
    pub(super) fn adapter(&mut self, at: Point, have: Ty, want: Ty) -> Result<Temp> {
        let key = (have, want);
        let depth = self.frames.len();
        if let Some(&(_, at, own)) = self.rebuilding.iter().find(|r| r.0 == key) {
            return match at == depth {
                true => Ok(own),
                false => gap("a value whose type holds itself, made again"),
            };
        }
        let ty = self.tables.ty(Type::Func([have].into(), want));
        self.open(at, "widen", want);
        let x = Val {
            t: self.param("_", have).1,
            ty: have,
            steady: true,
        };
        let recursive = match (&*self.tables.kind(have), &*self.tables.kind(want)) {
            (Type::Named(a, _), Type::Named(b, _)) if a == b => {
                matches!(self.tables.decl(*a).shape, Shape::Enum(_))
            }
            _ => false,
        };
        if recursive {
            let own = self.param("_", ty).1;
            self.rebuilding.push((key, depth + 1, own));
            let made = self.rebuilt_variants(at, x, want);
            self.rebuilding.pop();
            made?;
        } else {
            let v = self.converted(at, x, want)?;
            self.give_back(at, Some(v.t), Ctl::None);
        }
        let body = self.made_function("widen");
        Ok(self.func_of(at, body, ty, Vec::new(), recursive).t)
    }

    /// Ends a function the builder writes, called `name`.
    pub(super) fn made_function(&mut self, name: &str) -> FuncId {
        let func = self.close();
        let name = self.pool.str(name);
        self.pool.func(Func {
            name,
            label: name,
            ..func
        })
    }

    /// `v` as a function of the type `ty`: one that converts what it takes
    /// and what it answers.
    fn widened(&mut self, at: Point, v: Val, ty: Ty) -> Result<Val> {
        let (have, want) = (self.tables.kind(v.ty), self.tables.kind(ty));
        let (Type::Func(takes, answers), Type::Func(given, wanted)) = (&*have, &*want) else {
            return gap("a function as a value that is none");
        };
        if takes.len() != given.len() {
            return gap("a function of other parameters");
        }
        if takes == given && matches!(&*self.tables.kind(*wanted), Type::Dyn(..) | Type::Both(_)) {
            if self.boxed(*answers, *wanted)?.is_none() {
                return Ok(v);
            }
        }
        self.open(at, "widen", *wanted);
        let mut params = Vec::new();
        for &ty in given.iter() {
            let t = self.param("_", ty).1;
            let steady = true;
            params.push(Val { t, ty, steady });
        }
        let inner = self.param("_", v.ty).1;
        let mut args = Vec::new();
        for (p, &ty) in params.into_iter().zip(takes.iter()) {
            args.push(self.converted(at, p, ty)?.t);
        }
        let out = super::call::Out::value(inner);
        let made = self.emit_call(at, out, args, *answers);
        let made = self.converted(at, made, *wanted)?;
        self.give_back(at, Some(made.t), Ctl::None);
        let body = self.made_function("widen");
        Ok(self.func_of(at, body, ty, vec![v.t], false))
    }

    /// `v` as a `ty`, made of its parts, each as `ty` has it.
    fn rebuilt(&mut self, at: Point, v: Val, ty: Ty) -> Result<Val> {
        let (have, want) = (self.tables.kind(v.ty), self.tables.kind(ty));
        match (&*have, &*want) {
            (Type::Tuple(a), Type::Tuple(b)) if a.len() == b.len() => {
                let mut ops = Vec::new();
                for (i, (&a, &b)) in a.iter().zip(b.iter()).enumerate() {
                    let part = self.item(at, v, i, a);
                    ops.push(self.converted(at, part, b)?.t);
                }
                Ok(self.make(at, ty, false, MakeKind::Tuple, ops, |_, _| {}))
            }
            (Type::Record(a), Type::Record(b)) if a.len() == b.len() => {
                let mut ops = Vec::new();
                for ((name, a), (_, b)) in a.iter().zip(b.iter()) {
                    let part = self.field(at, v, name, *a);
                    ops.push(self.converted(at, part, *b)?.t);
                }
                let names = b.iter().map(|f| self.pool.str(&f.0)).collect::<Vec<_>>();
                Ok(self.make(at, ty, false, MakeKind::Record, ops, |_, m| {
                    m.names = List::from(names);
                }))
            }
            (Type::List(a), Type::List(b)) => {
                self.mapped(at, v, (IterDomain::List, IterOp::ToList), *a, *b, ty)
            }
            (Type::Set(a), Type::Set(b)) => {
                self.mapped(at, v, (IterDomain::Set, IterOp::ToSet), *a, *b, ty)
            }
            (Type::Vector(a), Type::Vector(b)) => {
                self.mapped(at, v, (IterDomain::Vector, IterOp::ToVector), *a, *b, ty)
            }
            (Type::Map(a, x), Type::Map(b, y)) => {
                let a = self.tables.ty(Type::Tuple([*a, *x].into()));
                let b = self.tables.ty(Type::Tuple([*b, *y].into()));
                self.mapped(at, v, (IterDomain::Map, IterOp::ToMap), a, b, ty)
            }
            (Type::Named(a, _), Type::Named(b, _)) if a == b => {
                let decl = self.tables.decl(*a);
                match &decl.shape {
                    Shape::Wrapper(Some(inner)) => {
                        let (from, to) = (self.part(v.ty, *inner), self.part(ty, *inner));
                        let part = self.inner(at, v, from);
                        let made = self.converted(at, part, to)?;
                        let steady = false;
                        Ok(self.wrap(at, ty, *a, Val { steady, ..made }))
                    }
                    Shape::Enum(_) => {
                        let f = self.adapter(at, v.ty, ty)?;
                        let out = super::call::Out::value(f);
                        Ok(self.emit_call(at, out, vec![v.t], ty))
                    }
                    Shape::Struct(fields) => {
                        let mut ops = Vec::new();
                        for f in fields {
                            let (from, to) = (self.part(v.ty, f.ty), self.part(ty, f.ty));
                            let part = self.field(at, v, &f.name, from);
                            ops.push(self.converted(at, part, to)?.t);
                        }
                        let names = fields.iter().map(|f| self.pool.str(&f.name));
                        let names = names.collect::<Vec<_>>();
                        Ok(self.make(at, ty, false, MakeKind::Struct, ops, |b, m| {
                            m.typ = Some(b.type_sym(*a));
                            m.names = List::from(names);
                        }))
                    }
                    _ => gap("a value of a host type made again"),
                }
            }
            (Type::Named(..), Type::Named(..)) => gap(format!("a declared conversion of {} to {}", crate::valtype::spelled(self.tables, v.ty, true), crate::valtype::spelled(self.tables, ty, true))),
            _ => gap(format!("a conversion at {}:{} {} of {} to {}", at.line, at.col, self.frames.len(), crate::valtype::spelled(self.tables, v.ty, true), crate::valtype::spelled(self.tables, ty, true))),
        }
    }

    /// A collection of `a`s as one of `b`s.
    fn mapped(
        &mut self,
        at: Point,
        v: Val,
        (over, to): (IterDomain, IterOp),
        a: Ty,
        b: Ty,
        ty: Ty,
    ) -> Result<Val> {
        let f = self.adapter(at, a, b)?;
        let (from, into) = (Type::Seq(a), Type::Seq(b));
        let (from, into) = (self.tables.ty(from), self.tables.ty(into));
        let seq = self.iter(at, IterOp::View, over, vec![v.t], from);
        let seq = self.iter(at, IterOp::Map, IterDomain::Seq, vec![seq.t, f], into);
        Ok(self.iter(at, to, IterDomain::Seq, vec![seq.t], ty))
    }

    /// Answers `x`, whichever variant it is, as one of `want`.
    fn rebuilt_variants(&mut self, at: Point, x: Val, want: Ty) -> Result<()> {
        let Type::Named(id, _) = &*self.tables.kind(want) else {
            return gap("the variants of no enum");
        };
        let decl = self.tables.decl(*id);
        let Shape::Enum(variants) = &decl.shape else {
            return gap("the variants of no enum");
        };
        for (i, variant) in variants.iter().enumerate() {
            let of = self.variant_of(*id, &variant.name)?;
            let mut next = None;
            if i + 1 < variants.len() {
                let test = self.variant_test(at, x, &of)?;
                let arm = self.block(at, format!("widen.{}", variant.name));
                let other = self.block(at, "widen.next");
                self.branch(at, test, arm, other);
                self.enter(arm);
                next = Some(other);
            }
            let made = self.rebuilt_variant(at, x, want, *id, &of, &variant.payload)?;
            self.give_back(at, Some(made.t), Ctl::None);
            if let Some(next) = next {
                self.enter(next);
            }
        }
        Ok(())
    }

    fn rebuilt_variant(
        &mut self,
        at: Point,
        x: Val,
        want: Ty,
        id: TypeId,
        of: &VariantOf,
        payload: &Payload,
    ) -> Result<Val> {
        let Payload::Fields(fields) = payload else {
            let (Payload::Value { ty, .. } | Payload::Embedded(ty)) = payload else {
                return Ok(self.variant_make(at, want, id, of.name(), Vec::new()));
            };
            let (from, to) = (self.part(x.ty, *ty), self.part(want, *ty));
            let part = self.payload_value(at, x, of, None, from);
            if matches!(payload, Payload::Embedded(_)) {
                return self.embed(at, part, want, of.clone());
            }
            let made = self.converted(at, part, to)?;
            return Ok(self.variant_make(at, want, id, of.name(), vec![made]));
        };
        let mut args = Vec::new();
        for (i, f) in fields.iter().enumerate() {
            let (from, to) = (self.part(x.ty, f.ty), self.part(want, f.ty));
            let part = self.payload_value(at, x, of, Some((i, &f.name)), from);
            args.push(self.converted(at, part, to)?);
        }
        let names = fields.iter().map(|f| self.pool.str(&f.name));
        let names = names.collect::<Vec<_>>();
        let ops = args.iter().map(|a| a.t).collect();
        Ok(self.make(at, want, true, MakeKind::Variant, ops, |b, m| {
            m.typ = Some(b.type_sym(id));
            m.text = b.pool.str(of.name());
            m.names = List::from(names);
        }))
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
        let v = match self.def(v.t) {
            Def::None | Def::Held | Def::Pure => v,
            _ => self.copy(at, v),
        };
        Ok(self.embed_make(at, ty, &of, v))
    }
}

/// Whether some variant is a value of another type itself.
fn embeds(variants: &[crate::input::Variant]) -> bool {
    variants
        .iter()
        .any(|v| matches!(v.payload, Payload::Embedded(_)))
}
