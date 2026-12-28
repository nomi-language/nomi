//! What a use of an interface asks of a type.
//!
//! A call through an interface, an order, an interpolation, a type parameter
//! with a bound and a `derive` each ask one question of a type: whether it
//! implements an interface. [`Checker::lacks`] answers it with every type
//! that does not, which is one the type is made of when its impl asks for the
//! interface of its arguments. A body asks when its types are whole, of the
//! steps it noted ([`crate::elaborate`]), so that a use that nothing answers
//! has a record and an error from one place.
//!
//! A type that lacks an impl is reported once for the program, where it is
//! first asked for.

use nomi_syntax::ast::{self, Head, NodeId};
use nomi_syntax::shape::{cast, walk, Field, Shape as Syntax};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::diagnostic::{Diagnostic, Problem};
use crate::elaborate::{Call, Step};
use crate::infer::Mode;
use crate::known::Item;
use crate::lack::{Asks, Lack};
use crate::program::{ImplOrigin, Meaning, Shape};
use crate::types::TypeKind;

use super::syntax::starts_at;
use super::Checker;

/// A type asked for an interface it does not implement.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Lacking {
    ty: TypeId,
    interface: DeclId,
}

/// Where a use of an interface is written, and how.
struct Site {
    pos: Pos,
    /// Where the function or the value it is of starts.
    start: Pos,
    end: Pos,
    /// The function or the operator, as written.
    by: Box<str>,
    /// Whether it is an `in`.
    tests: bool,
}

