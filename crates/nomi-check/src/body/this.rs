//! `self(x)`, which takes the type a default body runs for apart, or builds
//! one.
//!
//! Only a default bounded by `where self: Distinct<T>` has the form: each of
//! its implementors is a `type` over the `T`.

use nomi_syntax::ast::{self, Node};
use nomi_syntax::token::Pos;

use crate::arena::TypeId;
use crate::diagnostic::Problem;
use crate::elaborate::{Call, Fill, Step, Through};
use crate::infer::Mode;
use crate::known::Item;
use crate::misshapen::Misshapen;
use crate::program::Meaning;
use crate::types::TypeKind;

use super::{Checker, Ty};

impl<'a> Checker<'_, 'a> {
    /// What each implementor of the default around this body is over, when
    /// the default says it is a `type` over something.
    pub(super) fn self_inner(&self) -> Ty {
        let member = self.body.member?;
        let program = &self.declared.program;
        let Meaning::Member(of) = program.meaning(member) else {
            return None;
        };
        of.self_bounds.iter().find_map(|&x| {
            let (decl, args) = program.as_interface(x)?;
            let is = program.known.is(decl, Item::DistinctInterface);
            args.first().copied().filter(|_| is)
        })
    }

    /// [`Checker::self_inner`], for a `self(...)` at `pos`. Reports one that
    /// has none.
    fn admitted(&mut self, pos: Pos) -> Ty {
        let inner = self.self_inner();
        if inner.is_some() {
            return inner;
        }
        let mut help = None;
        let what = match self.body.member {
            Some(member) => {
                let name = self.name_of(member);
                Misshapen::SelfNeedsBound {
                    function: self.text(name).into(),
                }
            }
            None => {
                let holder = self
                    .body
                    .function
                    .and_then(|x| self.program().decls[x].holder);
                let owner = holder.and_then(|x| self.program().impls[x].receiver);
                let owner = owner.or(self.body.ruled);
                help = owner.and_then(|x| {
                    let ty = self.program().types.named(x, &[]);
                    self.opaque_help(ty)
                });
                let owner = owner.filter(|_| help.is_none());
                let owner = owner.map(|x| self.name_of(x));
                let owner = owner.map(|x| self.text(x).into());
                Misshapen::SelfOutsideDefault { owner }
            }
        };
        let file = self.file();
        let mut told = self.program().diagnostics.iter();
        let same = |x: &Problem| matches!(x, Problem::Misshapen(x) if *x == what);
        if !told.any(|x| x.file == file && x.pos == pos && same(&x.problem)) {
            self.problem_helped(pos, Problem::Misshapen(what), help, None);
        }
        None
    }

    fn self_type(&mut self) -> Ty {
        let (_, this) = self.body.interface?;
        Some(self.program().types.param(this))
    }

    /// `self` as a value: the function that builds one.
    pub(super) fn self_value(&mut self, pos: Pos) -> Ty {
        let inner = self.admitted(pos)?;
        let whole = self.self_type()?;
        Some(self.program().types.func(&[inner], whole))
    }

    /// What a call of `self` is through: the `Distinct` that each implementor
    /// has, which builds one.
    pub(super) fn self_through(&mut self) -> Option<Through> {
        Some(Through {
            interface: self.known(Item::DistinctInterface)?,
            receiver: self.self_type()?,
            args: vec![self.self_inner()?],
            reach: None,
        })
    }

    /// `self(x)`.
    pub(super) fn self_call(&mut self, node: &'a Node, x: &'a ast::Call) -> Ty {
        let pos = x.func.head.pos;
        let args = |c: &mut Self| {
            for arg in &x.args {
                c.expr(super::syntax::argument(arg));
            }
        };
        let Some(build) = self.self_value(pos) else {
            args(self);
            return None;
        };
        self.record(&x.func, Some(build));
        let (inner, whole) = (self.self_inner()?, self.self_type());
        let [arg] = &x.args[..] else {
            args(self);
            let got = x.args.len();
            self.misshapen(pos, Misshapen::SelfTakesOne { inner, got });
            return whole;
        };
        if let ast::NodeKind::NamedArg(_) = &arg.kind {
            args(self);
            self.misshapen(pos, Misshapen::SelfTakesOne { inner, got: 1 });
            return whole;
        }
        if let Some(have) = self.expr_as(arg, inner) {
            if !self.unify(Mode::Assign, inner, have) {
                let have = self.resolved(have);
                self.misshapen(arg, Misshapen::SelfTakes { inner, have });
            }
        }
        let call = Call {
            decl: None,
            copies: None,
            instance: Vec::new(),
            through: self.self_through(),
            slots: vec![Fill::Argument(0)],
            never_returns: false,
            unawaited: false,
        };
        self.note(node.head.id, Step::Call(call));
        whole
    }

    /// What `self(p)` leaves for `p`, of a value of `whole`.
    pub(super) fn self_taken(&mut self, pos: Pos, whole: Ty) -> Ty {
        let inner = self.admitted(pos)?;
        let this = self.body.interface.map(|x| x.1);
        let other =
            |c: &Self, x: TypeId| !matches!(c.kind(x), TypeKind::Param(x) if Some(*x) == this);
        if let Some(ty) = whole.map(|x| self.resolved(x)).filter(|&x| other(self, x)) {
            self.misshapen(pos, Misshapen::SelfTakesApart { ty });
            return None;
        }
        Some(inner)
    }
}
