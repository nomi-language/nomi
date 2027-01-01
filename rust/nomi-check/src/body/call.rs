//! Calls, and everything written as one.
//!
//! A function, an interface's function, a variant and a type's constructor
//! are each a [`Callee`]: type parameters, parameters and a result. A pipe's
//! value is the first argument. So one rule places the arguments and one
//! solves the type parameters, whatever is called and however.

use super::aside::Patch;
use nomi_syntax::ast::{self, Node, NodeId, NodeKind, Param, TypeExpr};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, LocalId, ParamId, TypeId};
use crate::declare::annotation::Bare;
use crate::declare::Part;
use crate::diagnostic::{article_for, Edit, Fix};
use crate::diagnostic::{Diagnostic, MissingArgument, Problem};
use crate::elaborate::{Call, Fill, Reach, Step, Through, Types};
use crate::infer::{Mode, Snapshot};
use crate::known::Item;
use crate::lack::Asks;
use crate::misfit::Misfit;
use crate::names::Name;
use crate::print::spelled;
use crate::program::{Label, Meaning, Means, Shape};
use crate::rules::iteration::Signals;
use crate::suggest::did_you_mean;
use crate::table::HashSet;
use crate::types::{each_part, FuncType, TypeKind};

use super::block::{piped, ungrouped};
use super::construct::Building;
use super::html::Place;
use super::member::Owner;
use super::select::site_of;
use super::solve::Opening;
use super::syntax::{
    argument, holds_number, holds_unnamed, is_collection_name, is_lambda, is_old, needs_type,
    starts_at, tail_needs_type, takes_nothing, takes_params, Unnamed,
};
use super::{Checker, Ty};
use crate::related::Beside;
use crate::source::Extent;

/// What is known of the parameters of what is called, beside their types.
#[derive(Clone, Copy)]
pub(super) enum Written<'a> {
    /// As its declaration writes them, or the lambda a local is bound to.
    As(&'a [Param]),
    /// None: it is a value that some function made or was given.
    Value,
    /// None: it is another name of a declared function or of a lambda, whose
    /// defaults it keeps.
    Copy(&'a [Param], Option<DeclId>),
    /// The checker's own, or a constructor's.
    Untold,
}

pub(super) struct Callee<'a> {
    /// What a call solves.
    pub params: Vec<ParamId>,
    pub ty: FuncType,
    pub names: Vec<Option<Name>>,
    pub written: Written<'a>,
    pub decl: Option<DeclId>,
    /// The interface of an interface's function, with the type that
    /// qualifies the call when one does.
    pub interface: Option<(DeclId, Option<TypeId>)>,
    /// The interface whose function it is, for the type it is called for, as
    /// declared.
    pub through: Option<Through>,
    /// The type a `.Variant` is of.
    pub whole: Ty,
    /// Whether it makes a value: a variant or a type.
    pub builds: bool,
    /// Where the call names it.
    pub site: Option<Pos>,
    /// What is written before the arguments. None for `in`.
    pub func: Option<&'a Node>,
    /// The place in a page that it writes its value to, which is the slot of
    /// an `Html` literal.
    pub writes: Option<Place>,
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
    pub(super) fn name(&self) -> Option<&'a str> {
        match &self.node.kind {
            NodeKind::NamedArg(x) if !self.piped => Some(&x.name),
            _ => None,
        }
    }
}

/// What a call comes to: its type, and what it calls when it has no error.
#[derive(Default)]
pub(super) struct Applied {
    pub ty: Ty,
    pub call: Option<Call>,
}