impl<'a> Checker<'_, 'a> {
    /// Reports what `step`, about the node `at`, asks of types that do not
    /// have it.
    pub(super) fn owed(&mut self, at: NodeId, step: &Step) {
        match step {
            Step::Call(x) => {
                // A function that a `derive` makes has the bounds it asks of
                // the type's arguments, and no text that writes them.
                let holder = x.decl.and_then(|x| self.program().decls[x].holder);
                let of = holder.map(|x| self.program().impls[x].origin);
                let met = of == Some(ImplOrigin::Derive) || self.bounds_of(at, x);
                if let (Some(of), true) = (&x.through, met) {
                    self.answered(at, of.receiver, of.interface, Asks::Call);
                }
            }
            Step::Reference(x) => {
                self.bounds_of(at, x);
            }
            Step::Shown(x) => {
                if let Some(display) = self.known(Item::Display) {
                    self.answered(at, x.ty, display, |_| Asks::Interpolation);
                }
            }
            Step::Operator(x) => match self.program().known.item(x.interface) {
                Some(Item::Comparable) => {
                    let asks = |op| Asks::Operator {
                        verb: "ordering",
                        op,
                    };
                    self.answered(at, x.receiver, x.interface, asks);
                }
                Some(Item::Equatable) => {
                    let part = self.program().without_equality(x.receiver, true);
                    let site = part.and_then(|part| Some((part, self.site(at)?)));
                    if let Some((part, site)) = site {
                        let (op, ty) = (site.by, x.receiver);
                        self.lack(site.pos, site.end, Lack::Compared { op, ty, part });
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Reports `ty` when it does not implement `interface`, which the use at
    /// `at` asks of it.
    fn answered(
        &mut self,
        at: NodeId,
        ty: TypeId,
        interface: DeclId,
        asks: impl Fn(Box<str>) -> Asks,
    ) {
        let item = self.program().known.item(interface);
        if matches!(item, Some(Item::Struct | Item::DistinctInterface)) {
            return;
        }
        let found = self.lacking(ty, interface);
        if found.is_empty() {
            return;
        }
        let Some(site) = self.site(at) else {
            return;
        };
        let asks = match site.tests {
            true => Asks::Membership,
            false => asks(site.by),
        };
        for of in found {
            let whole = of.ty == ty;
            if whole && site.tests {
                continue;
            }
            let lack = match &asks {
                Asks::Call(by) if whole && !self.is_unwritten(of) => {
                    match self.made_base(of, format!("`{by}`")) {
                        Some(lack) => lack,
                        None => Lack::Receiver {
                            ty,
                            interface,
                            by: by.clone(),
                        },
                    }
                }
                asks => self.lack_of(of, asks, whole),
            };
            self.lack(site.pos, site.end, lack);
        }
    }

    /// Whether `of` is a declared type with no impl of the interface at all,
    /// for which one can be written.
    fn is_unwritten(&mut self, of: Lacking) -> bool {
        let Some((decl, _)) = self.named(of.ty) else {
            return false;
        };
        let program = self.program();
        !program.is_subtype(of.ty) && !program.answers.contains_key(&(decl, of.interface))
    }

    fn made_base(&mut self, of: Lacking, by: String) -> Option<Lack> {
        let program = self.program();
        if !program.is_subtype(of.ty) {
            return None;
        }
        let maker = program.maker_of(of.interface)?;
        Some(Lack::MakesBase {
            ty: of.ty,
            base: program.subtype_base(of.ty),
            interface: of.interface,
            maker: program.decls[maker].name,
            by: by.into(),
        })
    }

    /// What is said of `of`, which `asks` for itself, or for the whole type
    /// that it is a part of.
    fn lack_of(&mut self, of: Lacking, asks: &Asks, whole: bool) -> Lack {
        let ty = of.ty;
        let derives = matches!(asks, Asks::Derive { .. });
        let shapeless = matches!(self.kind(ty), TypeKind::Func(_) | TypeKind::Record(_));
        let item = self.program().known.item(of.interface);
        match item {
            Some(Item::Display) if matches!(self.kind(ty), TypeKind::Func(_)) => {
                let asks = derives.then(|| asks.clone());
                Lack::Function { ty, asks }
            }
            Some(Item::Comparable) if shapeless => {
                let shown = derives || whole && matches!(asks, Asks::Operator { .. });
                let asks = shown.then(|| asks.clone());
                Lack::Order { ty, asks }
            }
            _ => Lack::Impl {
                interface: of.interface,
                ty,
                asks: asks.clone(),
            },
        }
    }

    /// Whether each type parameter of `call` is of a type with what its
    /// bounds ask for. Reports the ones that are not.
    fn bounds_of(&mut self, at: NodeId, call: &Call) -> bool {
        let mut met = true;
        let own = call.through.as_ref().and_then(|x| {
            let of = self.declared.program.type_decl(x.interface)?;
            match of.shape {
                Shape::Interface { self_param, .. } => Some(self_param),
                _ => None,
            }
        });
        let (params, types): (Vec<ParamId>, Vec<TypeId>) = call.instance.iter().copied().unzip();
        for &(param, ty) in &call.instance {
            let of_self = match own == Some(param) {
                true => self.program().types.params[param].bounds.len(),
                false => 0,
            };
            for bound in self.bounds_on(call, param).split_off(of_self) {
                let asked = self.program().types.substitute(bound, &params, &types);
                met &= self.bound(at, param, ty, (bound, asked));
            }
        }
        met
    }

    /// What `param` is bounded by where `call` calls its function: its own
    /// bounds, and then those of the function's `where`.
    pub(super) fn bounds_on(&mut self, call: &Call, param: ParamId) -> Vec<TypeId> {
        let program = &*self.declared.program;
        let wheres = match call.decl.map(|x| program.meaning(x)) {
            Some(Meaning::Function(x)) => {
                let f = program.types.as_func(x.ty);
                f.map_or(&[][..], |x| &x.wheres)
            }
            Some(Meaning::Member(x)) => &x.wheres,
            _ => &[],
        };
        let mut bounds = program.types.params[param].bounds.clone();
        for (_, more) in wheres.iter().filter(|x| x.0 == param) {
            for bound in more {
                if !bounds.contains(bound) {
                    bounds.push(*bound);
                }
            }
        }
        bounds
    }

    /// Whether `ty` implements `asked`, an interface with its arguments.
    pub(super) fn meets(&mut self, ty: TypeId, asked: TypeId) -> bool {
        let Some((interface, args)) = self.program().as_interface(asked) else {
            return true;
        };
        if !self.lacking(ty, interface).is_empty() {
            return false;
        }
        let known = !args.is_empty() && self.concrete(Some(ty)) && self.concrete(Some(asked));
        !known || self.would(Mode::Assign, asked, ty)
    }

    /// Whether `ty`, which `param` is, is what `bound` asks for, which is
    /// `asked` about this use. Reports it when it is not.
    fn bound(
        &mut self,
        at: NodeId,
        param: ParamId,
        ty: TypeId,
        (bound, asked): (TypeId, TypeId),
    ) -> bool {
        let Some((interface, _)) = self.program().as_interface(asked) else {
            return true;
        };
        if self.meets(ty, asked) {
            return true;
        }
        let found = self.lacking(ty, interface);
        let base = self.base(ty);
        // The impl's own bounds ask a part for more than it has.
        let of_parts = matches!(self.kind(base), TypeKind::Named(..))
            && found.iter().all(|x| x.ty != ty && x.ty != base);
        let Some(site) = self.site(at) else {
            return false;
        };
        if of_parts && !found.is_empty() {
            for of in found {
                let lack = self.lack_of(of, &Asks::Bound, false);
                self.lack(site.start, site.end, lack);
            }
            return false;
        }
        let name = self.program().types.params[param].name;
        let made = found.first().filter(|x| x.ty == ty).copied();
        let made = made.and_then(|x| {
            let program = &*self.declared.program;
            let by = format!("`where {}: {}`", program.text(name), program.display(bound));
            self.made_base(x, by)
        });
        let lack = made.unwrap_or(Lack::Bound {
            ty,
            param: name,
            bound,
            asked,
        });
        self.lack(site.start, site.end, lack);
        false
    }

    /// Every type that keeps `ty` from implementing `interface`: itself, or
    /// one it is made of. One that holds a part whose type was refused is
    /// said nothing of.
    fn lacking(&mut self, ty: TypeId, interface: DeclId) -> Vec<Lacking> {
        let mut found = Vec::new();
        self.lacks(ty, interface, &mut Vec::new(), &mut found);
        found.retain(|x| !self.declared.program.holds_unknown(x.ty));
        found
    }

    /// Adds each type that keeps `ty` from implementing `interface`: itself,
    /// or one it is made of.
    fn lacks(
        &mut self,
        ty: TypeId,
        interface: DeclId,
        trying: &mut Vec<Lacking>,
        out: &mut Vec<Lacking>,
    ) {
        let ty = self.resolved(ty);
        let this = Lacking { ty, interface };
        let item = self.program().known.item(interface);
        if trying.contains(&this) || out.contains(&this) || item == Some(Item::Debug) {
            return;
        }
        trying.push(this);
        let unlike = match item {
            Some(Item::Equatable) => self.program().without_equality(ty, false),
            Some(Item::Hashable) => self.program().without_hash(ty, false),
            _ => None,
        };
        if unlike.is_some() {
            return out.push(this);
        }
        match self.kind(ty) {
            // What a type parameter or an interface's value holds has its own
            // impl of what it is bounded by.
            TypeKind::Var(_)
            | TypeKind::Unknown
            | TypeKind::Param(_)
            | TypeKind::Conjunction(_)
            | TypeKind::Partial(_) => return,
            _ => {}
        }
        if self.program().as_interface(ty).is_some() {
            return;
        }
        if self.program().is_subtype(ty) {
            let base = self.base(ty);
            if self.program().lacks_impl(ty, interface) && self.implements(base, interface) {
                return out.push(this);
            }
            return self.lacks(base, interface, trying, out);
        }
        match item {
            Some(Item::Struct) if self.program().has_fields(ty) => return,
            Some(Item::DistinctInterface) if self.program().inner_of(ty).is_some() => return,
            Some(Item::Struct | Item::DistinctInterface) => return out.push(this),
            _ => {}
        }
        let Some((decl, args)) = self.named(ty) else {
            match self.program().asks_of_parts(ty, interface) {
                Some(parts) => {
                    for (part, need) in parts {
                        self.lacks(part, need, trying, out);
                    }
                }
                None => out.push(this),
            }
            return;
        };
        if !self.program().answers.contains_key(&(decl, interface)) {
            let met = match item {
                Some(Item::Equatable) => self.program().without_equality(ty, true).is_none(),
                Some(Item::Hashable) => self.program().without_hash(ty, true).is_none(),
                _ => false,
            };
            if !met {
                out.push(this);
            }
            return;
        }
        let infer = &mut self.body.infer;
        let found = infer.candidates(self.declared.program, interface, ty);
        let [only] = &found[..] else {
            if found.is_empty() {
                out.push(this);
            }
            return;
        };
        let by_parts = self.program().answers_by_parts(only.by);
        let before = self.body.infer.snapshot();
        self.unify(Mode::Same, only.receiver, ty);
        let mut asked = Vec::new();
        let params = self.program().head(only.by).map(|x| x.params.clone());
        for (param, &var) in params.unwrap_or_default().into_iter().zip(&only.vars) {
            let part = self.resolved(var);
            for bound in self.program().types.params[param].bounds.clone() {
                let bound = self.program().as_interface(bound);
                asked.extend(bound.map(|x| (part, x.0)));
            }
        }
        self.body.infer.rollback(before);
        // No impl of a `Regex` or a `Route` reads its argument.
        let phantom = matches!(
            self.program().known.item(decl),
            Some(Item::Regex | Item::Route)
        );
        let shared = matches!(
            item,
            Some(Item::Equatable | Item::Hashable | Item::Comparable | Item::Display)
        );
        if by_parts && shared && !phantom {
            asked.extend(args.into_iter().map(|x| (x, interface)));
        }
        // Only std's own `where` reads a subtype at its base.
        let std = {
            let file = self.program().impls[only.by].file;
            self.program().files[file].module.starts_with("std/")
        };
        for (part, need) in asked {
            let made = |c: &mut Self| c.program().maker_of(need).is_some();
            if !std && self.program().is_subtype(part) && made(self) {
                return out.push(this);
            }
            self.lacks(part, need, trying, out);
        }
    }

    /// Demands of each part of a type what its `derive` in `files` needs.
    pub(super) fn derived_parts(&mut self, files: &[FileId]) {
        for id in self.program().impls.ids().collect::<Vec<_>>() {
            let of = self.program().impls[id].clone();
            if of.origin != ImplOrigin::Derive || !files.contains(&of.file) {
                continue;
            }
            let (Some(interface), Some(decl)) = (of.interface, of.receiver) else {
                continue;
            };
            let Some(receiver) = self.program().head(id).map(|x| x.receiver) else {
                continue;
            };
            if self.program().known.is(interface, Item::Variants) {
                continue;
            }
            let own = self.program().decls[decl].file == of.file;
            self.body.env.file = of.file;
            for part in self.program().parts_of(receiver) {
                let found = self.lacking(part.ty, interface);
                let asks = Asks::Derive {
                    interface: self.program().decls[interface].name,
                    ty: self.program().decls[decl].name,
                    part: part.name.into(),
                };
                for of in found {
                    let lack = self.lack_of(of, &asks, of.ty == part.ty);
                    let pos = if own {
                        part.pos
                    } else {
                        self.program().impls[id].pos
                    };
                    self.lack(pos, Pos::default(), lack);
                }
            }
        }
    }

    /// Reports `lack`, or keeps it for the end when it is of an impl, which
    /// is reported once.
    pub(super) fn lack(&mut self, pos: Pos, end: Pos, lack: Lack) {
        let file = self.file();
        let kept = match &lack {
            &Lack::Impl { ty, interface, .. } => self.is_unwritten(Lacking { ty, interface }),
            _ => false,
        };
        let found = Diagnostic {
            file,
            pos,
            end,
            problem: Problem::Lack(lack),
            fix: None,
        };
        match kept {
            true => self.unmet.push(found),
            false => self.program().diagnostics.push(found),
        }
    }

    /// Reports each type that lacks an impl where it is first asked for.
    pub(super) fn missing(&mut self) {
        let mut found = std::mem::take(&mut self.unmet);
        let program = &*self.declared.program;
        let key = |x: &Diagnostic| match &x.problem {
            Problem::Lack(Lack::Impl { interface, ty, .. }) => {
                let decl = program.types.as_named(*ty).map(|x| x.0);
                let name = |x: DeclId| program.text(program.decls[x].name).to_string();
                Some((name(*interface), decl.map(name), *interface, decl))
            }
            _ => None,
        };
        let place = |x: &Diagnostic| (x.file, x.pos.line, x.pos.col);
        found.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| place(a).cmp(&place(b))));
        found.dedup_by(|b, a| key(a) == key(b));
        self.program().diagnostics.extend(found);
    }

    /// The node `at` of this file.
    pub(super) fn syntax_of(&self, at: NodeId) -> Option<(&'a Head, &'a dyn Syntax)> {
        let sources = self.declared.sources;
        let mut found = None;
        walk(sources[self.file()].tree.view(), &mut |head, shape| {
            if let Some(head) = head.filter(|x| x.id == at) {
                found = Some((head, shape));
            }
            found.is_none()
        });
        found
    }

    /// The use of an interface that the node `at` of this file is.
    fn site(&mut self, at: NodeId) -> Option<Site> {
        let (head, shape) = self.syntax_of(at)?;
        let mut site = Site {
            pos: head.pos,
            start: head.pos,
            end: head.span.end,
            by: "".into(),
            tests: false,
        };
        if let Some(x) = cast::<ast::Call>(shape) {
            site.start = starts_at(&x.func);
            site.by = self.written(&x.func);
        } else if let Some(x) = cast::<ast::Binary>(shape) {
            site.start = starts_at(&x.left);
            site.by = x.op.0.into();
            if x.op.0 == "in" {
                site.pos = x.right.head.pos;
                site.tests = true;
            }
        } else if let Some(x) = cast::<ast::FieldAccess>(shape) {
            site.start = starts_at(&x.object);
        }
        Some(site)
    }
}
