//! Working out type parameters from values.
//!
//! A call, a constructor and a struct literal all do one thing: they have
//! declared types with type parameters in them, and values that say what the
//! parameters are. An [`Opening`] is that work for one of them.
//!
//! What a value's place asks of it may name a parameter nothing has solved
//! yet. The value is then checked against a stand-in for that parameter,
//! which is no type a value has, and [`Checker::given`] puts the parameter
//! back into what the value turned out to be.

use nomi_syntax::ast::{Node, NodeKind};

use crate::arena::{ParamId, TypeId};
use crate::elaborate::Types;
use crate::infer::Mode;
use crate::known::Item;
use crate::types::{Param, TypeKind};

use super::block::ungrouped;
use super::syntax::{argument, is_lambda};
use super::Marks;
use super::{Checker, Ty};

pub(super) struct Opening {
    pub params: Vec<ParamId>,
    pub vars: Vec<TypeId>,
    /// The declared types met so far, with the type of the value for each.
    pub met: Vec<(TypeId, TypeId)>,
    /// Which parameters an argument solved, and not the call's place.
    said: Vec<bool>,
    /// Which parameters are part of what a lambda among the arguments
    /// returns.
    pub returned: Vec<bool>,
    /// What a type argument says each parameter is, or the type that qualifies
    /// the call, whose own parameters are open. No argument makes one of them a
    /// type that this is not.
    pub written: Vec<Ty>,
    /// What the body had found before this.
    marks: Marks,
}

/// Whether `node` is made of names, literals and calls of names alone, so
/// that checking it twice costs little.
fn is_plain(node: &Node, depth: usize) -> bool {
    if depth > 8 {
        return false;
    }
    let plain = |x: &Node| is_plain(argument(x), depth + 1);
    match &ungrouped(node).kind {
        NodeKind::Ident(_)
        | NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_)
        | NodeKind::StringLit(_)
        | NodeKind::CodepointLit(_)
        | NodeKind::TypeIdent(_)
        | NodeKind::DotVariant(_) => true,
        NodeKind::Unary(x) => plain(&x.right),
        NodeKind::FieldAccess(x) => plain(&x.object),
        NodeKind::ListLit(x) => x.spreads.is_empty() && x.items.iter().all(plain),
        NodeKind::TupleLit(x) => x.items.iter().all(plain),
        NodeKind::MapLit(x) => {
            let mut entries = x.entries.iter();
            x.spreads.is_empty() && entries.all(|x| plain(&x.key) && plain(&x.value))
        }
        NodeKind::Call(x) => plain(&x.func) && x.args.iter().all(plain),
        NodeKind::StructLit(x) => x.fields.iter().all(|x| plain(&x.value)),
        _ => false,
    }
}