/// What fills the parameters of a form that takes each argument in its
/// place.
pub(super) fn in_order(args: &[Arg<'_>]) -> Vec<Fill> {
    let piped = usize::from(args.first().is_some_and(|x| x.piped));
    let fills = args.iter().enumerate().map(|(i, x)| match x.piped {
        true => Fill::Piped,
        false => Fill::Argument(i - piped),
    });
    fills.collect()
}

/// What a call calls, or else what it names that cannot be called and has yet
/// to be reported.
pub(super) type Called<'a> = Result<Callee<'a>, Option<&'a Node>>;

impl<'a> Checker<'_, 'a> {
    pub(super) fn call(&mut self, node: &'a Node, x: &'a ast::Call, want: Ty) -> Ty {
        if let NodeKind::SelfExpr(_) = &x.func.kind {
            return self.self_call(node, x);
        }
        let callee = self.callee(x, false);
        let args = x.args.iter();
        let args: Vec<Arg<'a>> = args
            .map(|node| Arg {
                node,
                checked: None,
                piped: false,
            })
            .collect();
        let found = self.apply(
            (node.head.id, node.head.pos),
            &x.type_args,
            callee,
            &args,
            want,
        );
        let ty = self.called(node, found);
        if let Some(first) = x.args.first() {
            self.plainer(x, first, x.args.len(), ty);
        }
        ty
    }

    /// Notes the call that `node` is, and gives its type.
    pub(super) fn called(&mut self, node: &Node, found: Applied) -> Ty {
        if let Some(call) = found.call {
            self.note(node.head.id, Step::Call(call));
        }
        found.ty
    }

    /// What `x` calls, which a pipe may give one more argument.
    pub(super) fn callee(&mut self, x: &'a ast::Call, piped: bool) -> Called<'a> {
        let func = &*x.func;
        // A value has no names for its parameters.
        let named = |x: &Node| matches!(x.kind, NodeKind::NamedArg(_));
        let count = (!x.args.iter().any(named)).then(|| x.args.len() + usize::from(piped));
        let before = self.program().diagnostics.len();
        if let Some(mut callee) = self.callee_at(func, count) {
            if let NodeKind::SelfExpr(_) = &func.kind {
                callee.through = self.self_through();
            }
            if callee.decl.is_none() {
                callee.written = self.written_value(func);
                if let Written::As(params) = callee.written {
                    callee.names = self.names_of(params);
                }
            }
            callee.site = Some(site_of(func));
            callee.func = Some(func);
            return Ok(callee);
        }
        let reported = self.program().diagnostics.len() > before;
        // An `old` with two meanings is called as the binding.
        let is_bound = self.body.old.is_some() && is_old(func);
        Err((is_bound || !reported).then_some(func))
    }

    /// What is known of the parameters of `func`, which names no function.
    fn written_value(&mut self, func: &'a Node) -> Written<'a> {
        match &func.kind {
            NodeKind::GroupedExpr(_) if is_lambda(func) => Written::Untold,
            NodeKind::Ident(_) => {
                let local = self.local_read(func);
                let written = local.and_then(|x| self.functions.get(&x));
                written.copied().unwrap_or(Written::Value)
            }
            _ => Written::Value,
        }
    }

    /// Notes the function that a local is bound to.
    pub(super) fn bind_function(&mut self, local: LocalId, value: &'a Node) {
        let written = match &value.kind {
            NodeKind::Lambda(x) => Written::As(&x.params),
            _ => {
                let value = ungrouped(value);
                let read = self.local_read(value);
                let copied = match self.meaning_at(site_of(value)) {
                    Some(Means::Decl(decl)) => self.written_params(decl).map(|x| (x, Some(decl))),
                    _ => match read.and_then(|x| self.functions.get(&x)) {
                        Some(&Written::As(params)) => Some((params, None)),
                        Some(&Written::Copy(params, of)) => Some((params, of)),
                        _ => None,
                    },
                };
                let Some((params, of)) = copied else {
                    return;
                };
                Written::Copy(params, of)
            }
        };
        self.functions.insert(local, written);
    }

    fn names_of(&mut self, params: &[Param]) -> Vec<Option<Name>> {
        let names = params.iter().map(|x| {
            let named = x.destructure.is_none() && !x.type_only;
            named.then(|| self.program().names.intern(&x.name))
        });
        names.collect()
    }

    /// Reports a call of `func`, which is known and is no function.
    fn not_callable(&mut self, func: &'a Node, args: &[Arg<'a>]) {
        let Some(ty) = self.type_at(func).map(|x| self.resolved(x)) else {
            return;
        };
        let at = func;
        let named = match self.meaning_at(site_of(func)) {
            Some(Means::Decl(decl)) => Some(decl).filter(|&x| self.is_type(x)),
            _ => None,
        };
        if let Some(decl) = named {
            if self.is_refused(ty) {
                return;
            }
            let name = self.written(func);
            let interface = self.program().as_interface(ty).is_some();
            let shape = self.program().type_decl(decl).map(|x| &x.shape);
            let of_enum = matches!(shape, Some(Shape::Enum { .. }));
            if !of_enum && self.refuse_opaque(site_of(func), decl) {
                return;
            }
            let args: Vec<_> = args.iter().map(|x| argument(x.node)).collect();
            let help = self.instead_of_call((decl, ty), &name, &args);
            let problem = Problem::TypeNotCallable { name, interface };
            return self.problem_helped(at, problem, help, None);
        }
        if !matches!(self.kind(ty), TypeKind::Unknown | TypeKind::Var(_)) {
            self.problem(at, Problem::NotCallable { ty });
        }
    }

    /// What `func` calls, and the type of the name that says so. One of no
    /// known type is a function of `count` arguments, when that is given.
    fn callee_at(&mut self, func: &'a Node, count: Option<usize>) -> Option<Callee<'a>> {
        if let NodeKind::DotVariant(x) = &func.kind {
            let ty = self.dot_variant(func.head.pos, &x.name, true);
            self.record(func, ty);
            // One that this file may not build, or that is no variant.
            ty?;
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
            // One that this file may not build.
            Some(decl) if found.ty.is_none() && self.variant(decl).is_some() => None,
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
    fn callee_value(&mut self, ty: TypeId, count: Option<usize>) -> Option<Callee<'a>> {
        let mut ty = self.resolved(ty);
        if let Some(inner) = self.inner_of(ty) {
            ty = self.resolved(inner);
        }
        if let TypeKind::Var(_) = self.kind(ty) {
            let params: Vec<TypeId> = (0..count?).map(|_| self.hole()).collect();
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
            written: Written::Value,
            ty: f,
            decl: None,
            interface: None,
            through: None,
            whole: None,
            builds: false,
            site: None,
            func: None,
            writes: None,
        })
    }

    pub(super) fn callee_of(&mut self, decl: DeclId, owner: Option<Owner>) -> Option<Callee<'a>> {
        let params = self.type_params_of(decl, owner);
        let mut interface = None;
        let mut through = None;
        let mut builds = false;
        let ty = match self.program().meaning(decl).clone() {
            Meaning::Function(x) => {
                if let Some(member) = self.shared_member(decl, owner) {
                    return self.callee_of(member, owner);
                }
                through = self.held_by(decl);
                x.ty
            }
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
                through = self.declared_through(of, owner);
                self.member_signature(of, &x)?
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
                    Shape::Distinct { inner, .. } => inner,
                    Shape::Subtype { .. } => Some(base),
                    Shape::Struct { .. } => Some(whole),
                    _ => return None,
                };
                self.program().types.func(over.as_slice(), whole)
            }
            Meaning::Once(_) => {
                let ty = self.once_type(decl)?;
                return self.callee_value(ty, Some(0));
            }
            Meaning::Unknown => return None,
        };
        let f = self.program().types.as_func(ty)?.clone();
        let written = self.written_params(decl);
        let names = match written {
            Some(written) => self.names_of(written),
            None => vec![None; f.params.len()],
        };
        Some(Callee {
            params,
            ty: f,
            names,
            written: written.map_or(Written::Untold, Written::As),
            decl: Some(decl),
            interface,
            through,
            whole: None,
            builds,
            site: None,
            func: None,
            writes: None,
        })
    }

    /// The interface that an impl has `decl` for.
    pub(super) fn held_by(&mut self, decl: DeclId) -> Option<Through> {
        let holder = self.program().decls[decl].holder?;
        let interface = self.program().impls[holder].interface?;
        let head = self.program().head(holder)?.clone();
        Some(Through {
            interface,
            receiver: head.receiver,
            args: head.args.into_iter().flatten().collect(),
            reach: Some(Reach::Impl(holder)),
        })
    }

    /// `interface`, whose function is called, of its own parameters, or as
    /// the type parameter that qualifies the call is bounded by it.
    pub(super) fn declared_through(
        &mut self,
        interface: DeclId,
        owner: Option<Owner>,
    ) -> Option<Through> {
        let of = self.program().type_decl(interface)?.clone();
        let Shape::Interface { self_param, .. } = of.shape else {
            return None;
        };
        let mut args = self.program().types.params_of(&of.params);
        let mut receiver = self_param;
        if let Some(Owner::Param(param)) = owner {
            receiver = param;
            let bounds = self.program().types.params[param].bounds.clone();
            let mut bounds = bounds.into_iter();
            let bound =
                bounds.find_map(|x| self.program().as_interface(x).filter(|x| x.0 == interface));
            args = bound.map(|x| x.1).unwrap_or_default();
        }
        Some(Through {
            interface,
            receiver: self.program().types.param(receiver),
            args,
            reach: None,
        })
    }

    /// What fills each parameter of `callee`.
    fn fills(&self, callee: &Callee<'a>, args: &[Arg<'a>], slots: &[Option<usize>]) -> Vec<Fill> {
        let piped = usize::from(args.first().is_some_and(|x| x.piped));
        let (params, of) = match callee.written {
            Written::As(params) => (params, callee.decl),
            Written::Copy(params, of) => (params, of),
            _ => (&[][..], None),
        };
        let told = params.len() == callee.ty.params.len();
        let fill = |slot: usize| match slots.iter().position(|x| *x == Some(slot)) {
            Some(i) if args[i].piped => Fill::Piped,
            Some(i) => Fill::Argument(i - piped),
            None if told && params[slot].default.is_some() => Fill::Default(of),
            None => Fill::Nothing,
        };
        (0..callee.ty.params.len()).map(fill).collect()
    }

    /// Which parameter each argument is for. The last positional argument is
    /// for a last parameter that takes a function, when it can be one.
    pub(super) fn place(&mut self, callee: &Callee<'a>, args: &[Arg<'a>]) -> Vec<Option<usize>> {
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

    /// Notes the parameter that the label of each argument with one names.
    fn labels(&mut self, callee: &Callee<'a>, args: &[Arg<'a>], slots: &[Option<usize>]) {
        for (arg, slot) in args.iter().zip(slots) {
            let (Some(name), &Some(slot)) = (arg.name(), slot) else {
                continue;
            };
            let name = self.intern(name);
            let (of, ty) = (callee.decl, callee.ty.params[slot]);
            let label = Label::Parameter { of, name, ty };
            self.body.labels.set(arg.node.head.pos, label);
        }
    }

    /// Whether a name that is no lambda is for the last parameter.
    fn may_be_last(&mut self, callee: &Callee<'a>, arg: &'a Node, slot: Option<usize>) -> bool {
        let params = &callee.ty.params;
        let is_func = |c: &Self, ty: TypeId| matches!(c.kind(ty), TypeKind::Func(_));
        let (Some(&at), Some(&end)) = (slot.and_then(|x| params.get(x)), params.last()) else {
            return false;
        };
        is_func(self, end) && !is_func(self, at) && self.names_function(arg)
    }

    /// Whether `decl` is std's `testing.check`.
    pub(super) fn is_check(&self, decl: DeclId) -> bool {
        let of = &self.declared.program.decls[decl];
        let module = &self.declared.sources[of.file].module;
        **module == *"std/testing" && self.text(of.name) == "check"
    }

    /// `testing.check(subject)`, which takes what an `assert` does.
    fn checks(&mut self, at: NodeId, pos: Pos, args: &[Arg<'a>]) -> Ty {
        let failure = self.std(Item::AssertionFailure, &[])?;
        let mut passes = self.unit();
        match args {
            [arg] if arg.name().is_some() => {
                self.problem(arg.node, Problem::CheckNamed);
            }
            [arg] => {
                let ty = arg.checked.unwrap_or_else(|| self.expr(arg.node));
                self.note_assertion(at, ty);
                passes = self.assertable(pos, "testing.check", ty).unwrap_or(passes);
            }
            _ => {
                let piped = args.first().is_some_and(|x| x.piped);
                let at = args.get(1).map_or(pos, |x| starts_at(x.node));
                self.problem(
                    at,
                    Problem::CheckCount {
                        got: args.len(),
                        piped,
                    },
                );
            }
        }
        self.std(Item::Result, &[passes, failure])
    }

    pub(super) fn apply(
        &mut self,
        (at, pos): (NodeId, Pos),
        type_args: &'a [TypeExpr],
        callee: Called<'a>,
        args: &[Arg<'a>],
        want: Ty,
    ) -> Applied {
        let mut callee = match callee {
            Ok(callee) => callee,
            Err(func) => {
                self.arguments(args);
                if let Some(func) = func {
                    self.not_callable(func, args);
                }
                return Applied::default();
            }
        };
        if callee.builds {
            match self.may_build(&mut callee, args) {
                Building::Can => {}
                Building::Refused => {
                    let opening = self.opening(&callee.params);
                    let ret = self.open_type(&opening, callee.ty.ret);
                    self.whole(&opening, &callee, ret);
                    let ty = Some(self.close(&opening, ret));
                    return Applied { ty, call: None };
                }
                Building::Unknown => return Applied::default(),
            }
        }
        if callee.decl.is_some_and(|x| self.is_check(x)) {
            if let Some(first) = type_args.first() {
                let name = callee
                    .func
                    .map_or(String::new(), |x| self.written(x).into());
                let problem = Problem::CheckTypeArgs { name: name.into() };
                self.problem(first.head.pos, problem);
                let unit = self.unit();
                let failure = self.std(Item::AssertionFailure, &[]);
                let ty = failure.and_then(|x| self.std(Item::Result, &[unit, x]));
                return Applied { ty, call: None };
            }
            let ty = self.checks(at, pos, args);
            let call = Call {
                decl: callee.decl,
                copies: None,
                instance: Vec::new(),
                through: None,
                slots: in_order(args),
                never_returns: false,
                unawaited: false,
            };
            let call = Some(call);
            return Applied { ty, call };
        }
        self.prefer_operator(&mut callee, args.len());
        let operator = match args {
            [x, y] if x.name().is_none() && y.name().is_none() => self.operator_of(&callee),
            _ => None,
        };
        let before = self.program().diagnostics.len();
        let said = self.type_args((at, pos), &callee, type_args);
        let misled = self.program().diagnostics.len() - before;
        let mut own = args.to_vec();
        if let [head, rest @ ..] = &mut own[..] {
            // An operator's left operand is checked as a pipe's head is.
            let is_head = head.piped || operator.is_some() && said.is_some();
            if is_head && head.checked.is_none() && !callee.builds {
                let said = said.as_deref().unwrap_or_default();
                head.checked = Some(self.head(&callee, said, head.node, rest, want));
                // What is wrong with the head is said first.
                self.program().diagnostics[before..].rotate_left(misled);
            }
        }
        let args = &own[..];
        let Some(said) = said else {
            // So is how many arguments a stage takes.
            if args.first().is_some_and(|x| x.piped) {
                let from = self.program().diagnostics.len() - misled;
                let slots = self.place(&callee, args);
                self.count(at, &callee, args, &slots);
                self.program().diagnostics[from..].rotate_left(misled);
            }
            self.arguments(args);
            return Applied::default();
        };
        let called_for = match callee.interface {
            Some((_, None)) => said.first().map(|x| x.1),
            _ => None,
        };
        let receives = self.receives(&callee);
        let selected = self.select((at, pos), &mut callee, args, (called_for, want));
        if !selected {
            // A bare `.Variant` waits for the impl, whose choice is the error.
            let bare = |x: &Arg| matches!(argument(x.node).kind, NodeKind::DotVariant(_));
            let others: Vec<Arg> = args.iter().filter(|x| !bare(x)).cloned().collect();
            self.arguments(&others);
            return Applied::default();
        }
        if let (Some(item), [left, right]) = (operator, args) {
            return self.operator_call(item, (at, pos), &callee, [left, right], (&said, want));
        }
        let called = callee
            .decl
            .and_then(|x| self.declared.program.std_function(x));
        let updates = matches!(called, Some((Item::Struct, "update")));
        if let Some((Item::Iter, name)) = called {
            let nodes: Vec<&'a Node> = args.iter().map(|x| argument(x.node)).collect();
            self.note_callbacks(name.to_string().as_str(), &nodes);
        }
        let patch = self.body.patch.clone();
        if updates {
            let literals = args.iter().map(|x| argument(x.node));
            let mut patches = literals.filter(|x| match &x.kind {
                NodeKind::StructLit(x) => x.type_name.is_none() && x.spread.is_none(),
                _ => false,
            });
            self.body.patch = patches.next().map(|x| {
                let at = x.head.id;
                let mut nodes = args.iter().filter(|x| !x.piped).map(|x| argument(x.node));
                let of = nodes.find(|x| x.head.id != at);
                let of = of.and_then(|x| self.read_path(x));
                Patch { at, of }
            });
        }
        let want = want.filter(|_| !self.is_of_same(&callee, args));
        let slots = self.place(&callee, args);
        self.labels(&callee, args, &slots);
        self.count(at, &callee, args, &slots);
        // Whether it is the call form of a type that does not take its argument.
        let mut unbuilt = false;
        let mut opening = self.opening(&callee.params);
        let params = callee.ty.params.iter();
        let params: Vec<TypeId> = params.map(|&x| self.open_type(&opening, x)).collect();
        let ret = self.open_type(&opening, callee.ty.ret);
        self.say(&mut opening, &said);
        if self.qualify(&mut opening, &callee) {
            self.learn(&opening, &callee);
        }
        self.whole(&opening, &callee, ret);

        let seed = self.seed(&opening, &callee, args, ret, want);
        if self.is_told(&callee) {
            self.fill(&opening.vars.clone(), &seed.given);
        } else {
            self.fill_exact(&opening, ret, &seed.given);
        }
        self.note_returned(&mut opening, args, &slots, &params);
        let order = self.order(&callee, args, &slots);
        for i in order {
            let arg = args[i];
            if slots[i].is_some() && slots[i] == receives {
                self.body.receivers.insert(argument(arg.node).head.id);
            }
            let Some(&param) = slots[i].and_then(|x| params.get(x)) else {
                let told = !matches!(callee.written, Written::Untold);
                if let Some(name) = arg.name().filter(|_| told) {
                    let name = self.intern(name);
                    let help = match callee.written {
                        Written::Value | Written::Copy(..) => Some(
                            "a function type's parameters have no names; pass the arguments by \
                             position"
                                .to_string(),
                        ),
                        _ => {
                            let program = &self.declared.program;
                            let names = callee.names.iter().flatten();
                            did_you_mean(program.text(name), names.map(|x| program.text(*x)))
                        }
                    };
                    let problem = Problem::NoParameter { name };
                    self.problem_helped(arg.node.head.pos, problem, help, None);
                }
                if arg.checked.is_none() {
                    self.expr(argument(arg.node));
                }
                continue;
            };
            let have = match arg.checked {
                Some(ty) if arg.piped => ty,
                Some(ty) => {
                    let asked = self.asked_by(&opening, param, arg.node);
                    self.placed(argument(arg.node), ty, asked)
                }
                None => {
                    if seed.any() {
                        for part in self.seeded(arg.node, param, want) {
                            self.fill_in(&opening, part, &seed.given);
                        }
                    }
                    let mut asked = self.asked_by(&opening, param, arg.node);
                    if callee.builds && self.refuses_literal(argument(arg.node), asked) {
                        // It is the type that is built that does not fit.
                        asked = self.base(asked);
                    }
                    let node = if callee.params.is_empty() {
                        argument(arg.node)
                    } else {
                        arg.node
                    };
                    match self.checks_whole(&callee, arg.node, ret) {
                        true => self.expr(node),
                        false => self.expr_as(node, asked),
                    }
                }
            };
            if arg.piped || !callee.params.is_empty() {
                self.asks(argument(arg.node), param);
            }
            let Some(mut have) = have else {
                continue;
            };
            if !seed.proof.is_empty() && !arg.piped {
                have = self.proven_by_seed(&opening, arg.node, param, have, &seed.proof);
            }
            let fits = self.meet(&mut opening, param, have, arg.node);
            let before = self.program().diagnostics.len();
            let said = self.already_built(&callee, &arg, ret, have)
                || self.call_form(&callee, &arg, ret, (param, have, fits));
            unbuilt |= self.program().diagnostics.len() > before;
            if !said && !fits {
                self.refuse(&mut opening, &callee, i, &arg, param, have);
            }
            self.learn(&opening, &callee);
        }
        self.body.patch = patch;
        self.settle(&mut opening, &callee, ret, want);
        self.settle_waits();
        self.unnamed_instance(&callee);
        let mut through = callee.through.clone();
        if let Some(through) = &mut through {
            through.types(&mut |ty| self.open_type(&opening, ty));
            // A default that calls a function of its own interface that takes
            // no value of the type calls it for the same type.
            if let Some((interface, this)) = self.body.interface {
                if interface == through.interface && self.open(through.receiver) {
                    let this = self.program().types.param(this);
                    self.attempt(Mode::Same, through.receiver, this);
                }
            }
            let receiver = self.resolved(through.receiver);
            if let (TypeKind::Var(_), Some(decl)) = (self.kind(receiver), callee.decl) {
                self.unnamed(at, through.interface, decl);
            }
        }
        let instance = opening.params.iter().copied();
        let call = Call {
            decl: callee.decl,
            copies: match callee.written {
                Written::Copy(_, of) => of,
                _ => None,
            },
            instance: instance.zip(opening.vars.iter().copied()).collect(),
            through,
            slots: self.fills(&callee, args, &slots),
            never_returns: self.never_returns(&callee, args),
            unawaited: false,
        };
        self.open_bounds(at, &call);
        let ret = self.close(&opening, ret);
        self.embedded_path(&callee, args);
        Applied {
            ty: self.if_known(ret).filter(|_| !unbuilt),
            call: Some(call),
        }
    }

    /// The parameter that is for the value an interface's function is called
    /// for: the first of the type that implements the interface.
    fn receives(&mut self, callee: &Callee<'a>) -> Option<usize> {
        let through = callee.through.as_ref().filter(|x| x.reach.is_none())?;
        let mut params = callee.ty.params.iter();
        params.position(|&x| x == through.receiver)
    }

    /// Reports the argument `i`, which is a `have` where the call takes a
    /// `param`.
    fn refuse(
        &mut self,
        opening: &mut Opening,
        callee: &Callee<'a>,
        i: usize,
        arg: &Arg<'a>,
        param: TypeId,
        have: TypeId,
    ) {
        let want = self.asked(opening, param);
        let node = argument(arg.node);
        let at = node;
        if let Some(what) = self.builds(callee, i, arg.piped) {
            if let Misfit::Record { constructor } = &what {
                if self.take_record(opening, callee, arg, param, have, constructor) {
                    return;
                }
            }
            if let (Misfit::Wrapped { piped: false, .. }, TypeKind::Tuple(_)) =
                (&what, self.kind(have).clone())
            {
                if let Some((want, have)) = self.apart(want, have) {
                    return self.mismatch(Misfit::Apart, at, want, have);
                }
            }
            return self.mismatch(what, at, want, have);
        }
        if let Some(problem) = self.lost_result(param, have) {
            let last = match &node.kind {
                NodeKind::Lambda(x) => x.body.kind.stmts.last(),
                _ => None,
            };
            let fix = last.and_then(|x| match &x.kind {
                NodeKind::ExprStmt(x) => {
                    let at = x.expr.head.span.start;
                    let edit = Edit::new(at, at, "_ = ".to_string());
                    let title = "Discard the result with `_ =`".to_string();
                    Some(Fix::new(title, vec![edit]))
                }
                _ => None,
            });
            return self.problem_helped(at, problem, None, fix);
        }
        let of = param;
        let interface = self.program().as_interface(param).map(|x| x.0);
        if let Some(place) = callee.writes {
            return self.unshown(node, place, (want, interface), have);
        }
        let param = callee.names.get(i).copied().flatten();
        if let (Some(interface), Some(param), Some(func)) = (interface, param, callee.func) {
            let (param, by) = (self.text(param).into(), self.written(func));
            if self.lacks_parts(starts_at(at), have, interface, Asks::Argument { param, by }) {
                return;
            }
        }
        let interface = interface.filter(|_| !callee.params.is_empty());
        let lacks = interface.is_some_and(|x| {
            let have = self.base(have);
            let is = self.program().as_interface(have);
            is.is_none_or(|y| y.0 != x) && self.impls_for(x, have).is_empty()
        });
        let label = match (arg.name(), callee.func) {
            (Some(name), _) => Misfit::NamedArgument(self.intern(name)),
            (None, Some(_)) => Misfit::Argument(i + 1),
            (None, None) if i == 0 => Misfit::Membership("the collection `in` looks in"),
            (None, None) => Misfit::Membership("the value `in` looks for"),
        };
        if let (true, Some(func)) = (arg.piped, callee.func) {
            let (want, have) = (self.resolved(want), self.resolved(have));
            let stage = match &func.kind {
                NodeKind::Ident(_) | NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) => {
                    format!("`{}`", self.written(func)).into()
                }
                _ => "this stage".into(),
            };
            let problem = Problem::PipePasses {
                stage,
                want,
                have,
                lacks,
            };
            let (help, fix) = self.before_stage(func, &label, node, want, have);
            let found = Diagnostic::new(self.file(), func, problem).helped(help, fix);
            let found = found.beside(self.file(), piped(node), Beside::Piped(have));
            return self.program().diagnostics.push(found);
        }
        if !callee.params.is_empty() && self.takes_a_part(callee, node, &label, want, have) {
            // What the function gives is what the call has from it.
            let (of, given) = (self.func_of(Some(of)), self.func_of(Some(have)));
            if let Some((of, given)) = of.zip(given) {
                self.attempt(Mode::Same, of.ret, given.ret);
            }
            return;
        }
        let before = self.program().diagnostics.len();
        let route = arg.name().is_none();
        let route = route.then(|| self.other_route(callee, want, have));
        if lacks {
            // At the `.` or the `(` of what is written.
            let at = (node.head.pos, node);
            self.mismatch(Misfit::Lacks(label.into()), at, want, have);
        } else {
            self.mismatch(label, at, want, have);
        }
        if let (Some(help), Some(x)) = (
            route.flatten(),
            self.program().diagnostics[before..].first_mut(),
        ) {
            x.help.insert(0, help);
        }
        if self.unites(callee.decl, want, have) {
            for x in &mut self.program().diagnostics[before..] {
                let help = "`Set.add` is `+`, the union of two sets (`Set.union`); `Set.insert(s, \
                            x)` adds one element";
                x.help.insert(0, help.into());
            }
        }
    }

    /// Reports the function `have`, given at `node` to a generic callee that
    /// calls it with an enum, where it takes a type that the enum embeds.
    fn takes_a_part(
        &mut self,
        callee: &Callee<'a>,
        node: &'a Node,
        label: &Misfit,
        want: TypeId,
        have: TypeId,
    ) -> bool {
        let (want, have) = (self.resolved(want), self.resolved(have));
        let (TypeKind::Func(asked), TypeKind::Func(given)) =
            (self.kind(want).clone(), self.kind(have).clone())
        else {
            return false;
        };
        if asked.params.len() != given.params.len() {
            return false;
        }
        let mut pairs = given.params.iter().zip(asked.params.iter());
        let found = pairs.find_map(|(&takes, &passed)| {
            let narrows = match self.unsolved(Some(passed)) {
                true => None,
                false => self.narrower(takes, passed),
            };
            Some((takes, passed, narrows?))
        });
        let Some((takes, passed, (whole, part))) = found else {
            return false;
        };
        let given_by = match &node.kind {
            NodeKind::Ident(_) | NodeKind::FieldAccess(_) => Some(self.written(node)),
            _ => None,
        };
        let help = match passed == whole && asked.params.len() == 1 {
            true => self.pass_a_match(whole, part, given_by.as_deref()),
            false => self.only_a_match(whole, part),
        };
        let subject = match (&node.kind, given_by) {
            (_, Some(name)) => format!("`{name}`"),
            (NodeKind::Lambda(_), None) => "the lambda".to_string(),
            _ => "the function".to_string(),
        };
        let by = callee.func.map(|x| format!("`{}`", self.written(x)));
        let problem = Problem::TakesAPart {
            label: label.clone(),
            subject: subject.into(),
            by: by.unwrap_or_else(|| "the call".into()).into(),
            takes,
            passed,
            whole,
            part,
        };
        self.problem_helped(node, problem, Some(help), None);
        // What the function gives is known all the same.
        self.attempt(Mode::Same, asked.ret, given.ret);
        true
    }

    /// The function of `Route` that takes the route or the handler `have`,
    /// where a call of another of them takes a `want`.
    fn other_route(&mut self, callee: &Callee<'a>, want: TypeId, have: TypeId) -> Option<String> {
        let route = self.known(Item::Route)?;
        let decl = callee.decl.filter(|x| {
            let program = &self.declared.program;
            let holder = program.decls[*x].holder.map(|x| &program.impls[x]);
            holder.is_some_and(|x| x.receiver == Some(route) && x.interface.is_none())
        });
        let name = decl.map(|x| self.text(self.name_of(x)).to_string());
        let by = name.as_deref().unwrap_or("");
        let (want, have) = (self.resolved(want), self.resolved(have));
        if let ("to_with", TypeKind::Func(asked)) = (by, self.kind(want).clone()) {
            let TypeKind::Func(given) = self.kind(have).clone() else {
                return None;
            };
            let none = asked.params.len() == 2 && self.is_unit(asked.params[1]);
            return (none && given.params.len() == 1).then(|| {
                "this route has no parameters; use `Route.to(route, fn request -> ...)`, whose \
                 handler takes only the request"
                    .to_string()
            });
        }
        let params = self.takes_params(want, have)?;
        let has = format!(
            "this route has parameters, `{}`",
            self.program().display(params)
        );
        Some(match by {
            "path" => {
                format!("{has}; use `Route.path_with(route, params)` to fill them into the link")
            }
            "to" => format!(
                "{has}; use `Route.to_with(route, fn request, params -> ...)` to hand them to \
                 the handler"
            ),
            _ => format!("{has}; a `Route<Unit>` has none"),
        })
    }

    /// Whether a call of `decl` is a `Set.add` of an element, not of a set.
    fn unites(&mut self, decl: Option<DeclId>, want: TypeId, have: TypeId) -> bool {
        let add = self.known(Item::Add);
        let parent = decl.and_then(|x| self.program().decls[x].parent);
        let is_add = add.is_some() && parent == add;
        is_add && self.is(Some(want), Item::Set) && !self.is(Some(have), Item::Set)
    }

    /// What to do about the `have` that a pipe passes to a stage that takes a
    /// `want`, `value` being what gives it.
    fn before_stage(
        &mut self,
        stage: &Node,
        what: &Misfit,
        value: &'a Node,
        want: TypeId,
        have: TypeId,
    ) -> (Vec<String>, Option<Fix>) {
        // Only a function that is piped is read for a help.
        let is_func = matches!(self.kind(have), TypeKind::Func(_));
        let mut help = self.unfit(what, is_func.then_some(value), want, have);
        let (before, shows) = self.stage_before(value, want, have);
        help.extend(before);
        let fix = shows.then(|| {
            let at = starts_at(stage);
            let edit = Edit::new(at, at, "Display.to_string() |> ".to_string());
            let title = "Add `|> Display.to_string()` before this stage".to_string();
            Fix::new(title, vec![edit])
        });
        (help, fix)
    }

    /// The stage to add before one that takes a `want`, and whether it is one
    /// that shows the `have`.
    pub(super) fn stage_before(
        &mut self,
        value: &Node,
        want: TypeId,
        have: TypeId,
    ) -> (Option<String>, bool) {
        let inner = self.inner_of(have).map(|x| self.resolved(x));
        let display = self.known(Item::Display);
        let shows = self.is(Some(want), Item::String)
            && !self.is(Some(have), Item::String)
            && inner != Some(want)
            && self.named(have).is_some()
            && display.is_some_and(|x| self.implements(have, x));
        if shows {
            let help = format!(
                "{} implements Display; add `|> Display.to_string()` before this stage",
                self.program().display(have)
            );
            return (Some(help), true);
        }
        (self.first_convert(value, want, have), false)
    }

    /// The step that makes a `want` of the `have` a pipe passes.
    fn first_convert(&mut self, value: &Node, want: TypeId, have: TypeId) -> Option<String> {
        let inner = self.inner_of(have).map(|x| self.resolved(x));
        if inner == Some(want) {
            return self.taken_apart(have, value);
        }
        if let Some((of, args)) = self.held(have) {
            if args.first().map(|&x| self.resolved(x)) == Some(want) {
                let (one, may) = match of {
                    Item::Option => ("Option", "an Option may be None"),
                    _ => ("Result", "a Result may be an Err"),
                };
                return Some(format!(
                    "{may}; handle it before this stage: give a fallback with `|> \
                     {one}.with_default(...)`, match it with `case`, or propagate it with `try` in \
                     a function that returns {} {one}",
                    article_for(one)
                ));
            }
        }
        let is = |c: &Self, from, to| c.is(Some(have), from) && c.is(Some(want), to);
        let (from, by) = if is(self, Item::Int, Item::Float) {
            ("Int", "Int.to_float")
        } else if is(self, Item::Int, Item::Decimal) {
            ("Int", "Int.to_decimal")
        } else if is(self, Item::Decimal, Item::Float) {
            ("Decimal", "Decimal.to_float")
        } else {
            return None;
        };
        Some(format!("convert the {from} first with `|> {by}()`"))
    }

    /// What is said of the argument `i` of a call that makes a value of a
    /// type or of a variant over one.
    fn builds(&mut self, callee: &Callee<'a>, i: usize, piped: bool) -> Option<Misfit> {
        let decl = callee.decl.filter(|_| callee.builds)?;
        let mut of = decl;
        let mut constructor = match callee.func.map(|x| &x.kind) {
            Some(NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_)) => {
                callee.func.map(|x| self.written(x))
            }
            _ => None,
        };
        if let Meaning::Variant(_) = self.program().meaning(decl) {
            let variant = self.variant(decl)?;
            let owner = self.program().decls[decl].parent?;
            let (owner, name) = (self.name_of(owner), self.name_of(decl));
            constructor = Some(format!("{}.{}", self.text(owner), self.text(name)).into());
            if !variant.fields.is_empty() {
                return Some(Misfit::Record {
                    constructor: constructor?,
                });
            }
            of = self.named(variant.embedded?)?.0;
        }
        let whole = self.name_of(of);
        let constructor = constructor.unwrap_or_else(|| self.text(whole).into());
        match self.program().type_decl(of).map(|x| &x.shape) {
            Some(Shape::Struct { .. }) => Some(Misfit::Record { constructor }),
            Some(Shape::Distinct { .. } | Shape::Subtype { .. }) => {
                Some(match callee.ty.params.len() {
                    1 => Misfit::Wrapped {
                        constructor,
                        whole,
                        piped,
                    },
                    _ => Misfit::Element {
                        at: i + 1,
                        owner: whole,
                    },
                })
            }
            _ => None,
        }
    }

    /// The error of a function that returns something, given where what is
    /// returned is dropped.
    fn lost_result(&mut self, want: TypeId, have: TypeId) -> Option<Problem> {
        let (want, have) = (self.func_of(Some(want))?, self.func_of(Some(have))?);
        if !self.is_unit(want.ret) || self.is_unit(have.ret) {
            return None;
        }
        let params = |c: &mut Self, a: &FuncType, b: &FuncType| {
            let mut pairs = a.params.iter().zip(&b.params);
            a.params.len() == b.params.len() && pairs.all(|(&a, &b)| c.would(Mode::Assign, b, a))
        };
        if !params(self, &want, &have) {
            return None;
        }
        let ty = self.resolved(have.ret);
        let fails = self.holds_result(ty, &mut HashSet::default());
        Some(Problem::LostResult { ty, fails })
    }

    /// Whether dropping a value of `ty` may drop a `Result`: it is one, or has
    /// one in a part that this file may know of. What a function returns is no
    /// part of it. `asked` has the declarations whose parts were asked of.
    fn holds_result(&mut self, ty: TypeId, asked: &mut HashSet<DeclId>) -> bool {
        let ty = self.base(ty);
        let kind = self.kind(ty).clone();
        let mut parts = Vec::new();
        match kind {
            TypeKind::Func(_) => return false,
            TypeKind::Named(decl, _) if self.program().known.is(decl, Item::Result) => return true,
            TypeKind::Named(decl, _)
                if self.opaque_outside(decl).is_none() && asked.insert(decl) =>
            {
                let declared = self.program().parts_of(ty);
                parts.extend(declared.iter().map(|x| x.ty));
            }
            _ => {}
        }
        each_part(&kind, &mut |x| parts.push(x));
        parts.into_iter().any(|x| self.holds_result(x, asked))
    }

    /// Whether an interface's function is called for a value whose type is
    /// that interface: `Iter.to_list(numbers)` for an `Iter<Int>`. The value
    /// then says what the interface's parameters are, and the call's place
    /// nothing.
    fn is_of_same(&mut self, callee: &Callee<'a>, args: &[Arg<'a>]) -> bool {
        let (Some((interface, _)), Some(first)) = (callee.interface, args.first()) else {
            return false;
        };
        let of = self.program().type_decl(interface);
        if of.is_none_or(|x| x.params.is_empty()) {
            return false;
        }
        let ty = match (first.checked, &first.node.kind) {
            (Some(ty), _) => ty,
            (None, NodeKind::ListLit(_) | NodeKind::MapLit(_) | NodeKind::TupleLit(_)) => None,
            (None, _) => self.peek(first.node, None),
        };
        let Some(ty) = ty.map(|x| self.resolved(x)) else {
            return false;
        };
        let is = |c: &mut Self, ty| {
            c.program()
                .as_interface(ty)
                .is_some_and(|x| x.0 == interface)
        };
        if let TypeKind::Param(param) = *self.kind(ty) {
            let bounds = self.program().types.params[param].bounds.clone();
            return bounds.into_iter().any(|x| is(self, x));
        }
        is(self, ty)
    }

    /// Solves the parameters of a call that its type arguments say.
    fn say(&mut self, opening: &mut Opening, said: &[(ParamId, TypeId)]) {
        for &(param, ty) in said {
            if let Some(at) = opening.params.iter().position(|x| *x == param) {
                self.unify(Mode::Same, opening.vars[at], ty);
                opening.written[at] = Some(ty);
            }
        }
    }

    /// Solves the parameter that an interface's function is called for, by the
    /// type that qualifies the call.
    fn qualify(&mut self, opening: &mut Opening, callee: &Callee<'a>) -> bool {
        let Some((interface, Some(qualifier))) = callee.interface else {
            return false;
        };
        let shape = self.program().type_decl(interface).map(|x| &x.shape);
        let Some(&Shape::Interface { self_param, .. }) = shape else {
            return false;
        };
        let at = opening.params.iter().position(|&x| x == self_param);
        let Some(at) = at.filter(|&x| !self.is_solved(opening.vars[x])) else {
            return false;
        };
        opening.written[at] = Some(qualifier);
        self.unify(Mode::Same, opening.vars[at], qualifier)
    }

    /// The first parameter, once the type arguments and the type that
    /// qualifies the call have said what they do.
    pub(super) fn first_param(
        &mut self,
        callee: &Callee<'a>,
        said: &[(ParamId, TypeId)],
    ) -> Option<(Opening, TypeId)> {
        let &declared = callee.ty.params.first()?;
        let mut opening = self.opening(&callee.params);
        self.say(&mut opening, said);
        self.qualify(&mut opening, callee);
        let param = self.open_type(&opening, declared);
        let param = self.resolved(param);
        Some((opening, param))
    }

    /// The type of the value a pipe passes or of an operator's left operand,
    /// which is checked before the call is: for its parameter when that is
    /// known whole, for what the call's place makes of it when the value
    /// cannot say by itself, or else for the parameter as it is declared.
    fn head(
        &mut self,
        callee: &Callee<'a>,
        said: &[(ParamId, TypeId)],
        node: &'a Node,
        rest: &[Arg<'a>],
        want: Ty,
    ) -> Ty {
        let Some((opening, param)) = self.first_param(callee, said) else {
            return self.expr(node);
        };
        if !self.any_var(param, &opening.vars) {
            return self.expr_as(node, param);
        }
        if let Some(want) = want.filter(|&x| needs_type(node) && self.concrete(Some(x))) {
            let ret = self.open_type(&opening, callee.ty.ret);
            let mut exact = Vec::new();
            self.exact_parts(ret, false, &mut exact);
            let wanted = !self.seeded(node, param, Some(want)).is_empty()
                || exact.iter().any(|&x| self.any_var(param, &[x]));
            if let Some(given) = self.trial(&opening, want, ret).filter(|_| wanted) {
                let before = self.body.infer.snapshot();
                self.fill_in(&opening, param, &given);
                let asked = self.resolved(param);
                let known = !self.any_var(asked, &opening.vars);
                self.body.infer.rollback(before);
                if known {
                    return self.expr_as(node, asked);
                }
            }
        }
        let asked = self.asked(&opening, param);
        let asked = self.piped_literal(callee, node, rest).unwrap_or(asked);
        self.expr_as(node, asked)
    }

    fn note_returned(
        &mut self,
        opening: &mut Opening,
        args: &[Arg<'a>],
        slots: &[Option<usize>],
        params: &[TypeId],
    ) {
        for (arg, slot) in args.iter().zip(slots) {
            let param = slot.and_then(|x| params.get(x)).copied();
            let Some(f) = self.func_of(param).filter(|_| is_lambda(arg.node)) else {
                continue;
            };
            for i in 0..opening.vars.len() {
                opening.returned[i] |= self.any_var(f.ret, &[opening.vars[i]]);
            }
        }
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

    /// The parameters that the type arguments of a call say, in the order they
    /// are written, how many of them must be, and whether the first is the
    /// type that an interface's function is called for.
    fn said_by_arguments(&mut self, callee: &Callee<'a>) -> (Vec<ParamId>, usize, bool) {
        if callee.builds {
            let types = &self.declared.program.types;
            let mut params = callee.params.iter();
            let least = params.position(|&x| types.params[x].default.is_some());
            let least = least.unwrap_or(callee.params.len());
            return (callee.params.clone(), least, false);
        }
        // A value is of one type.
        if callee.decl.is_none() {
            return (Vec::new(), 0, false);
        }
        let mut own: Vec<ParamId> = Vec::new();
        for &ty in callee.ty.params.iter().chain([&callee.ty.ret]) {
            self.program().types.walk(ty, &mut |x| {
                if let TypeKind::Param(x) = x {
                    if callee.params.contains(x) && !own.contains(x) {
                        own.push(*x);
                    }
                }
            });
        }
        let mut called_for = None;
        if let Some((interface, qualifier)) = callee.interface {
            if let Some(of) = self.program().type_decl(interface) {
                own.retain(|x| !of.params.contains(x));
                if let Shape::Interface { self_param, .. } = of.shape {
                    own.retain(|x| *x != self_param);
                    called_for = qualifier.is_none().then_some(self_param);
                }
            }
        }
        if let Some(param) = called_for {
            own.insert(0, param);
        }
        let least = own.len();
        (own, least, called_for.is_some())
    }

    /// What the type arguments of `f<Int>(x)` say, by parameter. None when
    /// they are wrong, which is reported.
    fn type_args(
        &mut self,
        (at, pos): (NodeId, Pos),
        callee: &Callee<'a>,
        written: &'a [TypeExpr],
    ) -> Option<Vec<(ParamId, TypeId)>> {
        if written.is_empty() {
            return Some(Vec::new());
        }
        let (params, least, called_for) = self.said_by_arguments(callee);
        let (most, got) = (params.len(), written.len());
        let short = called_for && got == 1 && most > 1;
        let counted = short || (least..=most).contains(&got);
        if !counted {
            let or_one = called_for && most > 1;
            let problem = Problem::CallTypeArgCount {
                least,
                most,
                or_one,
                got,
            };
            let whole = callee.func.map_or(pos.into(), |x| self.whole_call(at, x));
            self.problem(whole, problem);
        }
        let env = self.body.env.clone();
        let mut said = Vec::new();
        for (i, written) in written.iter().enumerate() {
            let ty = self.declared.resolve(&env, written, Bare::Filled);
            said.extend(params.get(i).copied().zip(ty));
        }
        if !counted || said.len() < got {
            return None;
        }
        if callee.builds {
            for &param in &params[got..] {
                let default = self.program().types.params[param].default;
                said.extend(default.map(|x| (param, x)));
            }
        }
        Some(said)
    }

    /// The parameters a `.Variant`'s enum already says.
    fn whole(&mut self, opening: &Opening, callee: &Callee<'a>, ret: TypeId) {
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

    /// Holds a call to the number of its parameters, and to one argument for
    /// each.
    fn count(
        &mut self,
        at: NodeId,
        callee: &Callee<'a>,
        args: &[Arg<'a>],
        slots: &[Option<usize>],
    ) {
        let Some(func) = callee.func else {
            return;
        };
        let (most, got) = (callee.ty.params.len(), args.len());
        let piped = args.first().is_some_and(|x| x.piped);
        let mut least = most - (callee.ty.defaults as usize).min(most);
        let no_state = self.is_loop(callee) && matches!(args, [x] if takes_nothing(x.node));
        if no_state {
            least = least.min(1);
            self.body.stateless = args.first().map(|x| argument(x.node).head.id);
        }
        let mut code = got > most || !piped;
        let given_least = least;
        if matches!(callee.written, Written::Value) {
            code &= got > most || got < least;
            least = most;
        }
        let nameless = least != given_least && (given_least..most).contains(&got);
        let missing = self.first_missing(callee, args, slots, no_state);
        let few = got < least;
        // Of a pipe's call whose parameters have names, the missing one is
        // named and the count left out.
        let told = piped && matches!(callee.written, Written::As(_));
        if got > most || few && !told {
            // The arguments that are too many, or else the call.
            let more = args.get(most).filter(|x| !x.piped).zip(args.last());
            let place = match more {
                Some((first, last)) => Extent {
                    start: starts_at(first.node),
                    end: last.node.head.span.end,
                },
                None => self.whole_call(at, func),
            };
            let missing = missing.as_ref().filter(|_| few);
            let problem = Problem::ArgumentCount {
                least,
                most,
                got,
                missing: missing.map(|x| x.label()),
                piped,
                code,
            };
            let help = nameless.then(|| {
                "a function type's parameters have no defaults; pass every argument".to_string()
            });
            self.problem_helped(place, problem, help, None);
        }
        let mut filled = vec![false; most];
        let positional = args.iter().zip(slots).filter(|(x, _)| x.name().is_none());
        for slot in positional.filter_map(|(_, slot)| *slot) {
            if let Some(filled) = filled.get_mut(slot) {
                *filled = true;
            }
        }
        for (arg, slot) in args.iter().zip(slots) {
            let (Some(name), Some(slot)) = (arg.name(), *slot) else {
                continue;
            };
            if std::mem::replace(&mut filled[slot], true) {
                let name = self.intern(name);
                self.problem(arg.node.head.pos, Problem::FilledTwice { name });
            }
        }
        if let Some(missing) = missing.filter(|_| piped || got >= least && got <= most) {
            let whole = self.whole_call(at, func);
            self.problem(whole, Problem::MissingArgument(missing));
        }
    }

    /// The call `at` of `func`, without what a pipe passes it.
    fn whole_call(&self, at: NodeId, func: &Node) -> Extent {
        let head = self.syntax_of(at).map(|x| x.0);
        Extent {
            start: starts_at(func),
            end: head.map_or(Pos::default(), |x| x.span.end),
        }
    }

    /// The first parameter without a default that no argument is for.
    fn first_missing(
        &mut self,
        callee: &Callee<'a>,
        args: &[Arg<'a>],
        slots: &[Option<usize>],
        no_state: bool,
    ) -> Option<MissingArgument> {
        let Written::As(params) = callee.written else {
            return None;
        };
        if params.len() != callee.ty.params.len() {
            return None;
        }
        let is_for = |slot: usize| slots.iter().position(|x| *x == Some(slot));
        let missing = |(i, x): &(usize, &Param)| {
            is_for(*i).is_none() && x.default.is_none() && !(no_state && *i == 0)
        };
        let (at, param) = params.iter().enumerate().find(missing)?;
        let text = self.param_text(param);
        let named = param.destructure.is_none() && !param.type_only;
        let mut before = params[..at].iter().enumerate();
        let skipped = before.find(|(i, x)| {
            let arg = is_for(*i).and_then(|x| args.get(x));
            x.default.is_some() && arg.is_some_and(|x| x.name().is_none())
        });
        Some(MissingArgument {
            at: (!named).then_some(at + 1),
            text,
            skipped: skipped.filter(|_| named).map(|x| x.1.name.clone()),
        })
    }

    /// A parameter as it is written, without its type when it has a name.
    pub(super) fn param_text(&mut self, param: &'a Param) -> Box<str> {
        let written = param.type_annotation.as_deref().map(spelled);
        match (&param.destructure, written) {
            (Some(pattern), Some(ty)) => format!("{}: {ty}", self.written(pattern)).into(),
            (Some(pattern), None) => self.written(pattern),
            (None, Some(ty)) if param.type_only => ty.into(),
            _ => param.name.clone(),
        }
    }

    /// Whether the call is an `Iter.loop` that nothing ends: its callback
    /// holds no `break` and is no function that does.
    fn never_returns(&mut self, callee: &Callee<'a>, args: &[Arg<'a>]) -> bool {
        if !self.is_loop(callee) {
            return false;
        }
        let args = args.iter().filter(|x| !x.piped).map(|x| x.node);
        let mut named = args.clone().filter_map(|x| match &x.kind {
            NodeKind::NamedArg(x) if &*x.name == "f" => Some(&*x.value),
            _ => None,
        });
        let is_named = |x: &Node| matches!(x.kind, NodeKind::NamedArg(_));
        let last = || args.clone().rfind(|x| !is_named(x));
        let Some(callback) = named.next().or_else(last) else {
            return false;
        };
        let pos = match &callback.kind {
            NodeKind::Lambda(x) => return Signals::of(&x.body).breaks.is_none(),
            NodeKind::Ident(_) => callback.head.pos,
            NodeKind::FieldAccess(x) => x.field.head.pos,
            _ => return true,
        };
        let Some(Means::Decl(decl)) = self.meaning_at(pos) else {
            return true;
        };
        let part = self.declared.part(decl);
        !matches!(part, Some(Part::Node(x)) if matches!(&x.kind, NodeKind::FuncDef(x)
            if x.body.as_ref().is_some_and(|x| Signals::of(x).breaks.is_some())))
    }

    /// Whether `Iter.loop` is called, which takes its callback alone when
    /// the loop has no state.
    fn is_loop(&mut self, callee: &Callee<'a>) -> bool {
        let Some(decl) = callee.decl else {
            return false;
        };
        let name = self.name_of(decl);
        let file = self.known(Item::Iter).map(|x| self.program().decls[x].file);
        Some(self.program().decls[decl].file) == file && self.text(name) == "loop"
    }

    /// Solves the parameters of the interface whose function is called, once
    /// the type it is called for is known.
    fn learn(&mut self, opening: &Opening, callee: &Callee<'a>) {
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

    /// Solves what the arguments left open, by the call's bounds and what its
    /// place asks for.
    fn settle(&mut self, opening: &mut Opening, callee: &Callee<'a>, ret: TypeId, want: Ty) {
        self.past_makers(opening, callee.interface.map(|x| x.0), &callee.ty.wheres);
        self.solve_bounds(opening, &callee.ty.wheres);
        let Some(want) = want.filter(|&x| !self.foreign(x)) else {
            return;
        };
        self.widen(opening, ret, want);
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
    fn widen(&mut self, opening: &mut Opening, ret: TypeId, want: TypeId) {
        if !self.concrete(Some(want)) {
            return;
        }
        let before = self.body.infer.snapshot();
        let fresh = self.opening(&opening.params.clone());
        let vars = opening.vars.iter().copied();
        let pairs: Vec<(TypeId, TypeId)> = vars.zip(fresh.vars.iter().copied()).collect();
        let again = self.reopened(ret, &pairs);
        let Some(target) = self.trial(&fresh, want, again) else {
            return;
        };
        self.widen_to(opening, before, pairs, target, Self::assignable);
    }

    /// Makes a parameter that an argument says is a subtype the type it is
    /// over, where a bound's impl makes a value of the type: `Iter.sum` of
    /// ports is an Int. `interface` is the one whose function is used.
    pub(super) fn past_makers(
        &mut self,
        opening: &mut Opening,
        interface: Option<DeclId>,
        wheres: &[(ParamId, Box<[TypeId]>)],
    ) {
        let answers = interface.and_then(|x| match self.program().type_decl(x)?.shape {
            Shape::Interface { self_param, .. } => Some((x, self_param)),
            _ => None,
        });
        let mut target: Vec<Ty> = vec![None; opening.vars.len()];
        for (i, &param) in opening.params.iter().enumerate() {
            let ty = self.resolved(opening.vars[i]);
            if opening.written[i].is_some() || !self.program().is_subtype(ty) {
                continue;
            }
            let made = match answers {
                Some((x, of)) if of == param => self.program().maker_of(x).is_some(),
                _ => false,
            };
            if made || self.program().is_made(param, wheres) {
                target[i] = Some(self.program().subtype_base(ty));
            }
        }
        if target.iter().any(Option::is_some) {
            let before = self.body.infer.snapshot();
            let fresh = self.opening(&opening.params.clone());
            let vars = opening.vars.iter().copied();
            let pairs = vars.zip(fresh.vars.iter().copied()).collect();
            let fits = |c: &mut Self, want, have| c.would(Mode::Assign, want, have);
            self.widen_to(opening, before, pairs, target, fits);
        }
    }

    /// Makes each parameter that `target` has a wider type for that type,
    /// unless an argument is none of what its place then takes, as `fits`
    /// says. `pairs` are the parameters' variables, each with a new one.
    fn widen_to(
        &mut self,
        opening: &Opening,
        before: Snapshot,
        pairs: Vec<(TypeId, TypeId)>,
        target: Vec<Ty>,
        fits: impl Fn(&mut Self, TypeId, TypeId) -> bool,
    ) {
        let mut wider = false;
        for (&(var, new), target) in pairs.iter().zip(target) {
            if !self.is_solved(var) {
                continue;
            }
            let have = self.resolved(var);
            let mut ty = have;
            if let Some(target) = target {
                if !self.concrete(Some(have)) || !fits(self, target, have) {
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
            if self.open(declared) || !fits(self, declared, have) {
                self.body.infer.rollback(before);
                return;
            }
        }
        for (var, new) in pairs {
            if self.is_solved(new) {
                let ty = self.resolved(new);
                self.body.infer.settle(&self.declared.program, var, ty);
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
        callee: &Callee<'a>,
        args: &[Arg<'a>],
        ret: TypeId,
        want: Ty,
    ) -> Seed {
        let mut seed = Seed {
            given: vec![None; opening.vars.len()],
            proof: Vec::new(),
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
        // `{reply: n, new_state: n}` is read as the struct that is asked for
        // even where the call around has yet to solve what is in it.
        let mut asked = want;
        let record = |x: &&Node| holds_unnamed(argument(x), Unnamed::Struct);
        let partly = !self.open(want) && self.foreign(want) && self.holds_struct_type(want);
        if partly && nodes.iter().any(record) {
            asked = self.opened(want, &mut Vec::new());
        }
        if asked != want || self.concrete(Some(want)) {
            let takes = self.is_told(callee)
                || need
                || nodes.iter().any(|x| self.literal_takes(x, want))
                || !unit && nodes.iter().any(|x| self.takes_type(x))
                || self.holds_interface(want);
            if takes || self.holds_subtype(want) {
                if let Some(given) = self.trial(opening, asked, ret) {
                    if takes {
                        seed.given.clone_from(&given);
                    }
                    seed.proof = given;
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

    /// Whether the place of a call says what each of its arguments is to be,
    /// whatever they are: one of a type's constructor, of a `.Variant`, and of
    /// a variant that takes the elements of its tuple.
    fn is_told(&self, callee: &Callee<'a>) -> bool {
        let Some(decl) = callee.decl.filter(|_| callee.builds) else {
            return false;
        };
        let dot = callee
            .func
            .is_some_and(|x| matches!(x.kind, NodeKind::DotVariant(_)));
        let program = &self.declared.program;
        let over = match program.meaning(decl) {
            Meaning::Type(x) => !matches!(x.shape, Shape::Struct { .. }),
            _ => false,
        };
        dot || over || callee.ty.params.len() > 1
    }

    /// Whether a literal in `node` is to be read as something `want` holds.
    fn literal_takes(&mut self, node: &'a Node, want: TypeId) -> bool {
        let node = argument(node);
        if holds_number(node) && self.holds_number_type(want) {
            return true;
        }
        self.holds_subtype(want) && self.holds_literal(node)
    }

    fn holds_struct_type(&mut self, ty: TypeId) -> bool {
        self.any_part(ty, |program, kind| match kind {
            TypeKind::Record(_) => true,
            TypeKind::Named(decl, _) => program
                .type_decl(*decl)
                .is_some_and(|x| matches!(x.shape, Shape::Struct { .. })),
            _ => false,
        })
    }

    fn holds_subtype(&mut self, ty: TypeId) -> bool {
        self.without_subtypes(ty) != self.resolved(ty)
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
}

/// What a call's place says each type parameter is, where it says it.
pub(super) struct Seed {
    given: Vec<Ty>,
    /// The same, where it is only what an argument is proven to be.
    proof: Vec<Ty>,
}

impl Seed {
    fn any(&self) -> bool {
        self.given.iter().any(Option::is_some)
    }
}
