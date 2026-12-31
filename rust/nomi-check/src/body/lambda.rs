//! Lambdas, and what leaves a body: `return`, `break` and `try`.

use nomi_syntax::ast::{Block, Head, Lambda, Node, NodeKind, Param, Syntax};
use nomi_syntax::token::Pos;

use crate::arena::{ParamId, TypeId};
use crate::declare::annotation::Bare;
use crate::diagnostic::{Matched, Problem};
use crate::exit::{BadExit, Closed};
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::program::LocalKind;
use crate::types::{FuncType, TypeKind};

use super::block::{ends_in_dbg, tail, value_of};
use super::{upto, Boundary, Checker, Exit, Ty, Unwind};

/// Whether `node` is a struct literal, or an `if` or a `case` of them.
fn holds_struct(node: &Node) -> bool {
    match &value_of(node).kind {
        NodeKind::StructLit(_) => true,
        NodeKind::GroupedExpr(x) => holds_struct(&x.expr),
        NodeKind::If(x) => {
            x.then.kind.stmts.last().is_some_and(holds_struct)
                || x.otherwise.as_deref().is_some_and(holds_struct)
        }
        NodeKind::Case(x) => x.branches.iter().any(|x| holds_struct(&x.kind.body)),
        NodeKind::ExprStmt(x) => holds_struct(&x.expr),
        NodeKind::ListLit(x) => x.items.iter().any(holds_struct),
        NodeKind::Call(x) => x.args.iter().any(holds_struct),
        _ => false,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Runs `check` as a body that returns `ret`, and works the types of its
    /// `return`s and `try`s into its own.
    /// `at` is where it is.
    fn in_function(&mut self, at: Pos, ret: Ty, check: impl FnOnce(&mut Self) -> Ty) -> Ty {
        let boundary = std::mem::replace(&mut self.body.boundary, Boundary::Lambda);
        let outer = std::mem::replace(&mut self.body.ret, ret);
        let unwinds = self.body.unwinds.replace(Vec::new());
        let exits = self.body.exits.replace(Vec::new());
        let ty = check(self);
        let unwound = std::mem::replace(&mut self.body.unwinds, unwinds).unwrap_or_default();
        let left = std::mem::replace(&mut self.body.exits, exits).unwrap_or_default();
        let mut ty = self.result_of(at, ty, left);
        let settled = ret.filter(|&x| self.nothing_left(ty) && !self.unsolved(Some(x)));
        self.unwound(at, settled.or(ty), unwound);
        if let Some(found) = ty {
            ty = Some(self.resolved(found));
        }
        self.body.ret = outer;
        self.body.boundary = boundary;
        ty
    }

    /// The type of a body at `at` that ends in `ty` and also leaves by `exits`.
    pub(super) fn result_of(&mut self, at: Pos, ty: Ty, mut exits: Vec<Exit>) -> Ty {
        if exits.is_empty() {
            return ty;
        }
        let mut result = ty;
        let declared = self.body.ret.filter(|&x| !self.unsolved(Some(x)));
        if let Some(declared) = declared {
            let own = Exit {
                ty,
                pos: at,
                is_break: false,
            };
            exits.insert(0, own);
            result = Some(declared);
        }
        for exit in exits {
            let Some(next) = exit.ty.filter(|&x| !self.is_never(x)) else {
                continue;
            };
            let Some(have) = result.filter(|&x| !self.is_never(x)) else {
                result = Some(next);
                continue;
            };
            if self.unify(Mode::Same, have, next) {
                if declared.is_none() {
                    result = Some(self.embeds_join(have, next));
                }
                continue;
            }
            if declared.is_some() && self.unify(Mode::Assign, have, next) {
                continue;
            }
            if declared.is_none() {
                if let Some(joined) = self.subtype_join(have, next) {
                    result = Some(joined);
                    continue;
                }
            }
            let what = if exit.is_break {
                Misfit::Breaks
            } else {
                Misfit::Leaves
            };
            self.mismatch(what, exit.pos, have, next);
        }
        result
    }

    /// Makes the error a lambda's result holds the one its `try`s leave with,
    /// and reports a `try` that the result has no place for. `at` is where the
    /// lambda is.
    fn unwound(&mut self, at: Pos, ty: Ty, unwinds: Vec<Unwind>) {
        let Some((first, whole)) = unwinds.first().zip(ty) else {
            return;
        };
        let whole = self.resolved(whole);
        if self.is_never(whole) || matches!(self.kind(whole), TypeKind::Var(_) | TypeKind::Param(_))
        {
            return;
        }
        let into = self.held(whole).map(|x| x.0);
        let bad = match into {
            Some(into) => unwinds.iter().find(|x| x.from != into),
            None => Some(first),
        };
        if let Some(bad) = bad {
            let from = match bad.from {
                Item::Option => "an Option",
                _ => "a Result",
            };
            let either = into.is_some();
            let ty = whole;
            let problem = BadExit::OutOfLambda { from, ty, either };
            self.problem(bad.pos, Problem::BadExit(problem));
            return;
        }
        let errors: Vec<TypeId> = unwinds.iter().filter_map(|x| x.error).collect();
        let args = ty.and_then(|ty| self.args_of(ty, Item::Result));
        let (Some(&[_, error]), Some((&first, rest))) = (args, errors.split_first()) else {
            return;
        };
        let theirs = rest.iter().map(|&next| (first, next));
        for (one, other) in theirs.chain([(error, first)]) {
            if !self.attempt(Mode::Same, one, other) {
                let (one, other) = (self.resolved(one), self.resolved(other));
                let problem = BadExit::TwoErrors { one, other };
                return self.problem(at, Problem::BadExit(problem));
            }
        }
    }

    fn lambda_body(&mut self, at: Pos, body: &'a Syntax<Block>, ret: Ty, want: Ty) -> Ty {
        let expected = self.body.expected.take();
        let no_value = ret.is_some_and(|x| self.is_unit(x));
        let ty = self.in_function(at, ret, |c| {
            if no_value && tail(&body.kind).is_some_and(ends_in_dbg) {
                c.returning_block(body)
            } else {
                c.block(body, want)
            }
        });
        self.body.expected = expected;
        ty
    }

    /// What the last expression of a lambda is asked for: what the lambda is
    /// to return, when that says anything about it.
    fn tail_want(&mut self, ret: Ty, body: &Block) -> Ty {
        let ret = ret.filter(|&x| !self.is_unit(x))?;
        if !self.has_params(ret) && !self.open(ret) {
            return Some(ret);
        }
        let of_struct = self.any_part(ret, |program, kind| match kind {
            TypeKind::Record(_) => true,
            TypeKind::Named(decl, _) => {
                program.decls[*decl].kind == crate::program::DeclKind::Struct
            }
            _ => false,
        });
        let literal = tail(body).is_some_and(holds_struct);
        (of_struct && literal).then_some(ret)
    }

    /// A lambda whose place says nothing of its type. `alone` says that the
    /// place asks for no other type either, so a parameter with none is an
    /// error.
    pub(super) fn lambda(&mut self, head: &Head, x: &'a Lambda, alone: bool) -> Ty {
        let id = head.id;
        self.in_scope(upto(head, x.end), None, |c| {
            let mut params = Vec::new();
            let mut unknown = false;
            for (i, param) in x.params.iter().enumerate() {
                let peers = c.body.peers.get(&id);
                let of_peers = peers.and_then(|x| x.get(i).copied().flatten());
                let ty = c.lambda_param(param, of_peers, false);
                let says_none = param.type_annotation.is_none() && param.default.is_none();
                if ty.is_none() && says_none && param.destructure.is_none() && alone {
                    let name = c.intern(&param.name);
                    let in_item = c.body.peers.contains_key(&id);
                    c.problem(param.pos, Problem::UntypedParam { name, in_item });
                    unknown = true;
                }
                params.push(ty.unwrap_or_else(|| c.hole()));
            }
            let problems = c.program().diagnostics.len();
            let ret = c.lambda_body(head.pos, &x.body, None, None);
            let ret = c.result_or_unit(ret, problems)?;
            (!unknown).then(|| c.lambda_type(x, &params, ret))
        })
    }

    /// The type of a lambda's body, which is nothing's when it has none and
    /// no error was found in it since there were `problems` of them.
    fn result_or_unit(&mut self, ty: Ty, problems: usize) -> Ty {
        if ty.is_some() || self.program().diagnostics.len() > problems {
            return ty;
        }
        Some(self.unit())
    }

    fn lambda_type(&mut self, x: &Lambda, params: &[TypeId], ret: TypeId) -> TypeId {
        let defaults = x.params.iter().filter(|x| x.default.is_some()).count() as u32;
        self.program().types.intern(TypeKind::Func(FuncType {
            params: params.into(),
            ret,
            defaults,
            wheres: Box::default(),
        }))
    }

    /// Defines a lambda's parameter, whose place gives it `want`. One is
    /// `extra` when its place asks for a function of fewer, which is the error.
    fn lambda_param(&mut self, param: &'a Param, want: Ty, extra: bool) -> Ty {
        let env = self.type_env();
        let written = param.type_annotation.as_deref();
        let mut ty = match written {
            Some(written) => {
                let ty = self.declared.resolve(&env, written, Bare::Filled);
                if let (Some(ty), Some(want)) = (ty, want) {
                    if self.open(want) {
                        self.attempt(Mode::Same, want, ty);
                    }
                }
                ty
            }
            None => want,
        };
        if let Some(pattern) = &param.destructure {
            if ty.is_none() {
                let before = self.program().diagnostics.len();
                ty = self.declared.pattern_type(&env, pattern);
                if extra || param.default.is_some() {
                    self.program().diagnostics.truncate(before);
                }
            }
            if let Some(default) = &param.default {
                let place = Closed::Param(self.param_label(param));
                ty = self.closed_to(place, |c| match ty {
                    Some(ty) => c.expr_as(default, ty).and(Some(ty)),
                    None => c.expr(default),
                });
            }
            match ty {
                Some(_) => self.must_match(pattern, ty, Matched::Param),
                None => {
                    self.bound_once(pattern);
                    self.pattern(pattern, None);
                }
            }
            return ty;
        }
        if let Some(default) = &param.default {
            let of_param = ty.is_none_or(|ty| {
                let ty = self.resolved(ty);
                matches!(self.kind(ty), TypeKind::Param(_)) && self.foreign(ty)
            });
            let place = Closed::Param(self.param_label(param));
            if written.is_none() && of_param {
                ty = self.closed_to(place, |c| c.expr(default)).or(ty);
            } else if let Some(ty) = ty {
                let label = self.param_label(param);
                self.default_value(default, ty, param.pos, place, Misfit::Default(label));
            }
        }
        self.define(&param.name, param.pos, LocalKind::Param, ty);
        ty
    }

    /// `ty` with a hole for each type parameter the call around it has yet
    /// to solve, the same hole for the same one.
    pub(super) fn opened(&mut self, ty: TypeId, open: &mut Vec<(ParamId, TypeId)>) -> TypeId {
        let ty = self.resolved(ty);
        let mut foreign = Vec::new();
        let own = &self.body.env.params;
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Param(param) = kind {
                if !own.iter().any(|x| x.1 == *param) {
                    foreign.push(*param);
                }
            }
        });
        for param in foreign {
            if !open.iter().any(|x| x.0 == param) {
                let hole = self.hole();
                open.push((param, hole));
            }
        }
        let (params, holes): (Vec<ParamId>, Vec<TypeId>) = open.iter().copied().unzip();
        self.program().types.substitute(ty, &params, &holes)
    }

    /// A lambda where a function of type `want` is asked for.
    pub(super) fn lambda_as(&mut self, head: &Head, x: &'a Lambda, want: &FuncType) -> Ty {
        let id = head.id;
        self.in_scope(upto(head, x.end), None, |c| {
            let mut open = Vec::new();
            let mut params = Vec::new();
            let is_state = |x: &TypeId| matches!(c.kind(*x), TypeKind::Param(_));
            let no_state = c.body.stateless == Some(id)
                && x.params.is_empty()
                && matches!(&*want.params, [state] if is_state(state) && *state == want.ret);
            if x.params.is_empty() && !want.params.is_empty() {
                if !no_state {
                    let ty = c.program().types.intern(TypeKind::Func(want.clone()));
                    let count = want.params.len();
                    c.problem(head, Problem::TakesNothing { ty, count });
                }
                // `Iter.loop(fn -> …)` has no state.
                for &param in &want.params {
                    let param = c.resolved(param);
                    if let (true, &TypeKind::Param(id)) = (no_state, c.kind(param)) {
                        let unit = c.unit();
                        open.push((id, unit));
                    }
                    params.push(c.opened(param, &mut open));
                }
            }
            for (i, param) in x.params.iter().enumerate() {
                let asked = want.params.get(i).copied();
                let of_param = asked.is_some_and(|x| matches!(c.kind(x), TypeKind::Param(_)));
                let asked = match asked {
                    Some(asked) if param.default.is_none() || !of_param => {
                        Some(c.opened(asked, &mut open))
                    }
                    other => other,
                };
                let ty = c.lambda_param(param, asked, i >= want.params.len());
                if i < want.params.len() || param.default.is_none() {
                    params.push(ty.unwrap_or_else(|| c.hole()));
                }
                if let (Some(&asked), Some(ty)) = (want.params.get(i), ty) {
                    if let &TypeKind::Param(id) = c.kind(asked) {
                        if !open.iter().any(|x| x.0 == id) {
                            open.push((id, ty));
                        }
                    }
                }
            }
            c.bind_elements(id, x, &mut params, want);
            let (from, to): (Vec<ParamId>, Vec<TypeId>) = open.iter().copied().unzip();
            let ret = c.program().types.substitute(want.ret, &from, &to);
            let break_ty = c.body.break_ty.replace(ret);
            let tail = c.tail_want(Some(ret), &x.body.kind);
            let problems = c.program().diagnostics.len();
            let outer = std::mem::replace(&mut c.body.no_state, no_state);
            let ty = c.lambda_body(head.pos, &x.body, Some(ret), tail);
            c.body.break_ty = break_ty;
            c.body.no_state = outer;
            let mut ty = c.result_or_unit(ty, problems)?;
            if let (true, Some(last)) = (no_state, x.body.kind.stmts.last()) {
                let last = match &last.kind {
                    NodeKind::ExprStmt(x) => &x.expr,
                    _ => last,
                };
                if !c.without_state(last, Some(ty), true) {
                    ty = c.unit();
                }
            }
            c.close_result(ret, ty);
            Some(c.lambda_type(x, &params, ty))
        })
    }

    /// Where an interface is to be returned, what is still open in the body's
    /// type is never there: `Err` alone for an `Iter<Result<T, E>>`.
    fn close_result(&mut self, ret: TypeId, ty: TypeId) {
        let ret = self.resolved(ret);
        if self.program().as_interface(ret).is_none() {
            return;
        }
        let ty = self.resolved(ty);
        let mut open = Vec::new();
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Var(_) = kind {
                open.push(kind.clone());
            }
        });
        let Some(never) = self.never() else {
            return;
        };
        for var in open {
            let var = self.program().types.intern(var);
            self.unify(Mode::Same, var, never);
        }
    }
}
