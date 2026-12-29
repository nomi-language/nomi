//! Which impl a call of an interface's function is for.
//!
//! `String.contains?(text, 'x')` names a function that `String` has from two
//! impls of `Contains<_>`. The arguments say which, each typed by itself
//! before the call is checked; the result's type does when they do not.

use nomi_syntax::ast::{Node, NodeId, NodeKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ImplId, ParamId, TypeId};
use crate::diagnostic::Problem;
use crate::elaborate::{Reach, Through};
use crate::infer::{Answer, Mode};
use crate::known::Item;
use crate::names::Name;
use crate::program::{Meaning, Shape};
use crate::source::Extent;
use crate::types::{FuncType, TypeKind};
use crate::unchosen::{Unchosen, Why};

use super::call::{Arg, Callee};
use super::member::Owner;
use super::names::Found;
use super::operator::is_operator;
use super::syntax::{argument, starts_at};
use super::{Checker, Ty};

impl<'a> Checker<'_, 'a> {
    /// Makes `callee` the function of the one impl the arguments fit. False
    /// when none does, or more than one does and nothing says which.
    /// `called_for` is the type that a type argument says the function is
    /// called for.
    pub(super) fn select(
        &mut self,
        (id, pos): (NodeId, Pos),
        callee: &mut Callee<'a>,
        args: &[Arg<'a>],
        (called_for, want): (Ty, Ty),
    ) -> bool {
        let Some((interface, qualifier)) = callee.interface else {
            return true;
        };
        let (Some(member), Some(of)) = (callee.decl, self.program().type_decl(interface).cloned())
        else {
            return true;
        };
        let item = self.declared.program.known.item(interface);
        let Shape::Interface { self_param, .. } = of.shape else {
            return true;
        };
        if of.params.is_empty() || item.is_some_and(is_operator) {
            return true;
        }
        let types = self.types_alone(callee, args);
        let is_self =
            |c: &Self, ty: TypeId| matches!(c.kind(ty), TypeKind::Param(x) if *x == self_param);
        let at = callee.ty.params.iter().position(|&x| is_self(self, x));
        let known = |c: &mut Self, ty: Ty| {
            let ty = c.resolved(ty?);
            (!c.open(ty) && c.program().as_interface(ty).is_none()).then_some(ty)
        };
        let mut receiver = match at {
            Some(at) => known(self, types[at]),
            None if qualifier.is_none() && is_self(self, callee.ty.ret) => {
                known(self, want).filter(|&x| !self.has_params(x))
            }
            None => None,
        };
        receiver = called_for
            .or(receiver)
            .or(qualifier.and_then(|x| known(self, Some(x))));
        let Some(receiver) = receiver.filter(|&x| !self.has_params(x)) else {
            return true;
        };
        let receiver = self.base(receiver);
        let Some((decl, _)) = self.named(receiver) else {
            return true;
        };
        if let Some(qualifier) = qualifier {
            if self.named(qualifier).map(|x| x.0) != Some(decl) {
                return true;
            }
        }
        let candidates = self.candidates(member, interface, &of.params, self_param, receiver);
        if candidates.len() < 2 {
            return true;
        }
        let want = want.filter(|&x| !self.foreign(x));
        let all: Vec<FuncType> = candidates.iter().map(|x| x.1.clone()).collect();
        let chosen = match self.choose(&all, &types, want) {
            Ok(chosen) => chosen,
            Err(fits) => {
                let used = match callee.func {
                    Some(_) => {
                        let name = self.name_of(member);
                        self.function_name(interface, name)
                    }
                    None => "`in`".into(),
                };
                let unlike = |x: &usize| all[*x].params != all[fits[0]].params;
                let why = match &fits[..] {
                    [] => {
                        let others = types.iter().enumerate().filter(|x| Some(x.0) != at);
                        let others = others.filter_map(|x| *x.1);
                        Why::NoneTakes(others.map(|x| self.resolved(x)).collect())
                    }
                    more if more.iter().any(unlike) => Why::ByArgument,
                    _ => Why::ByResult,
                };
                let of = |x: &(ImplId, FuncType, Vec<TypeId>)| (x.0, x.2.clone());
                let shown = match &fits[..] {
                    [] => candidates.iter().map(of).collect(),
                    fits => fits.iter().map(|&x| of(&candidates[x])).collect(),
                };
                let call = self.syntax_of(id).filter(|_| callee.func.is_some());
                let at = Extent {
                    start: callee.func.map_or(pos, starts_at),
                    end: call.map_or(Pos::default(), |x| x.0.span.end),
                };
                self.unchosen(at, used, receiver, shown, why);
                return false;
            }
        };
        callee.params = match self.program().meaning(member).clone() {
            Meaning::Member(x) => x.type_params,
            _ => Vec::new(),
        };
        let (by, ty, args) = candidates[chosen].clone();
        callee.ty = ty;
        callee.through = Some(Through {
            interface,
            receiver,
            args,
            reach: Some(Reach::Impl(by)),
        });
        callee.interface = None;
        self.note_selected(callee, &types);
        true
    }

    /// The type each parameter's argument has by itself.
    fn types_alone(&mut self, callee: &Callee<'a>, args: &[Arg<'a>]) -> Vec<Ty> {
        let mut types = vec![None; callee.ty.params.len()];
        let slots = self.place(callee, args);
        for (arg, slot) in args.iter().zip(slots) {
            let Some(slot) = slot.filter(|&x| x < types.len()) else {
                continue;
            };
            let node = argument(arg.node);
            if matches!(node.kind, NodeKind::DotVariant(_)) {
                continue;
            }
            let ty = match arg.checked {
                Some(ty) => ty,
                None => self.peek(node, None),
            };
            types[slot] = ty.filter(|&x| !matches!(self.kind(x), TypeKind::Var(_)));
        }
        types
    }

    /// The function's type in each impl for `receiver`, with the interface's
    /// arguments there.
    fn candidates(
        &mut self,
        member: DeclId,
        interface: DeclId,
        params: &[ParamId],
        self_param: ParamId,
        receiver: TypeId,
    ) -> Vec<(ImplId, FuncType, Vec<TypeId>)> {
        let Meaning::Member(of) = self.program().meaning(member).clone() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for answer in self.distinct_answers(interface, receiver) {
            self.unify(Mode::Same, answer.receiver, receiver);
            let mut args = Vec::new();
            for arg in answer.args {
                let arg = arg.unwrap_or_else(|| self.hole());
                args.push(self.resolved(arg));
            }
            let Some(ty) = self.member_signature(interface, &of) else {
                continue;
            };
            let mut from = params.to_vec();
            from.push(self_param);
            let to: Vec<TypeId> = args.iter().copied().chain([receiver]).collect();
            let ty = self.program().types.substitute(ty, &from, &to);
            let TypeKind::Func(ty) = self.kind(ty).clone() else {
                continue;
            };
            out.push((answer.by, ty, args));
        }
        out
    }

    /// The impls of `interface` that are for `ty`, this file's before the
    /// others. One that another repeats, which is an error of its own, is no
    /// second choice.
    pub(super) fn distinct_answers(&mut self, interface: DeclId, ty: TypeId) -> Vec<Answer> {
        let infer = &mut self.body.infer;
        let mut found = infer.answers(&mut self.declared.program, interface, ty);
        if found.len() > 1 {
            let file = self.file();
            let program = self.program();
            found.sort_by_key(|x| program.impls[x.by].file != file);
            let mut seen: Vec<(TypeId, &[Option<TypeId>])> = Vec::new();
            found.retain(|x| {
                let of = program.head(x.by).map(|x| (x.receiver, &x.args[..]));
                let is_new = of.is_none_or(|x| !seen.contains(&x));
                seen.extend(of);
                is_new
            });
        }
        found
    }

    /// `interface.function`, as a message names it.
    pub(super) fn function_name(&self, interface: DeclId, function: Name) -> Box<str> {
        let interface = self.text(self.name_of(interface));
        format!("`{interface}.{}`", self.text(function)).into()
    }

    /// Reports a use of `receiver` that no one of its impls answers.
    pub(super) fn unchosen(
        &mut self,
        at: impl Into<Extent>,
        used: Box<str>,
        receiver: TypeId,
        impls: Vec<(ImplId, Vec<TypeId>)>,
        why: Why,
    ) {
        let shown = impls.into_iter().map(|(by, args)| {
            let written = self.program().head(by).map(|x| x.args.clone());
            let written = written.unwrap_or_default().into_iter();
            let written = written.chain(std::iter::repeat(None));
            let args = args.into_iter().zip(written);
            args.map(|(ty, written)| written.filter(|_| self.open(ty)).unwrap_or(ty))
                .collect()
        });
        let shown = shown.collect();
        let what = Unchosen {
            used,
            receiver,
            at: shown,
            why,
        };
        self.problem(at, Problem::Unchosen(what));
    }

    /// The one of `all` that the arguments fit best, or else the one whose
    /// result is a `want`. Otherwise those that the arguments fit.
    fn choose(&mut self, all: &[FuncType], types: &[Ty], want: Ty) -> Result<usize, Vec<usize>> {
        let mut fits: Vec<usize> = Vec::new();
        for (i, x) in all.iter().enumerate() {
            let mut pairs = x.params.iter().zip(types);
            if pairs.all(|(&want, &have)| have.is_none_or(|have| self.could_be(want, have))) {
                fits.push(i);
            }
        }
        if let [only] = fits[..] {
            return Ok(only);
        }
        let narrower = |c: &mut Self, a: usize, b: usize| {
            let params = all[a].params.iter().zip(&all[b].params);
            let mut given = params.zip(types).filter(|x| x.1.is_some());
            given.all(|((&a, &b), _)| c.could_be(b, a))
        };
        let mut best = fits.iter().copied().filter(|&i| {
            let mut others = fits.iter().filter(|&&j| j != i);
            others.all(|&j| narrower(self, i, j) && !narrower(self, j, i))
        });
        if let (Some(best), None) = (best.next(), best.next()) {
            return Ok(best);
        }
        let Some(want) = want.filter(|&x| !self.open(x)) else {
            return Err(fits);
        };
        let by_result = |x: &&usize| self.could_be(want, all[**x].ret);
        match fits.iter().filter(by_result).collect::<Vec<_>>()[..] {
            [&only] => Ok(only),
            _ => Err(fits),
        }
    }

    /// Whether a `have` is a `want` for some type parameters.
    fn could_be(&mut self, want: TypeId, have: TypeId) -> bool {
        let mut open = Vec::new();
        let (want, have) = (self.opened(want, &mut open), self.opened(have, &mut open));
        self.would(Mode::Assign, want, have)
    }

    /// Notes the function's type in the impl, as the arguments solve it, for
    /// the name the call was made by.
    fn note_selected(&mut self, callee: &Callee<'a>, types: &[Ty]) {
        let Some((pos, means)) = callee.site.and_then(|x| Some((x, self.meaning_at(x)?))) else {
            return;
        };
        let mut open = Vec::new();
        let ty = self
            .program()
            .types
            .intern(TypeKind::Func(callee.ty.clone()));
        let ty = self.opened(ty, &mut open);
        let TypeKind::Func(f) = self.kind(ty).clone() else {
            return;
        };
        let before = self.body.infer.snapshot();
        for (&param, have) in f.params.iter().zip(types) {
            if let Some(have) = *have {
                self.attempt(Mode::Assign, param, have);
            }
        }
        let solved = self.resolved(ty);
        self.body.infer.rollback(before);
        let ty = if self.open(solved) { ty } else { solved };
        self.used(pos, means, Some(ty));
    }

    /// `Decimal.divide(a, b)` is `a / b`, where `Decimal` has a `divide` of
    /// its own that does not take two operands.
    pub(super) fn prefer_operator(&mut self, callee: &mut Callee<'a>, count: usize) {
        let (Some(decl), None, 2) = (callee.decl, callee.interface, count) else {
            return;
        };
        let (most, defaults) = (callee.ty.params.len(), callee.ty.defaults as usize);
        let Some(holder) = self.program().decls[decl].holder else {
            return;
        };
        let holder = &self.program().impls[holder];
        let (Some(receiver), None) = (holder.receiver, holder.interface) else {
            return;
        };
        if most >= 2 && most - defaults.min(most) <= 2 {
            return;
        }
        let name = self.name_of(decl);
        let provided = self.kept.provided.get(&(receiver, name)).cloned();
        let interfaces = provided.unwrap_or_default().into_iter();
        for interface in interfaces.filter_map(|x| x.interface) {
            let item = self.program().known.item(interface);
            let member = self.program().members.get(&(interface, name)).copied();
            if let (true, Some(member)) = (item.is_some_and(is_operator), member) {
                let of = self.callee_of(member, Some(Owner::Type(receiver)));
                if let Some(of) = of {
                    let (site, func) = (callee.site, callee.func);
                    *callee = Callee { site, func, ..of };
                    return;
                }
            }
        }
    }

    /// The interface of the operator that a call of `callee` is.
    pub(super) fn operator_of(&mut self, callee: &Callee<'a>) -> Option<Item> {
        let (interface, by_type) = match callee.interface {
            Some((interface, qualifier)) => (interface, qualifier.is_some()),
            None => {
                let holder = self.program().decls[callee.decl?].holder?;
                (self.program().impls[holder].interface?, true)
            }
        };
        let item = self.program().known.item(interface)?;
        if !is_operator(item) {
            return None;
        }
        // `Int.remainder` is the operator's only where the file knows the
        // interface's name.
        let name = self.name_of(interface);
        let name = self.text(name).to_string();
        let seen = matches!(self.find(&name), Some(Found::Decl(x)) if x == interface);
        (!by_type || seen).then_some(item)
    }
}

/// Where `func`, the callee of a call, has its function's name.
pub(super) fn site_of(func: &Node) -> Pos {
    match &func.kind {
        NodeKind::FieldAccess(x) => x.field.head.pos,
        _ => func.head.pos,
    }
}
