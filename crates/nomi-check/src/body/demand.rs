//! What a use of an interface asks of a type.
//!
//! A call through an interface, an order, an interpolation, a type parameter
//! with a bound and a `derive` each ask one question of a type: whether it
//! implements an interface. [`Checker::lacks`] answers it with every type
//! that does not, which is one the type is made of when its impl asks for the
//! interface of its arguments. A body asks when its types are whole, of the
//! steps it noted ([`crate::elaborate`]), so that a use that nothing answers
//! has a record and an error from one place.
//!
//! A type that lacks an impl is reported once for the program, where it is
//! first asked for.

use nomi_syntax::ast::{self, Head, ImplConformance, Node, NodeId, NodeKind};
use nomi_syntax::shape::{cast, walk, Field, Shape as Syntax};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::diagnostic::{Diagnostic, Edit, Fix, Problem};
use crate::elaborate::{Call, Step, Through};
use crate::infer::Mode;
use crate::known::Item;
use crate::lack::{Asks, Lack, Within};
use crate::made::Tried;
use crate::program::{Impl, ImplOrigin, Meaning, Shape, Untyped};
use crate::related::{Beside, Related};
use crate::rules::decls::Misdeclared;
use crate::scope::known_name;
use crate::source::Extent;
use crate::types::TypeKind;
use crate::unchosen::Why;
use crate::unguaranteed::Subject;

use super::guarantee::Use;
use super::pattern::last_name;
use super::syntax::starts_at;
use super::Checker;

/// A type asked for an interface it does not implement.
#[derive(Clone, Copy)]
pub(super) struct Lacking {
    ty: TypeId,
    interface: DeclId,
    within: Option<Within>,
}

impl Lacking {
    fn is(&self, other: &Lacking) -> bool {
        (self.ty, self.interface) == (other.ty, other.interface)
    }
}

/// What has been asked on the way to a type that lacks an impl.
struct Search {
    /// Whether a type parameter's bound asks, whose function may call any
    /// function of the interface.
    bounds: bool,
    /// What asks for the interface that is being looked for, when it is not
    /// the one that the use names.
    within: Option<Within>,
    trying: Vec<Lacking>,
    found: Vec<Lacking>,
}

/// Where a use of an interface is written, and how.
pub(super) struct Site {
    pos: Pos,
    /// Where the call starts, or the operator.
    pub whole: Pos,
    /// The function a call calls, or where the value it is of starts.
    start: Extent,
    /// The function called or named, or the operator, as written.
    by: Box<str>,
    /// Whether it is an `in`.
    tests: bool,
}

