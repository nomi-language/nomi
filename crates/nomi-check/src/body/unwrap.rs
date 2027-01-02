//! `try` and `must`.

use nomi_syntax::ast::{Node, VariantKind};

use crate::arena::TypeId;
use crate::diagnostic::Problem;
use crate::elaborate::{Display, Must, Step, Through, Try};
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::program::Shape;

use super::waits::Wait;
use super::{Boundary, Checker, Ty, Unwind};

impl<'a> Checker<'_, 'a> {
    /// What an `Option` or a `Result` holds.
    pub(super) fn held(&mut self, ty: TypeId) -> Option<(Item, Vec<TypeId>)> {
        let ty = self.resolved(ty);
        for item in [Item::Option, Item::Result] {
            if let Some(args) = self.args_of(ty, item) {
                return Some((item, args.to_vec()));
            }
        }
        None
    }

    /// Notes that the `op` that `node` is gives a `value`, if that is not known
    /// yet.
    fn gives(&mut self, node: &Node, op: &'static str, value: TypeId) {
        if self.is_var(value) {
            let wait = Wait::Unwrap { op, gives: value };
            self.body.waits.set(node.head.id, wait);
        }
    }

    /// The value of a `must` over a value of `ty`, which `value` made: that,
    /// given what `piped` is, when the `must` is a stage.
    pub(super) fn payload(
        &mut self,
        node: &'a Node,
        piped: Option<&Node>,
        value: &Node,
        ty: Ty,
    ) -> Ty {
        let ty = ty?;
        let held = self.held(ty);
        let failure = match &held {
            Some((Item::Result, args)) => args.get(1).map(|x| Display::of(*x)),
            _ => None,
        };
        self.note(node.head.id, Step::Must(Must { ty, failure }));
        match held {
            Some((_, args)) => {
                let value = args.first().copied()?;
                self.gives(node, "must", value);
                Some(value)
            }
            None => {
                let ty = self.told(ty);
                let mut value = self.written(value);
                if let Some(piped) = piped {
                    value = format!("{} |> {value}", self.written(piped)).into();
                }
                let help = match self.is(Some(ty), Item::Bool) {
                    true => format!(
                        "to stop the program when `{value}` is False, write `assert {value}`"
                    ),
                    false => "remove the `must`: the value is not wrapped".into(),
                };
                let problem = Problem::MustOfPlain { value, ty };
                self.problem_helped(node.head.pos, problem, Some(help), None);
                None
            }
        }
    }

    /// `try` where a `want` is asked for.
    pub(super) fn try_as(&mut self, node: &'a Node, value: &'a Node, want: TypeId) -> Ty {
        let hole = self.hole();
        let asked = self.std(Item::Result, &[want, hole])?;
        let ty = self.expr_as(value, asked);
        // Nothing asks for the error, and an `Option` has none.
        if let Some((from, args)) = ty.and_then(|x| self.held(x)) {
            let place = match args.get(1) {
                Some(&error) => self.std(from, &[want, error]),
                None => self.std(from, &[want]),
            };
            place.into_iter().for_each(|x| self.asks(value, x));
        }
        self.tried(node, ty)
    }

    /// The value of a `try` over a value of `ty`, whose error leaves the
    /// function.
    pub(super) fn tried(&mut self, node: &'a Node, ty: Ty) -> Ty {
        let ty = ty?;
        let pos = node.head.pos;
        let Some((from, args)) = self.held(ty) else {
            let ty = self.told(ty);
            let help = self.already(node, ty);
            let problem = Problem::TryOfPlain { ty };
            self.problem_helped(pos, problem, help, None);
            return None;
        };
        let value = args.first().copied()?;
        self.gives(node, "try", value);
        let error = args.get(1).copied();
        if self.cannot_leave(pos, "try") {
            return Some(value);
        }
        let mut converts = None;
        if let Some(unwinds) = &mut self.body.unwinds {
            unwinds.push(Unwind { pos, from, error });
            self.note_try(node, ty, None);
            return Some(value);
        }
        if let Boundary::Function(_) = self.body.boundary {
            converts = self.leaves_with(pos, from, error);
        }
        self.note_try(node, ty, converts);
        Some(value)
    }

    fn note_try(&mut self, node: &Node, ty: TypeId, converts: Option<Through>) {
        if let Some(within) = self.within() {
            let step = Try {
                ty,
                converts,
                within,
            };
            self.note(node.head.id, Step::Try(step));
        }
    }

    /// Reports a `try` whose function does not return what it leaves with.
    /// Gives the use of `From` that makes its error the function's.
    fn leaves_with(
        &mut self,
        pos: nomi_syntax::token::Pos,
        from: Item,
        error: Ty,
    ) -> Option<Through> {
        let ret = self.body.ret?;
        let returned = self.held(ret);
        let Some((into, args)) = returned.filter(|x| x.0 == from) else {
            let ty = self.resolved(ret);
            self.problem(pos, Problem::TryCannotLeave { from, ty });
            return None;
        };
        let (Item::Result, Some(have), Some(&want)) = (into, error, args.get(1)) else {
            return None;
        };
        if self.attempt(Mode::Assign, want, have) {
            return None;
        }
        if self.converts(want, have) {
            return Some(Through {
                interface: self.known(Item::From)?,
                receiver: want,
                args: vec![have],
                reach: None,
            });
        }
        let returned = self.resolved(ret);
        let (to, of) = (self.resolved(want), self.resolved(have));
        let what = Misfit::Error {
            returned,
            converts: self.could_convert(to, of),
        };
        self.mismatch(what, pos, want, have);
        None
    }

    /// The stage that makes an error `have` the enum `want`, where one variant
    /// holds it.
    pub(super) fn wrapped_error(&mut self, want: TypeId, have: TypeId) -> Option<String> {
        let decl = self.named(want).filter(|x| x.1.is_empty())?.0;
        let variants = match self.program().type_decl(decl).map(|x| &x.shape) {
            Some(Shape::Enum { variants }) => variants.clone(),
            _ => return None,
        };
        let mut takes = Vec::new();
        for variant in variants {
            let of = self.variant(variant);
            let of = of.filter(|x| x.kind == VariantKind::Positional);
            if let Some(data) = of.and_then(|x| x.data) {
                takes.extend(self.would(Mode::Assign, data, have).then_some(variant));
            }
        }
        let &[variant] = &takes[..] else {
            return None;
        };
        let of = self.program().display(want);
        let of = format!("{of}.{}", self.text(self.name_of(variant)));
        Some(format!(
            "wrap the error in `{of}`: `|> try Result.map_err({of})`"
        ))
    }

    /// Whether a program may write `impl From<have> for want`: one of the two
    /// is a type of its own, and `have` is no enum that embeds the other, which
    /// a value of it may not hold.
    fn could_convert(&mut self, want: TypeId, have: TypeId) -> bool {
        if self.program().embeds(have, want) {
            return false;
        }
        [want, have].into_iter().any(|x| {
            let Some((decl, _)) = self.named(x) else {
                return false;
            };
            let file = self.program().decls[decl].file;
            &*self.declared.sources[file].package != "std"
        })
    }

    /// Whether `impl From<have> for want` makes one error the other.
    fn converts(&mut self, want: TypeId, have: TypeId) -> bool {
        let Some(from) = self.known(Item::From) else {
            return false;
        };
        let found = self.impls_for(from, want);
        let mut found = found.into_iter().filter_map(|x| x.1.first().copied()?);
        found.any(|x| self.would(Mode::Assign, x, have))
    }
}
