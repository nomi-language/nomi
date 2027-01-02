//! Calls that build a value: `Point({x: 1})`, `Meters(2)`, `Shape.Circle(r)`.
//!
//! A constructor is called as any function is ([`super::call`]). What is here
//! is only its own: how its arguments may be written, and who may call it.

use super::unfit::Place;
use nomi_syntax::ast::{NodeKind, StructLit, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::Problem;
use crate::misfit::Misfit;
use crate::names::Name;
use crate::program::{DeclKind, Shape};
use crate::refusal::{Over, Refusal};
use crate::types::TypeKind;
use crate::unproven::Unproven;

use super::call::{Arg, Callee};
use super::pattern::FieldType;
use super::select::site_of;
use super::solve::Opening;
use super::syntax::{argument, starts_at};
use super::{Checker, Ty};
use crate::source::Extent;

/// What comes of a call that builds a value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Building {
    Can,
    /// It is an error, which has been reported.
    Refused,
    /// The value may not be built here, or what it would hold was refused, so
    /// nothing more can be said of the call.
    Unknown,
}

impl<'a> Checker<'_, 'a> {
    /// Whether `callee` can build what it names from `args`, which are checked
    /// when it cannot. A type over a tuple is made to take its elements.
    pub(super) fn may_build(&mut self, callee: &mut Callee<'a>, args: &[Arg<'a>]) -> Building {
        let (Some(decl), Some(func)) = (callee.decl, callee.func) else {
            return Building::Can;
        };
        let site = site_of(func);
        let piped = args.first().is_some_and(|x| x.piped);
        let variant = self.variant(decl);
        let mut label: Box<str> = self.text(self.name_of(decl)).into();
        let mut of = Some(decl);
        if let Some(variant) = &variant {
            let owner = self.program().decls[decl].parent;
            let owner = owner.map_or("", |x| self.text(self.name_of(x)));
            let full: Box<str> = format!("{owner}.{label}").into();
            if variant.data.is_none() && variant.fields.is_empty() {
                if variant.kind != VariantKind::Bare {
                    self.arguments(args);
                    return Building::Unknown;
                }
                let label = match &func.kind {
                    NodeKind::DotVariant(_) => format!(".{label}").into(),
                    NodeKind::FieldAccess(_) => full,
                    _ => label,
                };
                return self.refuse_call(func, args, Refusal::NoData { label });
            }
            label = full;
            of = match variant.embedded {
                Some(embedded) => self.named(embedded).map(|x| x.0),
                None => None,
            };
        } else if matches!(func.kind, NodeKind::FieldAccess(_)) {
            label = self.written(func);
        }
        let shape = of.and_then(|x| self.program().type_decl(x));
        let shape = shape.map(|x| x.shape.clone());
        let fields = variant.as_ref().is_some_and(|x| !x.fields.is_empty());
        let record = fields || matches!(shape, Some(Shape::Struct { .. }));
        let over = matches!(shape, Some(Shape::Distinct { .. } | Shape::Subtype { .. }));
        let named = args.iter().any(|x| x.name().is_some());
        if let (None, Some(whole)) = (&variant, of) {
            if self.opaque_outside(whole).is_some() {
                // What is piped is read before the stage.
                let (piped, given) = args.split_at(args.iter().take_while(|x| x.piped).count());
                self.arguments(piped);
                self.refuse_opaque(site, whole);
                self.arguments(given);
                return Building::Unknown;
            }
        }
        let empty = matches!(shape, Some(Shape::Distinct { inner: None, .. }));
        if empty || callee.ty.params.is_empty() {
            let variant = variant.is_some();
            return self.refuse_call(site, args, Refusal::OneValue { label, variant });
        }
        // The count of a struct-shaped variant comes first.
        if named && !(record && variant.is_some()) {
            let help = match over {
                true => "a distinct type's constructor takes the value it wraps by position; pass \
                         it without a name"
                    .to_string(),
                false if record => format!(
                    "a struct's call form takes one record with the fields in it; write \
                     {label}({{...}}) or {label}{{...}}"
                ),
                false => "a variant's payload is positional and has no name; pass it by position"
                    .to_string(),
            };
            for arg in args {
                if let (Some(name), pos) = (arg.name(), arg.node.head.pos) {
                    let name = self.intern(name);
                    let help = Some(help.clone());
                    self.problem_helped(pos, Problem::NoParameter { name }, help, None);
                }
            }
            for arg in args {
                self.expr(argument(arg.node));
            }
            return match variant {
                Some(_) => Building::Unknown,
                None => Building::Refused,
            };
        }
        if piped && args.len() > 1 && (record || over) {
            let more = args.len() - 1;
            let record = record && variant.is_none();
            // The first argument is marked where the piped value is a record.
            let site = match args.get(1).filter(|_| record) {
                Some(first) => first.node.head.pos,
                None => site,
            };
            let refusal = Refusal::Piped {
                label,
                more,
                record,
            };
            return self.refuse_call(site, args, refusal);
        }
        if record && (named || args.len() != 1) {
            let refusal = match of.filter(|_| variant.is_none()) {
                Some(of) => {
                    let (whole, got) = (self.name_of(of), args.len());
                    let at = args
                        .get(1)
                        .map_or(func.head.pos.into(), |x| Extent::from(x.node));
                    return self.refuse_call(at, args, Refusal::TakesRecord { whole, got });
                }
                None => Refusal::NoPositionalForm { label },
            };
            return self.refuse_call(site, args, refusal);
        }
        let Some(of) = of.filter(|_| over) else {
            self.take_elements(callee, args.len());
            return Building::Can;
        };
        let over = self.over(of);
        // A subtype takes what its parent does, and a `type` over a type one
        // value of that.
        let held = match over.subtype {
            true => self.under_type(callee.ty.params[0]),
            false => self.base(callee.ty.params[0]),
        };
        if let TypeKind::Tuple(items) = self.kind(held).clone() {
            if items.len() >= 2 && args.len() != 1 {
                if self.refuse_opaque_base(func.head.pos, of) {
                    self.arguments(args);
                    return Building::Unknown;
                }
                if args.len() == items.len() {
                    callee.names = vec![None; items.len()];
                    callee.ty.params = items;
                    return Building::Can;
                }
                let refusal = Refusal::Elements {
                    whole: self.name_of(of),
                    over,
                    want: items.len(),
                    got: args.len(),
                };
                let at = args.get(items.len()).map(|x| starts_at(x.node));
                return self.refuse_call(at.unwrap_or(func.head.pos), args, refusal);
            }
        }
        if args.len() != 1 {
            let whole = variant.map(|_| self.name_of(of));
            let got = args.len();
            let site = match whole {
                Some(_) => site,
                None => func.head.pos,
            };
            let refusal = Refusal::TakesOne {
                label,
                whole,
                over,
                got,
            };
            return self.refuse_call(site, args, refusal);
        }
        Building::Can
    }

    /// `Point(1, 2)`, for a variant that holds a tuple.
    fn take_elements(&mut self, callee: &mut Callee<'a>, count: usize) {
        let [only] = callee.ty.params[..] else {
            return;
        };
        let only = self.base(only);
        if let TypeKind::Tuple(items) = self.kind(only).clone() {
            if items.len() >= 2 && count == items.len() {
                callee.names = vec![None; items.len()];
                callee.ty.params = items;
            }
        }
    }

    /// What `ty` is written as, past each type over another.
    fn under_type(&mut self, ty: TypeId) -> TypeId {
        let mut ty = self.base(ty);
        while let Some(inner) = self.inner_of(ty) {
            ty = self.base(inner);
        }
        ty
    }

    pub(super) fn over(&mut self, decl: DeclId) -> Over {
        let shape = self.program().type_decl(decl).map(|x| x.shape.clone());
        let (subtype, types) = match shape {
            Some(Shape::Subtype { parents, .. }) => (true, parents),
            Some(Shape::Distinct { inner, .. }) => (false, inner.into_iter().collect()),
            _ => (false, Vec::new()),
        };
        Over { subtype, types }
    }

    fn refuse_call(
        &mut self,
        at: impl Into<Extent>,
        args: &[Arg<'a>],
        refusal: Refusal,
    ) -> Building {
        self.arguments(args);
        self.problem(at, Problem::Refused(refusal));
        Building::Refused
    }

    /// Checks the arguments of a call that takes none of them. One with a name
    /// is not looked at.
    pub(super) fn arguments(&mut self, args: &[Arg<'a>]) {
        for arg in args {
            if arg.checked.is_none() && arg.name().is_none() {
                self.expr(arg.node);
            }
        }
    }

    /// Reports `variant` named after its enum as a value at `at`, where it is
    /// shaped like a struct and so is no function.
    pub(super) fn refuse_variant_value(&mut self, at: Pos, variant: DeclId) -> bool {
        let Some(of) = self.variant(variant) else {
            return false;
        };
        let shape = of.embedded.and_then(|x| self.shape_of(x));
        if of.kind != VariantKind::Struct && !matches!(shape, Some(Shape::Struct { .. })) {
            return false;
        }
        let owner = self.program().decls[variant].parent;
        let owner = owner.map_or("", |x| self.text(self.name_of(x)));
        let label = format!("{owner}.{}", self.text(self.name_of(variant))).into();
        self.problem(at, Problem::Refused(Refusal::NotAFunction { label }));
        true
    }

    /// Reports `by` named as a function at `at`, where that builds a `whole`
    /// with a rule: a call of it takes only a literal.
    pub(super) fn ruled_function(&mut self, at: Pos, by: DeclId, whole: DeclId) {
        let Some(ty) = self.declared_as(whole) else {
            return;
        };
        let written = self.program().type_decl(whole).map(|x| &x.shape);
        let is_struct = matches!(written, Some(Shape::Struct { .. }));
        if is_struct || !self.program().takes_literals(ty) {
            return;
        }
        let mut label = self.text(self.name_of(by)).to_string();
        if let Some(owner) = self.program().decls[by].parent.filter(|_| by != whole) {
            label = format!("{}.{label}", self.text(self.name_of(owner)));
        }
        let base = self.program().made_of(ty).unwrap_or(ty);
        let base = self.base(base);
        let (label, whole) = (label.into(), ty);
        self.problem(
            at,
            Problem::Unproven(Unproven::Function { label, whole, base }),
        );
    }

    /// Reports a value of `whole` built where its declaration does not let
    /// one be.
    pub(super) fn refuse_opaque(&mut self, at: Pos, whole: DeclId) -> bool {
        self.refuse_opaque_by(at, whole, None)
    }

    /// Reports a literal of the subtype `whole` that builds a value of an
    /// opaque type of another file, which it is a subtype of.
    pub(super) fn refuse_opaque_base(&mut self, at: Pos, whole: DeclId) -> bool {
        let base = self.declared_as(whole).map(|x| self.base(x));
        let Some((base, _)) = base.and_then(|x| self.named(x)) else {
            return false;
        };
        let shape = self.program().type_decl(base).map(|x| &x.shape);
        let written = matches!(shape, Some(Shape::Struct { .. } | Shape::Distinct { .. }));
        // A collection of the standard library is no more than its literal.
        let std = self.program().known.item(base).is_some();
        if !written || std || base == whole {
            return false;
        }
        let Some((base, home)) = self.opaque_outside(base) else {
            return false;
        };
        let help = self.declared_as(whole).and_then(|x| self.opaque_help(x));
        let (whole, by) = (base, None);
        let refusal = Problem::Refused(Refusal::Opaque { whole, home, by });
        self.problem_helped(at, refusal, help, None);
        true
    }

    /// The type that `decl` declares, at its own parameters.
    fn declared_as(&mut self, decl: DeclId) -> Ty {
        let params = self.program().type_decl(decl)?.params.clone();
        let args = self.program().types.params_of(&params);
        Some(self.program().types.named(decl, &args))
    }

    /// What a value of the type `decl` is written as.
    pub(super) fn written_as(&mut self, decl: DeclId) -> Ty {
        self.declared_as(decl).map(|x| self.under_type(x))
    }

    pub(super) fn refuse_opaque_by(&mut self, at: Pos, whole: DeclId, by: Option<Name>) -> bool {
        let Some((whole, home)) = self.opaque_outside(whole) else {
            return false;
        };
        self.problem(at, Problem::Refused(Refusal::Opaque { whole, home, by }));
        true
    }

    /// The name of `whole` and what a message calls its file, when it is an
    /// opaque type of another file. A host type with parameters is one, and its
    /// file is not named.
    pub(super) fn opaque_outside(&mut self, whole: DeclId) -> Option<(Name, Box<str>)> {
        let decl = &self.program().decls[whole];
        let (opaque, home, name) = (decl.opaque, decl.file, decl.name);
        let is_host = decl.kind == DeclKind::HostType;
        let params = self.program().type_decl(whole).map(|x| x.params.len());
        let of_host = is_host && params.is_some_and(|x| x > 0);
        if !(opaque || of_host) || self.declared.sources.are_one(home, self.file()) {
            return None;
        }
        if of_host {
            return Some((name, "its file".into()));
        }
        let module = &self.declared.sources[home].module;
        let home = module.rsplit('/').next().unwrap_or_default();
        Some((name, format!("`{home}.nomi`").into()))
    }

    /// Reports an update at `at` that names `field` of an `of`, where that is
    /// an opaque struct of another file.
    pub(super) fn refuse_opaque_field(&mut self, at: Pos, of: TypeId, field: Name) -> bool {
        let base = self.base(of);
        let inner = self.inner_of(base).map(|x| self.base(x));
        let mut decls = [Some(base), inner].into_iter().flatten();
        let refused = decls.find_map(|x| {
            let decl = self.named(x)?.0;
            self.opaque_outside(decl)
        });
        let Some((whole, home)) = refused else {
            return false;
        };
        let refusal = Refusal::OpaqueField { field, whole, home };
        self.problem(at, Problem::Refused(refusal));
        true
    }

    /// Reports `variant` built where its enum, or the type it embeds, does
    /// not let one be.
    pub(super) fn refuse_opaque_variant(&mut self, at: Pos, variant: DeclId) -> bool {
        let owner = self.program().decls[variant].parent;
        if owner.is_some_and(|x| self.refuse_opaque(at, x)) {
            return true;
        }
        let embedded = self.variant(variant).and_then(|x| x.embedded);
        let embedded = embedded.and_then(|x| self.named(x));
        embedded.is_some_and(|x| self.refuse_opaque(at, x.0))
    }

    /// Holds the record `have`, given at `node`, to the fields of `param`: a
    /// struct, or the record a variant is made of.
    pub(super) fn take_record(
        &mut self,
        opening: &mut Opening,
        callee: &Callee<'a>,
        arg: &Arg<'a>,
        param: TypeId,
        have: TypeId,
        constructor: &str,
    ) -> bool {
        let node = argument(arg.node);
        let have = self.resolved(have);
        let TypeKind::Record(given) = self.kind(have).clone() else {
            return false;
        };
        let Some(mut fields) = self.fields_of(param) else {
            return false;
        };
        let at = node;
        let mut shown: Box<str> = constructor.into();
        let whole = self.base(param);
        if let Some((decl, _)) = self.named(whole) {
            let rule = self.program().type_decl(decl).and_then(|x| x.shape.rule());
            if rule.is_some() {
                let label = shown;
                self.problem(at, Problem::Unproven(Unproven::Record { label, whole }));
                return true;
            }
            let whole = self.name_of(decl);
            shown = self.text(whole).into();
        } else if let Some(variant) = callee.decl.and_then(|x| self.variant(x)) {
            for field in &mut fields {
                let declared = variant.fields.iter().find(|x| x.name == field.name);
                field.has_default = declared.is_some_and(|x| x.has_default);
            }
        }
        // A variant's own fields are marked where a literal writes them, as
        // in the brace form.
        let variant = callee.decl.filter(|x| self.variant(*x).is_some());
        let variant = variant.filter(|_| self.named(whole).is_none());
        let literal = match &node.kind {
            NodeKind::StructLit(x) if variant.is_some() && !arg.piped => Some(x),
            _ => None,
        };
        for &(name, ty) in given.iter() {
            let owner = shown.clone();
            let written = literal.and_then(|x| {
                let mut fields = x.fields.iter();
                fields.find(|x| *x.name == *self.text(name)).map(|x| x.pos)
            });
            let Some(field) = fields.iter().find(|x| x.name == name).copied() else {
                let of = variant.and_then(|x| Some((self.program().decls[x].parent?, x)));
                match written.zip(of) {
                    Some((pos, (owner, variant))) => {
                        let (owner, variant) = (self.name_of(owner), self.name_of(variant));
                        let problem = Problem::NoVariantField {
                            owner,
                            variant,
                            name,
                        };
                        self.problem(pos, problem);
                    }
                    None => self.problem(at, Problem::NoLiteralField { owner, name }),
                }
                continue;
            };
            if !self.meet(opening, field.ty, ty, node) {
                let want = self.asked(opening, field.ty);
                match written {
                    Some(pos) => self.mismatch(Misfit::VariantField(name), pos, want, ty),
                    None => self.mismatch(Misfit::Field { name, owner }, at, want, ty),
                }
            }
        }
        let given: Vec<Name> = given.iter().map(|x| x.0).collect();
        match literal.and(callee.site) {
            Some(site) => self.missing_fields((site, node), &fields, &given, &shown),
            None => self.missing_fields(at, &fields, &given, &shown),
        }
        true
    }

    /// Reports each field with no default that is not `given`.
    pub(super) fn missing_fields(
        &mut self,
        at: impl Into<Place<'a>>,
        fields: &[FieldType],
        given: &[Name],
        owner: &str,
    ) {
        let at: Place<'a> = at.into();
        let mut help = at.node.and_then(|x| self.only_some_fields(x, owner));
        for field in fields {
            if !given.contains(&field.name) && !field.has_default {
                let (name, owner) = (field.name, owner.into());
                let problem = Problem::MissingField { name, owner };
                self.problem_helped(at.at, problem, help.take(), None);
            }
        }
    }

    /// The names of the fields a literal writes.
    pub(super) fn written_fields(&mut self, x: &StructLit) -> Vec<Name> {
        x.fields.iter().map(|x| self.intern(&x.name)).collect()
    }

    /// Whether `ty` is a type that was refused, of which nothing can be said.
    pub(super) fn is_refused(&mut self, ty: TypeId) -> bool {
        let ty = self.base(ty);
        match *self.kind(ty) {
            TypeKind::Unknown => true,
            TypeKind::Named(decl, _) => {
                let of = self.program().type_decl(decl);
                of.is_none_or(|x| matches!(x.shape, Shape::Unknown))
            }
            _ => false,
        }
    }

    /// `ty`, unless it is of a declaration that was refused.
    pub(super) fn if_known(&self, ty: TypeId) -> Ty {
        (*self.kind(ty) != TypeKind::Unknown).then_some(ty)
    }
}
