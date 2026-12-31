//! What answers a use of an interface once the types are known.
//!
//! A body asks when it ends. What lowers a body asks again for each instance
//! of a generic one, where the types that were its parameters are whole
//! ([`Program::answer`]). Both ask [`Infer::reached`].

use crate::arena::{DeclId, ImplId, ParamId, TypeId};
use crate::elaborate::{Reach, Through};
use crate::infer::{Infer, Mode};
use crate::known::Item;
use crate::program::{DeclKind, ImplOrigin, Meaning, Program, Shape};
use crate::types::TypeKind;

/// What a call of an interface's function runs for one type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    Function {
        /// The impl that answers.
        by: ImplId,
        /// Its function, or the interface's own, whose default it has.
        decl: DeclId,
        /// What the type parameters around `decl` are: the impl's, or for a
        /// default the interface's and its `self`. Those of the function
        /// itself are the call's.
        instance: Vec<(ParamId, TypeId)>,
    },
    /// The function of whatever the value holds.
    Held,
    /// Nothing declares it: it follows from the type's shape.
    Structure,
}

/// Which of two impls of one interface for one type stands: a written one
/// before a derived one, and either before the `Debug` every opaque type has.
fn precedence(origin: ImplOrigin) -> u8 {
    match origin {
        ImplOrigin::Derive => 1,
        ImplOrigin::NameOnlyDebug => 2,
        _ => 0,
    }
}

impl Program {
    /// What runs when `member`, a function of an interface, is called for a
    /// value of `ty`. `args` are the interface's arguments, or its first
    /// ones, and may have a subtype's base for the subtype. No type may hold
    /// a parameter. None when the type has no impl, one whose bounds it does
    /// not meet, or two that differ in the subtype.
    pub fn answer(&mut self, member: DeclId, args: &[TypeId], ty: TypeId) -> Option<Runs> {
        self.answer_exactly(member, args, ty).or_else(|| {
            let args = self.unerased(member, args, ty)?;
            self.answer_exactly(member, &args, ty)
        })
    }

    /// The arguments that the one impl for `ty` has of the interface of
    /// `member` which are `args` once each subtype is its base.
    fn unerased(&mut self, member: DeclId, args: &[TypeId], ty: TypeId) -> Option<Vec<TypeId>> {
        let interface = self.decls[member].parent?;
        let receiver = self.subtype_base(ty);
        let args: Vec<_> = args.iter().map(|&x| self.erased(x)).collect();
        let mut infer = Infer::default();
        let mut found = Vec::new();
        for mut impl_ in infer.candidates(self, interface, receiver) {
            let Some(own) = impl_.args.iter().copied().collect::<Option<Vec<_>>>() else {
                continue;
            };
            impl_.args = own.iter().map(|&x| Some(self.erased(x))).collect();
            let taken = infer.take_answer(self, Mode::Same, &impl_, &args);
            if taken.is_ok() {
                let own = own.iter().take(args.len());
                found.push(own.map(|&x| infer.resolved(self, x)).collect());
            }
        }
        // Of two, the base does not say which.
        found.pop().filter(|_| found.is_empty())
    }

    fn answer_exactly(&mut self, member: DeclId, args: &[TypeId], ty: TypeId) -> Option<Runs> {
        let interface = self.decls[member].parent?;
        let of = self.type_decl(interface)?;
        let Shape::Interface { self_param, .. } = of.shape else {
            return None;
        };
        let params = of.params.clone();
        let mut infer = Infer::default();
        let mut all = args.to_vec();
        while all.len() < params.len() {
            all.push(infer.hole(self));
        }
        let through = Through {
            interface,
            receiver: ty,
            args: all,
            reach: None,
        };
        let by = match infer.reached(self, &through)? {
            Reach::Impl(by) => by,
            Reach::Held => return Some(Runs::Held),
            Reach::Structure => return Some(Runs::Structure),
            Reach::Instance => return None,
        };
        let receiver = self.subtype_base(ty);
        let mut found = infer.candidates(self, interface, receiver);
        found.retain(|x| x.by == by);
        let found = found.pop()?;
        infer
            .take_answer(self, Mode::Same, &found, &through.args)
            .ok()?;
        if !found.vars.iter().all(|&x| infer.meets_bounds(self, x)) {
            return None;
        }
        let decl = self.runs(by, member);
        let of: Vec<(ParamId, TypeId)> = match decl == member {
            true => {
                let own = std::iter::once((self_param, receiver));
                own.chain(params.into_iter().zip(through.args)).collect()
            }
            false => {
                let params = self.head(by)?.params.clone();
                params.into_iter().zip(found.vars).collect()
            }
        };
        let instance = of.into_iter().map(|(x, ty)| (x, infer.resolved(self, ty)));
        let instance = instance.collect();
        Some(Runs::Function { by, decl, instance })
    }

    /// Whether the arguments of the interface are a part of what names the
    /// impl `id`. Two impls of one interface for one type differ in them. The
    /// impl writes them, or the interface is one of the program's own.
    pub fn is_apart(&self, id: ImplId) -> bool {
        let Some(interface) = self.impls[id].interface else {
            return false;
        };
        let of_std = self.files[self.decls[interface].file]
            .module
            .starts_with("std/");
        let head = self.head(id).filter(|x| !x.args.is_empty());
        head.is_some_and(|x| x.written || !of_std)
    }