impl<'a> Checker<'_, 'a> {
    /// Reports what `step`, about the node `at`, asks of types that do not
    /// have it.
    pub(super) fn owed(&mut self, at: NodeId, step: &Step) {
        match step {
            Step::Call(x) => self.owed_by(at, x, Asks::Call),
            Step::Reference(x) => self.owed_by(at, x, Asks::Function),
            Step::Shown(x) => {
                if let Some(display) = self.known(Item::Display) {
                    self.answered(at, x.ty, display, |_| Asks::Interpolation);
                }
            }
            Step::Operator(x) => match self.program().known.item(x.interface) {
                Some(Item::Comparable) => {
                    let name = self.intern("compare");
                    let compare = self.program().members.get(&(x.interface, name)).copied();
                    if self.unanswerable(at, (x.receiver, x.interface), compare, true) {
                        return;
                    }
                    let asks = |op| Asks::Operator {
                        verb: "ordering",
                        op,
                    };
                    self.answered(at, x.receiver, x.interface, asks);
                }
                Some(Item::Equatable) => {
                    let part = self.program().without_equality(x.receiver, true);
                    let site = part.and_then(|part| Some((part, self.site(at)?)));
                    if let Some((part, site)) = site {
                        let (op, ty) = (site.by, x.receiver);
                        self.lack(site.pos, Lack::Compared { op, ty, part });
                        let fix = self.listed_fix(at);
                        if let Some(last) = self.program().diagnostics.last_mut() {
                            last.fix = fix;
                        }
                    } else if let Some(site) = self.site(at) {
                        self.unmet_clauses(site.pos, (x.receiver, x.interface), &Asks::Bound);
                    }
                }
                Some(Item::Debug) => {
                    if let Some(site) = self.site(at) {
                        self.unmet_clauses(site.pos, (x.receiver, x.interface), &Asks::Dbg);
                    }
                }
                _ => {}
            },
            Step::Ruled(x) => {
                // The rule is a function over what the type's parameters are.
                let Some((decl, args)) = self.named(x.ty) else {
                    return;
                };
                let params = self.program().type_decl(decl).map(|x| x.params.clone());
                let params = params.unwrap_or_default();
                for (&param, &ty) in params.iter().zip(&args) {
                    for bound in self.program().types.params[param].bounds.clone() {
                        let asked = self.program().types.substitute(bound, &params, &args);
                        self.bound((at, true), param, ty, (bound, asked));
                    }
                }
            }
            _ => {}
        }
    }

    /// Reports what `call`, a call or a function named as a value at `at`, asks
    /// of its type parameters and its receiver that they do not have.
    fn owed_by(&mut self, at: NodeId, call: &Call, asks: fn(Box<str>) -> Asks) {
        // A function that a `derive` makes has the bounds it asks of the type's
        // arguments, and no text that writes them.
        let holder = call.decl.and_then(|x| self.program().decls[x].holder);
        let of = holder.map(|x| self.program().impls[x].origin);
        let met = of == Some(ImplOrigin::Derive) || self.bounds_of(at, call);
        if met {
            self.owed_through(at, call, asks);
        }
    }

    /// Reports a receiver of `call` that has no impl of the interface it goes
    /// through.
    pub(super) fn owed_through(&mut self, at: NodeId, call: &Call, asks: fn(Box<str>) -> Asks) {
        let Some(of) = &call.through else {
            return;
        };
        let (ty, interface) = (of.receiver, of.interface);
        if self.unanswerable(at, (ty, interface), call.decl, false)
            || !self.answered(at, ty, interface, asks)
        {
            return;
        }
        let Some(asked) = self.given_by(call, of) else {
            return;
        };
        let erased = self.without_subtypes(asked);
        let mut answers = [asked, erased].into_iter();
        if answers.any(|x| self.would(Mode::Assign, x, ty)) {
            return;
        }
        // An argument that was refused says nothing of what the use gives.
        let whole = self.syntax_of(at).map(|x| x.0.span);
        if whole.is_some_and(|x| self.has_error_in(x)) {
            return;
        }
        let has = self.interfaces_as(interface, ty);
        if let Some(site) = self.site(at).filter(|_| !has.is_empty()) {
            let by = site.by;
            self.lack(site.pos, Lack::Arguments { ty, asked, has, by });
        }
    }

    /// The interface of `of`, with the arguments that `call` gives it: those
    /// that the type of the interface's function names. The others are open.
    /// None when it gives none.
    fn given_by(&mut self, call: &Call, of: &Through) -> Option<TypeId> {
        let Meaning::Member(member) = self.program().meaning(call.decl?).clone() else {
            return None;
        };
        let named = self.program().type_decl(of.interface)?.params.clone();
        let mut gives = false;
        let mut args = Vec::new();
        for (&param, &arg) in named.iter().zip(&of.args) {
            let types = &mut self.declared.program.types;
            let mut parts = member.params.iter().chain(&member.ret);
            let says = parts.any(|&x| types.mentions(x, param));
            gives |= says;
            args.push(if says { arg } else { self.hole() });
        }
        gives.then(|| self.program().types.named(of.interface, &args))
    }

    /// `interface` with the arguments that each impl of it for `ty` has, or
    /// each bound of `ty`, a type parameter.
    fn interfaces_as(&mut self, interface: DeclId, ty: TypeId) -> Vec<TypeId> {
        if let &TypeKind::Param(param) = self.kind(ty) {
            let program = &self.declared.program;
            let mut bounds = program.types.params[param].bounds.clone();
            bounds.retain(|&x| program.as_interface(x).is_some_and(|x| x.0 == interface));
            return bounds;
        }
        let mut has = Vec::new();
        for of in self.distinct_answers(interface, ty) {
            let args: Option<Vec<TypeId>> = of.args.into_iter().collect();
            has.extend(args.map(|x| self.program().types.named(interface, &x)));
        }
        has
    }

    /// Reports a use of `function`, one of `interface`, for an interface's
    /// value that cannot say whose it is.
    fn unanswerable(
        &mut self,
        at: NodeId,
        (ty, interface): (TypeId, DeclId),
        function: Option<DeclId>,
        orders: bool,
    ) -> bool {
        let is_value = self.program().interfaces_of(ty).is_some();
        let Some(function) = function.filter(|_| is_value) else {
            return false;
        };
        let Some(site) = self.site(at) else {
            return false;
        };
        let op = orders.then_some(site.by);
        self.asks_implementor(at, (ty, interface, function), site.pos, op)
    }

    /// Notes that something asks `interface` of `ty`, so that an import of an
    /// impl of it is used. A file needs none for an impl of its own.
    fn demanded(&mut self, ty: TypeId, interface: DeclId) {
        let Some((decl, _)) = self.named(ty) else {
            return;
        };
        let file = self.file();
        let program = self.program();
        let mut impls = program
            .answers
            .get(&(decl, interface))
            .into_iter()
            .flatten();
        if impls.any(|&x| program.impls[x].file != file) {
            program.demanded.insert((decl, interface));
        }
    }

    /// Reports `ty` when it does not implement `interface`, which the use at
    /// `at` asks of it. Says whether it does.
    fn answered(
        &mut self,
        at: NodeId,
        ty: TypeId,
        interface: DeclId,
        asks: impl Fn(Box<str>) -> Asks,
    ) -> bool {
        let item = self.program().known.item(interface);
        if item == Some(Item::DistinctInterface) {
            return true;
        }
        if item == Some(Item::Struct) {
            let abstracts = matches!(self.kind(ty), TypeKind::Param(_))
                || self.program().interfaces_of(ty).is_some();
            let found = self.lacking(ty, interface, false);
            if let Some(site) = self.site(at).filter(|_| !abstracts && !found.is_empty()) {
                // At the start of the line.
                let pos = Pos { col: 1, ..site.pos };
                let by = site.by;
                self.lack(pos, Lack::NoStruct { ty, by });
            }
            return true;
        }
        self.demanded(ty, interface);
        let found = self.lacking(ty, interface, false);
        if found.is_empty() {
            return true;
        }
        let Some(site) = self.site(at) else {
            return false;
        };
        let orders = item == Some(Item::Comparable);
        let shows = matches!(asks(site.by.clone()), Asks::Interpolation);
        let of = Use { node: at, shows };
        let found = self.unsaid(found, (Some(of), site.pos), None, orders);
        let asks = match site.tests {
            true => Asks::Membership,
            false => asks(site.by),
        };
        for of in found {
            let whole = of.ty == ty;
            if whole && site.tests {
                self.lack(site.pos, Lack::Collection { ty, interface });
                continue;
            }
            let mut pos = site.pos;
            let lack = match &asks {
                Asks::Call(by) | Asks::Function(by) if whole && !self.is_unwritten(of) => {
                    let asked = self.program().types.named(interface, &[]);
                    match self.made_base(of, asked, format!("`{by}`")) {
                        Some(lack) => lack,
                        None => Lack::Receiver {
                            ty,
                            interface,
                            by: by.clone(),
                        },
                    }
                }
                asks => {
                    // A stage that lacks this is marked at its `|>`.
                    pos = self.stage_of(at).unwrap_or(pos);
                    self.lack_of(of, asks, whole)
                }
            };
            self.lack(pos, lack);
        }
        false
    }

    /// Reports what the `where` clauses of the impls of `interface` that a use
    /// of `ty` at `pos` reaches ask and nothing answers. The use itself asks no
    /// impl: every type has `Debug`, and one is equal by its parts.
    fn unmet_clauses(&mut self, pos: Pos, (ty, interface): (TypeId, DeclId), asks: &Asks) {
        for of in self.lacking(ty, interface, false) {
            if of.within.is_some() {
                let lack = self.lack_of(of, asks, false);
                self.lack(pos, lack);
            }
        }
    }

    /// Reports the types of `found` that are a type parameter or an
    /// interface's, and gives the others.
    fn unsaid(
        &mut self,
        found: Vec<Lacking>,
        (at, pos): (Option<Use>, Pos),
        field: Option<&Subject>,
        orders: bool,
    ) -> Vec<Lacking> {
        let mut out = Vec::new();
        for of in found {
            let program = self.program();
            let is_param = matches!(program.types.kind(of.ty), TypeKind::Param(_));
            // An iterator is a function, which has no equality.
            let item = program.known.item(of.interface);
            let equal = matches!(item, Some(Item::Equatable | Item::Hashable));
            if !is_param && (equal || program.interfaces_of(of.ty).is_none()) {
                out.push(of);
                continue;
            }
            let asked = (of.ty, of.interface);
            let (pos, lack) = self.unguaranteed(asked, (at, pos), field.cloned(), orders);
            let file = self.file();
            let problems = &self.program().diagnostics;
            let mut before = problems.iter().filter(|x| x.file == file && x.pos == pos);
            if !before.any(|x| matches!(&x.problem, Problem::Lack(x) if *x == lack)) {
                self.lack(pos, lack);
            }
        }
        out
    }

    /// Whether `of` is a declared type with no impl of the interface at all,
    /// for which one alone is what is wanting.
    fn is_unwritten(&mut self, of: Lacking) -> bool {
        let Some((decl, _)) = self.named(of.ty) else {
            return false;
        };
        let program = self.program();
        let item = program.known.item(of.interface);
        let none =
            !program.is_subtype(of.ty) && !program.answers.contains_key(&(decl, of.interface));
        none && !self.cannot_have(of.ty, item)
    }

    fn made_base(&mut self, of: Lacking, asked: TypeId, by: String) -> Option<Lack> {
        let program = self.program();
        if !program.is_subtype(of.ty) {
            return None;
        }
        let maker = program.maker_of(of.interface)?;
        Some(Lack::MakesBase {
            ty: of.ty,
            base: program.subtype_base(of.ty),
            interface: asked,
            maker: program.decls[maker].name,
            by: by.into(),
        })
    }

    /// What is said of `of`, which `asks` for itself, or for the whole type
    /// that it is a part of.
    fn lack_of(&mut self, of: Lacking, asks: &Asks, whole: bool) -> Lack {
        let ty = of.ty;
        let asked = self.program().types.named(of.interface, &[]);
        if let Some(lack) = self.made_base(of, asked, String::new()) {
            return lack;
        }
        let derives = matches!(asks, Asks::Derive { .. });
        let shapeless = matches!(self.kind(ty), TypeKind::Func(_) | TypeKind::Record(_));
        let item = self.program().known.item(of.interface);
        match item {
            Some(Item::Display) if matches!(self.kind(ty), TypeKind::Func(_)) => {
                let asks = derives.then(|| asks.clone());
                Lack::Function { ty, asks }
            }
            Some(Item::Comparable) if shapeless => {
                let shown = derives || whole && matches!(asks, Asks::Operator { .. });
                let asks = shown.then(|| asks.clone());
                Lack::Order { ty, asks }
            }
            _ => Lack::Impl {
                interface: of.interface,
                ty,
                asks: asks.clone(),
                within: of.within.filter(|_| !self.cannot_have(ty, item)),
            },
        }
    }

    /// Reports the parts of `ty` that keep an impl it has from giving it
    /// `interface`, when nothing else does.
    pub(super) fn lacks_parts(
        &mut self,
        pos: Pos,
        ty: TypeId,
        interface: DeclId,
        asks: Asks,
    ) -> bool {
        let found = self.lacking(ty, interface, false);
        if found.is_empty() || found.iter().any(|x| x.interface == interface) {
            return false;
        }
        for of in self.unsaid(found, (None, pos), None, false) {
            let lack = self.lack_of(of, &asks, false);
            self.lack(pos, lack);
        }
        true
    }

    /// Reports the `Hashable` that `x`, a derive, has for a type with an
    /// `Equatable` of its own.
    pub(super) fn derived_hash(&mut self, file: FileId, node: &Node, x: &ImplConformance) {
        let hashable = known_name(Item::Hashable);
        let Some(written) = x.interfaces.iter().find(|x| last_name(x) == hashable) else {
            return;
        };
        let program = self.program();
        let is_it = |x: &Impl| {
            let is_hash = x.interface == program.known.get(Item::Hashable);
            (x.file, x.node) == (file, node.head.id) && is_hash
        };
        let Some(id) = program.impls.ids().find(|&x| is_it(&program.impls[x])) else {
            return;
        };
        let head = program.head(id).map(|x| x.receiver);
        let Some((decl, receiver)) = program.impls[id].receiver.zip(head) else {
            return;
        };
        if program.says_equality(decl) {
            self.body.env.file = file;
            let ty = self.name_of(decl);
            let help = self.own_hash(receiver);
            let problem = Problem::HashOfOwnEquality { ty };
            self.problem_helped(written.head.pos, problem, Some(help), None);
        }
    }

    /// Whether each type parameter of `call` is of a type with what its
    /// bounds ask for. Reports the ones that are not.
    fn bounds_of(&mut self, at: NodeId, call: &Call) -> bool {
        let mut met = true;
        let own = call.through.as_ref().and_then(|x| {
            let of = self.declared.program.type_decl(x.interface)?;
            match of.shape {
                Shape::Interface { self_param, .. } => Some(self_param),
                _ => None,
            }
        });
        let (params, types): (Vec<ParamId>, Vec<TypeId>) = call.instance.iter().copied().unzip();
        for &(param, ty) in &call.instance {
            let of_self = match own == Some(param) {
                true => self.program().types.params[param].bounds.len(),
                false => 0,
            };
            // Its own bounds come before those of the function's `where`.
            let own = self.program().types.params[param].bounds.len();
            let bounds = self.program().bounds_on(call.decl, param);
            for (i, bound) in bounds.into_iter().enumerate().skip(of_self) {
                let asked = self.program().types.substitute(bound, &params, &types);
                met &= self.bound((at, i < own), param, ty, (bound, asked));
            }
        }
        met
    }

    /// Whether `ty` implements `asked`, an interface with its arguments.
    pub(super) fn meets(&mut self, ty: TypeId, asked: TypeId) -> bool {
        let Some((interface, args)) = self.program().as_interface(asked) else {
            return true;
        };
        if !self.lacking(ty, interface, true).is_empty() {
            return false;
        }
        let known = !args.is_empty() && self.concrete(Some(ty)) && self.concrete(Some(asked));
        !known || self.would(Mode::Assign, asked, ty)
    }

    /// Whether `ty`, which `param` is, is what `bound` asks for, which is
    /// `asked` about this use. Reports it when it is not. `own` is whether it
    /// is a bound of `param` wherever that is, as an impl's parameter has.
    fn bound(
        &mut self,
        (at, own): (NodeId, bool),
        param: ParamId,
        ty: TypeId,
        (bound, asked): (TypeId, TypeId),
    ) -> bool {
        let Some((interface, _)) = self.program().as_interface(asked) else {
            return true;
        };
        self.demanded(ty, interface);
        if self.meets(ty, asked) {
            return true;
        }
        let found = self.lacking(ty, interface, true);
        let Some(site) = self.site(at) else {
            return false;
        };
        let is_empty = found.is_empty();
        let of = Use {
            node: at,
            shows: false,
        };
        let found = self.unsaid(found, (Some(of), site.pos), None, false);
        if found.is_empty() && !is_empty {
            return false;
        }
        let base = self.base(ty);
        let item = self.program().known.item(interface);
        let splits = matches!(self.kind(base), TypeKind::Record(_) | TypeKind::Tuple(_));
        let mut of_records = splits && !is_empty && item == Some(Item::Comparable);
        let direct = match self.kind(base).clone() {
            TypeKind::Tuple(items) => items.iter().map(|&x| self.resolved(x)).collect(),
            _ => vec![base],
        };
        for of in &found {
            let is_record =
                direct.contains(&of.ty) && matches!(self.kind(of.ty), TypeKind::Record(_));
            of_records &= is_record && self.program().without_equality(of.ty, true).is_none();
        }
        // The call is what asks this of the parts.
        if of_records {
            for of in found {
                let lack = self.lack_of(of, &Asks::Bound, false);
                self.lack(site.pos, lack);
            }
            return false;
        }
        // The impl's own bounds ask a part for more than it has. No impl is
        // missing for a part without a name, so the whole is what is named.
        let named = matches!(self.kind(base), TypeKind::Named(..));
        let equal = matches!(item, Some(Item::Equatable | Item::Hashable));
        let mut of_parts = named || splits && equal;
        for of in &found {
            let nameless = matches!(
                self.kind(of.ty),
                TypeKind::Func(_) | TypeKind::Record(_) | TypeKind::Tuple(_)
            );
            let item = self.program().known.item(of.interface);
            let by_equality = matches!(item, Some(Item::Equatable | Item::Hashable));
            of_parts &= of.ty != ty && of.ty != base && (!nameless || by_equality);
            // A bound of an impl asks for another interface than the call does.
            of_parts &= named || of.interface != interface;
        }
        if of_parts && !found.is_empty() {
            for of in found {
                let lack = self.lack_of(of, &Asks::Bound, false);
                self.lack(site.start.start, lack);
            }
            return false;
        }
        let name = self.program().types.params[param].name;
        let made = found.first().filter(|x| x.ty == ty).copied();
        let made = made.and_then(|x| {
            let program = &self.declared.program;
            let by = format!("`where {}: {}`", program.text(name), program.display(bound));
            self.made_base(x, asked, by)
        });
        let has = match is_empty {
            true => self.interfaces_as(interface, ty),
            false => Vec::new(),
        };
        let lack = made.unwrap_or(Lack::Bound {
            ty,
            param: name,
            bound,
            asked,
            has,
        });
        // The whole of the function's name is marked for the one and its first
        // word for the other.
        match own {
            true => self.lack(site.start, lack),
            false => self.lack(site.start.start, lack),
        }
        false
    }

    /// Reports each bound of `call` that what is known of the types at the call
    /// leaves unanswered. A later statement is no answer.
    pub(super) fn open_bounds(&mut self, at: NodeId, call: &Call) {
        let (params, types): (Vec<ParamId>, Vec<TypeId>) = call.instance.iter().copied().unzip();
        let types: Vec<TypeId> = types.into_iter().map(|x| self.resolved(x)).collect();
        if !types.iter().any(|&x| self.open(x)) {
            return;
        }
        for (&param, &ty) in params.iter().zip(&types) {
            for bound in self.program().bounds_on(call.decl, param) {
                let asked = self.program().types.substitute(bound, &params, &types);
                let Some((interface, args)) = self.program().as_interface(asked) else {
                    continue;
                };
                let name = self.text(self.name_of(interface)).into();
                if self.leaves_open(at, ty, interface, &args, (name, Why::OfBound)) {
                    continue;
                }
                if self.has_params(ty) || !self.asks_open(ty, interface) {
                    continue;
                }
                if let Some(site) = self.site(at) {
                    let param = self.program().types.params[param].name;
                    let lack = Lack::Open {
                        ty,
                        param,
                        bound,
                        asked,
                    };
                    self.lack(site.start.start, lack);
                }
            }
        }
    }

    /// Whether the impl of `interface` for `ty` asks something of an argument
    /// that nothing says.
    fn asks_open(&mut self, ty: TypeId, interface: DeclId) -> bool {
        if !self.open(ty) || matches!(self.kind(ty), TypeKind::Var(_)) {
            return false;
        }
        let is_var = |c: &mut Self, x: TypeId| {
            let x = c.resolved(x);
            matches!(c.kind(x), TypeKind::Var(_))
        };
        if let Some(parts) = self.program().asks_of_parts(ty, interface) {
            let mut parts = parts.into_iter();
            return parts.any(|(x, need)| is_var(self, x) || self.asks_open(x, need));
        }
        let infer = &mut self.body.infer;
        let found = infer.candidates(&mut self.declared.program, interface, ty);
        let [only] = &found[..] else {
            return false;
        };
        let params = self.program().head(only.by).map(|x| x.params.clone());
        let before = self.body.infer.snapshot();
        self.unify(Mode::Same, only.receiver, ty);
        let mut asks = false;
        for (param, &var) in params.unwrap_or_default().into_iter().zip(&only.vars) {
            let program = &self.declared.program;
            let mut bounds = program.types.params[param].bounds.iter();
            let known = bounds.any(|&x| {
                let of = program.as_interface(x);
                of.is_some_and(|x| !program.known.is(x.0, Item::Debug))
            });
            asks |= known && is_var(self, var);
        }
        self.body.infer.rollback(before);
        asks
    }

    /// Reports a bound or a function that leaves the interface's `args` open
    /// for a type with several impls. `used` is what the message names and why
    /// no impl is chosen.
    pub(super) fn leaves_open(
        &mut self,
        at: NodeId,
        ty: TypeId,
        interface: DeclId,
        args: &[TypeId],
        used: (Box<str>, Why),
    ) -> bool {
        let args: Vec<TypeId> = args.iter().map(|&x| self.resolved(x)).collect();
        if self.open(ty) || self.has_params(ty) || !args.iter().any(|&x| self.open(x)) {
            return false;
        }
        let base = self.base(ty);
        let found = self.distinct_answers(interface, base);
        let shown = |args: Vec<Option<TypeId>>| args.into_iter().flatten().collect();
        let impls: Vec<_> = found.into_iter().map(|x| (x.by, shown(x.args))).collect();
        let site = self.site(at).filter(|_| impls.len() > 1);
        let Some(site) = site else {
            return false;
        };
        self.unchosen(site.start.start, used.0, ty, impls, used.1);
        true
    }

    /// Every type that keeps `ty` from implementing `interface`: itself, or
    /// one it is made of. One that holds a part whose type was refused is
    /// said nothing of.
    /// `bounds` is whether a type parameter's bound asks.
    pub(super) fn lacking(&mut self, ty: TypeId, interface: DeclId, bounds: bool) -> Vec<Lacking> {
        let mut search = Search {
            bounds,
            within: None,
            trying: Vec::new(),
            found: Vec::new(),
        };
        self.lacks(ty, interface, &mut search);
        let mut found = search.found;
        found.retain(|x| !self.declared.program.holds_unknown(x.ty));
        found
    }

    /// Adds each type that keeps `ty` from implementing `interface`: itself,
    /// or one it is made of.
    fn lacks(&mut self, ty: TypeId, interface: DeclId, of: &mut Search) {
        let ty = self.resolved(ty);
        let this = Lacking {
            ty,
            interface,
            within: of.within,
        };
        let item = self.program().known.item(interface);
        let seen = of.trying.iter().chain(&of.found).any(|x| x.is(&this));
        if seen {
            return;
        }
        of.trying.push(this);
        let unlike = match item {
            Some(Item::Equatable) => self.program().without_equality(ty, false),
            Some(Item::Hashable) => self.program().without_hash(ty, false),
            _ => None,
        };
        if unlike.is_some() {
            return of.found.push(this);
        }
        match self.kind(ty) {
            TypeKind::Var(_) | TypeKind::Unknown | TypeKind::Partial(_) => return,
            TypeKind::Param(_) | TypeKind::Conjunction(_) | TypeKind::Named(..) => {
                let is_param = matches!(self.kind(ty), TypeKind::Param(_));
                if is_param || self.program().interfaces_of(ty).is_some() {
                    if item != Some(Item::Debug)
                        && self.guaranteed(ty, interface, of.bounds) == Some(false)
                    {
                        of.found.push(this);
                    }
                    return;
                }
            }
            _ => {}
        }
        if self.program().is_subtype(ty) {
            let base = self.base(ty);
            if self.program().lacks_impl(ty, interface) && self.implements(base, interface) {
                return of.found.push(this);
            }
            return self.lacks(base, interface, of);
        }
        match item {
            Some(Item::Struct) if self.program().has_fields(ty) => return,
            Some(Item::DistinctInterface) if self.program().inner_of(ty).is_some() => return,
            Some(Item::Struct | Item::DistinctInterface) => return of.found.push(this),
            _ => {}
        }
        let Some((decl, args)) = self.named(ty) else {
            match self.program().asks_of_parts(ty, interface) {
                Some(parts) => {
                    for (part, need) in parts {
                        self.lacks(part, need, of);
                    }
                }
                None if item == Some(Item::Debug) => {}
                None => of.found.push(this),
            }
            return;
        };
        let shared = matches!(
            item,
            Some(Item::Debug | Item::Equatable | Item::Hashable | Item::Comparable | Item::Display)
        );
        if !self.program().answers.contains_key(&(decl, interface)) {
            if !self.program().has_by_shape(ty, item) {
                of.found.push(this);
            }
            // With no impl to say otherwise, a type answers by its parts.
            if shared {
                for part in args {
                    self.lacks(part, interface, of);
                }
            }
            return;
        }
        let infer = &mut self.body.infer;
        let found = infer.candidates(&mut self.declared.program, interface, ty);
        let [only] = &found[..] else {
            if found.is_empty() {
                of.found.push(this);
            }
            return;
        };
        let by_parts = self.program().answers_by_parts(only.by);
        let before = self.body.infer.snapshot();
        // A part that is derived for is the impl's own type: the values of an
        // interface may be of a type the impl is not for.
        let mode = match self.body.derive {
            Some(_) => Mode::Strict,
            None => Mode::Same,
        };
        if !self.unify(mode, only.receiver, ty) {
            self.body.infer.rollback(before);
            return of.found.push(this);
        }
        let mut asked = Vec::new();
        let params = self.program().head(only.by).map(|x| x.params.clone());
        for (param, &var) in params.unwrap_or_default().into_iter().zip(&only.vars) {
            let part = self.resolved(var);
            for bound in self.program().types.params[param].bounds.clone() {
                let Some((need, _)) = self.program().as_interface(bound) else {
                    continue;
                };
                let within = Within {
                    by: only.by,
                    param: self.program().types.params[param].name,
                    bound,
                };
                let within = (need != interface).then_some(within);
                asked.push((part, need, true, within));
            }
        }
        self.body.infer.rollback(before);
        // No impl of a `Regex` or a `Route` reads its argument.
        let phantom = matches!(
            self.program().known.item(decl),
            Some(Item::Regex | Item::Route)
        );
        if by_parts && shared && !phantom {
            asked.extend(args.into_iter().map(|x| (x, interface, of.bounds, None)));
        }
        // Only std's own `where` reads a subtype at its base.
        let std = {
            let file = self.program().impls[only.by].file;
            self.program().files[file].module.starts_with("std/")
        };
        let outer = (of.bounds, of.within);
        for (part, need, bounds, within) in asked {
            let made = |c: &mut Self| c.program().maker_of(need).is_some();
            if !std && self.program().is_subtype(part) && made(self) {
                return of.found.push(this);
            }
            of.bounds = bounds;
            of.within = within.or(outer.1);
            self.lacks(part, need, of);
            (of.bounds, of.within) = outer;
        }
    }

    /// Reports the first `Set` or `Map` in `ty` whose element or key cannot be
    /// one, when `node` is what builds it. It is said once for each type in a
    /// function, unless the trial that said it was taken back.
    pub(super) fn keys_built(&mut self, node: &Node, ty: TypeId) {
        let headed = matches!(&node.kind, NodeKind::ListLit(x) if x.type_name.is_some());
        let builds = match &node.kind {
            NodeKind::MapLit(_) | NodeKind::Call(_) => true,
            NodeKind::Binary(x) => x.op.0 == "|>",
            _ => headed,
        };
        if !builds {
            return;
        }
        let ty = self.resolved(ty);
        let of = self.program().collection(ty);
        if headed && !self.program().is_std(of, Item::Set) {
            return;
        }
        let Some(lack) = self.program().unkeyable(ty) else {
            let key = match headed || matches!(&node.kind, NodeKind::MapLit(_)) {
                true => self.named(of).and_then(|x| x.1.first().copied()),
                false => None,
            };
            for item in [Item::Equatable, Item::Hashable] {
                if let (Some(key), Some(interface)) = (key, self.known(item)) {
                    self.unmet_clauses(node.head.pos, (key, interface), &Asks::Bound);
                }
            }
            return;
        };
        let (file, function) = (self.file(), self.body.function);
        let help = match &lack {
            Lack::Key {
                part,
                hash: Some(_),
                ..
            } => Some(self.own_hash(*part)),
            _ => None,
        };
        let found = &self.declared.program.diagnostics;
        let is_same =
            |x: &Diagnostic| x.file == file && matches!(&x.problem, Problem::Lack(x) if *x == lack);
        let mut said = self.unkeyed.iter().filter(|x| x.0 == function);
        if said.any(|x| found.get(x.1).is_some_and(is_same)) {
            return;
        }
        self.unkeyed.push((function, found.len()));
        self.problem_helped(node.head.pos, Problem::Lack(lack), help, None);
    }

    /// Demands of each part of a type what its `derive` in `files` needs. It
    /// answers what is wrong at each, but for the impls no type has.
    pub(super) fn derived_parts(&mut self, files: &[FileId]) -> Vec<(Pos, Diagnostic)> {
        let mut out = Vec::new();
        let from = self.program().diagnostics.len();
        for id in self.program().impls.ids().collect::<Vec<_>>() {
            let of = self.program().impls[id].clone();
            if of.origin != ImplOrigin::Derive || !files.contains(&of.file) {
                continue;
            }
            let (Some(interface), Some(decl)) = (of.interface, of.receiver) else {
                continue;
            };
            let Some(receiver) = self.program().head(id).map(|x| x.receiver) else {
                continue;
            };
            if self.program().known.is(interface, Item::Variants) {
                continue;
            }
            let own = self.program().decls[decl].file == of.file;
            self.body.env.file = of.file;
            let hashes = self.program().known.is(interface, Item::Hashable);
            if hashes && self.program().says_equality(decl) {
                continue;
            }
            let head = self.program().head(id).map(|x| x.params.clone());
            self.body.env.params.clear();
            let head = head.unwrap_or_default();
            self.declared.add_params(&mut self.body.env, &head);
            let shown = self.program().display(receiver);
            let name = self.name_of(interface);
            self.body.derive = Some(format!("derive {} for {shown}", self.text(name)));
            if self.program().known.is(interface, Item::FromJson) && self.unwritten(decl) {
                continue;
            }
            let (mut read, mut unsaid) = (Vec::new(), Vec::new());
            for part in self.program().parts_of(receiver) {
                let found = self.lacking(part.ty, interface, false);
                // The error of a declared type inside the field's is enough.
                let again = |x: &Lacking| x.ty == part.ty || self.named(x.ty).is_none();
                if own && found.iter().any(again) && !self.implements(part.ty, interface) {
                    read.extend(self.read_as(part.ty, (interface, decl)));
                }
                let pos = match own {
                    true => part.pos,
                    false => self.program().impls[id].pos,
                };
                let field = Subject::Field {
                    interface: self.name_of(interface),
                    ty: self.name_of(decl),
                    part: part.name.clone().into(),
                };
                let before = self.program().diagnostics.len();
                let found = self.unsaid(found, (None, pos), Some(&field), false);
                unsaid.append(&mut self.program().diagnostics.split_off(before));
                let asks = Asks::Derive {
                    interface: self.program().decls[interface].name,
                    ty: self.program().decls[decl].name,
                    part: part.name.into(),
                };
                for of in found {
                    let lack = self.lack_of(of, &asks, of.ty == part.ty);
                    self.lack(pos, lack);
                }
            }
            let at = self.program().impls[id].pos;
            let found = self.program().diagnostics.split_off(from);
            let found = found.into_iter().chain(read).chain(unsaid);
            out.extend(found.map(|x| (at, x)));
        }
        out
    }

    /// What a derived `FromJson` of the struct `decl` says a second time of a
    /// field whose own type `ty` has none, at the struct's name: its function reads
    /// each field with a call that asks for the impl.
    fn read_as(&mut self, ty: TypeId, (interface, decl): (DeclId, DeclId)) -> Vec<Diagnostic> {
        let program = self.program();
        let of = program.type_decl(decl).map(|x| &x.shape);
        let reads = program.known.is(interface, Item::FromJson);
        if !reads || !matches!(of, Some(Shape::Struct { .. })) {
            return Vec::new();
        }
        let pos = program.decls[decl].pos;
        let before = program.diagnostics.len();
        let lack = match program.interfaces_of(ty) {
            Some(_) => {
                self.unguaranteed((ty, interface), (None, pos), None, false)
                    .1
            }
            None => {
                let bound = program.types.named(interface, &[]);
                Lack::Bound {
                    ty,
                    param: self.intern("T"),
                    bound,
                    asked: bound,
                    has: Vec::new(),
                }
            }
        };
        self.lack(pos, lack);
        self.program().diagnostics.split_off(before)
    }

    /// Notes what the rule of each generic type in `files` is tried at.
    pub(super) fn tried_rules(&mut self, files: &[FileId]) {
        const TRIED: [Item; 5] = [Item::Int, Item::String, Item::Float, Item::Bool, Item::Unit];
        let int = self.std(Item::Int, &[]);
        for decl in self.program().decls.ids().collect::<Vec<_>>() {
            let file = self.program().decls[decl].file;
            let of = self.program().type_decl(decl).cloned();
            let of = of.filter(|x| !x.params.is_empty() && x.shape.rule().is_some());
            let of = of.filter(|x| !matches!(x.shape, Shape::Struct { .. }));
            let std = self.program().files[file].module.starts_with("std/");
            let Some(params) = of.map(|x| x.params).filter(|_| !std) else {
                continue;
            };
            if !files.contains(&file) {
                continue;
            }
            let bounds = params.iter();
            let bounds: Vec<Box<[TypeId]>> = bounds
                .map(|&x| self.program().types.params[x].bounds.clone().into())
                .collect();
            let first = bounds.iter().map(|x| match &x[..] {
                [] => int,
                [only] => Some(*only),
                more => Some(self.program().conjunction(more)),
            });
            let Some(first) = first.collect::<Option<Vec<TypeId>>>() else {
                continue;
            };
            // A bound may name another parameter, `T: Into<U>`.
            let types = &mut self.program().types;
            let own = first.iter().map(|&x| types.substitute(x, &params, &first));
            let mut tries = vec![own.collect::<Vec<_>>()];
            if bounds.iter().any(|x| !x.is_empty()) {
                let one = TRIED.into_iter().find_map(|x| {
                    let ty = self.std(x, &[])?;
                    let asked = bounds.iter().flat_map(|x| x.iter());
                    let asked: Vec<TypeId> = asked.copied().collect();
                    let all = asked.into_iter().all(|x| {
                        let of = self.program().as_interface(x).map(|x| x.0);
                        of.is_some_and(|x| self.lacking(ty, x, true).is_empty())
                    });
                    all.then_some(ty)
                });
                tries.extend(one.map(|x| vec![x; params.len()]));
            }
            let open = self.program().types.params_of(&params);
            let whole = self.program().types.named(decl, &open);
            let Some(over) = self.program().made_of(whole) else {
                continue;
            };
            let tries = tries.into_iter().map(|args| {
                let base = self.program().types.substitute(over, &params, &args);
                Tried { args, base }
            });
            let tries = tries.collect();
            self.program().tried.insert(decl, tries);
        }
    }

    /// Reports the fields of `ty` that write no type, which a `from_json`
    /// made from the fields reads them by.
    fn unwritten(&mut self, ty: DeclId) -> bool {
        let program = self.program();
        let of = |x: &Untyped| x.decl == ty || program.decls[x.decl].parent == Some(ty);
        let fields: Vec<Untyped> = program.untyped.iter().copied().filter(of).collect();
        let mut found = false;
        for field in fields {
            let Some((name, pos)) = self.field_at(field) else {
                continue;
            };
            let name = match field.decl == ty {
                true => name.to_string(),
                false => format!("{}.{name}", self.text(self.name_of(field.decl))),
            };
            let text = self.default_of(field.decl, field.slot);
            let what = Misdeclared::UnwrittenField {
                ty: self.text(self.name_of(ty)).into(),
                field: name.into(),
                text: text.map(|x| self.written(x)).unwrap_or_default(),
            };
            self.problem(pos, Problem::Misdeclared(what.into()));
            found = true;
        }
        found
    }

    /// Reports `lack`, or keeps it for the end when it is of an impl, which
    /// is reported once.
    pub(super) fn lack(&mut self, pos: impl Into<Extent>, lack: Lack) {
        let file = self.file();
        let kept = match &lack {
            &Lack::Impl {
                ty,
                interface,
                within,
                ..
            } => self.is_unwritten(Lacking {
                ty,
                interface,
                within,
            }),
            _ => false,
        };
        let help = self.remedy(&lack);
        let found = Diagnostic::new(file, pos, Problem::Lack(lack)).helped(help, None);
        match kept {
            true => self.unmet.push(found),
            false => self.program().diagnostics.push(found),
        }
    }

    /// Reports each type that lacks an impl where it is first asked for.
    pub(super) fn missing(&mut self) {
        let mut found = std::mem::take(&mut self.unmet);
        let program = &self.declared.program;
        let key = |x: &Diagnostic| match &x.problem {
            Problem::Lack(Lack::Impl { interface, ty, .. }) => {
                let decl = program.types.as_named(*ty).map(|x| x.0);
                let name = |x: DeclId| program.text(program.decls[x].name).to_string();
                Some((name(*interface), decl.map(name), *interface, decl))
            }
            _ => None,
        };
        let place = |x: &Diagnostic| (x.file, x.pos.line, x.pos.col);
        found.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| place(a).cmp(&place(b))));
        found.dedup_by(|b, a| {
            let again = key(a) == key(b);
            let at = (b.file, b.pos);
            let is_told = (a.file, a.pos) == at || a.related.iter().any(|x| (x.file, x.pos) == at);
            if let (true, Problem::Lack(Lack::Impl { asks, .. })) = (again && !is_told, &b.problem)
            {
                let end = Pos::default();
                a.related.push(Related {
                    file: b.file,
                    pos: b.pos,
                    end,
                    what: Beside::AlsoRequired(asks.clone()),
                });
            }
            again
        });
        self.program().diagnostics.extend(found);
    }

    /// The edit that makes a list of each `Iter` that the comparison `at` has
    /// beside a list or another `Iter`.
    fn listed_fix(&mut self, at: NodeId) -> Option<Fix> {
        let (_, shape) = self.syntax_of(at)?;
        let x = cast::<ast::Binary>(shape)?;
        let mut edits = Vec::new();
        for node in [&*x.left, &*x.right] {
            let key = (self.file(), node.head.id);
            let ty = self.program().values.get(&key).copied();
            if self.is(ty, Item::Iter) {
                let (start, end) = (starts_at(node), node.head.span.end);
                edits.push(Edit::new(start, start, "Iter.to_list(".to_string()));
                edits.push(Edit::new(end, end, ")".to_string()));
            } else if !self.is(ty, Item::List) {
                return None;
            }
        }
        let title = "Collect the Iter with `Iter.to_list`".to_string();
        (!edits.is_empty()).then(|| Fix::new(title, edits))
    }

    /// The first `T` of this file that `is` holds of.
    pub(super) fn syntax_that<T: Syntax>(
        &self,
        is: impl Fn(&Head, &T) -> bool,
    ) -> Option<(&'a Head, &'a T)> {
        let sources = self.declared.sources;
        let mut found = None;
        walk(sources[self.file()].tree.view(), &mut |head, shape| {
            found = found.or(head.zip(cast::<T>(shape)).filter(|x| is(x.0, x.1)));
            found.is_none()
        });
        found
    }

    /// The node `at` of this file.
    pub(super) fn syntax_of(&self, at: NodeId) -> Option<(&'a Head, &'a dyn Syntax)> {
        let sources = self.declared.sources;
        let mut found = None;
        walk(sources[self.file()].tree.view(), &mut |head, shape| {
            if let Some(head) = head.filter(|x| x.id == at) {
                found = Some((head, shape));
            }
            found.is_none()
        });
        found
    }

    /// The `|>` before the call `at`.
    fn stage_of(&self, at: NodeId) -> Option<Pos> {
        let mut found = None;
        let sources = self.declared.sources;
        walk(sources[self.file()].tree.view(), &mut |head, shape| {
            let pipe = cast::<ast::Binary>(shape).filter(|x| x.op.0 == "|>");
            if pipe.is_some_and(|x| x.right.head.id == at) {
                found = head.map(|x| x.pos);
            }
            found.is_none()
        });
        found
    }

    /// Where the node `at` of this file starts.
    pub(super) fn starts_of(&mut self, at: NodeId) -> Option<Pos> {
        self.site(at).map(|x| x.start.start)
    }

    /// The use of an interface that the node `at` of this file is.
    pub(super) fn site(&mut self, at: NodeId) -> Option<Site> {
        let (head, shape) = self.syntax_of(at)?;
        let mut site = Site {
            pos: head.pos,
            whole: head.pos,
            start: head.pos.into(),
            by: "".into(),
            tests: false,
        };
        if let Some(x) = cast::<ast::Call>(shape) {
            site.start = Extent::from(&*x.func);
            site.whole = site.start.start;
            site.by = self.written(&x.func);
        } else if let Some(x) = cast::<ast::Binary>(shape) {
            site.start = starts_at(&x.left).into();
            site.by = x.op.0.into();
            if x.op.0 == "in" {
                site.pos = x.right.head.pos;
                site.tests = true;
            }
        } else if let Some(x) = cast::<ast::FieldAccess>(shape) {
            site.start = starts_at(&x.object).into();
            let object = self.written(&x.object);
            site.by = format!("{object}.{}", x.field.kind.name).into();
        } else if let Some(x) = cast::<ast::Ident>(shape) {
            site.by = x.name.clone();
        }
        Some(site)
    }
}
