//! Values of a type with a rule. The compiler holds a literal to the rule,
//! so a value written where such a type is built is a literal through and
//! through, unless its form alone proves the rule.

use nomi_syntax::ast::{Node, NodeKind, StructLit};

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::Problem;
use crate::elaborate::{Ruled, Step};
use crate::misfit::Misfit;
use crate::program::{Meaning, Shape};
use crate::unproven::Unproven;

use super::block::ungrouped;
use super::call::{Arg, Callee};
use super::names::Found;
use super::syntax::{argument, is_literal, starts_at};
use super::Checker;

/// Whether `node` is a literal written from parts, which builds the type its
/// place asks for.
fn of_parts(node: &Node) -> bool {
    match &ungrouped(node).kind {
        NodeKind::ListLit(_)
        | NodeKind::MapLit(_)
        | NodeKind::TupleLit(_)
        | NodeKind::RangeLit(_) => true,
        NodeKind::StructLit(x) => x.spread.is_none(),
        _ => false,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Whether the text of `node` says its whole value: literals, and what
    /// is built of them.
    pub(super) fn is_constant(&mut self, node: &'a Node) -> bool {
        self.computed_part(node).is_none()
    }

    /// The first part of `node` that is no literal. None when all of it is
    /// one.
    fn computed_part(&mut self, node: &'a Node) -> Option<&'a Node> {
        if is_literal(node) {
            return None;
        }
        let inner = ungrouped(node);
        let parts: Vec<&'a Node> = match &inner.kind {
            NodeKind::Call(x) if self.names_builder(&x.func) => x.args.iter().collect(),
            NodeKind::ListLit(x) => match x.spreads.first() {
                Some(spread) => return Some(&spread.head),
                None => x.items.iter().collect(),
            },
            NodeKind::TupleLit(x) => x.items.iter().collect(),
            NodeKind::RangeLit(x) => {
                let ends = [&x.start, &x.end].into_iter().flatten();
                ends.map(|x| &**x).collect()
            }
            NodeKind::MapLit(x) => match x.spreads.first() {
                Some(spread) => return Some(&spread.head),
                None => {
                    let entries = x.entries.iter();
                    entries.flat_map(|x| [&*x.key, &*x.value]).collect()
                }
            },
            NodeKind::StructLit(x) => match &x.spread {
                Some(base) => return Some(base),
                None if !x.positional.is_empty() => return Some(node),
                None => x.fields.iter().map(|x| &*x.value).collect(),
            },
            NodeKind::DotVariant(_) => return None,
            NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) if self.names_variant(inner) => {
                return None;
            }
            _ => return Some(node),
        };
        parts.into_iter().find_map(|x| self.computed_part(x))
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
    pub(super) fn built_by(&mut self, node: &'a Node) -> Option<(bool, DeclId)> {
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

    fn unproven(&mut self, node: &Node, what: Unproven) {
        self.problem_over(node, Problem::Unproven(what));
    }

    /// Reports a literal that is none because of `part`, unless what is
    /// wrong with the part is reported already.
    fn no_literal(&mut self, part: &Node, at: &Node, what: Unproven) {
        let file = self.file();
        let places = [part.head.pos, starts_at(part)];
        let mut told = self.program().diagnostics.iter().rev();
        if !told.any(|x| x.file == file && places.contains(&x.pos)) {
            self.problem(starts_at(at), Problem::Unproven(what));
        }
    }

    /// Holds a literal written from parts, which is a `ty`, to the rules of
    /// that type: every part is a literal, or the form of the whole proves
    /// the rule.
    pub(super) fn hold_to_rule(&mut self, node: &'a Node, ty: TypeId) {
        if !of_parts(node) || self.program().rules_of(ty).is_empty() {
            return;
        }
        if let NodeKind::StructLit(x) = &node.kind {
            let mut under = self.base(ty);
            while let Some(inner) = self.inner_of(under) {
                under = self.base(inner);
            }
            let is_struct = self.fields_of(under).is_some();
            if is_struct && self.program().is_ruled(under) && self.hold_struct(node, x, under) {
                return;
            }
        }
        let Some(bad) = self.computed_part(node) else {
            return;
        };
        let mut holds = ty;
        while !self.program().is_subtype(holds) && !self.program().is_ruled(holds) {
            match self.inner_of(holds) {
                Some(inner) => holds = inner,
                None => break,
            }
        }
        if self.is_std_non_empty(holds) {
            if !self.literal_holds(node) {
                let (whole, value) = (ty, self.written(node));
                let what = Unproven::MayBeEmpty {
                    whole,
                    holds,
                    value,
                };
                self.problem(starts_at(node), Problem::Unproven(what));
            }
            return;
        }
        self.part_computed(node, bad, ty);
    }

    fn part_computed(&mut self, node: &'a Node, bad: &'a Node, whole: TypeId) {
        let (parts, part) = match &ungrouped(node).kind {
            NodeKind::RangeLit(_) => ("endpoints", self.written(bad)),
            NodeKind::StructLit(x) => {
                let mut fields = x.fields.iter();
                let of = fields.find(|x| !self.is_constant(&x.value));
                let part = of.map(|x| x.name.clone());
                ("fields", part.unwrap_or_else(|| self.written(bad)))
            }
            _ => ("elements", self.written(bad)),
        };
        let what = Unproven::Part { whole, parts, part };
        self.no_literal(bad, bad, what);
    }

    /// Holds a literal of a struct with a rule to having every field, each a
    /// literal, and says whether one is not.
    fn hold_struct(&mut self, node: &'a Node, x: &'a StructLit, whole: TypeId) -> bool {
        let decl = self.named(whole).map(|x| x.0);
        if decl.is_some_and(|x| self.opaque_outside(x).is_some()) {
            return false;
        }
        for written in &x.fields {
            if let Some(bad) = self.computed_part(&written.value) {
                let field = written.name.clone();
                self.no_literal(bad, &written.value, Unproven::Field { whole, field });
                return true;
            }
        }
        let given = self.written_fields(x);
        let fields = self.fields_of(whole).unwrap_or_default();
        let omitted = fields.iter().find(|x| !given.contains(&x.name));
        if let Some(field) = omitted.filter(|x| x.has_default) {
            let field = self.text(field.name).into();
            let what = Unproven::Omits { whole, field };
            self.problem(node.head.pos, Problem::Unproven(what));
        }
        omitted.is_some()
    }

    /// Reports an update of a struct with a rule.
    pub(super) fn refuse_update(&mut self, node: &'a Node, whole: TypeId) {
        if self.program().is_ruled(whole) && self.fields_of(whole).is_some() {
            let what = Unproven::Updates { whole };
            self.problem(node.head.pos, Problem::Unproven(what));
        }
    }

    /// Holds the value of the call form of a type with a rule, or over one
    /// that has: `have`, given by `arg` where the type is made of a `param`,
    /// which it `fits` or not. Answers whether it said all there is to say.
    pub(super) fn call_form(
        &mut self,
        callee: &Callee<'a>,
        arg: &Arg<'a>,
        ret: TypeId,
        (param, have, fits): (TypeId, TypeId, bool),
    ) -> bool {
        let Some((whole, label)) = self.called_form(callee, ret) else {
            return false;
        };
        if callee.ty.params.len() != 1 {
            let whole = self.resolved(whole);
            let part = argument(arg.node);
            if let Some(bad) = self.computed_part(part).filter(|_| fits) {
                let (parts, part) = ("elements", self.written(bad));
                self.no_literal(bad, bad, Unproven::Part { whole, parts, part });
            }
            return false;
        }
        let node = argument(arg.node);
        let (whole, have) = (self.resolved(whole), self.resolved(have));
        let call = if arg.piped { "()" } else { "(...)" };
        let subtype = self.program().is_subtype(whole);
        let value = self.written(node);
        if self.fits(whole, have) {
            if !subtype {
                let what = Unproven::Needless {
                    label,
                    call,
                    value,
                    have,
                };
                self.unproven(node, what);
            }
            return true;
        }
        let bad = self.computed_part(node);
        let Some(bad) = bad else {
            if fits {
                // A variant takes the literal as a value of what it embeds.
                if callee.decl.is_some_and(|x| self.variant(x).is_some()) {
                    self.asks(node, whole);
                    let of = Vec::new();
                    self.note(node.head.id, Step::Ruled(Ruled { ty: whole, of }));
                }
                return true;
            }
            if is_literal(node) || of_parts(node) {
                self.mismatch(Misfit::At("type mismatch"), starts_at(node), whole, have);
            } else {
                let need = self.resolved(param);
                let what = Unproven::LiteralOf {
                    label,
                    need,
                    value,
                    have,
                };
                self.unproven(node, what);
            }
            return true;
        };
        let own_rule = self.program().is_ruled(whole);
        if !own_rule && !subtype && fits && !arg.piped && !of_parts(node) {
            // What a test proves of a number does not count here
            // (rust/go-defects.md).
            let own = self.peek(node, None);
            if let Some(have) = own.filter(|&x| !self.fits(param, x)) {
                let what = Unproven::Computed {
                    label,
                    call,
                    whole,
                    have: Some(have),
                    value,
                };
                self.unproven(node, what);
                return true;
            }
        }
        if of_parts(node) && fits {
            if subtype {
                self.part_computed(node, bad, whole);
            } else if own_rule {
                let what = Unproven::Computed {
                    label,
                    call,
                    whole,
                    have: None,
                    value,
                };
                self.no_literal(bad, bad, what);
            }
            return true;
        }
        if !own_rule && !subtype && fits || self.proven(node, Some(have), whole).is_some() {
            return true;
        }
        let have = Some(have);
        let what = Unproven::Computed {
            label,
            call,
            whole,
            have,
            value,
        };
        self.unproven(node, what);
        true
    }

    /// The type with a rule, or over one, that a call of `callee` makes, and the callee as written.
    fn called_form(&mut self, callee: &Callee<'a>, ret: TypeId) -> Option<(TypeId, Box<str>)> {
        let decl = callee.decl.filter(|_| callee.builds)?;
        let whole = match self.variant(decl) {
            Some(variant) => variant.embedded?,
            None => ret,
        };
        let of = self.named(whole)?.0;
        let shape = self.program().type_decl(of).map(|x| x.shape.clone());
        let is = matches!(shape, Some(Shape::Distinct { .. } | Shape::Subtype { .. }));
        if !is || self.program().rules_of(whole).is_empty() {
            return None;
        }
        let label = match self.program().decls[decl].parent {
            Some(owner) if owner != of => {
                let (owner, name) = (self.name_of(owner), self.name_of(decl));
                format!("{}.{}", self.text(owner), self.text(name)).into()
            }
            _ => callee.func.map(|x| self.written(x))?,
        };
        Some((whole, label))
    }
}
