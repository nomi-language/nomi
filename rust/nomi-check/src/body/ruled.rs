//! Values of a type with a rule. The compiler holds a literal to the rule,
//! so a value written where such a type is built is a literal through and
//! through, unless its form alone proves the rule.

use nomi_syntax::ast::{Node, NodeKind, StructLit};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::Problem;
use crate::elaborate::{Ruled, Step, StepKind};
use crate::infer::Mode;
use crate::misfit::Misfit;
use crate::program::{Meaning, Shape};
use crate::source::Extent;
use crate::unproven::Unproven;

use super::block::ungrouped;
use super::call::{Arg, Callee};
use super::names::Found;
use super::syntax::{argument, is_literal, starts_at};
use super::Checker;

/// Whether `node` is a literal written from parts, which builds the type its
/// place asks for.
pub(crate) fn of_parts(node: &Node) -> bool {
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
        self.problem(node, Problem::Unproven(what));
    }

    /// Reports a literal that is none because of `part`, unless what is
    /// wrong with the part is reported already.
    fn no_literal(&mut self, part: &Node, at: &Node, what: Unproven) {
        let file = self.file();
        let places = [part.head.pos, starts_at(part)];
        let mut told = self.program().diagnostics.iter().rev();
        if !told.any(|x| x.file == file && places.contains(&x.pos)) {
            let extent: Extent = match what {
                Unproven::Part { .. } | Unproven::Field { .. } => at.head.pos.into(),
                _ => at.into(),
            };
            self.problem(extent, Problem::Unproven(what));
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

    /// The type with a rule that the parts of `node` make, where that is
    /// written as a variant of `whole` that embeds the type.
    pub(super) fn ruled_payload(&mut self, node: &'a Node, whole: TypeId) -> Option<TypeId> {
        let variant = match &node.kind {
            NodeKind::StructLit(x) => {
                let head = x.type_name.as_deref()?;
                self.pattern_variant(head, Some(whole))?
            }
            NodeKind::Call(x) if x.args.len() > 1 => {
                match self.body.steps.get((node.head.id, StepKind::Call)) {
                    Some(Step::Call(x)) => x.decl?,
                    _ => return None,
                }
            }
            _ => return None,
        };
        let embedded = self.variant(variant)?.embedded?;
        let whole = self.base(whole);
        let payload = self.for_type(embedded, whole);
        let ruled = !self.program().rules_of(payload).is_empty();
        ruled.then_some(payload)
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

    /// Reports an update at `at` of a `whole`, a `type` over a struct that is
    /// built only through a check.
    pub(super) fn refuse_rebuild(&mut self, at: Pos, whole: TypeId) -> bool {
        let checked = self.inner_of(whole).is_some() && self.program().takes_literals(whole);
        if checked {
            self.problem(at, Problem::Unproven(Unproven::Rebuilds { whole }));
        }
        checked
    }

    /// Reports `have`, given by `arg` to the call form of a struct, or of a
    /// variant that embeds a type, when it is a value of that type already.
    pub(super) fn already_built(
        &mut self,
        callee: &Callee<'a>,
        arg: &Arg<'a>,
        ret: TypeId,
        have: TypeId,
    ) -> bool {
        let node = argument(arg.node);
        let record =
            matches!(&ungrouped(node).kind, NodeKind::StructLit(x) if x.type_name.is_none());
        let Some(decl) = callee.decl.filter(|_| callee.builds && !record) else {
            return false;
        };
        let variant = self.variant(decl);
        let whole = match &variant {
            Some(variant) => variant.embedded,
            None => Some(ret),
        };
        let have = self.resolved(have);
        let (Some((of, _)), Some((is, _))) = (whole.and_then(|x| self.named(x)), self.named(have))
        else {
            return false;
        };
        let shape = self.program().type_decl(of).map(|x| x.shape.clone());
        let is_struct = matches!(shape, Some(Shape::Struct { .. }));
        if of != is || !is_struct && (variant.is_none() || self.program().is_subtype(have)) {
            return false;
        }
        let what = match variant {
            Some(_) => {
                let owner = self.program().decls[decl].parent.unwrap_or(decl);
                let (owner, name) = (self.name_of(owner), self.name_of(decl));
                let label = format!("{}.{}", self.text(owner), self.text(name)).into();
                let inner = self.inner_of(have).filter(|_| !is_struct);
                Unproven::Built {
                    label,
                    owner,
                    have,
                    inner,
                }
            }
            None => {
                let label = callee.func.map_or("".into(), |x| self.written(x));
                if !self.program().is_ruled(have) {
                    let constructor = label;
                    self.mismatch(Misfit::Record { constructor }, node, have, have);
                    return true;
                }
                Unproven::Needless {
                    label,
                    call: if arg.piped { "()" } else { "(...)" },
                    value: self.written(node),
                    have,
                }
            }
        };
        self.unproven(node, what);
        true
    }

    /// Whether `node` is a literal of the language that is none of `ty`, a
    /// subtype, whatever its rule.
    pub(super) fn refuses_literal(&mut self, node: &'a Node, ty: TypeId) -> bool {
        if !is_literal(node) || !self.program().is_subtype(ty) {
            return false;
        }
        let base = self.base(ty);
        let have = self.peek(node, Some(base));
        have.is_some_and(|x| !self.would(Mode::Same, base, x))
    }

    /// Whether `node` is written from parts, one of them no literal, in the
    /// call form of a type with a rule of its own: the call is what refuses
    /// the part, and not the type it is over.
    pub(super) fn checks_whole(
        &mut self,
        callee: &Callee<'a>,
        node: &'a Node,
        ret: TypeId,
    ) -> bool {
        let node = argument(node);
        if callee.ty.params.len() != 1 || !of_parts(node) || self.is_constant(node) {
            return false;
        }
        let form = self.called_form(callee, ret);
        form.is_some_and(|(whole, _)| {
            let program = self.program();
            program.is_ruled(whole) && !program.is_subtype(whole)
        })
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
        if !fits {
            // One of what the type is over still says the type's arguments.
            let given = self.base(have);
            let mut over = Some(param);
            while let Some(ty) = over.map(|x| self.base(x)) {
                if self.attempt(Mode::Same, ty, given) {
                    break;
                }
                over = self.inner_of(ty);
            }
        }
        let (whole, have) = (self.resolved(whole), self.resolved(have));
        let over = self.inner_of(whole);
        let call = if arg.piped { "()" } else { "(...)" };
        let subtype = self.program().is_subtype(whole);
        let own_rule = self.program().is_ruled(whole);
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
            // A subtype's literal is its base's, so one that names a subtype
            // is of another type.
            if subtype && fits && self.program().is_subtype(have) && !is_literal(node) {
                self.other_literal(node, (label, whole), param, have);
                return true;
            }
            if fits {
                // A variant takes the literal as a value of what it embeds,
                // and a pipe has it where no call is around it.
                let of_variant = callee.decl.is_some_and(|x| self.variant(x).is_some());
                if arg.piped || of_variant {
                    let own = self.body.steps.get((node.head.id, StepKind::Ruled));
                    let named = match own {
                        Some(Step::Ruled(x)) => Some(x.ty),
                        _ => None,
                    };
                    if of_variant {
                        self.asks(node, whole);
                    }
                    let of = Vec::new();
                    let ruled = Ruled {
                        ty: whole,
                        named,
                        of,
                    };
                    self.note(node.head.id, Step::Ruled(ruled));
                }
                return true;
            }
            let of_whole = subtype || own_rule;
            if is_literal(node) || of_whole && of_parts(node) {
                self.mismatch(Misfit::At("type mismatch"), node, whole, have);
            } else {
                self.other_literal(node, (label, whole), param, have);
            }
            return true;
        };
        if !own_rule && !subtype && fits && !arg.piped && !of_parts(node) {
            // What a test proves of a number does not count here
            // (rust/go-defects.md).
            let own = self.peek(node, None);
            if let Some(have) = own.filter(|&x| !self.fits(param, x)) {
                let what = Unproven::Computed {
                    label,
                    call,
                    whole,
                    over,
                    have: Some(have),
                    value,
                };
                self.unproven(node, what);
                return true;
            }
        }
        if of_parts(node) && (fits || own_rule) {
            if subtype {
                self.part_computed(node, bad, whole);
            } else if own_rule {
                let what = Unproven::Computed {
                    label,
                    call,
                    whole,
                    over,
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
            over,
            have,
            value,
        };
        self.no_literal(bad, node, what);
        true
    }

    /// Reports a literal of `have` in the call form `label` of `whole`, which
    /// takes one of the base of `param`.
    fn other_literal(
        &mut self,
        node: &'a Node,
        (label, whole): (Box<str>, TypeId),
        param: TypeId,
        have: TypeId,
    ) {
        let need = self.base(param);
        let value = self.written(node);
        let help = self.unlike_rule(whole, have);
        let what = Unproven::LiteralOf {
            label,
            need,
            value,
            have,
        };
        self.problem_helped(node, Problem::Unproven(what), help, None);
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
