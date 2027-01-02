//! What answers a use of an interface, and how a value is shown.
//!
//! An operator, a call of an interface's function and a value in an
//! interpolation ask one question: which impl is the type's. A body asks it
//! when it ends, of types that are whole.

use nomi_syntax::ast::NodeId;

use crate::arena::{ImplId, ParamId, TypeId};
use crate::elaborate::{self, Display, Fill, Form, HtmlSlot, Reach, Rule, Step, Through};
use crate::known::Item;
use crate::program::Meaning;
use crate::types::TypeKind;

use super::Checker;

impl Checker<'_, '_> {
    /// Makes the decisions of `step`, about the node `at`, that waited for
    /// the body's end, and says whether it has anything to say.
    pub(super) fn decide(&mut self, at: NodeId, step: &mut Step) -> bool {
        match step {
            Step::Call(x) | Step::Reference(x) | Step::Slot(HtmlSlot { by: x, .. }) => {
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
            Step::Shown(x) => *x = self.display(x.ty),
            Step::Must(x) => x.failure = x.failure.take().map(|x| self.display(x.ty)),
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
                let own = self.program().rules_of(x.ty);
                let own = own.into_iter().map(|rule| Rule { ty: rule, by: x.ty });
                let named = x.named.map_or(Vec::new(), |by| {
                    let rules = self.program().rules_of(by);
                    rules.into_iter().map(|ty| Rule { ty, by }).collect()
                });
                x.of = Rule::beside(named, own.collect());
                x.of.retain(|x| kept.iter().all(|y| y.ty != x.ty));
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
        self.body.infer.reached(&mut self.declared.program, of)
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
