//! Operators, and the pipe.

use nomi_syntax::ast::{
    self, Binary, Head, If, Is, Lambda, Node, NodeId, NodeKind, Span, Syntax, Tap, TryOp, Unary,
};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ImplId, ParamId, TypeId};
use crate::diagnostic::{Diagnostic, Operand, Problem};
use crate::diagnostic::{Edit, Fix};
use crate::elaborate::{Call, Fill, Reach, Step, Through};
use crate::infer::Mode;
use crate::known::Item;
use crate::lack::{Asks, Lack};
use crate::misfit::Misfit;
use crate::misshapen::Misshapen;
use crate::names::Name;
use crate::program::{Means, Shape};
use crate::range::Family;
use crate::rational::Rational;
use crate::types::{FuncType, TypeKind};
use crate::unchosen::Why;

use super::annotate::Joined;
use super::block::{asserting, piped, ungrouped};
use super::call::{in_order, Applied, Arg, Callee};
use super::literal::{literal_form, literals_take};
use super::member::Owner;
use super::ranges::literal_range;
use super::syntax::{
    argument, holds_number, is_collection_name, is_number, is_number_literal, needs_type, starts_at,
};
use super::waits::Wait;
use super::{Checker, Ty};
use crate::related::Beside;
use crate::source::Extent;

/// Each operator with the interface it is a function of and what it does.
/// `Remainder` is an operator by its interface's name alone.
const OPERATORS: [(&str, Item, &str); 10] = [
    ("+", Item::Add, "add"),
    ("-", Item::Subtract, "subtract"),
    ("*", Item::Multiply, "multiply"),
    ("/", Item::Divide, "divide"),
    ("", Item::Remainder, "remainder"),
    ("&&&", Item::BitwiseAnd, "bitwise and"),
    ("|||", Item::BitwiseOr, "bitwise or"),
    ("^^^", Item::BitwiseXor, "bitwise xor"),
    ("<<<", Item::ShiftLeft, "shift left"),
    (">>>", Item::ShiftRight, "shift right"),
];

/// Whether a call of a function of `interface` is an operator.
pub(super) fn is_operator(interface: Item) -> bool {
    OPERATORS.iter().any(|x| x.1 == interface)
}

/// The interface an operator is a function of.
fn interface_of(op: &str) -> Option<Item> {
    OPERATORS.iter().find(|x| x.0 == op).map(|x| x.1)
}

/// An operator's use: `a / b`, or `Divide.divide(a, b)`.
#[derive(Clone, Copy)]
pub(super) struct Operation<'a> {
    pub at: NodeId,
    pub pos: Pos,
    interface: Item,
    /// What is called, when it is written as a call.
    call: Option<&'a Node>,
    left: &'a Node,
    right: &'a Node,
}

/// Whether `node` is a literal of a list, a vector, a set or a map.
fn is_collection(node: &Node) -> bool {
    match &ungrouped(node).kind {
        NodeKind::ListLit(x) => x.type_name.as_deref().is_none_or(is_collection_name),
        NodeKind::MapLit(x) => x.type_name.is_none(),
        _ => false,
    }
}

/// Whether `node` is a call that a pipe fills, or a `try`, a `must` or a `not`
/// of one.
fn is_call_stage(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Call(_) => true,
        NodeKind::Unwrap(x) => is_call_stage(&x.expr),
        NodeKind::TryOp(x) => x.expr.as_deref().is_some_and(is_call_stage),
        NodeKind::Unary(x) => x.op.0 == "not" && is_call_stage(&x.right),
        _ => false,
    }
}

/// The `is` test that ends `node`, written last in a run of `and`, `or` and
/// `not` without parentheses.
fn last_test(node: &Node) -> Option<&Is> {
    match &node.kind {
        NodeKind::Is(x) => Some(x),
        NodeKind::Binary(x) if matches!(x.op.0, "and" | "or") => last_test(&x.right),
        NodeKind::Unary(x) if x.op.0 == "not" => last_test(&x.right),
        _ => None,
    }
}

