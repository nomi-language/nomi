//! `if` and `case`.

use nomi_syntax::ast::{Case, CaseBranch, If, Node, NodeId, NodeKind, Span, Syntax};
use nomi_syntax::token::Pos;

use crate::arena::{LocalId, TypeId};
use crate::coverage::Coverage;
use crate::diagnostic::{Edit, Fix, Problem};
use crate::elaborate::{Step, StepKind};
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::program::{DeclKind, Means, Shape};
use crate::rules::exits::leaves;
use crate::types::TypeKind;

use super::annotate::Joined;
use super::block::{ends_in_dbg, tail, ungrouped, value_of};
use super::cover::Covers;
use super::instead::Compared;
use super::names::Found;
use super::narrow::Fact;
use super::pattern::Binds;
use super::ranges::Leaves;
use super::syntax::{holds_number, holds_unnamed, pattern_text, starts_at, Unnamed};
use super::{upto, Checker, Narrowed, Ty};
use crate::source::{before, Extent};

/// What is known where none of the arms before one was taken. An arm with a
/// guard says nothing: the guard may be what failed.
#[derive(Default)]
pub(super) struct Above<'a> {
    pub facts: Vec<Fact>,
    pub covers: Covers<'a>,
    /// The pattern of each of `covers`.
    pub patterns: Vec<&'a Node>,
    /// Whether they are the arms of a binding's `else`.
    pub of_else: bool,
    /// Whether the value is piped into the `case`, whose arms then prove
    /// nothing of it.
    pub piped: bool,
}

/// Whether an `if` and the `else if`s after it end without an `else`.
fn lacks_else(x: &If) -> bool {
    match x.otherwise.as_deref().map(|x| &x.kind) {
        None => true,
        Some(NodeKind::If(next)) => lacks_else(next),
        Some(_) => false,
    }
}

fn links(node: &Node) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut at = Some(node);
    while let Some(node) = at {
        let NodeKind::If(x) = &node.kind else {
            break;
        };
        out.push(node.head.id);
        at = x.otherwise.as_deref();
    }
    out
}

/// The edit that adds `else None` to the chain that the `if` at `node`
/// begins.
fn gives_none(node: &Node, x: &If) -> Option<Fix> {
    let end = node.head.span.end;
    let (at, text) = match x.inline {
        true => (end, " else None".to_string()),
        false => {
            let indent = " ".repeat(end.col.checked_sub(4)? as usize);
            (before(end, 3), format!("else\n{indent}    None\n{indent}"))
        }
    };
    let edit = Edit::new(at, at, text);
    Some(Fix::new("Add `else None`".to_string(), vec![edit]))
}

