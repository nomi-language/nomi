//! The order a call's arguments are checked in.
//!
//! An argument is checked with what the ones before it said of the type
//! parameters. A lambda whose parameters a later argument types, a literal a
//! type reads, and a number that takes the type of what is beside it wait for
//! the others. Which do is decided before any is checked, so it asks only for
//! types that names already have.

use nomi_syntax::ast::{Call, Node, NodeKind};

use crate::arena::{ParamId, TypeId};
use crate::infer::Mode;
use crate::program::{Meaning, Shape};
use crate::types::{FuncType, TypeKind};

use super::block::ungrouped;
use super::call::{Arg, Callee};
use super::names::Found;
use super::syntax::{argument, holds_number, is_lambda, is_literal, is_number_literal};
use super::{Checker, Ty};

/// What a call has for each of its arguments: the argument and the type of
/// the parameter it is for.
type Slot<'a> = (&'a Node, Option<TypeId>);

impl<'a> Checker<'_, 'a> {
    /// The arguments in the order they are checked. One that takes its type
    /// from what others solve comes after them.
    pub(super) fn order(
        &mut self,
        callee: &Callee<'a>,
        args: &[Arg<'a>],
        slots: &[Option<usize>],
    ) -> Vec<usize> {
        let all: Vec<usize> = (0..args.len()).collect();
        if callee.params.is_empty() {
            return all;
        }
        let last_named = args.iter().rposition(|x| x.name().is_some());
        let late = |i: usize| {
            args[i].name().is_none() && last_named.is_some_and(|x| i < x) && is_lambda(args[i].node)
        };
        let is_patch = |i: usize| self.body.patch == Some(argument(args[i].node).head.id);
        let (patches, all): (Vec<usize>, Vec<usize>) = all.into_iter().partition(|&i| is_patch(i));
        let (late, mut order): (Vec<usize>, Vec<usize>) = all.into_iter().partition(|&i| late(i));
        order.extend(late);
        order.extend(patches);

        let params = &callee.ty.params;
        let param = |i: usize| slots[i].and_then(|x| params.get(x)).copied();
        let nodes = args.iter().enumerate();
        let of: Vec<Slot<'a>> = nodes.map(|(i, x)| (argument(x.node), param(i))).collect();
        let mut deferred = Vec::new();
        for (k, &i) in order.iter().enumerate() {
            let Some(own) = param(i).filter(|_| args[i].checked.is_none()) else {
                continue;
            };
            let mentioned = self.params_of(own);
            let (waits, from) =
                if self.is_read_literal(of[i].0, own) || self.is_late_number(&of, i, &mentioned) {
                    (mentioned, 0)
                } else {
                    (self.lambda_waits(&of, i, &order[..k]), k + 1)
                };
            let mut others = order[from..].iter().filter(|&&j| j != i);
            if !waits.is_empty() && others.any(|&j| self.solves_alone(of[j], &waits)) {
                deferred.push(i);
            }
        }
        order.retain(|x| !deferred.contains(x));
        order.extend(deferred);
        order
    }

    /// The type parameters in `ty`.
    fn params_of(&self, ty: TypeId) -> Vec<ParamId> {
        let mut out = Vec::new();
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Param(param) = kind {
                out.push(*param);
            }
        });
        out
    }

    /// Whether an argument has a type by itself that says one of `wanted`.
    fn solves_alone(&mut self, (node, param): Slot<'a>, wanted: &[ParamId]) -> bool {
        let Some(param) = param else {
            return false;
        };
        let solves = self.params_of(param);
        solves.iter().any(|x| wanted.contains(x)) && self.typed_alone(node)
    }

    /// The parameters that a lambda leaves to its place and that no argument
    /// before it says.
    fn lambda_waits(&mut self, of: &[Slot<'a>], i: usize, before: &[usize]) -> Vec<ParamId> {
        let (NodeKind::Lambda(lambda), Some(own)) = (&ungrouped(of[i].0).kind, of[i].1) else {
            return Vec::new();
        };
        let TypeKind::Func(f) = self.kind(own).clone() else {
            return Vec::new();
        };
        let mut waits = Vec::new();
        for (written, &param) in lambda.params.iter().zip(&f.params) {
            if written.type_annotation.is_none() {
                waits.extend(self.params_of(param));
            }
        }
        for &j in before {
            if let Some(param) = of[j].1 {
                let said = self.params_of(param);
                waits.retain(|x| !said.contains(x));
            }
        }
        waits
    }

    /// Whether `node` is a string that `param`, a type that reads them and
    /// is not known whole, reads.
    fn is_read_literal(&mut self, node: &'a Node, param: TypeId) -> bool {
        let literal = matches!(
            ungrouped(node).kind,
            NodeKind::TaggedString(_) | NodeKind::StringLit(_) | NodeKind::StringInterp(_)
        );
        literal
            && !matches!(self.kind(param), TypeKind::Param(_))
            && !self.params_of(param).is_empty()
            && self.reads_literals(param).is_some()
    }

    /// Whether the argument `i` is a number that takes its type from the
    /// others, and no lambda among them waits for it.
    fn is_late_number(&mut self, of: &[Slot<'a>], i: usize, mentioned: &[ParamId]) -> bool {
        let node = of[i].0;
        if mentioned.is_empty()
            || !(is_number_literal(ungrouped(node)) || holds_number(node) && self.others_fix(of, i))
        {
            return false;
        }
        for (j, &(other, param)) in of.iter().enumerate() {
            if j == i || !is_lambda(other) {
                continue;
            }
            let Some(TypeKind::Func(f)) = param.map(|x| self.kind(x).clone()) else {
                return false;
            };
            for &param in &f.params {
                let takes = self.params_of(param);
                if mentioned.iter().any(|x| takes.contains(x)) {
                    let mut others = of.iter().enumerate().filter(|x| x.0 != i);
                    if !others.any(|(_, &of)| self.solves_alone(of, &takes)) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Whether the other arguments say by themselves that the argument `i`
    /// holds numbers of a type of their own.
    fn others_fix(&mut self, of: &[Slot<'a>], i: usize) -> bool {
        self.said_by_others(of, i).is_some_and(|target| {
            self.holds_number_type(target) && self.without_subtypes(target) == target
        })
    }

    /// What a literal that a pipe passes is, by the call's other arguments.
    pub(super) fn piped_literal(
        &mut self,
        callee: &Callee<'a>,
        node: &'a Node,
        rest: &[Arg<'a>],
    ) -> Ty {
        let &own = callee.ty.params.first()?;
        let read = self.is_read_literal(node, own);
        if callee.params.is_empty() || !read && !holds_number(node) {
            return None;
        }
        let slots = self.place(callee, rest);
        let mut of: Vec<Slot<'a>> = vec![(node, Some(own))];
        let mut at = 0;
        for (arg, slot) in rest.iter().zip(slots) {
            let slot = match arg.name() {
                Some(_) => slot,
                None => {
                    at += 1;
                    Some(at)
                }
            };
            let param = slot.and_then(|x| callee.ty.params.get(x)).copied();
            of.push((argument(arg.node), param));
        }
        let ty = self.said_by_others(&of, 0)?;
        let fixed = self.holds_number_type(ty) && self.without_subtypes(ty) == ty;
        (read || fixed).then_some(ty)
    }

    /// The parameter's type for argument `i` once those that the others say
    /// by themselves are solved.
    fn said_by_others(&mut self, of: &[Slot<'a>], i: usize) -> Ty {
        let target = of[i].1?;
        let mut params = Vec::new();
        for param in of.iter().filter_map(|x| x.1) {
            params.extend(self.params_of(param));
        }
        let before = self.body.infer.snapshot();
        let opening = self.opening(&params);
        let mut said = false;
        for (j, &(other, param)) in of.iter().enumerate() {
            let (true, Some(param)) = (j != i, param) else {
                continue;
            };
            if let Some(ty) = self.own_type(other) {
                let param = self.open_type(&opening, param);
                said |= self.attempt(Mode::Assign, param, ty);
            }
        }
        let target = self.open_type(&opening, target);
        let target = self.asked(&opening, target);
        self.body.infer.rollback(before);
        said.then_some(target)
    }

    // What an argument is before any is checked.

    fn typed_alone(&mut self, node: &'a Node) -> bool {
        match &ungrouped(argument(node)).kind {
            NodeKind::Lambda(x) => x.params.iter().all(|x| x.type_annotation.is_some()),
            NodeKind::Call(x) => {
                let mut args = x.args.iter();
                self.solvable(x).is_some()
                    && args.all(|x| !matches!(x.kind, NodeKind::NamedArg(_)) && self.typed_alone(x))
            }
            _ => self.own_type(node).is_some(),
        }
    }

    /// The type of a name, or of a call of names, that needs nothing from
    /// its place and holds no type parameter.
    fn own_type(&mut self, node: &'a Node) -> Ty {
        let node = ungrouped(argument(node));
        let ty = if let NodeKind::Call(x) = &node.kind {
            let f = self.solvable(x)?;
            let mut params = Vec::new();
            for &param in &f.params {
                params.extend(self.params_of(param));
            }
            let opening = self.opening(&params);
            for (arg, &param) in x.args.iter().zip(&f.params) {
                if let NodeKind::NamedArg(_) = &arg.kind {
                    return None;
                }
                let ty = self.own_type(arg)?;
                let param = self.open_type(&opening, param);
                if !self.attempt(Mode::Assign, param, ty) {
                    return None;
                }
            }
            self.open_type(&opening, f.ret)
        } else {
            self.type_of_name(node)?
        };
        let ty = self.resolved(ty);
        (!self.has_params(ty) && !self.open(ty)).then_some(ty)
    }

    fn type_of_name(&mut self, node: &'a Node) -> Ty {
        match self.named_value(node)? {
            Found::Local(id) => self.program().locals[id].ty,
            Found::Decl(decl) => match self.program().meaning(decl).clone() {
                Meaning::Function(x) => Some(x.ty),
                Meaning::Variant(x) => Some(x.ty),
                Meaning::Once(_) => self.once_type(decl),
                Meaning::Member(x) => {
                    let interface = self.program().decls[decl].parent?;
                    self.member_signature(interface, &x)
                }
                _ => None,
            },
            Found::Module(_) => None,
        }
    }

    /// The type of what `call` calls, when its arguments say all of its
    /// result.
    fn solvable(&mut self, call: &'a Call) -> Option<FuncType> {
        let ty = self.type_of_name(&call.func)?;
        let ty = self.resolved(ty);
        let TypeKind::Func(f) = self.kind(ty).clone() else {
            return None;
        };
        if self.open(ty) || call.args.len() != f.params.len() {
            return None;
        }
        let mut said = Vec::new();
        for &param in &f.params {
            said.extend(self.params_of(param));
        }
        let result = self.params_of(f.ret);
        result.iter().all(|x| said.contains(x)).then_some(f)
    }

    /// What `node` names, when it is a name and names a value.
    pub(super) fn named_value(&mut self, node: &Node) -> Option<Found> {
        let NodeKind::FieldAccess(x) = &node.kind else {
            return match &node.kind {
                NodeKind::Ident(x) => self.find(&x.name),
                _ => None,
            };
        };
        let name = self.intern(&x.field.kind.name);
        let owner = match &x.object.kind {
            NodeKind::TypeIdent(owner) => {
                let owner = self.intern(&owner.name);
                if let Some(param) = self.body.env.param(owner) {
                    let bounds = self.program().types.params[param].bounds.clone();
                    let mut members = bounds.into_iter().filter_map(|x| {
                        let (interface, _) = self.named(x)?;
                        self.program().members.get(&(interface, name)).copied()
                    });
                    return members.next().map(Found::Decl);
                }
                let owner = self.text(owner).to_string();
                self.find(&owner)?
            }
            NodeKind::Ident(owner) => self.find(&owner.name)?,
            _ => return None,
        };
        match owner {
            Found::Local(_) => None,
            Found::Module(file) => {
                let scope = self.program().module_scope(file);
                let found = scope.names.get(&name).and_then(|x| x.target.decl());
                found.map(Found::Decl)
            }
            Found::Decl(owner) => {
                let member = self.program().members.get(&(owner, name)).copied();
                let member = member.or_else(|| self.type_function(owner, name));
                member.map(Found::Decl)
            }
        }
    }

    /// Whether `node` is the name of a function, or of a local that holds
    /// one.
    pub(super) fn names_function(&mut self, node: &Node) -> bool {
        match self.named_value(node) {
            Some(Found::Local(id)) => {
                let ty = self.local_type(id);
                self.func_of(ty).is_some()
            }
            Some(Found::Decl(decl)) => matches!(
                self.program().meaning(decl),
                Meaning::Function(_) | Meaning::Member(_)
            ),
            _ => match &node.kind {
                NodeKind::FieldAccess(x) => {
                    let ty = self.app_field(&x.object, &x.field.kind.name);
                    self.func_of(ty).is_some()
                }
                _ => false,
            },
        }
    }

    // Literals of a subtype.

    /// Whether `node` holds a literal that a subtype's rule could be checked
    /// for.
    pub(super) fn holds_literal(&mut self, node: &'a Node) -> bool {
        if is_literal(node) {
            return true;
        }
        match &ungrouped(argument(node)).kind {
            NodeKind::ListLit(x) => {
                x.items.is_empty() && x.spreads.is_empty()
                    || x.items.iter().any(|x| self.holds_literal(x))
            }
            NodeKind::TupleLit(x) => x.items.iter().any(|x| self.holds_literal(x)),
            NodeKind::MapLit(x) => {
                x.entries.is_empty() && x.spreads.is_empty()
                    || x.entries
                        .iter()
                        .any(|x| self.holds_literal(&x.key) || self.holds_literal(&x.value))
            }
            NodeKind::RangeLit(_) => self.is_constant(node),
            NodeKind::StructLit(x) => {
                x.spread.is_none()
                    && (x.fields.is_empty()
                        || x.fields.iter().any(|x| self.holds_literal(&x.value)))
            }
            NodeKind::DotVariant(_) => true,
            NodeKind::Call(x) => x.args.iter().any(|x| self.holds_literal(x)),
            _ if is_literal(argument(node)) => true,
            _ => false,
        }
    }

    /// Whether the text of `node` says its whole value: literals, and what
    /// is built of them.
    pub(super) fn is_constant(&mut self, node: &'a Node) -> bool {
        if is_literal(node) {
            return true;
        }
        let node = ungrouped(node);
        match &node.kind {
            NodeKind::Call(x) => {
                self.names_builder(&x.func) && x.args.iter().all(|x| self.is_constant(x))
            }
            NodeKind::ListLit(x) => {
                x.spreads.is_empty() && x.items.iter().all(|x| self.is_constant(x))
            }
            NodeKind::TupleLit(x) => x.items.iter().all(|x| self.is_constant(x)),
            NodeKind::RangeLit(x) => {
                let mut ends = [&x.start, &x.end].into_iter().flatten();
                ends.all(|x| self.is_constant(x))
            }
            NodeKind::MapLit(x) => {
                x.spreads.is_empty()
                    && x.entries
                        .iter()
                        .all(|x| self.is_constant(&x.key) && self.is_constant(&x.value))
            }
            NodeKind::StructLit(x) => {
                x.spread.is_none()
                    && x.positional.is_empty()
                    && x.fields.iter().all(|x| self.is_constant(&x.value))
            }
            NodeKind::DotVariant(_) => true,
            NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) => self.names_variant(node),
            _ => false,
        }
    }

    fn names_variant(&mut self, node: &'a Node) -> bool {
        self.built_by(node).is_some_and(|x| x.0)
    }

    fn names_builder(&mut self, node: &'a Node) -> bool {
        matches!(node.kind, NodeKind::DotVariant(_)) || self.built_by(node).is_some()
    }

    /// Whether `node` names a variant or the constructor of a type over
    /// another, and
    /// which.
    pub(super) fn built_by(&mut self, node: &'a Node) -> Option<(bool, crate::arena::DeclId)> {
        let found = match &node.kind {
            NodeKind::TypeIdent(x) => self.find(&x.name),
            _ => self.named_value(node),
        };
        let Found::Decl(decl) = found? else {
            return None;
        };
        match self.program().meaning(decl) {
            Meaning::Variant(_) => Some((true, decl)),
            Meaning::Type(x)
                if matches!(x.shape, Shape::Distinct { .. } | Shape::Subtype { .. }) =>
            {
                Some((false, decl))
            }
            _ => None,
        }
    }
}
