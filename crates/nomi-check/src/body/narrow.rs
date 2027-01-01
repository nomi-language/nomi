//! What a test proves of a local: `if n > 0 then` leaves an `Int` that is a
//! `PositiveInt` in the branch.
//!
//! A test, a pattern and an `assert` each give [`Fact`]s. A fact is worked
//! into the local's type and range by [`Checker::narrow`], for as long as the
//! scope around it lasts.

use nomi_syntax::ast::{If, Node, NodeKind, Span};

use crate::arena::{LocalId, TypeId};
use crate::program::{LocalKind, Meaning};
use crate::range::{Family, Range};

use super::block::{tail, ungrouped};
use super::ranges::{compared_to, mirrored, Proof};
use super::syntax::argument;
use super::{Checker, Narrowed, Ty};

/// What is proved of one local.
#[derive(Clone, Debug)]
pub(super) struct Fact {
    local: LocalId,
    range: Option<(Family, Range)>,
    /// It is not empty.
    holds: bool,
    /// The subtype it is.
    is: Ty,
}

impl Fact {
    fn is(local: LocalId, ty: TypeId) -> Fact {
        Fact {
            local,
            range: None,
            holds: false,
            is: Some(ty),
        }
    }

    fn within(local: LocalId, family: Family, range: Range) -> Fact {
        Fact {
            local,
            range: Some((family, range)),
            holds: false,
            is: None,
        }
    }
}

fn negated(op: &str) -> &str {
    match op {
        "==" => "!=",
        "!=" => "==",
        "<" => ">=",
        "<=" => ">",
        ">" => "<=",
        ">=" => "<",
        _ => op,
    }
}

