//! What a declaration or an impl may not be, where that depends on types.
//! What the text alone rules out is in [`crate::rules::decls`], with the
//! messages of both.

use nomi_syntax::ast::{
    ConjunctionType, FuncDef, GenericType, ImplBlock, Node, NodeId, NodeKind, TestDecl, TypeDef,
};
use nomi_syntax::token::Pos;

use crate::arena::{FileId, ImplId, TypeId};
use crate::diagnostic::{Diagnostic, Problem};
use crate::known::Item;
use crate::lack::Lack;
use crate::program::DeclKind;
use crate::rules::decls::{base_name, InBody, Misdeclared};
use crate::rules::At;

use super::Checker;

impl<'a> Checker<'_, 'a> {
    fn misdeclared(&mut self, file: FileId, pos: Pos, what: Misdeclared) {
        let problem = Problem::Misdeclared(Box::new(what));
        self.declared.report(file, pos, 0, problem);
    }

    /// The type that the type expression `node` names.
    fn written_type(&mut self, file: FileId, node: NodeId) -> Option<TypeId> {
        let types = &self.program().elaboration.types;
        types.get(&(file, node)).copied()
    }

    /// Reports each `A and B` of `file` that no value is, each argument of an
    /// alias that lacks what the alias asks of it, and each type over a subtype
    /// that stands in a body.
    pub(super) fn declared_types(&mut self, file: FileId) {
        self.body.env = self.declared.file_env(file);
        let nodes = self.declared.nodes(file);
        nodes.walk(&mut |at| {
            if let Some(x) = at.cast::<GenericType>() {
                self.alias_bounds(file, x);
            }
            let found = at.cast::<ConjunctionType>();
            if let Some(x) = found {
                self.joined(file, x);
            }
            found.is_none()
        });
        let mut found = Vec::new();
        let has_bodies = |x: At<'_>| {
            x.cast::<FuncDef>().is_some()
                || x.cast::<TestDecl>().is_some()
                || x.cast::<ImplBlock>().is_some()
        };
        for all in nodes.tops().filter(|x| has_bodies(x[0])) {
            for at in all {
                let x = at
                    .cast::<TypeDef>()
                    .filter(|x| !x.subtype && x.rule.is_none());
                if let (Some(x), Some(head)) = (x, at.head()) {
                    found.push((head, x));
                }
            }
        }
        for (head, x) in found {
            let decl = self.declared.program.by_node.get(&(file, head.id)).copied();
            let ty = decl.map(|x| self.program().types.named(x, &[]));
            if ty.is_some_and(|x| self.wraps_subtype(x)) {
                let (what, name) = (InBody::OverSubtype, x.name.clone());
                self.misdeclared(file, head.pos, Misdeclared::InBody { what, name });
            }
        }
    }

    /// Whether `ty` is a `type` over a subtype.
    fn wraps_subtype(&mut self, ty: TypeId) -> bool {
        let inner = self.inner_of(ty);
        inner.is_some_and(|x| self.program().is_subtype(x))
    }

    /// Holds the arguments of an alias to the bounds of its parameters. Its
    /// target has no place for a bound, so nothing asks for one later.
    fn alias_bounds(&mut self, file: FileId, x: &GenericType) {
        let (module, name) = match x.name.rsplit_once('.') {
            Some((module, name)) => (Some(module), name),
            None => (None, &*x.name),
        };
        let found = self.declared.type_named(&self.body.env, module, name);
        let alias = found.filter(|&x| self.declared.program.decls[x].kind == DeclKind::Alias);
        let Some(alias) = alias else {
            return;
        };
        let params = self.declared.own_params(alias).to_vec();
        if params.len() != x.params.len() {
            return;
        }
        for (param, node) in params.into_iter().zip(&x.params) {
            let ty = self.written_type(file, node.head.id);
            let Some(ty) = ty.filter(|&x| !self.program().types.has_params(x)) else {
                continue;
            };
            let of = &self.program().types.params[param];
            let (param, bounds) = (of.name, of.bounds.clone());
            for &bound in bounds.iter() {
                if !self.meets(ty, bound) {
                    let lack = Lack::Alias {
                        ty,
                        param,
                        bound,
                        alias,
                    };
                    let help = self.remedy(&lack);
                    let found = Diagnostic::new(file, node.head.pos, Problem::Lack(lack));
                    let found = found.helped(help, None);
                    self.program().diagnostics.push(found);
                }
            }
        }
    }

    fn joined(&mut self, file: FileId, x: &ConjunctionType) {
        let members = x.members.iter();
        let members: Vec<_> = members
            .filter_map(|x| Some((x.head.pos, self.written_type(file, x.head.id)?)))
            .collect();
        let mut types = members.iter().map(|x| x.1);
        let Some(ty) = types.find(|&x| self.program().is_subtype(x)) else {
            return;
        };
        let base = self.base(ty);
        if self.program().types.has_params(base) {
            return;
        }
        for (pos, member) in members {
            for interface in self.program().interfaces_of(member).unwrap_or_default() {
                if !self.meets(base, interface) {
                    let what = Misdeclared::NoneIsBoth {
                        ty,
                        base,
                        interface,
                    };
                    self.misdeclared(file, pos, what);
                }
            }
        }
    }

    /// Reports a subtype that narrows nothing, or whose parents are not over
    /// one type.
    pub(super) fn narrows(&mut self, file: FileId, node: &Node, x: &TypeDef) {
        let decl = self
            .declared
            .program
            .by_node
            .get(&(file, node.head.id))
            .copied();
        let Some(decl) = decl.filter(|_| x.subtype) else {
            return;
        };
        let params = self.declared.own_params(decl).to_vec();
        let args = self.program().types.params_of(&params);
        let ty = self.program().types.named(decl, &args);
        if self.program().parents(ty).is_empty() {
            return;
        }
        let ruled = !self.program().rules_of(ty).is_empty();
        if let Some(what) = Misdeclared::ruleless(x, ruled) {
            return self.misdeclared(file, node.head.pos, what);
        }
        let first = x.inner_type_expr.as_deref();
        let Some(first) = first.and_then(|x| self.written_type(file, x.head.id)) else {
            return;
        };
        let first = (first, self.base(first));
        let mut seen = vec![first.0];
        for more in &x.more_parents {
            let Some(parent) = self.written_type(file, more.head.id) else {
                continue;
            };
            let (pos, name) = (more.head.pos, x.name.clone());
            if seen.contains(&parent) {
                self.misdeclared(file, pos, Misdeclared::ParentTwice { name, parent });
                continue;
            }
            seen.push(parent);
            let other = (parent, self.base(parent));
            // One that is a parent of itself is over nothing.
            let endless = self.is_refused(first.1) || self.is_refused(other.1);
            if other.1 != first.1 && !endless {
                self.misdeclared(file, pos, Misdeclared::ParentsApart { name, first, other });
            }
        }
    }

    /// The impl that the block `node` writes.
    pub(super) fn impl_at(&mut self, file: FileId, node: NodeId) -> Option<ImplId> {
        let program = self.program();
        let mut own = program.impls_of(file);
        own.find(|x| x.1.node == node).map(|x| x.0)
    }

    /// Reports an impl that the type it is for cannot have.
    pub(super) fn may_implement(&mut self, file: FileId, node: &Node, x: &ImplBlock) {
        let Some(id) = self.impl_at(file, node.head.id) else {
            return;
        };
        let (Some(head), Some(receiver)) = (self.program().head(id).cloned(), &x.receiver) else {
            return;
        };
        let (ty, pos) = (head.receiver, node.head.pos);
        let Some(interface) = self.program().impls[id].interface else {
            return;
        };
        let item = self.program().known.item(interface);
        let args = match head.written {
            true => head.args,
            false => Vec::new(),
        };
        let name: Box<str> = base_name(receiver).unwrap_or_default().into();
        if let (Some(Item::OptionFrom), &[Some(from)]) = (item, &args[..]) {
            let inner = self.inner_of(ty);
            let ruled = self.program().is_ruled(ty) || self.wraps_subtype(ty);
            let base = inner.filter(|_| ruled).map(|x| self.base(x));
            if base == Some(from) {
                let what = Misdeclared::SuppliedOptionFrom { name, base: from };
                return self.misdeclared(file, pos, what);
            }
        }
        let checked = [
            Item::Divide,
            Item::Remainder,
            Item::ShiftLeft,
            Item::ShiftRight,
        ];
        let first = usize::from(item.is_some_and(|x| checked.contains(&x)));
        for arg in args.into_iter().skip(first).flatten() {
            if self.program().is_subtype(arg) {
                let base = self.base(arg);
                return self.misdeclared(file, pos, Misdeclared::TakesSubtype { arg, base });
            }
        }
        if self.program().is_subtype(ty) {
            let what = Misdeclared::ForSubtype {
                name,
                interface: self.text(self.name_of(interface)).into(),
                base: self.base(ty),
                over: self.program().parents(ty).first().copied().unwrap_or(ty),
            };
            return self.misdeclared(file, pos, what);
        }
        if item == Some(Item::CheckedLiteral) {
            let literal = self.known(Item::Literal);
            let of = self.named(ty).map(|x| x.0);
            let both = of.zip(literal);
            if both.is_some_and(|x| self.program().answers.contains_key(&x)) {
                self.misdeclared(file, pos, Misdeclared::TwoHandlers { name });
            }
        }
    }

    /// Reports an `option_from` in the body of the type at `node` whose rule
    /// makes one.
    pub(super) fn takes_made_name(&mut self, file: FileId, node: &Node, items: &[Node]) {
        let Some(&decl) = self.declared.program.by_node.get(&(file, node.head.id)) else {
            return;
        };
        let written = |x: &FuncDef| *x.name == *"option_from";
        for item in items {
            let NodeKind::FuncDef(of) = &item.kind else {
                continue;
            };
            let params = self.declared.own_params(decl).to_vec();
            let args = self.program().types.params_of(&params);
            let ty = self.program().types.named(decl, &args);
            let made = self.program().is_subtype(ty)
                || self.program().is_ruled(ty)
                || self.wraps_subtype(ty);
            if written(of) && made {
                self.misdeclared(file, item.head.pos, Misdeclared::OwnOptionFrom { ty });
            }
        }
    }
}
