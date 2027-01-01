//! What a body comes back to once it knows a type.
//!
//! A value may be used before its type is known: where a fold starts from
//! `None`, the type of its state is what the callback gives, and the callback
//! reads the state first. A rule that needs the type notes what it has to
//! check in `Body::waits`, and goes on with a type variable for what that
//! gives. It is checked when the call around it has solved its type
//! parameters, or when the body ends, by the code that checks it where the
//! type is known. What nothing decides is an error ([`super::undetermined`]).

use nomi_syntax::ast::{Ident, Node, Syntax};

use crate::arena::TypeId;
use crate::elaborate::{Step, StepKind, Through};
use crate::infer::Mode;
use crate::types::TypeKind;

use super::answers::Mark;
use super::operator::Operation;
use super::{Checker, Ty};

/// What waits, by the node it is about.
#[derive(Clone, Copy)]
pub(super) enum Wait<'a> {
    /// A `must` or a `try`, with which it is. It has nothing to check, and is
    /// an error where what it `gives` stays open.
    Unwrap { op: &'static str, gives: TypeId },
    /// A member of a value.
    Member(Member<'a>),
    /// An operator whose left operand says which impl it is by.
    Operator {
        of: Operation<'a>,
        left: TypeId,
        right: TypeId,
        want: Ty,
        gives: TypeId,
    },
}

/// `object.field`, which is `node`, where `object` is an `of`.
#[derive(Clone, Copy)]
pub(super) struct Member<'a> {
    pub node: &'a Node,
    pub object: &'a Node,
    pub field: &'a Syntax<Ident>,
    pub of: TypeId,
    pub gives: TypeId,
}

impl Wait<'_> {
    /// The type that it waits for.
    fn on(&self) -> Option<TypeId> {
        match self {
            Wait::Unwrap { .. } => None,
            Wait::Member(x) => Some(x.of),
            Wait::Operator { left, .. } => Some(*left),
        }
    }
}

impl<'a> Checker<'_, 'a> {
    /// Whether the variable `ty` is for what something that waits gives, and
    /// so is not for what stands beside it to decide.
    pub(super) fn is_awaited(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        for at in self.body.waits.since(Mark::default()) {
            let (gives, on) = match self.body.waits.get(at) {
                Some(Wait::Member(x)) => (x.gives, x.of),
                Some(Wait::Operator { gives, left, .. }) => (*gives, *left),
                Some(Wait::Unwrap { .. }) | None => continue,
            };
            if self.resolved(gives) == ty && self.resolved(on) != ty {
                return true;
            }
        }
        false
    }

    /// Checks what waited for a type that is known now.
    pub(super) fn settle_waits(&mut self) {
        loop {
            let mut settled = false;
            for at in self.body.waits.since(Mark::default()) {
                let Some(&wait) = self.body.waits.get(at) else {
                    continue;
                };
                if wait.on().is_none_or(|x| self.is_var(x)) {
                    continue;
                }
                self.body.waits.take(at);
                match wait {
                    Wait::Unwrap { .. } => {}
                    Wait::Member(x) => self.settle_member(x),
                    Wait::Operator {
                        of,
                        left,
                        right,
                        want,
                        gives,
                    } => self.settle_operator(&of, (left, right), want, gives),
                }
                settled = true;
            }
            if !settled {
                return;
            }
        }
    }

    /// Takes each operator whose operands nothing decided to give what they
    /// are, so that `fn a, b -> a + b + 1` is of `Int`s. With a type `of`,
    /// only those whose types are a part of it.
    pub(super) fn assume(&mut self, of: Ty) {
        loop {
            let mut assumed = false;
            for at in self.body.waits.since(Mark::default()) {
                let Some(&Wait::Operator {
                    left, right, gives, ..
                }) = self.body.waits.get(at)
                else {
                    continue;
                };
                if !of.is_none_or(|x| self.turns_on(x, [left, gives])) {
                    continue;
                }
                for other in [right, gives] {
                    if self.resolved(left) != self.resolved(other) {
                        self.attempt(Mode::Same, left, other);
                        // What has an error agrees with anything.
                        assumed |= self.resolved(left) == self.resolved(other);
                    }
                }
                self.settle_waits();
            }
            if !assumed {
                return;
            }
        }
    }

    /// Whether a variable of `vars` is in `ty`.
    fn turns_on(&mut self, ty: TypeId, vars: [TypeId; 2]) -> bool {
        let vars = vars.map(|x| {
            let x = self.resolved(x);
            self.kind(x).clone()
        });
        self.any_part(ty, |_, kind| {
            matches!(kind, TypeKind::Var(_)) && vars.contains(kind)
        })
    }

    fn settle_member(&mut self, x: Member<'a>) {
        let (at, pos) = (x.node.head.id, x.field.head.pos);
        let ty = self.value_member((at, pos), x.object, x.of, &x.field.kind.name);
        let Some(ty) = ty.filter(|&x| !self.is_refused(x)) else {
            return self.refused(x.gives);
        };
        if !self.fits(x.gives, ty) {
            self.mismatch("type mismatch", x.node, x.gives, ty);
        }
        self.record(x.node, Some(ty));
        // What read it meanwhile took it for what it was used as, which may be
        // an interface that it implements.
        let is_placed = self.body.steps.get((at, StepKind::Place)).is_some();
        if !is_placed && self.resolved(x.gives) != self.resolved(ty) {
            self.asks(x.node, x.gives);
        }
    }

    fn settle_operator(
        &mut self,
        of: &Operation<'a>,
        (left, right): (TypeId, TypeId),
        want: Ty,
        gives: TypeId,
    ) {
        let (left, right) = self.operand_types(left, right);
        let (ty, through) = self.operator(of, left, right, want);
        if let Some(through) = through {
            self.chosen(of, through);
        }
        match ty.filter(|&x| !self.is_refused(x)) {
            Some(ty) if !self.fits(gives, ty) => {
                self.mismatch("type mismatch", of.pos, gives, ty);
            }
            Some(_) => {}
            None => self.refused(gives),
        }
    }

    /// Puts the impl that the operator `of` is by into what was noted of it.
    fn chosen(&mut self, of: &Operation<'a>, through: Through) {
        for kind in [StepKind::Operator, StepKind::Call] {
            let mut step = self.body.steps.get((of.at, kind)).cloned();
            let noted = match &mut step {
                Some(Step::Operator(x)) => Some(x),
                Some(Step::Call(x)) => x.through.as_mut(),
                _ => None,
            };
            if let Some(noted) = noted {
                let receiver = noted.receiver;
                *noted = Through {
                    receiver,
                    ..through
                };
                step.into_iter().for_each(|x| self.note(of.at, x));
                return;
            }
        }
    }

    /// Makes the variable of what has an error a type that has no other.
    fn refused(&mut self, gives: TypeId) {
        let gives = self.resolved(gives);
        let unknown = self.program().types.unknown();
        self.body
            .infer
            .settle(&self.declared.program, gives, unknown);
    }
}
