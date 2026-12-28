//! Calls, and everything written as one.
//!
//! A function, an interface's function, a variant and a type's constructor
//! are each a [`Callee`]: type parameters, parameters and a result. A pipe's
//! value is the first argument. So one rule places the arguments and one
//! solves the type parameters, whatever is called and however.

use nomi_syntax::ast::{Call, Node, NodeKind, TypeExpr};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ParamId, TypeId};
use crate::declare::annotation::Bare;
use crate::diagnostic::Problem;
use crate::infer::Mode;
use crate::known::Item;
use crate::names::Name;
use crate::program::{Meaning, Shape};
use crate::types::{FuncType, TypeKind};

use super::block::ungrouped;
use super::member::Owner;
use super::solve::Opening;
use super::syntax::{
    argument, holds_number, holds_unnamed, is_collection_name, is_lambda, is_literal, needs_type,
    tail_needs_type, takes_params, Unnamed,
};
use super::{Checker, Ty};

pub(super) struct Callee {
    /// What a call solves.
    pub params: Vec<ParamId>,
    pub ty: FuncType,
    pub names: Vec<Option<Name>>,
    pub decl: Option<DeclId>,
    /// The interface of an interface's function, with the type that
    /// qualifies the call when one does.
    pub interface: Option<(DeclId, Option<TypeId>)>,
    /// The type a `.Variant` is of.
    pub whole: Ty,
    /// Whether it makes a value: a variant or a type.
    pub builds: bool,
}

/// An argument, or the value a pipe passes.
#[derive(Clone, Copy)]
pub(super) struct Arg<'a> {
    pub node: &'a Node,
    /// Its type, when it was checked to choose what is called.
    pub checked: Option<Ty>,
    /// Whether a pipe passes it, so that it is the first parameter's.
    pub piped: bool,
}

impl<'a> Arg<'a> {
    fn name(&self) -> Option<&'a str> {
        match &self.node.kind {
            NodeKind::NamedArg(x) if !self.piped => Some(&x.name),
            _ => None,
        }
    }
}

