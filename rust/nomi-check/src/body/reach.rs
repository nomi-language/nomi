//! What answers a use of an interface, and how a value is shown.
//!
//! An operator, a call of an interface's function and a value in an
//! interpolation ask one question: which impl is the type's. A body asks it
//! when it ends, of types that are whole.

use nomi_syntax::ast::NodeId;

use crate::arena::{ImplId, ParamId, TypeId};
use crate::elaborate::{self, Display, Fill, Form, Reach, Step, Through};
use crate::infer::Mode;
use crate::known::Item;
use crate::program::{DeclKind, ImplOrigin, Meaning, Shape};
use crate::types::TypeKind;

use super::{Checker, Ty};

/// Which of two impls of one interface for one type stands: a written one
/// before a derived one, and either before the `Debug` every opaque type has.
fn precedence(origin: ImplOrigin) -> u8 {
    match origin {
        ImplOrigin::Derive => 1,
        ImplOrigin::NameOnlyDebug => 2,
        _ => 0,
    }
}

impl Checker<'_, '_> {
    /// Makes the decisions of `step`, about the node `at`, that waited for
    /// the body's end, and says whether it has anything to say.
    pub(super) fn decide(&mut self, at: NodeId, step: &mut Step) -> bool {
        match step {
            Step::Call(x) | Step::Reference(x) | Step::Slot(x) => {
                // A function that an impl holds is the one that runs.
                let held = x.decl.and_then(|x| self.program().decls[x].holder);
                if let (Some(through), None) = (&mut x.through, held) {
                    through.reach = self.reached(through);
                    if let Some(Reach::Impl(block)) = through.reach {
                        self.own_defaults(block, x);
                    }
                }
            }
            Step::Operator(x) => x.reach = self.reached(x),
            Step::Shown(x) | Step::Failure(x) => *x = self.display(x.ty),
            Step::Place(x) => x.enters = self.enters(at, x),
            Step::Try(x) => {
                if let Some(converts) = &mut x.converts {
                    converts.reach = self.reached(converts);
                }
            }
            Step::Rows(x) => x.walk = self.walk_of(x.row, x.ty),
            Step::Spread(x) => {
                let file = self.file();
                let mut source = self.program().values.get(&(file, at)).copied();
                if x.own {
                    let whole = source.map(|x| self.base(x));
                    source = whole.and_then(|x| self.inner_of(x));
                }
                x.walk = source.and_then(|source| self.walk_of(x.item, source));
            }
            Step::Ruled(x) => {
                let kept = std::mem::take(&mut x.of);
                x.of = self.program().rules_of(x.ty);
                x.of.retain(|x| !kept.contains(x));
                return !x.of.is_empty();
            }
            Step::Tagged(x) => {
                x.failure = x.failure.take().map(|x| self.display(x.ty));
            }
            Step::Pattern(_)
            | Step::Assertion(_)
            | Step::Item(_)
            | Step::AppRead(_)
            | Step::Target(_)
            | Step::Written(_)
            | Step::Fallback(_)
            | Step::Implements(_) => {}
        }
        true
    }

    /// Fills what a call leaves out with the defaults of the impl's function,
    /// where it has them.
    fn own_defaults(&mut self, block: ImplId, call: &mut elaborate::Call) {
        let program = &self.declared.program;
        let own = call.decl.map(|x| program.runs(block, x));
        let Some((own, params)) = own.and_then(|x| Some((x, self.written_params(x)?))) else {
            return;
        };
        for (slot, param) in call.slots.iter_mut().zip(params) {
            if param.default.is_some() && matches!(slot, Fill::Default(_)) {
                *slot = Fill::Default(Some(own));
            }
        }
    }

    /// Notes that the function around this body shows a value of `param`.
    fn inspects(&mut self, param: ParamId) {
        let Some(function) = self.body.function else {
            return;
        };
        let program = self.program();
        let block = program.decls[function].holder;
        let of_impl = block.and_then(|x| program.head(x));
        let of_impl = of_impl.is_some_and(|x| x.params.contains(&param));
        let own = match program.meaning(function) {
            Meaning::Function(x) => x.params.contains(&param) && !of_impl,
            _ => false,
        };
        let shown = program.inspected.entry(function);
        if own {
            let shown = shown.or_default();
            if !shown.contains(&param) {
                shown.push(param);
            }
        }
    }