impl<'a> Checker<'_, 'a> {
    pub(super) fn opening(&mut self, params: &[ParamId]) -> Opening {
        let vars = self
            .body
            .infer
            .arguments(&mut self.declared.program, params);
        Opening {
            params: params.to_vec(),
            said: vec![false; vars.len()],
            returned: vec![false; vars.len()],
            written: vec![None; vars.len()],
            vars,
            met: Vec::new(),
            marks: self.marks(),
        }
    }

    /// `ty` as declared, about this opening's variables.
    pub(super) fn open_type(&mut self, of: &Opening, ty: TypeId) -> TypeId {
        self.program().types.substitute(ty, &of.params, &of.vars)
    }

    /// What stands in for `param`, with the bounds `param` has here: its own
    /// function's `where` adds to them in that function's body.
    fn twin(&mut self, param: ParamId) -> ParamId {
        let params = &mut self.declared.program.types.params;
        if let Some(&twin) = self.kept.twins.get(&param) {
            if params[twin].bounds != params[param].bounds {
                params[twin].bounds = params[param].bounds.clone();
            }
            return twin;
        }
        let twin = params.push(Param {
            twin_of: Some(param),
            ..params[param].clone()
        });
        self.kept.twins.insert(param, twin);
        twin
    }

    /// What a value for `ty` is asked for.
    pub(super) fn asked(&mut self, of: &Opening, ty: TypeId) -> TypeId {
        let ty = self.resolved(ty);
        if !self.program().types.has_vars(ty) {
            return ty;
        }
        let mut pairs = Vec::new();
        for (&param, &var) in of.params.iter().zip(&of.vars) {
            if self.resolved(var) == var && self.open(var) {
                let twin = self.twin(param);
                pairs.push((var, self.program().types.param(twin)));
            }
        }
        self.swap(ty, &pairs)
    }

    /// The type of a value that was asked for an [`Checker::asked`] type.
    pub(super) fn given(&mut self, of: &Opening, ty: TypeId) -> TypeId {
        let ty = self.resolved(ty);
        if !self.program().types.has_params(ty) {
            return ty;
        }
        let mut pairs = Vec::new();
        for (param, &var) in of.params.iter().zip(&of.vars) {
            if let Some(&twin) = self.kept.twins.get(param) {
                pairs.push((self.program().types.param(twin), var));
            }
        }
        self.swap(ty, &pairs)
    }

    fn swap(&mut self, ty: TypeId, pairs: &[(TypeId, TypeId)]) -> TypeId {
        self.program().types.map(ty, &mut |_, part| {
            let found = pairs.iter().find(|x| x.0 == part);
            found.map(|x| x.1)
        })
    }

    pub(super) fn is_solved(&mut self, var: TypeId) -> bool {
        self.resolved(var) != var
    }

    /// What the argument `node`, for a parameter of type `ty`, is asked for.
    /// A literal is read by the base of what earlier arguments said, so that
    /// `max(count, 0)` is no error where `count` is a `PositiveInt`.
    pub(super) fn asked_by(&mut self, of: &Opening, ty: TypeId, node: &'a Node) -> TypeId {
        let node = argument(node);
        if !of.said.contains(&true) {
            return self.asked(of, ty);
        }
        if !self.holds_literal(node) {
            let wider = self.wider_for(of, ty, node);
            return wider.unwrap_or_else(|| self.asked(of, ty));
        }
        let own = of.vars.iter().position(|&x| x == ty);
        if own.is_some_and(|x| of.said[x]) {
            let solved = self.resolved(ty);
            if self.program().is_subtype(solved) {
                let mut all = vec![solved];
                all.extend(self.program().ancestors(solved));
                if let Some(ty) = all.into_iter().find(|&x| self.literal_fits(node, x)) {
                    return ty;
                }
            }
        }
        let mut pairs = Vec::new();
        for (&var, &said) in of.vars.iter().zip(&of.said) {
            if said && self.is_solved(var) {
                pairs.push((var, self.without_subtypes(var)));
            }
        }
        let ty = self.swap(ty, &pairs);
        self.asked(of, ty)
    }

    /// The type `node`, a literal of names and calls, is asked for when by
    /// itself it is of a type that also holds what the earlier arguments
    /// are.
    fn wider_for(&mut self, of: &Opening, ty: TypeId, node: &'a Node) -> Ty {
        let literal = matches!(
            ungrouped(node).kind,
            NodeKind::ListLit(_) | NodeKind::MapLit(_) | NodeKind::TupleLit(_)
        );
        if self.probing || !literal || !is_plain(node, 0) {
            return None;
        }
        let mut pairs = Vec::new();
        for (i, &var) in of.vars.iter().enumerate() {
            if of.said[i] && self.any_part_is(ty, var) {
                let twin = self.twin(of.params[i]);
                pairs.push((var, self.program().types.param(twin)));
            }
        }
        if pairs.is_empty() {
            return None;
        }
        let open = self.swap(ty, &pairs);
        let open = self.asked(of, open);
        self.probing = true;
        let have = self.peek(node, Some(open));
        self.probing = false;
        let have = have.filter(|&x| self.concrete(Some(x)))?;
        let before = self.body.infer.snapshot();
        let was: Vec<TypeId> = of.vars.iter().map(|&x| self.resolved(x)).collect();
        let fits = self.solves(of, ty, have);
        let now = of.vars.iter().map(|&x| self.resolved(x));
        let now: Vec<TypeId> = now.collect();
        let mut both = was.iter().zip(&now).zip(&of.vars);
        let wider = fits && both.any(|((was, now), var)| was != var && was != now);
        let asked = wider.then(|| self.asked(of, ty));
        self.body.infer.rollback(before);
        asked
    }

    pub(super) fn any_part_is(&mut self, ty: TypeId, part: TypeId) -> bool {
        let mut found = false;
        self.program().types.map(ty, &mut |_, x| {
            found |= x == part;
            None
        });
        found
    }

    /// Whether `ty` is what `written` says, whatever its open parts were solved
    /// by before.
    fn is_still(&mut self, written: TypeId, ty: TypeId) -> bool {
        let mut open = Vec::new();
        self.program().types.map(written, &mut |types, x| {
            if matches!(types.kind(x), TypeKind::Var(_)) {
                open.push(x);
            }
            None
        });
        let open: Vec<_> = open.into_iter().map(|x| (x, self.hole())).collect();
        let written = self.swap(written, &open);
        self.would(Mode::Strict, written, ty)
    }

    /// Solves the parameters in `declared` by a value of `have`. False when
    /// it does not fit, or fits only by making an earlier one not to.
    fn solves(&mut self, of: &Opening, declared: TypeId, have: TypeId) -> bool {
        let before: Vec<TypeId> = of.vars.iter().map(|&x| self.resolved(x)).collect();
        let point = self.body.infer.snapshot();
        let mut fits = self.unify(Mode::Assign, declared, have);
        if fits {
            let mut widened = false;
            for (i, (&var, &was)) in of.vars.iter().zip(&before).enumerate() {
                // What the value says of a part of it is no other type.
                if was != var && self.resolved(var) != self.resolved(was) {
                    widened = true;
                    fits &= of.written[i].is_none_or(|x| self.is_still(x, var));
                }
            }
            if fits && widened {
                let met = of.met.clone();
                fits = met
                    .into_iter()
                    .all(|(declared, have)| self.would(Mode::Assign, declared, have));
            }
        }
        if !fits {
            self.body.infer.rollback(point);
        }
        fits
    }

    /// Solves the parameters in `declared` by the argument `node` of `have`.
    /// False when it does not fit.
    pub(super) fn meet(
        &mut self,
        of: &mut Opening,
        declared: TypeId,
        have: TypeId,
        node: &'a Node,
    ) -> bool {
        let have = self.given(of, have);
        let target = self.resolved(declared);
        if let TypeKind::Partial(inner) = *self.kind(target) {
            // A record that names a field of an opaque struct has its error.
            if let TypeKind::Record(fields) = self.kind(have).clone() {
                let first = fields.first().map(|x| x.0);
                if first.is_some_and(|x| self.refuse_opaque_field(node.head.pos, inner, x)) {
                    return true;
                }
            }
            return self.open(inner) || self.changes(inner, have);
        }
        let before: Vec<TypeId> = of.vars.iter().map(|&x| self.resolved(x)).collect();
        let fits = self.solves(of, declared, have);
        of.met.push((declared, have));
        for (i, was) in before.into_iter().enumerate() {
            let var = of.vars[i];
            let now = self.resolved(var);
            if now == was {
                continue;
            }
            of.said[i] = true;
            if !fits || !of.returned[i] || is_lambda(node) {
                continue;
            }
            // `Iter.reduce(xs, 0, …)` is not of the subtype its first value
            // is one of.
            let base = self.without_subtypes(now);
            if base != now {
                let ty = self.swap(declared, &[(var, base)]);
                if self.would(Mode::Assign, ty, have) {
                    self.body.infer.settle(&self.declared.program, var, base);
                }
            }
        }
        fits
    }

    /// What each parameter would be if a `declared` were an `expected`. None
    /// when it could not be, and in place of each that this does not say.
    pub(super) fn trial(
        &mut self,
        of: &Opening,
        expected: TypeId,
        declared: TypeId,
    ) -> Option<Vec<Ty>> {
        let before = self.body.infer.snapshot();
        let fits = self.unify(Mode::Assign, expected, declared);
        let mut out = Vec::new();
        for &var in &of.vars {
            let ty = self.resolved(var);
            let known = ty != var && !self.any_var(ty, &of.vars);
            out.push(known.then_some(ty));
        }
        self.body.infer.rollback(before);
        fits.then_some(out)
    }

    pub(super) fn any_var(&mut self, ty: TypeId, vars: &[TypeId]) -> bool {
        let mut open = Vec::new();
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Var(_) = kind {
                open.push(kind.clone());
            }
        });
        let mut open = open.into_iter();
        open.any(|x| vars.contains(&self.program().types.intern(x)))
    }

    /// Solves each variable that is still open by its place in `with`.
    pub(super) fn fill(&mut self, vars: &[TypeId], with: &[Ty]) {
        for (&var, ty) in vars.iter().zip(with) {
            if let (Some(ty), false) = (*ty, self.is_solved(var)) {
                self.unify(Mode::Same, var, ty);
            }
        }
    }

    /// Solves the arguments of the interfaces that solved parameters
    /// implement: `T: Iter<E>` as a `List<Int>` says `E`.
    pub(super) fn solve_bounds(&mut self, of: &Opening, wheres: &[(ParamId, Box<[TypeId]>)]) {
        for (i, &param) in of.params.iter().enumerate() {
            let wheres = wheres.iter().filter(|x| x.0 == param);
            let also = wheres.flat_map(|x| x.1.iter().copied());
            let also: Vec<TypeId> = also.collect();
            // What is still open is asked for what the `where` asks.
            let var = self.resolved(of.vars[i]);
            let asked = also.iter().map(|&x| self.open_type(of, x)).collect();
            self.body.infer.ask(&self.declared.program, var, asked);
            if !self.is_solved(of.vars[i]) {
                continue;
            }
            let mut bounds = self.program().types.params[param].bounds.clone();
            bounds.extend(also);
            for bound in bounds {
                let bound = self.open_type(of, bound);
                if self.open(bound) {
                    self.attempt(Mode::Assign, bound, of.vars[i]);
                }
            }
        }
    }

    /// Ends the opening, whose value is of `ty`. A parameter nothing solved
    /// is a hole for what follows to fill.
    pub(super) fn close(&mut self, of: &Opening, ty: TypeId) -> TypeId {
        let mut pairs = Vec::new();
        for (param, &var) in of.params.iter().zip(&of.vars) {
            if let Some(&twin) = self.kept.twins.get(param) {
                pairs.push((self.program().types.param(twin), var));
            }
        }
        if !pairs.is_empty() {
            for node in self.body.values.since(of.marks.values) {
                let Some(&ty) = self.body.values.get(node) else {
                    continue;
                };
                if self.program().types.has_params(ty) {
                    let ty = self.swap(ty, &pairs);
                    self.body.values.set(node, ty);
                }
            }
            for at in self.body.steps.since(of.marks.steps) {
                let Some(mut step) = self.body.steps.get(at).cloned() else {
                    continue;
                };
                step.types(&mut |ty| self.swap(ty, &pairs));
                self.body.steps.set(at, step);
            }
        }
        self.body.infer.leave_open(&self.declared.program, &of.vars);
        self.resolved(ty)
    }

    /// Whether `ty` is known whole.
    pub(super) fn concrete(&mut self, ty: Ty) -> bool {
        ty.is_some_and(|ty| !self.has_params(ty) && !self.open(ty))
    }

    /// Whether a number literal could take a type that `ty` holds.
    pub(super) fn holds_number_type(&mut self, ty: TypeId) -> bool {
        let ty = self.without_subtypes(ty);
        self.any_part(ty, |program, kind| match kind {
            TypeKind::Named(decl, _) => matches!(
                program.known.item(*decl),
                Some(Item::Float | Item::Decimal | Item::Byte)
            ),
            _ => false,
        })
    }
}