impl<'a> Checker<'_, 'a> {
    pub(super) fn call(&mut self, node: &'a Node, x: &'a Call, want: Ty) -> Ty {
        let callee = self.callee(&x.func, x.args.len());
        let args = x.args.iter();
        let args: Vec<Arg<'a>> = args
            .map(|node| Arg {
                node,
                checked: None,
                piped: false,
            })
            .collect();
        self.apply(node.head.pos, &x.type_args, callee, &args, want)
    }

    /// What `func` calls, and the type of the name that says so.
    pub(super) fn callee(&mut self, func: &'a Node, count: usize) -> Option<Callee> {
        if let NodeKind::DotVariant(x) = &func.kind {
            let ty = self.dot_variant(func.head.pos, &x.name, true);
            self.record(func, ty);
            let whole = self.body.expected.map(|x| self.base(x))?;
            let variant = self.variant_named(whole, &x.name)?;
            let mut callee = self.callee_of(variant, None)?;
            callee.whole = Some(whole);
            return Some(callee);
        }
        let named = matches!(
            func.kind,
            NodeKind::Ident(_) | NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_)
        );
        if !named {
            let ty = self.expr(func)?;
            return self.callee_value(ty, count);
        }
        let found = self.reference(func, true);
        self.record(func, found.ty);
        match found.decl {
            Some(decl) => {
                let mut callee = self.callee_of(decl, found.owner);
                if let (Some(x), Some(ty)) = (&mut callee, found.ty) {
                    if let (Some(Owner::Param(_)), TypeKind::Func(f)) =
                        (found.owner, self.kind(ty).clone())
                    {
                        x.ty = f;
                    }
                }
                if callee.is_none() {
                    return self.callee_value(found.ty?, count);
                }
                callee
            }
            None => self.callee_value(found.ty?, count),
        }
    }

    /// A value that is called.
    fn callee_value(&mut self, ty: TypeId, count: usize) -> Option<Callee> {
        let mut ty = self.resolved(ty);
        if let Some(inner) = self.inner_of(ty) {
            ty = self.resolved(inner);
        }
        if let TypeKind::Var(_) = self.kind(ty) {
            let params: Vec<TypeId> = (0..count).map(|_| self.hole()).collect();
            let ret = self.hole();
            let f = self.program().types.func(&params, ret);
            self.unify(Mode::Same, ty, f);
            ty = f;
        }
        let TypeKind::Func(f) = self.kind(ty).clone() else {
            return None;
        };
        Some(Callee {
            params: Vec::new(),
            names: vec![None; f.params.len()],
            ty: f,
            decl: None,
            interface: None,
            whole: None,
            builds: false,
        })
    }

    pub(super) fn callee_of(&mut self, decl: DeclId, owner: Option<Owner>) -> Option<Callee> {
        let params = self.type_params_of(decl, owner);
        let mut interface = None;
        let mut builds = false;
        let ty = match self.program().meaning(decl).clone() {
            Meaning::Function(x) => x.ty,
            Meaning::Member(x) => {
                let of = self.program().decls[decl].parent?;
                let qualifier = match owner {
                    Some(Owner::Type(ty)) if ty != of => {
                        let params = self.program().type_decl(ty)?.params.len();
                        let args: Vec<TypeId> = (0..params).map(|_| self.hole()).collect();
                        Some(self.program().types.named(ty, &args))
                    }
                    _ => None,
                };
                interface = Some((of, qualifier));
                self.member_type_of(of, &x)?
            }
            Meaning::Variant(x) => {
                builds = true;
                let args = self.program().types.params_of(&params);
                let whole = self.program().decls[decl].parent?;
                let whole = self.program().types.named(whole, &args);
                let payload = self.payload_of(decl, whole).or(x.data);
                self.program().types.func(payload.as_slice(), whole)
            }
            Meaning::Type(x) => {
                if let Shape::Alias { target } = x.shape {
                    let (decl, _) = self.named(target)?;
                    return self.callee_of(decl, owner);
                }
                builds = true;
                let args = self.program().types.params_of(&params);
                let whole = self.program().types.named(decl, &args);
                let base = self.program().subtype_base(whole);
                let over = match x.shape {
                    Shape::Distinct { inner, .. } => inner?,
                    Shape::Subtype { .. } => base,
                    Shape::Struct { .. } => whole,
                    _ => return None,
                };
                self.program().types.func(&[over], whole)
            }
            Meaning::Once(_) => {
                let ty = self.once_type(decl)?;
                return self.callee_value(ty, 0);
            }
            Meaning::Unknown => return None,
        };
        let f = self.program().types.as_func(ty)?.clone();
        let names = match self.written_params(decl) {
            Some(written) => {
                let names = written.iter();
                let names = names.map(|x| {
                    let named = x.destructure.is_none() && !x.type_only;
                    named.then(|| self.program().names.intern(&x.name))
                });
                names.collect()
            }
            None => vec![None; f.params.len()],
        };
        Some(Callee {
            params,
            ty: f,
            names,
            decl: Some(decl),
            interface,
            whole: None,
            builds,
        })
    }

    fn member_type_of(&mut self, interface: DeclId, member: &crate::program::Member) -> Ty {
        let of = self.program().type_decl(interface)?.clone();
        let Shape::Interface { self_param, .. } = of.shape else {
            return None;
        };
        let args = self.program().types.params_of(&of.params);
        let receiver = self.program().types.param(self_param);
        self.declared
            .member_type(interface, member, receiver, &args)
    }

    /// Which parameter each argument is for. The last positional argument is
    /// for a last parameter that takes a function, when it can be one.
    pub(super) fn place(&mut self, callee: &Callee, args: &[Arg<'a>]) -> Vec<Option<usize>> {
        let params = callee.ty.params.len();
        let mut out = vec![None; args.len()];
        let mut claimed = vec![false; params];
        for (i, arg) in args.iter().enumerate() {
            let Some(name) = arg.name() else {
                continue;
            };
            let name = self.program().names.find(name);
            let slot = callee.names.iter().position(|x| x.is_some() && *x == name);
            if let Some(slot) = slot {
                out[i] = Some(slot);
                claimed[slot] = true;
            }
        }
        let (mut next, mut last, mut after_name) = (0, None, false);
        for (i, arg) in args.iter().enumerate() {
            if arg.name().is_some() {
                after_name = true;
                continue;
            }
            while after_name && next < params && claimed[next] {
                next += 1;
            }
            out[i] = Some(next);
            next += 1;
            if !arg.piped {
                last = Some(i);
            }
        }
        let (Some(last), Some(end)) = (last, params.checked_sub(1)) else {
            return out;
        };
        if claimed[end] || out[last] == Some(end) {
            return out;
        }
        if is_lambda(args[last].node) || self.may_be_last(callee, args[last].node, out[last]) {
            out[last] = Some(end);
        }
        out
    }

    /// Whether a name that is no lambda is for the last parameter.
    fn may_be_last(&mut self, callee: &Callee, arg: &'a Node, slot: Option<usize>) -> bool {
        let params = &callee.ty.params;
        let is_func = |c: &Self, ty: TypeId| matches!(c.kind(ty), TypeKind::Func(_));
        let (Some(&at), Some(&end)) = (slot.and_then(|x| params.get(x)), params.last()) else {
            return false;
        };
        is_func(self, end) && !is_func(self, at) && self.names_function(arg)
    }

    /// Whether `node` is the name of a function, or of a local that holds
    /// one.
    fn names_function(&mut self, node: &Node) -> bool {
        let found = match &node.kind {
            NodeKind::Ident(x) => self.find(&x.name),
            NodeKind::FieldAccess(x) => {
                let name = self.intern(&x.field.kind.name);
                let owner = match &x.object.kind {
                    NodeKind::TypeIdent(owner) => match self.find(&owner.name) {
                        Some(super::names::Found::Decl(decl)) => Some(decl),
                        _ => None,
                    },
                    NodeKind::Ident(owner) => match self.find(&owner.name) {
                        Some(super::names::Found::Module(file)) => {
                            let scope = self.program().module_scope(file);
                            let found = scope.names.get(&name).and_then(|x| x.target.decl());
                            return found.is_some_and(|x| {
                                let meaning = self.program().meaning(x);
                                matches!(meaning, Meaning::Function(_))
                            });
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let Some(owner) = owner else {
                    return false;
                };
                let member = self.program().members.get(&(owner, name)).copied();
                let member = member.or_else(|| self.type_function(owner, name));
                member.map(super::names::Found::Decl)
            }
            _ => None,
        };
        match found {
            Some(super::names::Found::Local(id)) => {
                let ty = self.local_type(id);
                self.func_of(ty).is_some()
            }
            Some(super::names::Found::Decl(decl)) => matches!(
                self.program().meaning(decl),
                Meaning::Function(_) | Meaning::Member(_)
            ),
            _ => false,
        }
    }

    pub(super) fn apply(
        &mut self,
        pos: Pos,
        type_args: &'a [TypeExpr],
        callee: Option<Callee>,
        args: &[Arg<'a>],
        want: Ty,
    ) -> Ty {
        let Some(mut callee) = callee else {
            for arg in args.iter().filter(|x| x.checked.is_none()) {
                self.expr(arg.node);
            }
            return None;
        };
        // `Point(1, 2)` for a variant over a tuple.
        if let (true, [only]) = (callee.builds, &callee.ty.params[..]) {
            let only = self.base(*only);
            if let TypeKind::Tuple(items) = self.kind(only).clone() {
                let named = args.iter().any(|x| x.name().is_some());
                if items.len() >= 2 && args.len() == items.len() && !named {
                    callee.names = vec![None; items.len()];
                    callee.ty.params = items;
                }
            }
        }
        let selected = self.select(pos, &mut callee, args, want);
        if !selected {
            for arg in args.iter().filter(|x| x.checked.is_none()) {
                self.expr(arg.node);
            }
            return None;
        }
        let called = callee.decl.and_then(|x| self.std_function(x));
        if let Some((Item::Iter, name)) = called {
            let nodes: Vec<&'a Node> = args.iter().map(|x| argument(x.node)).collect();
            self.note_callbacks(name.to_string().as_str(), &nodes);
        }
        let slots = self.place(&callee, args);
        self.count(pos, &callee, args.len());
        let mut opening = self.opening(&callee.params);
        let params = callee.ty.params.iter();
        let params: Vec<TypeId> = params.map(|&x| self.open_type(&opening, x)).collect();
        let ret = self.open_type(&opening, callee.ty.ret);
        self.type_args(&opening, type_args);
        self.whole(&opening, &callee, ret);

        let seed = self.seed(&opening, &callee, args, ret, want);
        if callee.builds {
            self.fill(&opening.vars.clone(), &seed.given);
        } else {
            self.fill_exact(&opening, ret, &seed.given);
        }
        let order = self.order(&callee, args, &slots);
        for i in order {
            let arg = args[i];
            let Some(&param) = slots[i].and_then(|x| params.get(x)) else {
                if arg.checked.is_none() {
                    self.expr(arg.node);
                }
                continue;
            };
            let have = match arg.checked {
                Some(ty) => {
                    let asked = self.asked(&opening, param);
                    self.placed(argument(arg.node), ty, asked)
                }
                None => {
                    if seed.any() {
                        for part in self.seeded(arg.node, param, want) {
                            self.fill_in(&opening, part, &seed.given);
                        }
                    }
                    let asked = self.asked(&opening, param);
                    let node = if callee.params.is_empty() {
                        argument(arg.node)
                    } else {
                        arg.node
                    };
                    self.expr_as(node, asked)
                }
            };
            let Some(mut have) = have else {
                continue;
            };
            if seed.any() {
                have = self.proven_by_seed(&opening, arg.node, param, have, &seed.given);
            }
            if !self.meet(&mut opening, param, have) {
                let want = self.asked(&opening, param);
                let at = argument(arg.node).head.pos;
                self.mismatch("argument type mismatch", at, want, have);
            }
            self.learn(&opening, &callee);
        }
        self.settle(&mut opening, &callee, &params, ret, want);
        Some(self.close(&opening, ret))
    }

    /// The type of an argument that is always what its place in the call and
    /// the call's own place ask for together.
    fn proven_by_seed(
        &mut self,
        opening: &Opening,
        node: &'a Node,
        param: TypeId,
        have: TypeId,
        given: &[Ty],
    ) -> TypeId {
        let before = self.body.infer.snapshot();
        let open = self.resolved(param);
        self.fill_in(opening, param, given);
        let asked = self.resolved(param);
        self.body.infer.rollback(before);
        if asked == open || self.open(asked) {
            return have;
        }
        let node = argument(node);
        let proven = self.proven(node, Some(have), asked);
        self.record(node, proven);
        proven.unwrap_or(have)
    }

    /// `f<Int>(x)`
    fn type_args(&mut self, opening: &Opening, type_args: &'a [TypeExpr]) {
        let env = self.body.env.clone();
        let own = opening.vars.len().saturating_sub(type_args.len());
        for (i, written) in type_args.iter().enumerate() {
            let ty = self.declared.resolve(&env, written, Bare::Filled);
            if let (Some(ty), Some(&var)) = (ty, opening.vars.get(own + i)) {
                self.unify(Mode::Same, var, ty);
            }
        }
    }

    /// The parameters a `.Variant`'s enum already says.
    fn whole(&mut self, opening: &Opening, callee: &Callee, ret: TypeId) {
        let Some(whole) = callee.whole else {
            return;
        };
        let (Some((_, args)), Some((_, vars))) = (self.named(whole), self.named(ret)) else {
            return;
        };
        for (arg, var) in args.into_iter().zip(vars) {
            if opening.vars.contains(&var) && !self.foreign(arg) {
                self.unify(Mode::Same, var, arg);
            }
        }
    }

    /// Reports a call with too few or too many arguments.
    fn count(&mut self, pos: Pos, callee: &Callee, got: usize) {
        let most = callee.ty.params.len();
        let mut least = most - (callee.ty.defaults as usize).min(most);
        if self.is_loop(callee) && got == 1 {
            least = least.min(1);
        }
        if got < least || got > most {
            self.problem(pos, Problem::ArgumentCount { least, most, got });
        }
    }

    /// Whether `Iter.loop` is called, which takes its callback alone when
    /// the loop has no state.
    fn is_loop(&mut self, callee: &Callee) -> bool {
        let Some(decl) = callee.decl else {
            return false;
        };
        let name = self.name_of(decl);
        let file = self.known(Item::Iter).map(|x| self.program().decls[x].file);
        Some(self.program().decls[decl].file) == file && self.text(name) == "loop"
    }

    /// Solves the parameters of the interface whose function is called, once
    /// the type it is called for is known.
    fn learn(&mut self, opening: &Opening, callee: &Callee) {
        let Some((interface, _)) = callee.interface else {
            return;
        };
        let Some(of) = self.program().type_decl(interface).cloned() else {
            return;
        };
        let Shape::Interface { self_param, .. } = of.shape else {
            return;
        };
        let place = |x: ParamId| opening.params.iter().position(|&y| y == x);
        let Some(receiver) = place(self_param).map(|x| opening.vars[x]) else {
            return;
        };
        if of.params.is_empty() || !self.is_solved(receiver) {
            return;
        }
        let args = of.params.iter().filter_map(|&x| place(x));
        let args: Vec<TypeId> = args.map(|x| opening.vars[x]).collect();
        let whole = self.program().types.named(interface, &args);
        self.attempt(Mode::Assign, whole, receiver);
    }

    /// Solves what the arguments left open, by the call's qualifier, its
    /// bounds and what its place asks for.
    fn settle(
        &mut self,
        opening: &mut Opening,
        callee: &Callee,
        params: &[TypeId],
        ret: TypeId,
        want: Ty,
    ) {
        if let Some((interface, Some(qualifier))) = callee.interface {
            let shape = self.program().type_decl(interface).map(|x| x.shape.clone());
            if let Some(Shape::Interface { self_param, .. }) = shape {
                let at = opening.params.iter().position(|&x| x == self_param);
                if let Some(at) = at.filter(|&x| !self.is_solved(opening.vars[x])) {
                    let var = opening.vars[at];
                    self.unify(Mode::Same, var, qualifier);
                    self.learn(opening, callee);
                }
            }
        }
        self.solve_bounds(opening);
        let Some(want) = want.filter(|&x| !self.foreign(x)) else {
            return;
        };
        self.widen(opening, params, ret, want);
        let vars = opening.vars.clone();
        if self.any_var(ret, &vars) {
            let ret = self.resolved(ret);
            if let Some(given) = self.trial(opening, want, ret) {
                let known = given.into_iter();
                let known: Vec<Ty> = known
                    .map(|x| x.filter(|&x| !self.has_params(x) || !self.foreign(x)))
                    .collect();
                self.fill(&vars, &known);
                self.learn(opening, callee);
            }
        }
    }

    /// Makes a parameter the wider type its place asks for, when each
    /// argument is one too.
    fn widen(&mut self, opening: &mut Opening, params: &[TypeId], ret: TypeId, want: TypeId) {
        let _ = params;
        if !self.concrete(Some(want)) {
            return;
        }
        let before = self.body.infer.snapshot();
        let fresh = self.opening(&opening.params.clone());
        let mut at = 0;
        let pairs: Vec<(TypeId, TypeId)> = opening
            .vars
            .iter()
            .map(|&x| {
                at += 1;
                (x, fresh.vars[at - 1])
            })
            .collect();
        let again = self.reopened(ret, &pairs);
        let Some(target) = self.trial(&fresh, want, again) else {
            return;
        };
        let mut wider = false;
        for (&(var, new), target) in pairs.iter().zip(target) {
            if !self.is_solved(var) {
                continue;
            }
            let have = self.resolved(var);
            let mut ty = have;
            if let Some(target) = target {
                if !self.concrete(Some(have)) || !self.assignable(target, have) {
                    self.body.infer.rollback(before);
                    return;
                }
                wider |= target != have;
                ty = target;
            }
            self.unify(Mode::Same, new, ty);
        }
        if !wider {
            self.body.infer.rollback(before);
            return;
        }
        for (declared, have) in opening.met.clone() {
            let declared = self.reopened(declared, &pairs);
            if self.open(declared) || !self.would(Mode::Assign, declared, have) {
                self.body.infer.rollback(before);
                return;
            }
        }
        for (var, new) in pairs {
            if self.is_solved(new) {
                let ty = self.resolved(new);
                self.body.infer.settle(self.declared.program, var, ty);
            }
        }
    }

    /// `ty`, whose variables are not looked through, with each first of a
    /// pair as its second.
    fn reopened(&mut self, ty: TypeId, pairs: &[(TypeId, TypeId)]) -> TypeId {
        self.program().types.map(ty, &mut |_, part| {
            let found = pairs.iter().find(|x| x.0 == part);
            found.map(|x| x.1)
        })
    }

    // What a call's place says of its type parameters.

    /// What each type parameter would be if the result were what the call's
    /// place asks for. It helps the arguments that say too little by
    /// themselves.
    fn seed(
        &mut self,
        opening: &Opening,
        callee: &Callee,
        args: &[Arg<'a>],
        ret: TypeId,
        want: Ty,
    ) -> Seed {
        let mut seed = Seed {
            given: vec![None; opening.vars.len()],
        };
        let Some(want) = want else {
            return seed;
        };
        let resolved = self.resolved(ret);
        if callee.params.is_empty() || !self.open(resolved) {
            return seed;
        }
        let unit = self.is_unit(want);
        let nodes = args.iter().filter(|x| x.checked.is_none());
        let nodes: Vec<&'a Node> = nodes.map(|x| x.node).collect();
        let need = nodes.iter().any(|x| needs_type(x));
        let only_lambdas = unit && nodes.iter().all(|x| !needs_type(x) || is_lambda(x));
        let need = need && !only_lambdas;
        if self.concrete(Some(want)) {
            let takes = callee.builds
                || need
                || nodes.iter().any(|x| self.literal_takes(x, want))
                || !unit && nodes.iter().any(|x| self.takes_type(x))
                || self.holds_interface(want);
            if takes {
                if let Some(given) = self.trial(opening, want, ret) {
                    seed.given = given;
                }
            }
        } else if need {
            if let Some(given) = self.trial(opening, want, ret) {
                for (i, ty) in given.into_iter().enumerate() {
                    seed.given[i] = ty.filter(|&x| !self.open(x) && !self.foreign(x));
                }
            }
        }
        seed
    }

    /// Whether a literal in `node` is to be read as something `want` holds.
    fn literal_takes(&mut self, node: &'a Node, want: TypeId) -> bool {
        let node = argument(node);
        if holds_number(node) && self.holds_number_type(want) {
            return true;
        }
        self.holds_subtype(want) && self.holds_literal(node)
    }

    fn holds_subtype(&mut self, ty: TypeId) -> bool {
        self.without_subtypes(ty) != self.resolved(ty)
    }

    fn holds_literal(&self, node: &Node) -> bool {
        is_literal(node)
            || match &ungrouped(node).kind {
                NodeKind::ListLit(x) => x.items.iter().any(|x| self.holds_literal(x)),
                NodeKind::TupleLit(x) => x.items.iter().any(|x| self.holds_literal(x)),
                NodeKind::Call(x) => x.args.iter().any(|x| self.holds_literal(argument(x))),
                _ => false,
            }
    }

    /// Whether an argument of `ty` is an interface, whose value is any that
    /// implements it.
    fn holds_interface(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        let args = match self.kind(ty) {
            TypeKind::Named(_, args) => args.to_vec(),
            TypeKind::Tuple(args) => args.to_vec(),
            _ => return false,
        };
        args.into_iter().any(|x| {
            let of = self.program().as_interface(x).map(|x| x.0);
            of.is_some_and(|x| !self.program().known.is(x, Item::Iter)) || self.holds_interface(x)
        })
    }

    /// Whether an argument that has a type by itself is still read by what
    /// its place asks for.
    fn takes_type(&mut self, node: &'a Node) -> bool {
        match &node.kind {
            NodeKind::NamedArg(x) => self.takes_type(&x.value),
            NodeKind::GroupedExpr(x) => self.takes_type(&x.expr),
            NodeKind::Ident(_) | NodeKind::FieldAccess(_) => self.names_declared_function(node),
            NodeKind::ListLit(x) => {
                x.type_name.as_deref().is_none_or(is_collection_name)
                    && (x.items.len() > 1 || x.items.iter().any(|x| self.takes_type(x)))
            }
            NodeKind::MapLit(x) => {
                x.type_name.is_none() && x.spreads.is_empty() && x.entries.len() > 1
            }
            NodeKind::TupleLit(x) => x.items.iter().any(|x| self.takes_type(x)),
            _ => false,
        }
    }

    fn names_declared_function(&mut self, node: &'a Node) -> bool {
        if let NodeKind::Ident(x) = &node.kind {
            if let Some(super::names::Found::Local(_)) = self.find(&x.name) {
                return false;
            }
        }
        self.names_function(node)
    }

    /// The parts of `param` whose type parameters are to be what the call's
    /// place says before `node` is checked. A lambda that writes no types is
    /// told its parameters, and what it returns only when its last expression
    /// cannot say.
    fn seeded(&mut self, node: &'a Node, param: TypeId, want: Ty) -> Vec<TypeId> {
        let node = ungrouped(argument(node));
        if want.is_some_and(|x| self.literal_takes(node, x)) {
            return vec![param];
        }
        let bare = matches!(self.kind(param), TypeKind::Var(_));
        let all = match &node.kind {
            NodeKind::Lambda(x) => {
                let (takes, tail) = (takes_params(x), tail_needs_type(&x.body.kind));
                let TypeKind::Func(f) = self.kind(param).clone() else {
                    return if takes || tail {
                        vec![param]
                    } else {
                        Vec::new()
                    };
                };
                let mut parts = if takes { f.params.to_vec() } else { Vec::new() };
                parts.extend(tail.then_some(f.ret));
                return parts;
            }
            NodeKind::ListLit(x)
                if x.type_name.is_none()
                    && !x.items.is_empty()
                    && !bare
                    && !x.items.iter().any(needs_type) =>
            {
                false
            }
            NodeKind::MapLit(x)
                if x.type_name.is_none() && !x.entries.is_empty() && !bare && !needs_type(node) =>
            {
                false
            }
            NodeKind::If(_) | NodeKind::Case(_) => bare || needs_type(node),
            _ => needs_type(node) || self.takes_type(node),
        };
        if all {
            vec![param]
        } else {
            Vec::new()
        }
    }

    /// Solves the open parameters in `param` by the seed.
    fn fill_in(&mut self, opening: &Opening, param: TypeId, given: &[Ty]) {
        let ty = self.resolved(param);
        for (i, &var) in opening.vars.iter().enumerate() {
            if self.any_var(ty, &[var]) {
                self.fill(&[var], &given[i..=i]);
            }
        }
    }

    /// Solves by the seed the parameters that the result holds where no
    /// other type will do: those a type does not vary with.
    fn fill_exact(&mut self, opening: &Opening, ret: TypeId, given: &[Ty]) {
        if given.iter().all(Option::is_none) {
            return;
        }
        let mut exact = Vec::new();
        self.exact_parts(ret, false, &mut exact);
        for (i, var) in opening.vars.iter().enumerate() {
            if exact.contains(var) {
                self.fill(&[*var], &given[i..=i]);
            }
        }
    }

    fn exact_parts(&mut self, ty: TypeId, exact: bool, out: &mut Vec<TypeId>) {
        let ty = self.resolved(ty);
        match self.kind(ty).clone() {
            TypeKind::Var(_) if exact => out.push(ty),
            TypeKind::Named(decl, args) => {
                let iter = self.program().known.is(decl, Item::Iter);
                let interface = self.program().as_interface(ty).is_some();
                for (i, &arg) in args.iter().enumerate() {
                    let varies = self.program().variance(decl, i);
                    let fixed = if interface {
                        !iter
                    } else {
                        varies.out && varies.into
                    };
                    self.exact_parts(arg, exact || fixed, out);
                }
            }
            TypeKind::Tuple(items) => {
                for &item in &items {
                    self.exact_parts(item, exact, out);
                }
            }
            TypeKind::Record(fields) => {
                for field in &fields {
                    self.exact_parts(field.1, exact, out);
                }
            }
            TypeKind::Func(f) => {
                for &param in &f.params {
                    self.exact_parts(param, exact, out);
                }
                self.exact_parts(f.ret, exact, out);
            }
            TypeKind::Partial(inner) => self.exact_parts(inner, true, out),
            _ => {}
        }
    }

    // The order arguments are checked in.

    /// The arguments in the order they are checked. One that takes its type
    /// from what others solve comes after them.
    fn order(&mut self, callee: &Callee, args: &[Arg<'a>], slots: &[Option<usize>]) -> Vec<usize> {
        let all: Vec<usize> = (0..args.len()).collect();
        if callee.params.is_empty() {
            return all;
        }
        let last_named = args.iter().rposition(|x| x.name().is_some());
        let late = |i: usize| {
            args[i].name().is_none() && last_named.is_some_and(|x| i < x) && is_lambda(args[i].node)
        };
        let (late, mut order): (Vec<usize>, Vec<usize>) = all.into_iter().partition(|&i| late(i));
        order.extend(late);

        let param = |i: usize| slots[i].and_then(|x| callee.ty.params.get(x)).copied();
        let mut deferred = Vec::new();
        for (k, &i) in order.iter().enumerate() {
            let Some(own) = param(i).filter(|_| args[i].checked.is_none()) else {
                continue;
            };
            let NodeKind::Lambda(lambda) = &ungrouped(argument(args[i].node)).kind else {
                continue;
            };
            let TypeKind::Func(f) = self.kind(own).clone() else {
                continue;
            };
            let mut waits = Vec::new();
            for (written, &param) in lambda.params.iter().zip(&f.params) {
                if written.type_annotation.is_none() {
                    self.params_in(param, &mut waits);
                }
            }
            let mut before = Vec::new();
            for &j in &order[..k] {
                if let Some(ty) = param(j) {
                    self.params_in(ty, &mut before);
                }
            }
            waits.retain(|x| !before.contains(x));
            for &j in &order[k + 1..] {
                let mut solves = Vec::new();
                if let Some(ty) = param(j) {
                    self.params_in(ty, &mut solves);
                }
                if solves.iter().any(|x| waits.contains(x)) && self.typed_alone(args[j].node) {
                    deferred.push(i);
                    break;
                }
            }
        }
        order.retain(|x| !deferred.contains(x));
        order.extend(deferred);
        order
    }

    fn params_in(&mut self, ty: TypeId, out: &mut Vec<ParamId>) {
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Param(param) = kind {
                out.push(*param);
            }
        });
    }

    /// Whether `node` has a type whatever its place asks for.
    fn typed_alone(&mut self, node: &'a Node) -> bool {
        let node = ungrouped(argument(node));
        match &node.kind {
            NodeKind::Lambda(x) => x.params.iter().all(|x| x.type_annotation.is_some()),
            NodeKind::Ident(_) | NodeKind::FieldAccess(_) => !self.names_generic(node),
            NodeKind::Call(x) => {
                !holds_unnamed(node, Unnamed::Collection) && !x.args.iter().any(needs_type)
            }
            _ => false,
        }
    }

    fn names_generic(&mut self, node: &'a Node) -> bool {
        let NodeKind::Ident(x) = &node.kind else {
            return self.names_function(node);
        };
        match self.find(&x.name) {
            Some(super::names::Found::Decl(decl)) => !self.type_params_of(decl, None).is_empty(),
            Some(super::names::Found::Local(id)) => {
                let ty = self.local_type(id);
                ty.is_none_or(|x| self.open(x))
            }
            _ => true,
        }
    }
}

/// What a call's place says each type parameter is, where it says it.
pub(super) struct Seed {
    given: Vec<Ty>,
}

impl Seed {
    fn any(&self) -> bool {
        self.given.iter().any(Option::is_some)
    }
}