    /// What answers `of`, where `of.reach` is an impl that the use chose.
    pub(super) fn reached(&mut self, of: &Through) -> Option<Reach> {
        let receiver = self.base(of.receiver);
        let shows = self.program().known.is(of.interface, Item::Debug);
        if let (&TypeKind::Param(param), true) = (self.kind(receiver), shows) {
            self.inspects(param);
        }
        let named = match self.kind(receiver) {
            TypeKind::Named(decl, _) => Some(*decl),
            _ => None,
        };
        let is_interface =
            |c: &Self, decl| c.declared.program.decls[decl].kind == DeclKind::Interface;
        let declared = named.filter(|&x| !is_interface(self, x));
        if declared.is_some() && self.program().types.has_params(receiver) {
            return Some(Reach::Instance);
        }
        let block = match of.reach {
            Some(Reach::Impl(block)) => Some(block),
            _ => self.block_for(of, receiver),
        };
        let item = self.program().known.item(of.interface);
        if let Some(block) = block {
            let by_shape = self.program().derives_by_shape(block);
            return Some(match by_shape {
                true => Reach::Structure,
                false => Reach::Impl(block),
            });
        }
        let by_shape = (item != Some(Item::BitwiseNot)).then_some(Reach::Structure);
        match self.kind(receiver) {
            TypeKind::Param(_) => return Some(Reach::Instance),
            TypeKind::Conjunction(_) => return Some(Reach::Held),
            TypeKind::Named(decl, _) if is_interface(self, *decl) => return Some(Reach::Held),
            TypeKind::Named(..) => {}
            TypeKind::Tuple(_) | TypeKind::Record(_) | TypeKind::Func(_) => return by_shape,
            _ => return None,
        }
        if [Item::List, Item::Map]
            .into_iter()
            .any(|x| self.is(Some(receiver), x))
        {
            return by_shape;
        }
        let answers = &self.declared.program.answers;
        if answers.contains_key(&(declared?, of.interface)) {
            return None;
        }
        let is_struct = matches!(self.shape_of(receiver), Some(Shape::Struct { .. }));
        match item {
            Some(Item::Equatable | Item::Hashable | Item::Debug) => by_shape,
            Some(Item::Struct) if is_struct => by_shape,
            _ => None,
        }
    }

    /// The one impl of `of`'s interface for `receiver`, or among several the
    /// one with its arguments.
    pub(super) fn block_for(&mut self, of: &Through, receiver: TypeId) -> Option<ImplId> {
        let infer = &mut self.body.infer;
        let mut found = infer.candidates(self.declared.program, of.interface, receiver);
        let impls = &self.declared.program.impls;
        let rank = |id: ImplId| precedence(impls[id].origin);
        let best = found.iter().map(|x| rank(x.by)).min()?;
        found.retain(|x| rank(x.by) == best);
        if let [only] = &found[..] {
            return Some(only.by);
        }
        found.retain(|x| {
            let mut pairs = x.args.iter().zip(&of.args);
            let before = self.body.infer.snapshot();
            let same = self.unify(Mode::Same, x.receiver, receiver)
                && pairs.all(|(have, &want)| have.is_none_or(|x| self.unify(Mode::Same, want, x)));
            self.body.infer.rollback(before);
            same
        });
        if let [only] = &found[..] {
            return Some(only.by);
        }
        // An enum and what it embeds are told apart here.
        let mut arg = |x: Ty| x.map(|x| self.resolved(x));
        let args: Vec<Ty> = of.args.iter().map(|&x| arg(Some(x))).collect();
        found.retain(|x| x.args.iter().map(|&x| arg(x)).eq(args.iter().copied()));
        match &found[..] {
            [only] => Some(only.by),
            _ => None,
        }
    }

    /// How a value of `ty` is shown.
    pub(super) fn display(&mut self, ty: TypeId) -> Display {
        let ty = self.base(ty);
        let form = self.form(ty);
        Display { ty, form }
    }

    fn form(&mut self, ty: TypeId) -> Form {
        if self.is(Some(ty), Item::String) {
            return Form::Text;
        }
        let scalars = [Item::Int, Item::Float, Item::Decimal, Item::Bool];
        if scalars.into_iter().any(|x| self.is(Some(ty), x)) {
            return Form::Scalar;
        }
        if self.reads_as_text(ty) {
            return Form::Structure;
        }
        match self.kind(ty).clone() {
            TypeKind::Param(_) => return Form::Instance,
            TypeKind::Conjunction(_) => return Form::Held,
            TypeKind::Tuple(items) => {
                let items = items.iter().map(|&x| self.display(x));
                return Form::Parts(items.collect());
            }
            TypeKind::Record(fields) => {
                let mut fields = fields.to_vec();
                fields.sort_by_key(|x| self.text(x.0).to_string());
                let parts = fields.iter().map(|x| self.display(x.1));
                return Form::Parts(parts.collect());
            }
            _ => {}
        }
        if self.program().as_interface(ty).is_some() {
            return Form::Held;
        }
        let Some(interface) = self.known(Item::Display) else {
            return Form::Impl(None);
        };
        let through = Through {
            interface,
            receiver: ty,
            args: Vec::new(),
            reach: None,
        };
        match self.reached(&through) {
            Some(Reach::Impl(block)) => Form::Impl(Some(block)),
            Some(Reach::Structure) => Form::Structure,
            _ => Form::Impl(None),
        }
    }

    /// Whether a value of `ty` is shown as a number, a `Bool` and a `String`
    /// are, or as a tuple, a record, a list, a vector or a map of such.
    fn reads_as_text(&mut self, ty: TypeId) -> bool {
        let plain = [Item::Int, Item::Float, Item::Bool, Item::String];
        if plain.into_iter().any(|x| self.is(Some(ty), x)) {
            return true;
        }
        for item in [Item::List, Item::Vector, Item::Map] {
            if let Some(args) = self.args_of(ty, item).map(<[TypeId]>::to_vec) {
                return args.into_iter().all(|x| self.reads_as_text(x));
            }
        }
        match self.kind(ty).clone() {
            TypeKind::Tuple(items) => {
                !items.is_empty() && items.iter().all(|&x| self.reads_as_text(x))
            }
            TypeKind::Record(fields) => {
                !fields.is_empty() && fields.iter().all(|x| self.reads_as_text(x.1))
            }
            _ => false,
        }
    }
}
