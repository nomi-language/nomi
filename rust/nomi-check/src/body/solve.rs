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

use crate::arena::{ParamId, TypeId};
use crate::infer::Mode;
use crate::known::Item;
use crate::types::TypeKind;

use super::answers::Mark;
use super::{Checker, Ty};

pub(super) struct Opening {
    pub params: Vec<ParamId>,
    pub vars: Vec<TypeId>,
    /// The declared types met so far, with the type of the value for each.
    pub met: Vec<(TypeId, TypeId)>,
    /// What the body had found before this.
    mark: Mark,
}

impl Checker<'_, '_> {
    pub(super) fn opening(&mut self, params: &[ParamId]) -> Opening {
        let vars = self.body.infer.arguments(self.declared.program, params);
        Opening {
            params: params.to_vec(),
            vars,
            met: Vec::new(),
            mark: self.body.values.mark(),
        }
    }

    /// `ty` as declared, about this opening's variables.
    pub(super) fn open_type(&mut self, of: &Opening, ty: TypeId) -> TypeId {
        self.program().types.substitute(ty, &of.params, &of.vars)
    }

    fn twin(&mut self, param: ParamId) -> ParamId {
        if let Some(&twin) = self.twins.get(&param) {
            return twin;
        }
        let params = &mut self.declared.program.types.params;
        let twin = params[param].clone();
        let twin = params.push(twin);
        self.twins.insert(param, twin);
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
            if self.resolved(var) == var {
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
            if let Some(&twin) = self.twins.get(param) {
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

    /// Solves the parameters in `declared` by a value of `have`. False when
    /// the value does not fit, or fits only by making an earlier one not to.
    pub(super) fn meet(&mut self, of: &mut Opening, declared: TypeId, have: TypeId) -> bool {
        let have = self.given(of, have);
        let vars = of.vars.clone();
        let before: Vec<TypeId> = vars.iter().map(|&x| self.resolved(x)).collect();
        let point = self.body.infer.snapshot();
        let mut fits = self.unify(Mode::Assign, declared, have);
        if fits {
            let mut widened = false;
            for (&var, &was) in vars.iter().zip(&before) {
                widened |= was != var && self.resolved(var) != was && !self.open(was);
            }
            if widened {
                let met = of.met.clone();
                fits = met
                    .into_iter()
                    .all(|(declared, have)| self.would(Mode::Assign, declared, have));
            }
        }
        if !fits {
            self.body.infer.rollback(point);
        }
        of.met.push((declared, have));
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
    pub(super) fn solve_bounds(&mut self, of: &Opening) {
        for (i, &param) in of.params.iter().enumerate() {
            if !self.is_solved(of.vars[i]) {
                continue;
            }
            let bounds = self.program().types.params[param].bounds.clone();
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
            if let Some(&twin) = self.twins.get(param) {
                pairs.push((self.program().types.param(twin), var));
            }
        }
        if !pairs.is_empty() {
            for node in self.body.values.since(of.mark) {
                let Some(&ty) = self.body.values.get(node) else {
                    continue;
                };
                if self.program().types.has_params(ty) {
                    let ty = self.swap(ty, &pairs);
                    self.body.values.set(node, ty);
                }
            }
        }
        self.body.infer.leave_open(self.declared.program, &of.vars);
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