impl<'a> Checker<'_, 'a> {
    pub(super) fn unary(&mut self, node: &'a Node, x: &'a Unary, want: Ty) -> Ty {
        self.asserts_no_operand(&x.right, x.op.0);
        let asked = self.arithmetic_as(node, want);
        let operand = self.expr_wanting(&x.right, asked)?;
        let pos = node.head.pos;
        match x.op.0 {
            "-" => {
                let base = self.base(operand);
                let numbers = [Item::Int, Item::Float, Item::Decimal];
                if !numbers.into_iter().any(|x| self.is(Some(base), x)) {
                    self.problem(pos, Problem::NotNumeric { ty: base });
                    return Some(operand);
                }
                Some(base)
            }
            "not" => {
                self.must_be_bool(Misfit::Not, pos, operand);
                self.std(Item::Bool, &[])
            }
            _ => self.bitwise_not(node, operand),
        }
    }

    /// Reports an assertion that is the operand `node` of `op`. Its value is
    /// what it checked, so `not assert x` is never the check it reads as.
    fn asserts_no_operand(&mut self, node: &Node, op: &'static str) {
        let node = ungrouped(node);
        if let NodeKind::Assertion(x) = &node.kind {
            let keyword = asserting(x);
            self.misshapen(node.head.pos, Misshapen::AssertionOperand { keyword, op });
        }
    }

    fn bitwise_not(&mut self, node: &'a Node, operand: TypeId) -> Ty {
        let operand = self.base(operand);
        if let TypeKind::Var(_) = self.kind(operand) {
            return Some(operand);
        }
        let interface = self.known(Item::BitwiseNot)?;
        match self.arguments_of(interface, operand).as_deref() {
            Some(&[out]) => {
                self.uses_operator(node, interface, operand, &[out], None);
                Some(out)
            }
            _ => {
                let found = self.impls_for(interface, operand);
                match found.first().map(|x| (x.0, &x.1[..])) {
                    Some((by, &[Some(out)])) => {
                        self.uses_operator(node, interface, operand, &[out], Some(by));
                        Some(out)
                    }
                    _ if self.is(Some(operand), Item::Int) => Some(operand),
                    _ => {
                        let how = ("~~~".into(), "bitwise not");
                        self.no_operator(node.head.pos, interface, operand, how);
                        Some(operand)
                    }
                }
            }
        }
    }

    /// Notes that `node` is a use of `interface` for a `receiver`.
    pub(super) fn uses_operator(
        &mut self,
        node: &Node,
        interface: DeclId,
        receiver: TypeId,
        args: &[TypeId],
        by: Option<ImplId>,
    ) {
        let through = Through {
            interface,
            receiver,
            args: args.to_vec(),
            reach: by.map(Reach::Impl),
        };
        self.note(node.head.id, Step::Operator(through));
    }

    pub(super) fn must_be_bool(&mut self, what: Misfit, at: impl Into<Extent>, have: TypeId) {
        let Some(bool) = self.std(Item::Bool, &[]) else {
            return;
        };
        if !self.attempt(Mode::Same, bool, have) {
            self.mismatch(what, at.into(), bool, have);
        }
    }

    pub(super) fn binary(&mut self, node: &'a Node, x: &'a Binary, want: Ty) -> Ty {
        let pos = node.head.pos;
        if x.op.0 != "|>" {
            self.asserts_no_operand(&x.left, x.op.0);
            self.asserts_no_operand(&x.right, x.op.0);
        }
        match x.op.0 {
            "|>" => self.pipe(&x.left, &x.right, want),
            "in" => self.contains(node, x),
            "==" | "!=" | "<" | ">" | "<=" | ">=" => {
                let (left, right) = self.compared(node.head.pos, x);
                if let (Some(left), Some(right)) = (left, right) {
                    self.compares(node, x.op.0, left, right);
                    let (left, right) = (self.without_subtypes(left), self.without_subtypes(right));
                    if !self.unify(Mode::Same, left, right) {
                        let what = match x.op.0 {
                            "==" | "!=" => "equality",
                            _ => "comparison",
                        };
                        self.mismatch(Misfit::Compared(what), pos, left, right);
                    }
                }
                self.std(Item::Bool, &[])
            }
            "and" | "or" => {
                let left = self.expr(&x.left);
                let right = self.in_scope(Span::default(), None, |c| {
                    let facts = c.condition_facts(&x.left, x.op.0 == "and");
                    c.narrow(&facts);
                    c.expr(&x.right)
                });
                let op = if x.op.0 == "and" { "and" } else { "or" };
                if let Some(ty) = left {
                    self.must_be_bool(Misfit::Operands(op, None), starts_at(&x.left), ty);
                }
                if let Some(ty) = right {
                    let patterns = last_test(&x.left).filter(|_| op == "or").map(|test| {
                        let mut written = |x| self.written(ungrouped(x));
                        let (value, first) = (written(&test.value), written(&test.pattern));
                        format!("{value} is ({first} or {})", written(&x.right)).into()
                    });
                    self.must_be_bool(Misfit::Operands(op, patterns), starts_at(&x.right), ty);
                }
                self.std(Item::Bool, &[])
            }
            _ => self.arithmetic(node, x, want),
        }
    }

    // Arithmetic.

    fn arithmetic(&mut self, node: &'a Node, x: &'a Binary, want: Ty) -> Ty {
        let (left, right) = self.operands(node, x, want);
        let (Some(have), Some(right)) = (left, right) else {
            return left;
        };
        let (left, right) = self.operand_types(have, right);
        let of = Operation {
            at: node.head.id,
            pos: node.head.pos,
            interface: interface_of(x.op.0)?,
            call: None,
            left: &x.left,
            right: &x.right,
        };
        let (ty, through) = self.operator(&of, left, right, want);
        if let Some(through) = through {
            let receiver = have;
            let through = Through {
                receiver,
                ..through
            };
            self.note(node.head.id, Step::Operator(through));
        }
        ty
    }

    /// The types that the operands `left` and `right` are added or divided
    /// as: what both are, where they hold subtypes.
    pub(super) fn operand_types(&mut self, left: TypeId, right: TypeId) -> (TypeId, TypeId) {
        let (left, right) = (self.base(left), self.base(right));
        if left != right {
            let has_subtype = |c: &mut Self, ty| c.without_subtypes(ty) != ty;
            if has_subtype(self, left) || has_subtype(self, right) {
                if let Some(joined) = self.subtype_join(left, right) {
                    return (joined, joined);
                }
            }
        }
        (left, right)
    }

    /// `Divide.divide(a, b)`, which is `a / b`.
    pub(super) fn operator_call(
        &mut self,
        item: Item,
        (at, pos): (NodeId, Pos),
        callee: &Callee<'a>,
        args: [&Arg<'a>; 2],
        (said, want): (&[(ParamId, TypeId)], Ty),
    ) -> Applied {
        let [left, right] = args;
        let have = left.checked.flatten();
        let (opening, first) = self.first_param(callee, said).unzip();
        let is_named = have.zip(first).is_none_or(|(have, named)| {
            self.must_fit(Misfit::Argument(1), argument(left.node), named, have)
        });
        // `todo` is whatever the first parameter is.
        let have = match first {
            Some(first) if self.nothing_left(have) => Some(first),
            _ => have,
        };
        let asked = have
            .filter(|_| is_named && is_number(right.node))
            .and_then(|ty| self.literal_operand(item, right.node, ty, true));
        let other = self.expr_wanting(right.node, asked);
        if !is_named {
            return Applied::default();
        }
        let (Some(have), Some(other)) = (have, other) else {
            return Applied::default();
        };
        let (have, other) = (self.base(have), self.base(other));
        let of = Operation {
            at,
            pos,
            interface: item,
            call: callee.func,
            left: left.node,
            right: right.node,
        };
        let (ty, through) = self.operator(&of, have, other, want);
        // The left operand says each type parameter of an impl's own function.
        let instance = match (callee.interface, opening) {
            (None, Some(x)) => x.params.into_iter().zip(x.vars).collect(),
            _ => Vec::new(),
        };
        let call = through.map(|through| Call {
            decl: callee.decl,
            copies: None,
            instance,
            through: Some(through),
            slots: in_order(&args.map(|x| *x)),
            never_returns: false,
            unawaited: false,
        });
        Applied { ty, call }
    }

    fn operands(&mut self, node: &'a Node, x: &'a Binary, want: Ty) -> (Ty, Ty) {
        match (is_number(&x.left), is_number(&x.right)) {
            (true, true) => {
                let mut asked = self.arithmetic_as(node, want);
                if asked.is_none() {
                    asked = literal_form(node).and_then(|x| self.std(x, &[]));
                }
                let left = self.expr_wanting(&x.left, asked);
                return (left, self.expr_wanting(&x.right, asked));
            }
            (false, true) => {
                let left = self.expr(&x.left);
                let asked = left
                    .and_then(|ty| self.literal_operand(interface_of(x.op.0)?, &x.right, ty, true));
                return (left, self.expr_wanting(&x.right, asked));
            }
            (true, false) => {
                let right = self.expr(&x.right);
                let asked = right
                    .and_then(|ty| self.literal_operand(interface_of(x.op.0)?, &x.left, ty, false));
                return (self.expr_wanting(&x.left, asked), right);
            }
            (false, false) => {}
        }
        if matches!(x.op.0, "+" | "-") {
            match (is_collection(&x.left), is_collection(&x.right)) {
                (false, true) => {
                    let left = self.expr(&x.left);
                    let right = self.collection_operand(&x.right, left);
                    return (left, right);
                }
                (true, false) => {
                    let right = self.expr(&x.right);
                    let left = self.collection_operand(&x.left, right);
                    return (left, right);
                }
                _ => {}
            }
        }
        let left = self.expr(&x.left);
        (left, self.expr(&x.right))
    }

    /// What a number literal beside a value of `other` is read as.
    fn literal_operand(&mut self, op: Item, node: &Node, other: TypeId, on_right: bool) -> Ty {
        let other = self.base(other);
        if let Some(item) = self.number_item(other) {
            return literals_take(node, item).then_some(other);
        }
        if !matches!(self.kind(other), TypeKind::Named(..)) {
            return None;
        }
        let interface = self.known(op)?;
        let own = literal_form(node).unwrap_or(Item::Int);
        let takes = |c: &mut Self, item: Item| {
            let Some(ty) = c.std(item, &[]) else {
                return false;
            };
            let (receiver, operand) = if on_right { (other, ty) } else { (ty, other) };
            let operand = c.resolved(operand);
            let found = c.impls_for(interface, receiver);
            found
                .iter()
                .any(|x| x.1.first().copied().flatten() == Some(operand))
        };
        if takes(self, own) {
            return None;
        }
        let mut found = None;
        for item in [Item::Byte, Item::Float, Item::Decimal] {
            if item != own && literals_take(node, item) && takes(self, item) {
                if found.is_some() {
                    return None;
                }
                found = Some(item);
            }
        }
        self.std(found?, &[])
    }

    fn collection_operand(&mut self, node: &'a Node, other: Ty) -> Ty {
        let Some(other) = other else {
            return self.expr(node);
        };
        let other = self.base(other);
        let is_map = self.is(Some(other), Item::Map);
        let is_seq = [Item::List, Item::Vector, Item::Set]
            .into_iter()
            .any(|x| self.is(Some(other), x));
        let fits = match &ungrouped(node).kind {
            NodeKind::MapLit(_) => is_map,
            NodeKind::ListLit(x) => match x.type_name.as_deref() {
                Some(head) => is_seq && self.std_head(head) == self.sequence_of(other),
                None => is_seq,
            },
            _ => is_seq,
        };
        if !fits || !self.concrete(Some(other)) {
            return self.expr(node);
        }
        self.either_way(node, other)
    }

    /// Checks `node` as an `asked`, or by itself when it is not one.
    fn either_way(&mut self, node: &'a Node, asked: TypeId) -> Ty {
        let before = self.point();
        let ty = self.expr_as(node, asked);
        if self.program().diagnostics.len() == before.problems {
            return ty;
        }
        self.back_to(before);
        self.expr(node)
    }

    /// The arguments of `interface` that a type parameter or an interface
    /// says for itself.
    fn arguments_of(&mut self, interface: DeclId, ty: TypeId) -> Option<Vec<TypeId>> {
        let bounds = match self.kind(ty) {
            &TypeKind::Param(param) => self.program().types.params[param].bounds.clone(),
            _ => vec![ty],
        };
        let mut bounds = bounds.into_iter();
        bounds.find_map(|x| {
            let of = self.program().as_interface(x)?;
            (of.0 == interface).then_some(of.1)
        })
    }

    /// What an operator gives for a `left` and a `right`, and the impl it is
    /// by.
    pub(super) fn operator(
        &mut self,
        of: &Operation<'a>,
        left: TypeId,
        right: TypeId,
        want: Ty,
    ) -> (Ty, Option<Through>) {
        let mut left = self.resolved(left);
        let Some(interface) = self.known(of.interface) else {
            return (None, None);
        };
        if self.is_var(left) && !self.is_awaited(left) {
            self.attempt(Mode::Same, left, right);
            left = self.resolved(left);
        }
        let through = |args: [TypeId; 2], by: Option<ImplId>| {
            let through = Through {
                interface,
                receiver: left,
                args: args.to_vec(),
                reach: by.map(Reach::Impl),
            };
            Some(through)
        };
        if self.is_var(left) {
            let gives = self.hole();
            let wait = Wait::Operator {
                of: *of,
                left,
                right,
                want,
                gives,
            };
            self.body.waits.set(of.at, wait);
            return (Some(gives), through([right, gives], None));
        }
        if let Some(args) = self.arguments_of(interface, left) {
            let &[operand, out] = &args[..] else {
                return (Some(left), None);
            };
            self.right_operand(of, left, operand, right);
            return (Some(out), through([operand, out], None));
        }
        let mut found: Vec<(TypeId, TypeId, ImplId)> = Vec::new();
        for (by, args) in self.impls_for(interface, left) {
            if let [Some(operand), Some(out)] = args[..] {
                found.push((operand, out, by));
            }
        }
        let mut fit = found.clone();
        fit.retain(|x| self.checks_operand(x.0, right) || self.would(Mode::Assign, x.0, right));
        if fit.is_empty() {
            let op = self.written_op(of.interface);
            if of.call.is_none() && self.unlike(op, left, right, found.is_empty()) {
                if !self.unify(Mode::Same, left, right) {
                    let help = self.unlike_operands(of, left, right);
                    let problem = Problem::UnlikeOperands { op, left, right };
                    let said = self.program().diagnostics.len();
                    self.problem_helped(of.pos, problem, help, None);
                    let kind = self.sequence_of(left);
                    if kind.is_some() && kind == self.sequence_of(right) {
                        let of = Joined::Each {
                            values: vec![(of.left, left), (of.right, right)],
                            spread: None,
                        };
                        self.help_to_annotate(said, &of, left, right);
                    }
                }
                return (Some(left), None);
            }
            let by_name = of.call.is_some() && !matches!(self.kind(left), TypeKind::Param(_));
            if found.len() > 1 || by_name && found.is_empty() {
                let interface = self.name_of(interface);
                let op = if op.is_empty() { "and" } else { op };
                let problem = Problem::NoOperatorFits {
                    interface,
                    op,
                    left,
                    right,
                };
                self.problem(of.call.map_or(of.pos, starts_at), problem);
                return (Some(left), None);
            }
            fit = found;
        }
        if fit.len() > 1 {
            let right = self.resolved(right);
            let same = fit.iter().filter(|x| self.resolved(x.0) == right).count();
            if same > 0 {
                fit.retain(|x| self.resolved(x.0) == right);
            }
        }
        if let (Some(want), true) = (want, fit.len() > 1) {
            let fits = fit
                .iter()
                .copied()
                .filter(|x| self.would(Mode::Assign, want, x.1));
            let fits: Vec<_> = fits.collect();
            if fits.len() == 1 {
                fit = fits;
            }
        }
        if let (Some(function), [(operand, ..), _, ..]) =
            (self.operator_function(interface), &fit[..])
        {
            let mut types = fit.iter().flat_map(|x| [x.0, x.1]).chain([right]);
            if !types.any(|x| self.open(x)) {
                let why = match fit.iter().all(|x| x.0 == *operand) {
                    true => Why::ByResult,
                    false => Why::ByArgument,
                };
                let at = fit.iter().map(|x| (x.2, vec![x.0, x.1])).collect();
                let used = self.function_name(interface, function);
                self.unchosen(of.call.map_or(of.pos, starts_at), used, left, at, why);
                return (None, None);
            }
        }
        match fit.first() {
            Some(&(operand, out, by)) => {
                self.right_operand(of, left, operand, right);
                let through = through([operand, out], Some(by));
                // One that names no type was refused where the impl writes it.
                let program = self.program();
                let own = program.type_decl(interface).and_then(|x| x.params.last());
                let said = program.head(by).and_then(|x| *x.args.last()?);
                let kind = said.map(|x| program.types.kind(x));
                let is_refused = matches!(kind, Some(TypeKind::Param(x)) if Some(x) == own);
                ((!is_refused).then(|| self.resolved(out)), through)
            }
            None => {
                let written = OPERATORS.iter().find(|x| x.1 == of.interface);
                let Some(&(op, _, verb)) = written else {
                    return (None, None);
                };
                let written: Box<str> = match of.call {
                    Some(call) => self.written(call),
                    None => op.into(),
                };
                let pos = of.call.map_or(of.pos, starts_at);
                self.no_operator(pos, interface, left, (written, verb));
                (Some(left), None)
            }
        }
    }

    /// The one function of an operator's `interface`.
    fn operator_function(&self, interface: DeclId) -> Option<Name> {
        match &self.declared.program.type_decl(interface)?.shape {
            Shape::Interface { members, .. } => Some(self.name_of(*members.first()?)),
            _ => None,
        }
    }

    /// The `self` of the default that this body is, and its interface's type.
    fn this(&mut self) -> Option<(TypeId, TypeId)> {
        let (interface, this) = self.body.interface?;
        let params = self.program().type_decl(interface)?.params.clone();
        let types = &mut self.program().types;
        let args: Vec<TypeId> = params.into_iter().map(|x| types.param(x)).collect();
        Some((types.param(this), types.named(interface, &args)))
    }

    /// `ty` as a message says it: in an interface's default, a `self` is one of
    /// the interface.
    pub(super) fn told(&mut self, ty: TypeId) -> TypeId {
        let ty = self.resolved(ty);
        let (Some((_, param)), Some((_, whole))) = (self.body.interface, self.this()) else {
            return ty;
        };
        self.program().types.substitute(ty, &[param], &[whole])
    }

    /// Reports that `ty` has no impl of an operator's `interface`.
    fn no_operator(
        &mut self,
        pos: Pos,
        interface: DeclId,
        ty: TypeId,
        (op, verb): (Box<str>, &'static str),
    ) {
        if let TypeKind::Param(_) | TypeKind::Func(_) = self.kind(ty) {
            let interface = self.name_of(interface);
            let ty = self.told(ty);
            self.problem(pos, Problem::NoOperator { interface, ty, op });
            return;
        }
        if self.program().holds_unknown(ty) {
            return;
        }
        let asks = Asks::Operator { verb, op };
        let lack = Lack::Impl {
            within: None,
            interface,
            ty,
            asks,
        };
        self.lack(pos, lack);
    }

    /// Whether the two operands, for which there is no impl, are held to be of
    /// one type: when the left one, or the right one where the left has no
    /// impl at all, is of a type the language gives the operator to.
    fn unlike(&mut self, op: &str, left: TypeId, right: TypeId, none: bool) -> bool {
        let numbers = [Item::Int, Item::Float, Item::Decimal];
        let joined = [Item::String, Item::List, Item::Vector];
        let bits = !matches!(op, "+" | "-" | "*" | "/");
        let takes = |c: &mut Self, ty: TypeId| {
            let ty = c.resolved(ty);
            let is = |x: &Item| c.is(Some(ty), *x);
            match bits {
                _ if matches!(c.kind(ty), TypeKind::Var(_)) => true,
                true => is(&Item::Int),
                false => numbers.iter().any(is) || op == "+" && joined.iter().any(is),
            }
        };
        takes(self, left) || none && !bits && takes(self, right)
    }

    /// Whether an operand of `right` is checked for the rule of `want`, a
    /// subtype of what it is: `/` divides by a `NonZeroInt`.
    fn checks_operand(&mut self, want: TypeId, right: TypeId) -> bool {
        let want = self.resolved(want);
        self.program().is_subtype(want) && self.base(want) == self.base(right)
    }

    /// Holds the right operand, whose base is `right`, to what the operator
    /// takes.
    fn right_operand(&mut self, of: &Operation<'a>, left: TypeId, want: TypeId, right: TypeId) {
        let node = of.right;
        if !self.checks_operand(want, right) {
            if !self.unify(Mode::Assign, want, right) {
                let what = match of.call {
                    Some(_) => Misfit::OfOperator(2),
                    None => Misfit::Operand {
                        op: self.written_op(of.interface),
                        interface: self.interface_name(of.interface),
                    },
                };
                let before = self.program().diagnostics.len();
                self.mismatch(what, (starts_at(node), node), want, right);
                let help = self.swapped(of, left, right);
                for x in &mut self.program().diagnostics[before..] {
                    x.help.extend(help.clone());
                }
            }
            return;
        }
        let have = self.type_at(node);
        let Some(have) = have.or_else(|| self.type_at(ungrouped(node))) else {
            return;
        };
        let (have, want) = (self.resolved(have), self.resolved(want));
        let fits = have == want
            || self.is_never(have)
            || matches!(self.kind(have), TypeKind::Var(_))
            || self.program().subtype_widens(have, want)
            || self.proven(node, Some(have), want).is_some()
            || matches!(ungrouped(node).kind, NodeKind::TaggedString(_));
        if fits {
            return;
        }
        let shifts = matches!(of.interface, Item::ShiftLeft | Item::ShiftRight);
        let problem = Problem::UncheckedOperand {
            op: match of.call {
                Some(call) => self.written(call),
                None => self.written_op(of.interface).into(),
            },
            shifts,
            want,
            operand: self.unchecked(node, have, want, shifts),
        };
        self.problem(starts_at(node), problem);
    }

    fn written_op(&self, interface: Item) -> &'static str {
        let written = OPERATORS.iter().find(|x| x.1 == interface);
        written.map_or("", |x| x.0)
    }

    fn interface_name(&mut self, interface: Item) -> Name {
        match self.known(interface) {
            Some(decl) => self.name_of(decl),
            None => self.intern(""),
        }
    }

    /// What is known of `node`, an operand of `have` that is no `want`.
    fn unchecked(&mut self, node: &'a Node, have: TypeId, want: TypeId, shifts: bool) -> Operand {
        let inner = ungrouped(node);
        let family = self.family_of(Some(want));
        let name = match &inner.kind {
            NodeKind::Ident(x) => Some(self.intern(&x.name)),
            NodeKind::TypeIdent(x) => Some(self.intern(&x.name)),
            _ => None,
        };
        let zero = Rational::from(0);
        if let Some(family) = family {
            if is_number_literal(inner) {
                let range = literal_range(inner, family);
                let is_zero = range.is_some_and(|x| x.as_point() == Some(&zero));
                let text = self.written(inner);
                return match is_zero && !shifts {
                    true => Operand::ZeroLiteral(text),
                    false => Operand::Literal(text),
                };
            }
            let range = self.value_range(node, family);
            if let Some(at) = range.as_point() {
                if *at == zero && !shifts {
                    return Operand::Zero(name);
                }
                if let (Some(name), Family::Int) = (name, family) {
                    return Operand::Known(name, at.to_string().into());
                }
            }
        }
        match name {
            Some(name) => Operand::Named(name, have),
            None => {
                let text = self.written(inner);
                let text = match text.len() <= 40 {
                    true => format!("`{text}`"),
                    false if shifts => "this count".to_string(),
                    false => "this divisor".to_string(),
                };
                Operand::Written(text.into(), have)
            }
        }
    }

    // Comparison.

    /// Notes what a comparison of a `left` and a `right` is by: the type of
    /// the left one, or of the right one when it is the wider, an interface
    /// or an enum that embeds the other.
    fn compares(&mut self, node: &Node, op: &str, left: TypeId, right: TypeId) {
        let interface = match op {
            "==" | "!=" => Item::Equatable,
            _ => Item::Comparable,
        };
        let Some(interface) = self.known(interface) else {
            return;
        };
        let held = |c: &mut Self, ty| {
            let ty = c.resolved(ty);
            c.program().as_interface(ty).is_some() || matches!(c.kind(ty), TypeKind::Conjunction(_))
        };
        let (from, into) = (self.base(left), self.base(right));
        let wider = held(self, into) && !held(self, from)
            || self.is_wider(into, from) && !self.is_wider(from, into);
        let receiver = if wider { right } else { left };
        self.uses_operator(node, interface, receiver, &[], None);
    }

    /// Whether a `narrow` goes where a `wide` is asked for, and not because it
    /// is a subtype, whose values are the same.
    fn is_wider(&mut self, wide: TypeId, narrow: TypeId) -> bool {
        let (wide, narrow) = (self.without_subtypes(wide), self.without_subtypes(narrow));
        self.would(Mode::Assign, wide, narrow)
    }

    /// The types of the sides of a comparison, which are checked each against
    /// the other: the left one first, unless only the right one says what it
    /// is.
    fn compared(&mut self, pos: Pos, x: &'a Binary) -> (Ty, Ty) {
        let outer = self.body.expected.take();
        let types = match (needs_type(&x.left), needs_type(&x.right)) {
            (true, true) if self.neither_names_enum(pos, x) => (None, None),
            (true, false) => self.left_against_right(x),
            (_, true) => {
                let before = self.point();
                let left = self.expr(&x.left);
                let mut found = self.program().diagnostics[before.problems..].iter();
                if found.any(|x| matches!(x.problem, Problem::VariantWithoutEnum { .. })) {
                    self.back_to(before);
                    self.left_against_right(x)
                } else {
                    (left, self.against(&x.right, left))
                }
            }
            (false, false) => self.compared_numbers(x),
        };
        self.body.expected = outer;
        types
    }

    fn left_against_right(&mut self, x: &'a Binary) -> (Ty, Ty) {
        let right = self.expr(&x.right);
        (self.against(&x.left, right), right)
    }

    /// Reports a comparison of two sides that each take their enum from the
    /// other, one of them a `.Variant`.
    fn neither_names_enum(&mut self, pos: Pos, x: &'a Binary) -> bool {
        let named = |node: &'a Node| match &ungrouped(node).kind {
            NodeKind::DotVariant(x) => Some(&*x.name),
            NodeKind::Call(x) => match &x.func.kind {
                NodeKind::DotVariant(x) => Some(&*x.name),
                _ => None,
            },
            _ => None,
        };
        let (Some(name), Some(_)) = (named(&x.left), named(&x.right)) else {
            return false;
        };
        let (op, name) = (x.op.0, self.intern(name));
        self.problem(pos, Problem::NeitherNamesEnum { op, name });
        for node in [&x.left, &x.right] {
            if let NodeKind::Call(x) = &ungrouped(node).kind {
                for arg in &x.args {
                    self.expr(argument(arg));
                }
            }
        }
        true
    }

    fn compared_numbers(&mut self, x: &'a Binary) -> (Ty, Ty) {
        let number = |c: &mut Self, node: &Node, ty: Ty| {
            let ty = c.base(ty?);
            let item = c.number_item(ty)?;
            literals_take(node, item).then_some(ty)
        };
        match (is_number(&x.left), is_number(&x.right)) {
            (true, true) => {
                let forms = [literal_form(&x.left), literal_form(&x.right)];
                let form = match forms.contains(&Some(Item::Decimal)) {
                    true => Some(Item::Decimal),
                    false => forms[0].or(forms[1]),
                };
                let asked = form.and_then(|x| self.std(x, &[]));
                let left = self.expr_wanting(&x.left, asked);
                (left, self.expr_wanting(&x.right, asked))
            }
            (true, false) => {
                let right = self.expr(&x.right);
                let asked = number(self, &x.left, right);
                (self.expr_wanting(&x.left, asked), right)
            }
            (false, true) => {
                let left = self.expr(&x.left);
                let asked = number(self, &x.right, left);
                (left, self.expr_wanting(&x.right, asked))
            }
            (false, false) if !holds_number(&x.right) && holds_number(&x.left) => {
                let right = self.expr(&x.right);
                (self.numbers_against(&x.left, right), right)
            }
            (false, false) => {
                let left = self.expr(&x.left);
                (left, self.numbers_against(&x.right, left))
            }
        }
    }

    /// Checks a side whose number literals take their types from the other.
    fn numbers_against(&mut self, node: &'a Node, other: Ty) -> Ty {
        let takes = other.is_some_and(|x| self.holds_number_type(x)) && holds_number(node);
        self.against(node, other.filter(|_| takes))
    }

    /// Checks the side of a comparison that takes its type from the other.
    fn against(&mut self, node: &'a Node, other: Ty) -> Ty {
        let Some(other) = other else {
            return self.expr(node);
        };
        let other = self.without_subtypes(other);
        if let TypeKind::Var(_) = self.kind(other) {
            return self.expr(node);
        }
        let before = self.point();
        let ty = self.expr_as(node, other);
        if self.program().diagnostics.len() == before.problems {
            return ty;
        }
        self.back_to(before);
        if let Some(own) = self.expr(node) {
            let clean = self.program().diagnostics.len() == before.problems && !self.open(own);
            if clean && (self.assignable(other, own) || self.assignable(own, other)) {
                return Some(own);
            }
        }
        self.program().diagnostics.truncate(before.problems);
        self.expr_as(node, other)
    }

    /// `x in xs`, a call of `Contains.contains?`.
    fn contains(&mut self, node: &'a Node, x: &'a Binary) -> Ty {
        let pos = node.head.pos;
        let interface = self.known(Item::Contains)?;
        let name: Name = self.intern("contains?");
        let member = self.program().members.get(&(interface, name)).copied()?;
        self.used(pos, Means::Decl(interface), None);
        self.used(pos.right(1), Means::Decl(member), None);
        let mut callee = self.callee_of(member, Some(Owner::Type(interface)));
        if let Some(callee) = &mut callee {
            callee.site = Some(pos.right(1));
        }
        let args = [&*x.right, &*x.left].map(|node| Arg {
            node,
            checked: None,
            piped: false,
        });
        let found = self.apply((node.head.id, pos), &[], callee.ok_or(None), &args, None);
        self.called(node, found);
        self.std(Item::Bool, &[])
    }

    // The pipe.

    /// `left |> stage`
    fn pipe(&mut self, left: &'a Node, stage: &'a Node, want: Ty) -> Ty {
        let depth = self.body.stage_params.len();
        let mut before = left;
        while let NodeKind::Binary(x) = &before.kind {
            if x.op.0 != "|>" {
                break;
            }
            let (lambda, name) = match &x.right.kind {
                NodeKind::Then(x) => (Some(&*x.lambda), "then"),
                NodeKind::Tap(x) => (x.lambda.as_deref(), "tap"),
                _ => (None, ""),
            };
            let bare = lambda.filter(|x| !x.kind.body.kind.end.is_known());
            for param in bare.map_or(&[][..], |x| &x.kind.params) {
                if param.destructure.is_none() {
                    let param = self.intern(&param.name);
                    let line = x.right.head.pos.line;
                    self.body.stage_params.push((param, name, line));
                }
            }
            before = &x.left;
        }
        let ty = self.pipe_into(left, stage, want);
        self.body.stage_params.truncate(depth);
        ty
    }

    fn pipe_into(&mut self, left: &'a Node, stage: &'a Node, want: Ty) -> Ty {
        let inner = ungrouped(stage);
        match &stage.kind {
            // Parentheses around a stage are the one thing wrong with it.
            NodeKind::GroupedExpr(_) if is_call_stage(inner) => {
                self.problem(stage, Problem::NotAStage { name: None });
                return self.pipe_into(left, inner, want);
            }
            NodeKind::Unwrap(x) => {
                let ty = self.pipe(left, &x.expr, None);
                return self.payload(stage, Some(left), &x.expr, ty);
            }
            // Outside parentheses the `try` of a call is a stage of its own.
            NodeKind::TryOp(TryOp { expr: Some(x) }) => {
                let ty = self.pipe(left, x, None);
                return self.tried(stage, ty);
            }
            NodeKind::Unary(x) if x.op.0 == "not" => {
                let ty = self.pipe(left, &x.right, None);
                let bool = self.std(Item::Bool, &[]);
                self.record(stage, bool);
                self.must_be_bool(Misfit::Not, stage.head.pos, ty?);
                return bool;
            }
            NodeKind::Call(x) => return self.pipe_call(stage, x, left, want),
            _ => {}
        }
        let ty = self.expr(left);
        match &inner.kind {
            NodeKind::Dbg(x) if x.expr.is_none() => {
                self.record(inner, ty);
                self.shows(inner, ty);
                ty
            }
            // The right of the pipe has another error without its parentheses.
            NodeKind::Dbg(_) if !std::ptr::eq(inner, stage) => {
                self.misshapen(stage, Misshapen::GroupedDbg);
                None
            }
            NodeKind::TryOp(x) if x.expr.is_none() => self.tried(inner, ty),
            NodeKind::If(x) if x.cond.is_none() => self.pipe_if(inner, x, left, ty, want),
            NodeKind::Case(x) if x.value.is_none() => {
                let result = self.arms(inner, x, Some(left), ty, want);
                self.record(inner, result);
                result
            }
            NodeKind::Tap(x) => {
                self.tap(x, left, ty);
                self.runs_stage(inner);
                ty
            }
            NodeKind::Then(x) => {
                self.takes_one(&x.lambda, "then");
                let result = self.stage_lambda(&x.lambda.head, &x.lambda.kind, ty, want);
                self.found(x.lambda.head.id, result);
                self.runs_stage(inner);
                self.returned_by(result)
            }
            NodeKind::Lambda(x) => {
                self.lambda_stage(stage, inner, x);
                let result = self.stage_lambda(&inner.head, x, ty, want);
                self.record(inner, result);
                self.returned_by(result)
            }
            NodeKind::Todo(_) | NodeKind::Unreachable(_) => self.expr(stage),
            NodeKind::Assertion(x) => {
                self.note_assertion(inner.head.id, ty);
                let keyword = asserting(x);
                self.misshapen(inner.head.pos, Misshapen::AssertionStage { keyword });
                None
            }
            NodeKind::Ident(x) if *x.name == *"todo" && self.find("todo").is_none() => {
                self.expr(stage)
            }
            NodeKind::DotVariant(x) => {
                let name = self.intern(&x.name);
                self.problem(stage, Problem::VariantStage { name });
                None
            }
            _ => {
                let named = matches!(
                    inner.kind,
                    NodeKind::Ident(_) | NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_)
                );
                let name = named.then(|| self.written(inner));
                let end = stage.head.span.end;
                let ends = name.as_ref().filter(|_| starts_at(stage).line == end.line);
                let fix = ends.map(|x| {
                    let edit = Edit::new(end, end, "()".to_string());
                    Fix::new(format!("Call `{x}()`"), vec![edit])
                });
                self.problem_helped(stage, Problem::NotAStage { name }, None, fix);
                if named {
                    self.reference(inner, false);
                } else {
                    self.expr(stage);
                }
                None
            }
        }
    }

    /// What to do about two operands of unlike types.
    fn unlike_operands(
        &mut self,
        of: &Operation<'a>,
        left: TypeId,
        right: TypeId,
    ) -> Option<String> {
        let help = self.percent(of.right, left);
        let help = help.or_else(|| self.percent(of.left, right));
        let help = help.or_else(|| self.not_a_literal(of.right, left, right));
        let help = help.or_else(|| self.not_a_literal(of.left, right, left));
        help.or_else(|| self.swapped(of, left, right))
    }

    /// Why `operand`, a name of type `have`, does not take the type `other`
    /// of the operand beside it.
    fn not_a_literal(&mut self, operand: &Node, other: TypeId, have: TypeId) -> Option<String> {
        let NodeKind::Ident(x) = &ungrouped(operand).kind else {
            return None;
        };
        let is = |c: &Self, to, from| c.is(Some(other), to) && c.is(Some(have), from);
        let (to, by) = if is(self, Item::Float, Item::Int) {
            ("a Float", "Int.to_float")
        } else if is(self, Item::Decimal, Item::Int) {
            ("a Decimal", "Int.to_decimal")
        } else if is(self, Item::Decimal, Item::Float) {
            ("a Decimal", "Float.to_decimal")
        } else {
            return None;
        };
        let (name, bare) = (&x.name, &to[2..]);
        Some(format!(
            "only a literal takes the other operand's type: annotate the binding of `{name}` \
             (`{name}: {bare} = ...`) so the literal it holds is {to}, or convert it with `{by}`"
        ))
    }

    /// How the operands are written the other way around, where the type on
    /// the right has the operator.
    fn swapped(&mut self, of: &Operation<'a>, left: TypeId, right: TypeId) -> Option<String> {
        let op = match of.interface {
            Item::Add if of.call.is_none() => "+",
            Item::Multiply if of.call.is_none() => "*",
            _ => return None,
        };
        let interface = self.known(of.interface)?;
        let (left, right) = (self.resolved(left), self.resolved(right));
        self.named(right)?;
        let takes = self.impls_for(interface, right).into_iter();
        let takes = takes.filter_map(|x| x.1.first().copied().flatten());
        let takes: Vec<_> = takes.map(|x| self.resolved(x)).collect();
        let takes = takes.into_iter().find(|&x| {
            let read = holds_number(of.left)
                && self
                    .number_item(x)
                    .is_some_and(|x| literals_take(of.left, x));
            x == left || read
        })?;
        let program = self.program();
        let (right, takes) = (program.display(right), program.display(takes));
        Some(format!(
            "`{op}` is defined with the {right} on the left, `{right} {op} {takes}`: swap the \
             operands"
        ))
    }

    /// Notes that a stage calls the function it is written with.
    fn runs_stage(&mut self, stage: &Node) {
        let call = Call {
            decl: None,
            copies: None,
            instance: Vec::new(),
            through: None,
            slots: vec![Fill::Piped],
            never_returns: false,
            unawaited: false,
        };
        self.note(stage.head.id, Step::Call(call));
    }

    /// Notes that `dbg` shows a value of `ty`.
    pub(super) fn shows(&mut self, node: &Node, ty: Ty) {
        if let (Some(ty), Some(debug)) = (ty, self.known(Item::Debug)) {
            self.uses_operator(node, debug, ty, &[], None);
        }
    }

    fn pipe_if(&mut self, node: &'a Node, x: &'a If, left: &'a Node, ty: Ty, want: Ty) -> Ty {
        let result = self.if_branches(node, x, Some(left), ty, want);
        self.record(node, result);
        result
    }

    fn returned_by(&mut self, lambda: Ty) -> Ty {
        self.func_of(lambda).and_then(|f| self.if_known(f.ret))
    }

    fn stage_type(&mut self, given: Ty, ret: Ty) -> FuncType {
        let given = given.unwrap_or_else(|| self.hole());
        let ret = ret.unwrap_or_else(|| self.hole());
        FuncType {
            params: [given].into(),
            ret,
            defaults: 0,
            wheres: Box::default(),
        }
    }

    fn stage_lambda(&mut self, head: &Head, x: &'a Lambda, given: Ty, want: Ty) -> Ty {
        let of = self.stage_type(given, want);
        self.lambda_as(head, x, &of)
    }

    /// Reports a lambda that is a stage by itself.
    fn lambda_stage(&mut self, stage: &Node, inner: &Node, x: &Lambda) {
        let named = |x: &ast::Param| x.destructure.is_none() && !x.name.is_empty();
        let params = match x.params.iter().all(named) {
            true => x.params.iter().map(|x| x.name.clone()).collect(),
            false => vec!["v".into()],
        };
        let (pos, what) = (inner.head.pos, Misshapen::LambdaStage { params });
        if stage.head.id != inner.head.id {
            return self.misshapen(inner, what);
        }
        let title = "Write `then` before the lambda".to_string();
        self.misshapen_fix(inner, what, title, (pos, pos, "then ".to_string()));
    }

    fn takes_one(&mut self, lambda: &Syntax<Lambda>, keyword: &'static str) {
        let takes = lambda.kind.params.len();
        if takes != 1 {
            self.misshapen(lambda.head.pos, Misshapen::StageTakesOne { keyword, takes });
        }
    }

    /// `|> tap f`, which passes its value on.
    fn tap(&mut self, x: &'a Tap, left: &'a Node, given: Ty) {
        let unit = self.unit();
        let of = self.stage_type(given, Some(unit));
        let before = self.program().diagnostics.len();
        if let Some(name) = &x.name {
            let of = self.program().types.intern(TypeKind::Func(of));
            let ty = self.expr_as(name, of);
            if self.program().diagnostics.len() == before {
                self.tapped(name, left, given, ty);
            }
        } else if let Some(lambda) = &x.lambda {
            self.takes_one(lambda, "tap");
            let ty = self.lambda_as(&lambda.head, &lambda.kind, &of);
            self.found(lambda.head.id, ty);
            let ret = self.returned_by(ty).filter(|&x| self.is_value(x));
            if let (Some(ty), true) = (ret, self.program().diagnostics.len() == before) {
                let last = lambda.kind.body.kind.stmts.last();
                let at = last.map_or(lambda.head.pos.into(), |x| match &x.kind {
                    NodeKind::ExprStmt(x) => Extent::from(&*x.expr),
                    _ => lambda.head.pos.into(),
                });
                self.misshapen(at, Misshapen::TapReturns { name: None, ty });
            }
        }
    }

    /// Whether a function that returns `ty` gives a value to use.
    fn is_value(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        !self.is_unit(ty) && !self.is_never(ty) && !self.open(ty)
    }

    /// Reports the function `name` of a `tap` that is none, or that takes or
    /// returns what no `tap`'s does.
    fn tapped(&mut self, node: &'a Node, left: &'a Node, given: Ty, ty: Ty) {
        let (Some(given), Some(ty)) = (given, ty) else {
            return;
        };
        let (at, name) = (node, self.written(node));
        let ty = self.resolved(ty);
        let Some(of) = self.func_of(Some(ty)) else {
            return self.misshapen(at, Misshapen::TapsNoFunction { name, ty });
        };
        let &[want] = &of.params[..] else {
            let takes = of.params.len();
            return self.misshapen(at, Misshapen::TapsFunctionOf { name, takes });
        };
        if !self.fits(want, given) {
            let (want, have) = (self.resolved(want), self.resolved(given));
            let help = self.stage_before(ungrouped(left), want, have).0;
            let problem = Problem::Misshapen(Misshapen::TapTakes { name, want, have });
            let found = Diagnostic::new(self.file(), at, problem);
            let found = found.beside(self.file(), piped(left), Beside::Piped(have));
            let found = found.helped(help, None);
            return self.program().diagnostics.push(found);
        }
        if self.is_value(of.ret) {
            let (name, ty) = (Some(name), self.resolved(of.ret));
            self.misshapen(at, Misshapen::TapReturns { name, ty });
        }
    }

    fn pipe_call(&mut self, stage: &'a Node, x: &'a ast::Call, left: &'a Node, want: Ty) -> Ty {
        let callee = self.callee(x, true);
        let mut args = vec![Arg {
            node: left,
            checked: None,
            piped: true,
        }];
        args.extend(x.args.iter().map(|node| Arg {
            node,
            checked: None,
            piped: false,
        }));
        let found = self.apply(
            (stage.head.id, stage.head.pos),
            &x.type_args,
            callee,
            &args,
            want,
        );
        let ty = self.called(stage, found);
        self.plainer(x, left, args.len(), ty);
        ty
    }
}