impl<'a> Checker<'_, 'a> {
    /// Whether `node` always leaves the block it is in by a jump. A loop that
    /// never ends has a type of its own, which the block's value keeps.
    pub(super) fn leaves(&self, node: &Node) -> bool {
        let never = |id| {
            let call = self.body.steps.get((id, StepKind::Call));
            matches!(call, Some(Step::Call(x)) if x.never_returns)
        };
        leaves(node, false, &never).jumps()
    }

    pub(super) fn if_else(&mut self, node: &'a Node, x: &'a If, want: Ty) -> Ty {
        let Some(cond) = &x.cond else {
            return Some(self.unit());
        };
        let ty = self.expr(cond);
        self.if_branches(node, x, Some(cond), ty, want)
    }

    /// The branches of an `if` whose condition is a value of `subject`.
    pub(super) fn if_branches(
        &mut self,
        node: &'a Node,
        x: &'a If,
        cond: Option<&'a Node>,
        subject: Ty,
        want: Ty,
    ) -> Ty {
        if let (Some(cond), None, Some(ty)) = (cond, &x.cond_pattern, subject) {
            self.must_be_bool(Misfit::Condition("if condition"), cond, ty);
        }
        let id = node.head.id;
        if self.elseless_link(id).is_some() || !lacks_else(x) {
            return self.two_branches(node, x, cond, subject, want);
        }
        let chain = links(node);
        let depth = self.body.elseless.len();
        let optional = want.is_some_and(|x| self.is(Some(x), Item::Option));
        let dropped = self.body.statement_if == Some(id) || want.is_some_and(|x| self.is_unit(x));
        let chain = chain.into_iter().map(|x| (x, dropped));
        self.body.elseless.extend(chain);
        let unit = self.unit();
        let asked = if optional { want } else { Some(unit) };
        let ty = self.two_branches(node, x, cond, subject, asked);
        self.body.elseless.truncate(depth);
        let ty = ty?;
        if self.is_unit(ty) || self.is_never(ty) {
            return Some(unit);
        }
        self.elseless(node, x, Some(ty), dropped);
        (!dropped && self.is(Some(ty), Item::Option)).then_some(ty)
    }

    /// For one of the `if`s without an `else` that are being checked, whether
    /// its value is dropped.
    fn elseless_link(&self, id: NodeId) -> Option<bool> {
        let mut links = self.body.elseless.iter();
        links.find(|x| x.0 == id).map(|x| x.1)
    }

    /// Reports the branch of an `if` without an `else` that has a value.
    fn elseless(&mut self, node: &'a Node, x: &'a If, joined: Ty, dropped: bool) {
        let mut link = Some(x);
        let mut found = None;
        let mut branch = x;
        while let (Some(x), None) = (link, found) {
            branch = x;
            let last = tail(&x.then.kind).filter(|x| !is_statement(x));
            let ty = last.and_then(|x| self.type_at(x));
            found = last.zip(ty.filter(|&x| !self.is_unit(x) && !self.is_never(x)));
            link = match x.otherwise.as_deref().map(|x| &x.kind) {
                Some(NodeKind::If(next)) => Some(next),
                _ => None,
            };
        }
        let first = tail(&x.then.kind).zip(joined);
        if found.is_none() {
            branch = x;
        }
        let Some((at, ty)) = found.or(first) else {
            return;
        };
        let ty = self.resolved(ty);
        let optional = self.is(Some(ty), Item::Option);
        let dropped = dropped.then(|| {
            let text = self.written(at);
            match starts_at(at).line == at.head.span.end.line && text.len() <= 32 {
                true => format!("Write `_ = {text}` in the branch").into(),
                false => "Write `_ = ...` before it in the branch".into(),
            }
        });
        let fix = match (&dropped, optional) {
            (Some(_), _) => self.drops_value(node, x, branch, at),
            (None, true) => gives_none(node, x),
            (None, false) => None,
        };
        let problem = Problem::Elseless {
            ty,
            optional,
            dropped,
        };
        self.problem_helped(at, problem, None, fix);
    }

    /// The edit that drops `at`, the value of `branch` in the chain that the
    /// `if` at `node` begins. A binding has a line of its own, so an `if` on
    /// one line is written as a block, and a chain on one line has no edit.
    fn drops_value(
        &mut self,
        node: &'a Node,
        x: &'a If,
        branch: &'a If,
        at: &'a Node,
    ) -> Option<Fix> {
        let title = "Drop the value with `_ = ...`".to_string();
        let (start, end) = (starts_at(at), at.head.span.end);
        if !branch.inline {
            let edit = Edit::new(start, start, "_ = ".to_string());
            return Some(Fix::new(title, vec![edit]));
        }
        let whole = node.head.span.start;
        if x.otherwise.is_some() || whole.line != start.line {
            return None;
        }
        let mut cond: String = self.written(x.cond.as_deref()?).into();
        if let Some(pattern) = &x.cond_pattern {
            cond = format!("{} = {cond}", pattern_text(pattern));
        }
        let indent = " ".repeat(whole.col.saturating_sub(1) as usize);
        let value = self.written(at);
        let text = format!("if {cond} then\n{indent}    _ = {value}\n{indent}end");
        Some(Fix::new(title, vec![Edit::new(whole, end, text)]))
    }

    /// Notes the local that `if name = value` hides.
    fn note_hidden(&mut self, pattern: &Node) {
        let NodeKind::IdentPattern(x) = &pattern.kind else {
            return;
        };
        if let Some(Found::Local(local)) = self.find(&x.name) {
            self.program().hidden.insert(local);
        }
    }

    fn then_branch(
        &mut self,
        node: &'a Node,
        x: &'a If,
        cond: Option<&'a Node>,
        subject: Ty,
        want: Ty,
    ) -> Ty {
        let within = upto(&node.head, x.then.kind.end);
        let ty = self.in_scope(within, None, |c| {
            if let Some(pattern) = &x.cond_pattern {
                c.note_hidden(pattern);
                let help = c.instead_of_binding(pattern, subject);
                let with = Compared {
                    value: cond,
                    guarded: false,
                };
                let always = c.verdict(pattern, subject, Binds::Tests(with));
                if let (Some(true), Some(ty)) = (always, subject) {
                    let ty = c.resolved(ty);
                    let what = Coverage::NothingToTest { ty };
                    c.problem_helped(pattern.head.pos, Problem::Coverage(what), help, None);
                }
                if let Some(cond) = cond {
                    c.narrow_embedded(cond, subject, pattern);
                }
            }
            let facts = c.if_facts(x, cond, true);
            c.narrow(&facts);
            c.block(&x.then, want)
        });
        if self.elseless_link(node.head.id).is_some()
            && tail(&x.then.kind).is_some_and(is_statement)
        {
            return Some(self.unit());
        }
        ty
    }

    fn two_branches(
        &mut self,
        node: &'a Node,
        x: &'a If,
        cond: Option<&'a Node>,
        subject: Ty,
        want: Ty,
    ) -> Ty {
        let then = self.then_branch(node, x, cond, subject, want);
        let Some(otherwise) = &x.otherwise else {
            return then;
        };
        let asked = if self.nothing_left(then) {
            want
        } else {
            self.after_arms(want, then, otherwise)
        };
        let other = self.in_scope(Span::default(), None, |c| {
            let facts = c.if_facts(x, cond, false);
            c.narrow(&facts);
            match &otherwise.kind {
                NodeKind::Block(_) => c.block_node(otherwise, asked),
                NodeKind::If(next) => c.if_else(otherwise, next, asked),
                _ => c.expr_wanting(otherwise, asked),
            }
        });
        if self.nothing_left(then) {
            return other;
        }
        if self.nothing_left(other) {
            return then;
        }
        let (Some(have), Some(next)) = (then, other) else {
            return then;
        };
        if let Some(joined) = self.one_type(have, next) {
            return Some(joined);
        }
        if let Some(joined) = self.branches_join(want, have, next) {
            let literals = Leaves::of_block(&x.then.kind, x.then.head.id);
            let arms = [(literals, have), (Leaves::of(otherwise), next)];
            return Some(self.narrow_literals(joined, &arms));
        }
        if let Some(dropped) = self.elseless_link(node.head.id) {
            self.elseless(node, x, None, dropped);
            return None;
        }
        let at = value_of(otherwise);
        let said = self.program().diagnostics.len();
        self.mismatch(Misfit::Branches, at, have, next);
        if want.is_none() {
            self.help_to_annotate(said, &Joined::Branches(node), have, next);
        }
        Some(have)
    }

    /// A block reached without a node of its own being typed.
    pub(super) fn block_node(&mut self, node: &'a Node, want: Ty) -> Ty {
        let NodeKind::Block(block) = &node.kind else {
            return None;
        };
        let within = upto(&node.head, block.end);
        self.in_scope(within, Some(node.head.id), |c| c.statements(block, want))
    }

    pub(super) fn expr_wanting(&mut self, node: &'a Node, want: Ty) -> Ty {
        match want {
            Some(want) => self.expr_as(node, want),
            None => self.expr(node),
        }
    }

    /// The type of two branches, when they are of one type.
    fn one_type(&mut self, have: TypeId, next: TypeId) -> Ty {
        if self.unify(Mode::Same, have, next) {
            return Some(self.branch_join(have, next));
        }
        // `.Wait` is a `Turn<R>` of what the call around has yet to solve,
        // which another branch says.
        if !self.foreign(have) && !self.foreign(next) {
            return None;
        }
        let mut open = Vec::new();
        let (have, next) = (self.opened(have, &mut open), self.opened(next, &mut open));
        let same = self.attempt(Mode::Same, have, next);
        same.then(|| self.resolved(have))
    }

    fn branch_join(&mut self, have: TypeId, next: TypeId) -> TypeId {
        let of = |c: &mut Self, ty| {
            let ty = c.resolved(ty);
            c.program().as_interface(ty).is_some()
        };
        if of(self, next) && !of(self, have) {
            return next;
        }
        self.embeds_join(have, next)
    }

    fn branches_join(&mut self, want: Ty, have: TypeId, next: TypeId) -> Ty {
        if want.is_none_or(|x| self.open(x)) {
            if let Some(joined) = self.subtype_join(have, next) {
                return Some(joined);
            }
        }
        if let Some(want) = want {
            let fits =
                self.attempt(Mode::Assign, want, have) && self.attempt(Mode::Assign, want, next);
            if fits && !self.foreign(want) {
                return Some(want);
            }
            if self.program().interfaces_of(want).is_some() {
                let filled = self.opened(want, &mut Vec::new());
                let both = self.attempt(Mode::Assign, filled, have)
                    && self.attempt(Mode::Assign, filled, next);
                if both {
                    return Some(self.resolved(filled));
                }
            }
        }
        self.subtype_join(have, next)
    }

    /// What a later branch is asked for: what the earlier ones are, where
    /// its own place says less.
    pub(super) fn after_arms(&mut self, want: Ty, have: Ty, body: &'a Node) -> Ty {
        let Some(have) = have.filter(|&x| !self.is_never(x)) else {
            return want;
        };
        let value = value_of(body);
        let says_nothing = want.is_none_or(|x| {
            let x = self.resolved(x);
            matches!(self.kind(x), TypeKind::Var(_) | TypeKind::Param(_))
        });
        if says_nothing && self.holds_number_type(have) && holds_number(value) {
            return Some(self.without_subtypes(have));
        }
        let open = want.is_some_and(|x| self.foreign(x) && !self.open(x)) && !self.open(have);
        if want.is_some() && !open {
            return want;
        }
        let of_enum = self.any_part(have, |program, kind| match kind {
            TypeKind::Named(decl, _) => program.decls[*decl].kind == DeclKind::Enum,
            _ => false,
        });
        let of_struct = self.any_part(have, |program, kind| match kind {
            TypeKind::Named(decl, _) => program.decls[*decl].kind == DeclKind::Struct,
            _ => false,
        });
        let of_seq = self.any_part(have, |program, kind| match kind {
            TypeKind::Named(decl, _) => {
                program.known.is(*decl, Item::Vector)
                    || program.known.is(*decl, Item::Set)
                    || program.decls[*decl].kind == DeclKind::Distinct
            }
            _ => false,
        });
        let reads_struct = of_struct && holds_unnamed(value, Unnamed::Struct);
        let reads_seq = of_seq && holds_unnamed(value, Unnamed::Collection);
        if !(of_enum || reads_struct || reads_seq) {
            return want;
        }
        let have = self.without_subtypes(have);
        let Some(asked) = want else {
            return Some(have);
        };
        let mut open = Vec::new();
        let filled = self.opened(asked, &mut open);
        if self.attempt(Mode::Assign, filled, have) {
            return Some(self.resolved(filled));
        }
        want
    }

    pub(super) fn case(&mut self, node: &'a Node, x: &'a Case, want: Ty) -> Ty {
        let outer = self.body.case_literal.take();
        let mut subject = None;
        if let Some(value) = &x.value {
            subject = self.expr(value);
            self.body.case_literal = self.checked_tag(value).map(Into::into);
        }
        let ty = self.arms(node, x, x.value.as_deref(), subject, want);
        self.body.case_literal = outer;
        ty
    }

    /// Reports the values that no arm of `node` is for.
    fn has_every_arm(&mut self, node: &'a Node, x: &'a Case, has_value: bool, subject: Ty) {
        let whole = x.branches.iter().filter(|x| x.kind.guard.is_none());
        if has_value {
            let covers = whole.map(|x| self.cover(&x.kind.pattern, subject));
            let covers = covers.collect();
            // `case value`
            let head = Extent {
                start: node.head.pos,
                end: x
                    .value
                    .as_deref()
                    .map_or(Pos::default(), |x| x.head.span.end),
            };
            return self.covered(head, "case", &covers, subject);
        }
        let mut whole = whole.map(|x| &x.kind.pattern.kind);
        if !whole.any(|x| matches!(x, NodeKind::WildcardPattern(_))) {
            let what = Coverage::NeedsRest { place: "case" };
            self.problem(node.head.pos, Problem::Coverage(what));
        }
    }

    pub(super) fn arms(
        &mut self,
        whole: &'a Node,
        x: &'a Case,
        value: Option<&'a Node>,
        subject: Ty,
        want: Ty,
    ) -> Ty {
        let mut result: Ty = None;
        let mut widened = false;
        let mut arms = Vec::new();
        let mut above = Above {
            piped: value.is_some() && x.value.is_none(),
            ..Above::default()
        };
        self.has_every_arm(whole, x, value.is_some(), subject);
        for branch in &x.branches {
            let asked = self.after_arms(want, result, &branch.kind.body);
            let ty = self.arm(branch, value, subject, asked, &mut above);
            let Some(next) = ty else {
                continue;
            };
            arms.push((Leaves::of(&branch.kind.body), next));
            let Some(have) = result.filter(|&x| !self.is_never(x)) else {
                result = Some(next);
                continue;
            };
            if self.is_never(next) {
                continue;
            }
            let param = |c: &mut Self, ty| {
                let ty = c.resolved(ty);
                matches!(c.kind(ty), TypeKind::Param(_))
            };
            if param(self, have) {
                result = Some(next);
                continue;
            }
            if param(self, next) {
                continue;
            }
            if let Some(joined) = self.one_type(have, next) {
                result = Some(joined);
            } else if let Some(joined) = self.branches_join(want, have, next) {
                result = Some(joined);
                widened = true;
            } else {
                let node = value_of(&branch.kind.body);
                let said = self.program().diagnostics.len();
                self.mismatch("case branch type mismatch", node, have, next);
                if want.is_none() {
                    self.help_to_annotate(said, &Joined::Branches(whole), have, next);
                }
            }
        }
        if let (true, Some(joined)) = (widened, result) {
            result = Some(self.narrow_literals(joined, &arms));
        }
        if x.branches.is_empty() {
            return self.never();
        }
        result
    }

    /// An arm over `value`, or one whose pattern is a condition. `above` is
    /// what the arms before it say by not being taken.
    pub(super) fn arm(
        &mut self,
        arm: &'a Syntax<CaseBranch>,
        value: Option<&'a Node>,
        subject: Ty,
        want: Ty,
        above: &mut Above<'a>,
    ) -> Ty {
        let within = upto(&arm.head, arm.kind.end);
        let arm = &arm.kind;
        let piped = above.piped;
        let proves = |c: &mut Self, truth| match value {
            Some(_) if piped => Vec::new(),
            Some(value) => c.pattern_facts(value, &arm.pattern, truth),
            None => c.condition_facts(&arm.pattern, truth),
        };
        self.in_scope(within, None, |c| {
            match value {
                Some(value) => c.arm_pattern(arm, value, subject, above),
                None => c.in_scope(Span::default(), None, |c| {
                    c.narrow(&above.facts);
                    c.condition(&arm.pattern, "case condition");
                }),
            }
            let facts = c.facts_where(above.facts.clone(), |c| proves(c, true));
            if let (NodeKind::AsPattern(x), Some(_)) = (&arm.pattern.kind, value) {
                if let Some(&local) = c.kept.locals.get(&(c.file(), x.name_pos)) {
                    c.bind_facts(local, &facts);
                }
            }
            if arm.guard.is_none() {
                let facts = std::mem::take(&mut above.facts);
                above.facts = c.facts_where(facts, |c| proves(c, false));
            }
            if let Some(value) = value.filter(|_| !piped) {
                c.narrow_embedded(value, subject, &arm.pattern);
            }
            c.narrow(&facts);
            if let Some(guard) = &arm.guard {
                c.condition(guard, "`when` guard");
                let facts = c.condition_facts(guard, true);
                c.narrow(&facts);
            }
            c.expr_wanting(&arm.body, want)
        })
    }

    /// Checks the pattern of an arm that runs where none of `above` matched.
    fn arm_pattern(
        &mut self,
        arm: &'a CaseBranch,
        value: &'a Node,
        subject: Ty,
        above: &mut Above<'a>,
    ) {
        let with = Compared {
            value: Some(value).filter(|_| !above.of_else),
            guarded: true,
        };
        if self
            .verdict(&arm.pattern, subject, Binds::Tests(with))
            .is_none()
        {
            return;
        }
        let cover = self.cover(&arm.pattern, subject);
        let runs = self.reached_by(&arm.pattern, &cover, subject, above);
        if runs && arm.guard.is_none() {
            above.covers.push(cover);
            above.patterns.push(&arm.pattern);
        }
    }

    /// Checks `node`, which `what` names, as a condition.
    fn condition(&mut self, node: &'a Node, what: &'static str) {
        if matches!(node.kind, NodeKind::WildcardPattern(_)) {
            return;
        }
        let ty = match self.std(Item::Bool, &[]) {
            Some(bool) => self.expr_as(node, bool),
            None => self.expr(node),
        };
        if let Some(ty) = ty.filter(|_| !self.nothing_left(ty)) {
            self.must_be_bool(Misfit::Condition(what), node, ty);
        }
    }

    // What a test proves of a local.

    /// The local `node` reads, when it is only that.
    pub(super) fn local_read(&self, node: &Node) -> Option<LocalId> {
        let node = ungrouped(node);
        let NodeKind::Ident(_) = &node.kind else {
            return None;
        };
        match self.meaning_at(node.head.pos)? {
            Means::Local(id) => Some(id),
            _ => None,
        }
    }

    /// Makes the local a pattern matches the struct that a variant embeds.
    fn narrow_embedded(&mut self, value: &'a Node, subject: Ty, pattern: &'a Node) {
        let (Some(local), Some(subject)) = (self.local_read(value), subject) else {
            return;
        };
        let base = self.base(subject);
        let ty = self.narrowed_to(pattern, base);
        if ty.is_some() {
            self.body.narrowed.push(Narrowed {
                local,
                ty,
                proof: None,
            });
        }
    }

    fn narrowed_to(&mut self, pattern: &'a Node, subject: TypeId) -> Ty {
        let head = match &pattern.kind {
            NodeKind::EnumPattern(x) => &x.variant,
            NodeKind::AsPattern(x) => return self.narrowed_to(&x.pattern, subject),
            NodeKind::StructPattern(x) => x.type_name.as_deref()?,
            _ => return None,
        };
        let Some(Shape::Enum { .. }) = self.shape_of(subject) else {
            return None;
        };
        let variant = self.pattern_variant(head, Some(subject))?;
        let embedded = self.variant(variant)?.embedded?;
        let base = self.base(embedded);
        let shape = self.shape_of(base);
        matches!(shape, Some(Shape::Struct { .. } | Shape::Distinct { .. })).then_some(embedded)
    }
}

/// Whether an expression at the end of a block is there for its effect.
pub(super) fn is_statement(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Dbg(_) | NodeKind::Assertion(_) | NodeKind::With(_) => true,
        NodeKind::Binary(x) if x.op.0 == "|>" => {
            ends_in_dbg(node) || matches!(ungrouped(&x.right).kind, NodeKind::Assertion(_))
        }
        _ => false,
    }
}
