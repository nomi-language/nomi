//! Blocks and statements.

use nomi_syntax::ast::{
    Assertion, Binding, Block, Node, NodeKind, PatternBinding, Syntax, TestDecl,
};
use nomi_syntax::token::Pos;

use crate::declare::annotation::Bare;
use crate::diagnostic::Problem;
use crate::infer::Mode;
use crate::known::Item;
use crate::program::{LocalKind, Shape};
use crate::types::TypeKind;

use super::flow::is_statement;
use super::syntax::starts_at;
use super::{Boundary, Checker, Exit, Ty};

/// The expression in any parentheses.
pub(super) fn ungrouped(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::GroupedExpr(x) => ungrouped(&x.expr),
        _ => node,
    }
}

/// Whether a block ends in `dbg`, whose value the block of a function that
/// returns nothing leaves out.
pub(super) fn ends_in_dbg(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Dbg(x) => x.expr.is_some(),
        NodeKind::Binary(x) if x.op.0 == "|>" => {
            matches!(&ungrouped(&x.right).kind, NodeKind::Dbg(x) if x.expr.is_none())
        }
        _ => false,
    }
}

/// The last statement's expression.
pub(super) fn tail(block: &Block) -> Option<&Node> {
    match &block.stmts.last()?.kind {
        NodeKind::ExprStmt(x) => Some(&x.expr),
        _ => block.stmts.last(),
    }
}