fn is_empty_literal(node: &Node) -> bool {
    match &ungrouped(node).kind {
        NodeKind::ListLit(x) => x.type_name.is_none() && x.items.is_empty() && x.spreads.is_empty(),
        NodeKind::MapLit(x) => {
            x.type_name.is_none() && x.entries.is_empty() && x.spreads.is_empty()
        }
        NodeKind::StringLit(x) => x.value.is_empty() && !x.triple,
        _ => false,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Notes a proof of `local` for the scope around it.
    pub(super) fn prove(&mut self, local: LocalId, proof: Proof) {
        self.body.narrowed.push(Narrowed {
            local,
            ty: None,
            proof: Some(proof),
        });
    }

    /// The local `node` reads, when a test can say more of it.
    pub(super) fn narrowable(&self, node: &Node) -> Option<LocalId> {
        let local = self.local_read(node)?;
        let kind = self.declared.program.locals[local].kind;
        matches!(kind, LocalKind::Param | LocalKind::Binding).then_some(local)
    }

    // What a condition proves.

    /// What `cond` proves of locals when it is `truth`.
    pub(super) fn condition_facts(&mut self, cond: &'a Node, truth: bool) -> Vec<Fact> {
        match &ungrouped(cond).kind {
            NodeKind::Unary(x) if x.op.0 == "not" => self.condition_facts(&x.right, !truth),
            NodeKind::Binary(x) => match x.op.0 {
                "and" | "or" => {
                    if (x.op.0 == "and") != truth {
                        return Vec::new();
                    }
                    let first = self.condition_facts(&x.left, truth);
                    self.facts_where(first, |c| c.condition_facts(&x.right, truth))
                }
                op @ ("==" | "!=" | "<" | "<=" | ">" | ">=") => {
                    let left = self.narrowable(&x.left);
                    if let Some(fact) = self.compared_fact(left, &x.right, op, truth) {
                        return vec![fact];
                    }
                    let right = self.narrowable(&x.right);
                    let fact = self.compared_fact(right, &x.left, mirrored(op), truth);
                    fact.into_iter().collect()
                }
                "|>" => match &ungrouped(&x.right).kind {
                    NodeKind::Call(call) if call.args.is_empty() => {
                        self.call_facts(&call.func, &x.left, truth)
                    }
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            },
            NodeKind::Call(x) => match &x.args[..] {
                [arg] => self.call_facts(&x.func, argument(arg), truth),
                _ => Vec::new(),
            },
            NodeKind::Is(x) => self.pattern_facts(&x.value, &x.pattern, truth),
            _ => Vec::new(),
        }
    }

    /// What `proves` finds where `first` is so, with `first`.
    pub(super) fn facts_where(
        &mut self,
        first: Vec<Fact>,
        proves: impl FnOnce(&mut Self) -> Vec<Fact>,
    ) -> Vec<Fact> {
        let next = self.in_scope(Span::default(), None, |c| {
            c.narrow(&first);
            let mut facts = proves(c);
            for fact in &mut facts {
                let ty = c.local_type(fact.local);
                if let Some(ty) = c.meet_subtype(ty, fact.is) {
                    fact.is = Some(ty);
                }
            }
            facts
        });
        self.merged(first, next)
    }

    fn merged(&mut self, mut all: Vec<Fact>, more: Vec<Fact>) -> Vec<Fact> {
        for fact in more {
            let Some(have) = all.iter_mut().find(|x| x.local == fact.local) else {
                all.push(fact);
                continue;
            };
            have.holds |= fact.holds;
            have.range = match (have.range.take(), fact.range) {
                (Some((family, a)), Some((of, b))) if family == of => {
                    Some((family, a.meet(&b, family)))
                }
                (have, new) => have.or(new),
            };
            have.is = match (have.is, fact.is) {
                (Some(a), Some(b)) => {
                    let a = self.resolved(a);
                    Some(self.program().intersection(&[a, b]))
                }
                (a, b) => a.or(b),
            };
        }
        all
    }

    /// `f(x)` with a function that a subtype names as its rule, and
    /// `Iter.empty?(x)`.
    fn call_facts(&mut self, func: &'a Node, arg: &'a Node, truth: bool) -> Vec<Fact> {
        let Some(local) = self.narrowable(arg) else {
            return Vec::new();
        };
        if self.std_callee(func) == Some((crate::known::Item::Iter, "empty?")) {
            return match truth {
                true => Vec::new(),
                false => self.holds_fact(local),
            };
        }
        if !truth {
            return Vec::new();
        }
        self.rule_facts(func, local)
    }

    fn rule_facts(&mut self, func: &'a Node, local: LocalId) -> Vec<Fact> {
        let func = ungrouped(func);
        let pos = match &func.kind {
            NodeKind::FieldAccess(x) => x.field.head.pos,
            _ => func.head.pos,
        };
        let Some(crate::program::Means::Decl(function)) = self.meaning_at(pos) else {
            return Vec::new();
        };
        let Some(ruled) = self.kept.ruled.get(&function).cloned() else {
            return Vec::new();
        };
        let Some(ty) = self.local_type(local).map(|x| self.resolved(x)) else {
            return Vec::new();
        };
        let mut facts = Vec::new();
        let (home, file) = (self.program().decls[function].file, self.file());
        for decl in ruled {
            let program = self.program();
            let names = |file| {
                let mut names = program.module_scope(file).names.values();
                names.any(|x| x.target.decl() == Some(decl))
            };
            // An import that names what the function's own file does adds
            // nothing.
            let through_import = !names(home) && names(file);
            let sees = names(home) || through_import;
            let base = self.base(ty);
            let Some(is) = sees.then(|| self.subtype_for(decl, base)).flatten() else {
                continue;
            };
            let parents = self.program().parents(is);
            let proven = parents.into_iter().all(|x| {
                !self.program().is_subtype(x) || ty == x || self.program().subtype_widens(ty, x)
            });
            if proven {
                if through_import {
                    self.program().proves.insert((file, decl));
                }
                facts = self.merged(facts, vec![Fact::is(local, is)]);
            }
        }
        facts
    }

    /// Notes the subtypes whose rule is a function with a name.
    pub(super) fn index_ruled(&mut self) {
        for decl in self.declared.program.new_decls() {
            let Some(crate::declare::Part::Node(node)) = self.declared.part(decl) else {
                continue;
            };
            let NodeKind::TypeDef(x) = &node.kind else {
                continue;
            };
            let program = &self.declared.program;
            let scope = program.files[program.decls[decl].file].scope;
            let target = |scope, name: &str| {
                let name = program.names.find(name)?;
                program.lookup(scope, name).map(|x| x.target)
            };
            let rule = x.rule.as_deref().filter(|_| x.subtype);
            let function = match rule.map(|x| &x.kind) {
                Some(NodeKind::Ident(x)) => target(scope, &x.name),
                Some(NodeKind::FieldAccess(x)) => match &x.object.kind {
                    NodeKind::Ident(module) => match target(scope, &module.name) {
                        Some(crate::program::Target::Module(file)) => {
                            target(program.files[file].scope, &x.field.kind.name)
                        }
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            let function = function.and_then(|x| x.decl());
            let is = |x: &crate::arena::DeclId| matches!(program.meaning(*x), Meaning::Function(_));
            if let Some(function) = function.filter(is) {
                self.kept.ruled.entry(function).or_default().push(decl);
            }
        }
        let program = &self.declared.program;
        for of in self.kept.ruled.values_mut() {
            of.sort_by_key(|&x| (program.text(program.decls[x].name), x));
        }
    }

    fn holds_fact(&mut self, local: LocalId) -> Vec<Fact> {
        let ty = self.local_type(local);
        if !self.may_be_empty(ty) {
            return Vec::new();
        }
        vec![Fact {
            local,
            range: None,
            holds: true,
            is: None,
        }]
    }

    /// What `local op other` being `truth` proves.
    fn compared_fact(
        &mut self,
        local: Option<LocalId>,
        other: &'a Node,
        op: &str,
        truth: bool,
    ) -> Option<Fact> {
        let local = local?;
        let equal = match op {
            "==" => Some(truth),
            "!=" => Some(!truth),
            _ => None,
        };
        let holds = equal.is_some_and(|equal| match is_empty_literal(other) {
            true => !equal,
            false => equal && self.literal_holds(other),
        });
        if holds {
            return self.holds_fact(local).pop();
        }
        let ty = self.local_type(local);
        let family = self.family_of(ty)?;
        let other = self.value_range(other, family);
        let at = other.as_point()?;
        // A float may be a NaN, which no comparison is true of, until a range
        // is known.
        let ordered = family != Family::Float || self.local_range(local, family).known;
        if !ordered && truth == (op == "!=") {
            return None;
        }
        let op = if truth { op } else { negated(op) };
        let mut range = compared_to(op, at)?;
        range.typed = true;
        Some(Fact::within(local, family, range.normal(family)))
    }

    // What a pattern proves.

    /// What `subject` matching `pattern`, or not, proves of the local it is.
    pub(super) fn pattern_facts(
        &mut self,
        subject: &'a Node,
        pattern: &'a Node,
        truth: bool,
    ) -> Vec<Fact> {
        match self.narrowable(subject) {
            Some(local) => self.match_facts(local, pattern, truth),
            None => Vec::new(),
        }
    }

    pub(super) fn match_facts(
        &mut self,
        local: LocalId,
        pattern: &'a Node,
        truth: bool,
    ) -> Vec<Fact> {
        let tested = self.body.tested.get(&pattern.head.id).copied();
        let subtype = tested.filter(|x| x.tests).map(|x| x.subtype);
        let holds = match &pattern.kind {
            NodeKind::AsPattern(x) => return self.match_facts(local, &x.pattern, truth),
            NodeKind::OrPattern(x) => {
                let mut facts = Vec::new();
                if !truth {
                    for alternative in &x.alternatives {
                        let more = self.match_facts(local, alternative, false);
                        facts = self.merged(facts, more);
                    }
                }
                return facts;
            }
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::StringLit(_) => {
                let fact = self.compared_fact(Some(local), pattern, "==", truth);
                return fact.into_iter().collect();
            }
            NodeKind::EnumPattern(_) => {
                return match subtype {
                    Some(ty) => self.subtype_facts(local, ty, truth),
                    None => Vec::new(),
                };
            }
            NodeKind::ListPattern(x) => {
                let takes = x.heads.len() + x.tails.len() > 0;
                if let Some(ty) = subtype {
                    return self.shape_facts(local, ty, truth, takes);
                }
                if takes {
                    truth
                } else {
                    x.tail_spread.is_none() && !truth
                }
            }
            NodeKind::MapPattern(x) => {
                let takes = !x.entries.is_empty();
                if let Some(ty) = subtype {
                    return self.shape_facts(local, ty, truth, takes);
                }
                truth && takes
            }
            NodeKind::StructPattern(_) => {
                return match subtype {
                    Some(ty) => self.shape_facts(local, ty, truth, false),
                    None => Vec::new(),
                };
            }
            NodeKind::Binary(x) => match &x.left.kind {
                NodeKind::StringLit(prefix) => truth && x.op.0 == "+" && !prefix.value.is_empty(),
                _ => false,
            },
            _ => false,
        };
        if holds {
            return self.holds_fact(local);
        }
        Vec::new()
    }

    /// A subtype's name over a list, a map or a struct.
    fn shape_facts(&mut self, local: LocalId, ty: TypeId, truth: bool, takes: bool) -> Vec<Fact> {
        if !truth {
            return Vec::new();
        }
        let facts = self.subtype_facts(local, ty, true);
        if !takes {
            return facts;
        }
        let holds = self.holds_fact(local);
        self.merged(facts, holds)
    }

    fn subtype_facts(&mut self, local: LocalId, ty: TypeId, truth: bool) -> Vec<Fact> {
        if truth {
            return vec![Fact::is(local, ty)];
        }
        let Some(family) = self.family_of(Some(ty)) else {
            return Vec::new();
        };
        let known = family != Family::Float || self.local_range(local, family).known;
        if !known || !self.is_provable(ty, family) {
            return Vec::new();
        }
        let (range, exact) = self.type_range(Some(ty), family);
        let outside = range.outside(family).filter(|_| exact);
        let facts = outside.map(|x| Fact::within(local, family, x));
        facts.into_iter().collect()
    }

    // Working facts in.

    /// `ty` as `is` too, when they are subtypes of one type.
    fn meet_subtype(&mut self, ty: Ty, is: Ty) -> Ty {
        let (ty, is) = (self.resolved(ty?), is?);
        if self.base(ty) != self.base(is) {
            return None;
        }
        Some(self.program().intersection(&[ty, is]))
    }

    /// Makes each fact so for the rest of the scope around it.
    pub(super) fn narrow(&mut self, facts: &[Fact]) {
        for fact in facts {
            let Some(ty) = self.local_type(fact.local) else {
                continue;
            };
            let (ty, proof) = self.with_fact(ty, fact);
            if ty.is_some() || proof.is_some() {
                self.body.narrowed.push(Narrowed {
                    local: fact.local,
                    ty,
                    proof,
                });
            }
        }
    }

    /// The type and the proof that `fact` gives a local of `ty`, where it
    /// says more.
    fn with_fact(&mut self, ty: TypeId, fact: &Fact) -> (Ty, Option<Proof>) {
        let mut ty = self.resolved(ty);
        let mut new = None;
        if let Some(met) = self.meet_subtype(Some(ty), fact.is) {
            if met != ty {
                (new, ty) = (Some(met), met);
            }
        }
        if fact.holds {
            if let Some(holds) = self.non_empty(ty) {
                return (Some(holds), None);
            }
            let proof = self.may_be_empty(Some(ty)).then_some(Proof::Holds);
            return (new, proof);
        }
        let Some(family) = self.family_of(Some(ty)) else {
            return (new, None);
        };
        let mut said = match &fact.range {
            Some((of, _)) if *of != family => return (new, None),
            Some((_, range)) => range.clone(),
            None => Range::default(),
        };
        if new.is_some() {
            let stated = self.type_range(fact.is, family).0;
            said = stated.meet(&said, family);
        }
        if !said.known {
            return (new, None);
        }
        let own = self.local_range(fact.local, family);
        let mut range = own.meet(&said, family);
        let mut of_type = range.clone();
        if own.known && !own.typed {
            of_type = self.type_range(Some(ty), family).0.meet(&said, family);
            range.typed = false;
        }
        let proved = self.type_in(family, &of_type, ty);
        if proved != ty {
            new = Some(proved);
        }
        (new, Some(Proof::In(family, range)))
    }

    /// Makes facts about a value so for a new local that holds it.
    pub(super) fn bind_facts(&mut self, local: LocalId, facts: &[Fact]) {
        for fact in facts {
            let Some(ty) = self.declared.program.locals[local].ty else {
                return;
            };
            let fact = Fact {
                local,
                ..fact.clone()
            };
            let (ty, proof) = self.with_fact(ty, &fact);
            if ty.is_some() {
                self.program().locals[local].ty = ty;
            }
            if let Some(proof) = proof {
                self.prove(local, proof);
            }
        }
    }

    // After a statement.

    /// Makes what follows `stmt` know what `stmt` proves by letting it
    /// follow.
    pub(super) fn narrow_after(&mut self, stmt: &'a Node) {
        let stmt = match &stmt.kind {
            NodeKind::ExprStmt(x) => &x.expr,
            _ => stmt,
        };
        let facts = match &ungrouped(stmt).kind {
            NodeKind::Assertion(x) => match &x.expr {
                Some(expr) => self.condition_facts(expr, !x.refute),
                None => return,
            },
            NodeKind::PatternBinding(x) => self.pattern_facts(&x.value, &x.pattern, true),
            NodeKind::PatternDestructure(x) => self.pattern_facts(&x.value, &x.pattern, true),
            NodeKind::If(x) => self.facts_after_if(x),
            _ => return,
        };
        self.narrow(&facts);
    }

    fn facts_after_if(&mut self, x: &'a If) -> Vec<Fact> {
        if let Some(NodeKind::Block(otherwise)) = x.otherwise.as_deref().map(|x| &x.kind) {
            if self.block_leaves(&x.then.kind) {
                return self.if_facts(x, x.cond.as_deref(), false);
            }
            if self.block_leaves(otherwise) {
                return self.if_facts(x, x.cond.as_deref(), true);
            }
            return Vec::new();
        }
        let mut facts = Vec::new();
        let mut link = Some(x);
        while let Some(x) = link {
            if !self.block_leaves(&x.then.kind) {
                return Vec::new();
            }
            facts = self.facts_where(facts, |c| c.if_facts(x, x.cond.as_deref(), false));
            link = match x.otherwise.as_deref().map(|x| &x.kind) {
                None => None,
                Some(NodeKind::If(next)) => Some(next),
                Some(_) => return Vec::new(),
            };
        }
        facts
    }

    /// What an `if`'s condition proves in a branch.
    pub(super) fn if_facts(&mut self, x: &'a If, cond: Option<&'a Node>, truth: bool) -> Vec<Fact> {
        match (cond, &x.cond_pattern) {
            (None, _) => Vec::new(),
            (Some(cond), Some(pattern)) => self.pattern_facts(cond, pattern, truth),
            (Some(cond), None) => self.condition_facts(cond, truth),
        }
    }

    fn block_leaves(&self, block: &nomi_syntax::ast::Block) -> bool {
        tail(block).is_some_and(|x| self.nothing_left(self.type_at(x)))
    }
}