    /// The type parameters of the function `decl`, without those of what
    /// holds it, that it reads values of from JSON or from texts. A subtype
    /// given for one is read with its rules.
    pub fn reads(&self, decl: DeclId) -> Vec<ParamId> {
        let own = match self.meaning(decl) {
            Meaning::Function(of) => {
                let around = self.decls[decl].holder.and_then(|x| self.head(x));
                let around = around.map_or(&[][..], |x| &x.params);
                let own = of.params.iter().filter(|x| !around.contains(x));
                own.copied().collect()
            }
            Meaning::Member(of) => of.type_params.clone(),
            _ => Vec::new(),
        };
        let reader = |bound: &TypeId| {
            let interface = self.as_interface(*bound).and_then(|x| self.known.item(x.0));
            matches!(interface, Some(Item::FromJson | Item::ParseFields))
        };
        let mut own = own;
        own.retain(|&x| self.bounds_on(Some(decl), x).iter().any(reader));
        own
    }

    /// What `param` is bounded by in a call of `decl`: its own bounds, and
    /// then those of the function's `where`.
    pub fn bounds_on(&self, decl: Option<DeclId>, param: ParamId) -> Vec<TypeId> {
        let wheres = match decl.map(|x| self.meaning(x)) {
            Some(Meaning::Function(x)) => {
                let f = self.types.as_func(x.ty);
                f.map_or(&[][..], |x| &x.wheres)
            }
            Some(Meaning::Member(x)) => &x.wheres,
            _ => &[],
        };
        let mut bounds = self.types.params[param].bounds.clone();
        for (_, more) in wheres.iter().filter(|x| x.0 == param) {
            for bound in more {
                if !bounds.contains(bound) {
                    bounds.push(*bound);
                }
            }
        }
        bounds
    }
}

impl Infer {
    /// What answers `of`, where `of.reach` is an impl that the use chose.
    pub(crate) fn reached(&mut self, program: &mut Program, of: &Through) -> Option<Reach> {
        let receiver = self.resolved(program, of.receiver);
        let receiver = program.subtype_base(receiver);
        let is_interface = |x: DeclId| program.decls[x].kind == DeclKind::Interface;
        let named = program.types.as_named(receiver).map(|x| x.0);
        let declared = named.filter(|&x| !is_interface(x));
        if declared.is_some() && program.types.has_params(receiver) {
            return Some(Reach::Instance);
        }
        let block = match of.reach {
            Some(Reach::Impl(block)) => Some(block),
            _ => self.block_for(program, of, receiver),
        };
        let item = program.known.item(of.interface);
        if let Some(block) = block {
            return Some(match program.derives_by_shape(block) {
                true => Reach::Structure,
                false => Reach::Impl(block),
            });
        }
        let by_shape = (item != Some(Item::BitwiseNot)).then_some(Reach::Structure);
        match program.types.kind(receiver) {
            TypeKind::Param(_) => return Some(Reach::Instance),
            TypeKind::Conjunction(_) => return Some(Reach::Held),
            TypeKind::Named(..) if declared.is_none() => return Some(Reach::Held),
            TypeKind::Named(..) => {}
            TypeKind::Tuple(_) | TypeKind::Record(_) | TypeKind::Func(_) => return by_shape,
            _ => return None,
        }
        let declared = declared?;
        let which = program.known.item(declared);
        if matches!(which, Some(Item::List | Item::Map)) {
            return by_shape;
        }
        if program.answers.contains_key(&(declared, of.interface)) {
            return None;
        }
        let shape = program.type_decl(declared).map(|x| &x.shape);
        let is_struct = matches!(shape, Some(Shape::Struct { .. }));
        match item {
            Some(Item::Equatable | Item::Hashable | Item::Debug) => by_shape,
            Some(Item::Struct) if is_struct => by_shape,
            _ => None,
        }
    }

    /// The one impl of `of`'s interface for `receiver`, or among several the
    /// one with its arguments.
    pub(crate) fn block_for(
        &mut self,
        program: &mut Program,
        of: &Through,
        receiver: TypeId,
    ) -> Option<ImplId> {
        let mut found = self.candidates(program, of.interface, receiver);
        let rank = |id: ImplId| precedence(program.impls[id].origin);
        let best = found.iter().map(|x| rank(x.by)).min()?;
        found.retain(|x| rank(x.by) == best);
        if let [only] = &found[..] {
            return Some(only.by);
        }
        found.retain(|x| {
            let before = self.snapshot();
            let same = self.take_answer(program, Mode::Same, x, &of.args).is_ok();
            self.rollback(before);
            same
        });
        if let [only] = &found[..] {
            return Some(only.by);
        }
        // An enum and what it embeds are told apart here.
        let mut whole = |x: TypeId| self.resolved(program, x);
        let args: Vec<_> = of.args.iter().map(|&x| Some(whole(x))).collect();
        found.retain(|x| x.args.iter().map(|x| x.map(&mut whole)).eq(args.clone()));
        match &found[..] {
            [only] => Some(only.by),
            _ => None,
        }
    }
}