/// What a block's value is: its last expression, or the node itself.
pub(super) fn value_of(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::Block(x) => tail(x).unwrap_or(node),
        _ => node,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Checks a block in a scope of its own. Its type is its last
    /// statement's.
    pub(super) fn block(&mut self, block: &'a Syntax<Block>, want: Ty) -> Ty {
        self.in_scope(Some(block.head.id), |c| c.statements(&block.kind, want))
    }

    /// A function's body, whose last expression is what it returns.
    pub(super) fn returning_block(&mut self, block: &'a Syntax<Block>) -> Ty {
        let want = self.body.ret;
        let no_value = want.is_some_and(|x| self.is_unit(x));
        if no_value && tail(&block.kind).is_some_and(ends_in_dbg) {
            return self.in_scope(Some(block.head.id), |c| {
                let last = block.kind.stmts.len() - 1;
                c.leading(&block.kind.stmts[..last]);
                if let Some(tail) = tail(&block.kind) {
                    c.expr(tail);
                }
                Some(c.unit())
            });
        }
        self.block(block, want)
    }

    pub(super) fn statements(&mut self, block: &'a Block, want: Ty) -> Ty {
        let Some((last, rest)) = block.stmts.split_last() else {
            return Some(self.unit());
        };
        self.leading(rest);
        let ty = match (&last.kind, want) {
            (NodeKind::ExprStmt(x), Some(want)) => {
                let ty = self.expr_as(&x.expr, want);
                self.record(last, ty);
                ty
            }
            (_, Some(_)) => self.statement(last),
            _ => self.expr(last),
        };
        if ty.is_some() && self.leaves(last) {
            return self.never();
        }
        ty
    }

    /// The statements before a block's last.
    fn leading(&mut self, stmts: &'a [Node]) {
        for stmt in stmts {
            let ty = self.statement(stmt);
            self.not_ignored(stmt, ty);
            self.narrow_after(stmt);
        }
    }

    /// A statement whose value nothing takes.
    fn statement(&mut self, stmt: &'a Node) -> Ty {
        let expected = self.body.expected.take();
        let statement_if = self.body.statement_if.take();
        if let NodeKind::ExprStmt(x) = &stmt.kind {
            let inner = ungrouped(&x.expr);
            if matches!(inner.kind, NodeKind::If(_)) {
                self.body.statement_if = Some(inner.head.id);
            }
        }
        let ty = self.expr(stmt);
        self.body.expected = expected;
        self.body.statement_if = statement_if;
        ty
    }

    /// Reports a value that a statement in the middle of a block drops.
    fn not_ignored(&mut self, stmt: &'a Node, ty: Ty) {
        let (NodeKind::ExprStmt(x), Some(ty)) = (&stmt.kind, ty) else {
            return;
        };
        if self.is_unit(ty) || self.is_never(ty) || is_statement(&x.expr) || self.is_refused(ty) {
            return;
        }
        let ty = self.resolved(ty);
        let pos = match stmt.head.pos.col {
            0 => starts_at(&x.expr),
            _ => stmt.head.pos,
        };
        self.problem(pos, Problem::Ignored { ty });
    }

    pub(super) fn binding(&mut self, node: &'a Node, x: &'a Binding) -> Ty {
        let declared = match &x.type_annotation {
            Some(written) => {
                let env = self.body.env.clone();
                let Some(ty) = self.declared.resolve(&env, written, Bare::Filled) else {
                    self.expr(&x.value);
                    self.define(&x.name, node.head.pos, LocalKind::Binding, None);
                    return Some(self.unit());
                };
                Some(ty)
            }
            None => None,
        };
        let ty = match declared {
            Some(declared) => {
                if let Some(ty) = self.expr_as(&x.value, declared) {
                    self.must_fit("type mismatch", &x.value, declared, ty);
                }
                Some(declared)
            }
            None => self.expr(&x.value),
        };
        let local = self.define(&x.name, node.head.pos, LocalKind::Binding, ty);
        self.bind_function(local, &x.value);
        if declared.is_none() {
            self.bind_range(local, ty, &x.value);
        }
        Some(self.unit())
    }

    pub(super) fn pattern_binding(&mut self, x: &'a PatternBinding) -> Ty {
        let ty = self.expr(&x.value);
        if let Some(otherwise) = &x.otherwise {
            let payload = ty.and_then(|ty| self.fallback(&x.pattern, ty));
            let mut above = Vec::new();
            self.in_scope(None, |c| {
                c.pattern(&x.pattern, ty);
                above = c.pattern_facts(&x.value, &x.pattern, false);
            });
            if let Some(block) = &otherwise.kind.block {
                self.in_scope(None, |c| {
                    c.narrow(&above);
                    c.block(block, payload);
                });
            }
            for arm in &otherwise.kind.arms {
                self.arm(&arm.kind, Some(&x.value), ty, payload, &mut above);
            }
        }
        self.pattern(&x.pattern, ty);
        Some(self.unit())
    }

    pub(super) fn defer(&mut self, pos: Pos, call: &'a Node) -> Ty {
        if !matches!(call.kind, NodeKind::Call(_)) {
            self.problem(pos, Problem::DeferWithoutCall);
        }
        let ty = self.expr(call);
        if let (NodeKind::Call(_), Some(ty)) = (&call.kind, ty) {
            let ty = self.resolved(ty);
            if !self.is_unit(ty) && !self.is_never(ty) && !self.is_refused(ty) && !self.open(ty) {
                self.problem(pos, Problem::DeferredValue { ty });
            }
        }
        Some(self.unit())
    }

    /// `concurrent scope … end`, whose name is the scope tasks start in.
    pub(super) fn concurrent(
        &mut self,
        scope: Option<&'a Syntax<nomi_syntax::ast::Ident>>,
        body: &'a Syntax<Block>,
    ) -> Ty {
        self.in_scope(None, |c| {
            if let Some(name) = scope {
                let ty = c.std(Item::ConcurrentScope, &[]);
                c.define(&name.kind.name, name.head.pos, LocalKind::Binding, ty);
                if let Some(ty) = ty {
                    c.body.values.set(name.head.id, ty);
                }
            }
            let ty = c.block(body, None);
            ty.or_else(|| Some(c.unit()))
        })
    }

    pub(super) fn assertion(&mut self, pos: Pos, x: &'a Assertion) -> Ty {
        let ty = self.expr(x.expr.as_deref()?);
        self.asserted(pos, x, ty)
    }

    /// What an assertion written at `pos` about a value of `ty` gives.
    pub(super) fn asserted(&mut self, pos: Pos, x: &Assertion, ty: Ty) -> Ty {
        let what = if x.refute { "`refute`" } else { "`assert`" };
        self.assertable(pos, what, ty)
    }

    /// What an assertion about a value of `ty` gives.
    pub(super) fn assertable(&mut self, pos: Pos, what: &'static str, ty: Ty) -> Ty {
        let Some(ty) = ty else {
            return Some(self.unit());
        };
        if self.is(Some(ty), Item::Bool) {
            return self.std(Item::Bool, &[]);
        }
        let known = [Item::Result, Item::Option];
        if known.into_iter().any(|x| self.is(Some(ty), x)) {
            return Some(ty);
        }
        let assertable = self.known(Item::Assertable);
        if assertable.is_some_and(|x| self.implements(ty, x)) {
            return Some(ty);
        }
        if !self.is_refused(ty) {
            let ty = self.resolved(ty);
            self.problem(pos, Problem::NotAssertable { what, ty });
        }
        Some(self.unit())
    }

    /// Whether `ty` implements `interface`.
    pub(super) fn implements(&mut self, ty: super::TypeId, interface: super::DeclId) -> bool {
        let ty = self.resolved(ty);
        let infer = &mut self.body.infer;
        infer.implements(self.declared.program, ty, interface, &mut Vec::new())
    }

    pub(super) fn returned(&mut self, pos: Pos, value: Option<&'a Node>) -> Ty {
        let ty = match value {
            Some(value) => {
                let ty = match self.body.ret {
                    Some(ret) => self.expr_as(value, ret),
                    None => self.expr(value),
                };
                if let (Some(want), Some(have)) = (self.body.ret, ty) {
                    // What a lambda returns may be of a type parameter that
                    // the call around it has yet to solve.
                    let filled = self.opened(want, &mut Vec::new());
                    if !self.fits(filled, have) {
                        self.mismatch("return type mismatch", starts_at(value), want, have);
                    }
                }
                ty
            }
            None => Some(self.unit()),
        };
        if let Some(exits) = &mut self.body.exits {
            exits.push(Exit {
                ty,
                pos,
                is_break: false,
            });
        }
        self.never()
    }

    pub(super) fn broken(&mut self, pos: Pos, value: Option<&'a Node>) -> Ty {
        if let Some(value) = value {
            let ty = self.expr(value);
            if let (Some(want), Some(have)) = (self.body.break_ty, ty) {
                // What the callback returns may be of a type parameter that
                // nothing has solved, which any value will do for.
                if self.foreign(want) || self.unify(Mode::Assign, want, have) {
                    if let Some(exits) = &mut self.body.exits {
                        exits.push(Exit {
                            ty,
                            pos,
                            is_break: true,
                        });
                    }
                } else {
                    self.mismatch("break value type mismatch", pos, want, have);
                }
            }
        }
        self.never()
    }

    /// The type a value taking the place of `pattern`'s payload has.
    fn fallback(&mut self, pattern: &'a Node, ty: super::TypeId) -> Ty {
        let ty = self.base(ty);
        let (variant, payload) = match &pattern.kind {
            NodeKind::EnumPattern(x) if x.payload.is_some() || !x.binding.is_empty() => (
                self.pattern_variant(&x.variant, Some(ty))?,
                x.payload.as_deref(),
            ),
            NodeKind::StructPattern(x) => {
                let head = x.type_name.as_deref()?;
                let variant = self.pattern_variant(head, Some(ty))?;
                let all = x.fields.iter().filter_map(|x| x.pattern.as_deref());
                let mut all = all;
                if !all.all(|x| self.always_matches(x)) {
                    return None;
                }
                (variant, None)
            }
            _ => return None,
        };
        if payload.is_some_and(|x| !self.always_matches(x)) {
            return None;
        }
        self.payload_of(variant, ty)
    }

    /// Whether every value matches `pattern`, as far as its shape says.
    fn always_matches(&self, pattern: &Node) -> bool {
        match &pattern.kind {
            NodeKind::WildcardPattern(_) | NodeKind::IdentPattern(_) => true,
            NodeKind::AsPattern(x) => self.always_matches(&x.pattern),
            NodeKind::TuplePattern(x) => x.patterns.iter().all(|x| self.always_matches(x)),
            NodeKind::StructPattern(x) => {
                let fields = x.fields.iter();
                let mut fields = fields.filter_map(|x| x.pattern.as_deref());
                fields.all(|x| self.always_matches(x))
            }
            _ => false,
        }
    }

    // Tests.

    /// A test or a group. `context` is what the group's `setup` gives.
    pub(super) fn test(&mut self, x: &'a TestDecl, context: super::TypeId) {
        let boundary = std::mem::replace(&mut self.body.boundary, Boundary::Test);
        self.in_scope(None, |c| {
            if !x.group {
                if let Some(pattern) = &x.context_pattern {
                    c.pattern(pattern, Some(context));
                }
                if let Some(body) = &x.body {
                    c.block(body, None);
                }
                return;
            }
            match &x.subtests {
                Some(rows) => {
                    let (rows, of) = (c.expr(&rows.kind.rows), &rows.kind);
                    c.rows(rows, of.pattern.as_deref(), of.name.as_deref(), |c| {
                        c.group(x)
                    });
                }
                None => c.group(x),
            }
        });
        self.body.boundary = boundary;
    }

    /// What a group gives its tests, and the tests.
    fn group(&mut self, x: &'a TestDecl) {
        if let Some(clock) = &x.clock {
            match self.std(Item::Clock, &[]) {
                Some(ty) => self.expr_as(clock, ty),
                None => self.expr(clock),
            };
        }
        if let Some(boot) = &x.boot {
            self.test_boot(boot);
        }
        let mut context = self.unit();
        if let Some(setup) = &x.setup {
            let exits = self.body.exits.replace(Vec::new());
            let ty = self.expr(setup);
            let left = std::mem::replace(&mut self.body.exits, exits).unwrap_or_default();
            if let Some(ty) = self.result_of(ty, left) {
                context = ty;
            }
        }
        for stmt in x.body.iter().flat_map(|x| &x.kind.stmts) {
            if let NodeKind::TestDecl(child) = &stmt.kind {
                self.test(child, context);
            }
        }
    }

    /// `boot` of a group: a value of the program's app, or a function that
    /// makes it from a `Startup`.
    fn test_boot(&mut self, boot: &'a Node) {
        let startup = self.std(Item::Startup, &[]);
        match (&boot.kind, startup) {
            (NodeKind::Lambda(x), Some(startup)) if !x.params.is_empty() => {
                let hole = self.hole();
                let want = self.program().types.func(&[startup], hole);
                self.expr_as(boot, want);
            }
            _ => {
                self.expr(boot);
            }
        }
    }

    /// The type of `ty` when it is a struct or an interface's `self`.
    pub(super) fn shape_of(&mut self, ty: super::TypeId) -> Option<Shape> {
        let (decl, _) = self.named(ty)?;
        Some(self.program().type_decl(decl)?.shape.clone())
    }

    pub(super) fn func_of(&mut self, ty: Ty) -> Option<crate::types::FuncType> {
        let ty = self.resolved(ty?);
        match self.kind(ty) {
            TypeKind::Func(f) => Some(f.clone()),
            _ => None,
        }
    }
}
