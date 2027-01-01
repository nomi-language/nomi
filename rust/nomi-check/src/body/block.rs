//! Blocks and statements.

use nomi_syntax::ast::{
    Assertion, Binding, Block, Node, NodeId, NodeKind, PatternBinding, Span, Syntax, TestDecl,
};
use nomi_syntax::token::Pos;

use crate::coverage::Coverage;
use crate::declare::annotation::Bare;
use crate::diagnostic::{Matched, Problem, Undecided};
use crate::elaborate::{Assertion as Asserted, Step};
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::misshapen::Misshapen;
use crate::names::{is_discard, Name};
use crate::program::{LocalKind, Means, Shape};
use crate::rules::tasks::call_of;
use crate::rules::tests::Mistested;
use crate::rules::{entry, At};
use crate::types::TypeKind;

use super::flow::{is_statement, Above};
use super::instead::Compared;
use super::pattern::{last_name, Binds};
use super::syntax::starts_at;
use super::{upto, Boundary, Checker, Exit, Ty};
use crate::source::Extent;

/// What gives the value that `left` passes to the next stage: the stage
/// before that one, or the head of the pipe.
pub(super) fn piped(left: &Node) -> &Node {
    let left = ungrouped(left);
    match &left.kind {
        NodeKind::Binary(x) if x.op.0 == "|>" => &x.right,
        _ => left,
    }
}

/// The expression in any parentheses.
pub(crate) fn ungrouped(node: &Node) -> &Node {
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
        let within = upto(&block.head, block.kind.end);
        self.in_scope(within, Some(block.head.id), |c| {
            c.statements(&block.kind, want)
        })
    }

    /// A function's body, whose last expression is what it returns.
    pub(super) fn returning_block(&mut self, block: &'a Syntax<Block>) -> Ty {
        let want = self.body.ret;
        let no_value = want.is_some_and(|x| self.is_unit(x));
        if no_value && tail(&block.kind).is_some_and(ends_in_dbg) {
            let within = upto(&block.head, block.kind.end);
            return self.in_scope(within, Some(block.head.id), |c| {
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
                let env = self.type_env();
                let Some(ty) = self.declared.resolve(&env, written, Bare::Filled) else {
                    self.expr(&x.value);
                    self.define(&x.name, node.head.pos, LocalKind::Binding, None);
                    return Some(self.unit());
                };
                Some(ty)
            }
            None => None,
        };
        if is_discard(&x.name) {
            self.body.discarded.extend(call_of(&x.value));
        }
        let ty = match declared {
            Some(declared) => {
                if let Some(ty) = self.expr_as(&x.value, declared) {
                    self.must_fit("type mismatch", &x.value, declared, ty);
                }
                Some(declared)
            }
            None => {
                let ty = self.expr(&x.value);
                if let Some(what) = self
                    .gives_nothing(&x.value)
                    .filter(|_| !is_discard(&x.name))
                {
                    let name = self.intern(&x.name);
                    self.problem(node.head.pos, Problem::NamesNothing { name, what });
                    self.define(&x.name, node.head.pos, LocalKind::Binding, None);
                    return Some(self.unit());
                }
                let name = self.intern(&x.name);
                self.decided(node.head.pos, name, ty, &x.value, false);
                ty
            }
        };
        let local = self.define(&x.name, node.head.pos, LocalKind::Binding, ty);
        self.bind_function(local, &x.value);
        if declared.is_none() {
            self.bind_range(local, ty, &x.value);
        }
        Some(self.unit())
    }

    /// Reports a name that a statement bound, by itself or by a pattern,
    /// where a part of its type `ty` is not known. What an error in the
    /// `value` left open follows from that one.
    pub(super) fn decided(&mut self, pos: Pos, name: Name, ty: Ty, value: &Node, by_pattern: bool) {
        let Some(ty) = ty.filter(|&x| self.open(x)) else {
            return;
        };
        self.assume(Some(ty));
        if !self.open(ty) {
            return;
        }
        if is_discard(self.text(name)) || self.has_error_in(value.head.span) {
            return;
        }
        let how = match by_pattern {
            false => Undecided::Value,
            true if self.is_var(ty) => Undecided::Alone,
            true => Undecided::Destructured,
        };
        self.problem(pos, Problem::Undecided { name, how });
    }

    /// [`Checker::decided`], for each name that the pattern of a statement
    /// bound to a part of `value` since `before`.
    pub(super) fn all_decided(&mut self, before: usize, value: &Node) {
        for local in self.bound_since(before) {
            let of = &self.program().locals[local];
            let (pos, name, ty) = (of.pos, of.name, of.ty);
            self.decided(pos, name, ty, value, true);
        }
    }

    /// Which of `todo` and `unreachable` a value is.
    fn gives_nothing(&self, node: &Node) -> Option<&'static str> {
        match &ungrouped(node).kind {
            NodeKind::Todo(_) => Some("todo"),
            NodeKind::Ident(x) if *x.name == *"todo" && self.find("todo").is_none() => Some("todo"),
            NodeKind::Unreachable(_) => Some("unreachable"),
            NodeKind::Binary(x) if x.op.0 == "|>" => self.gives_nothing(&x.right),
            _ => None,
        }
    }

    pub(super) fn pattern_binding(&mut self, node: &Node, x: &'a PatternBinding) -> Ty {
        let pos = node.head.pos;
        let ty = self.expr(&x.value);
        if let Some(otherwise) = &x.otherwise {
            let mut above = Above {
                of_else: true,
                ..Above::default()
            };
            let mut always = None;
            let with = Compared {
                value: Some(&x.value),
                guarded: false,
            };
            self.in_scope(Span::default(), None, |c| {
                always = c.verdict(&x.pattern, ty, Binds::Either(with));
                above.facts = c.pattern_facts(&x.value, &x.pattern, false);
            });
            let at = otherwise.head.pos;
            if always == Some(true) {
                self.problem(at, Problem::Coverage(Coverage::NothingToElse));
            }
            let cover = self.cover(&x.pattern, ty);
            if otherwise.kind.block.is_none() {
                let arms = otherwise.kind.arms.iter();
                let arms = arms.filter(|x| x.kind.guard.is_none());
                let arms = arms.map(|x| self.cover(&x.kind.pattern, ty));
                let covers = [cover.clone()].into_iter().chain(arms).collect();
                self.covered(at, "`else`", &covers, ty);
            }
            if always == Some(false) {
                above.covers.push(cover);
                above.patterns.push(&x.pattern);
            }
            let payload = ty.and_then(|ty| self.fallback(&x.pattern, ty));
            self.note(node.head.id, Step::Fallback(payload));
            if let Some(block) = &otherwise.kind.block {
                let given = self.in_scope(Span::default(), None, |c| {
                    c.narrow(&above.facts);
                    c.block(block, payload)
                });
                let at = match block.kind.stmts.last() {
                    None => block.head.pos.into(),
                    Some(last) => match &last.kind {
                        NodeKind::ExprStmt(x) => Extent::from(&*x.expr),
                        _ => last.head.pos.into(),
                    },
                };
                self.stands_in(at, &x.pattern, payload, given);
            }
            for arm in &otherwise.kind.arms {
                let given = self.arm(arm, Some(&x.value), ty, payload, &mut above);
                self.stands_in(&*arm.kind.body, &x.pattern, payload, given);
            }
        }
        let defined = self.body.defined.len();
        let before = self.program().diagnostics.len();
        let always = self.verdict(&x.pattern, ty, Binds::Destructures);
        if x.otherwise.is_some() {
            // What is wrong with it was said above.
            self.program().diagnostics.truncate(before);
        } else if let (Some(false), Some(ty)) = (always, ty) {
            let ty = self.resolved(ty);
            let help = self.instead_of_failing(&x.pattern, &x.value, ty);
            let problem = Problem::Coverage(Coverage::MayFail { ty });
            self.problem_helped(pos, problem, help, None);
        }
        self.all_decided(defined, &x.value);
        Some(self.unit())
    }

    /// Checks what a path through the `else` of a binding of `pattern` gives,
    /// which stands in for its `payload`.
    fn stands_in(&mut self, at: impl Into<Extent>, pattern: &'a Node, payload: Ty, given: Ty) {
        let Some(given) = given.filter(|&x| !self.is_never(x)) else {
            return;
        };
        let head = match &pattern.kind {
            NodeKind::EnumPattern(x) => Some(&*x.variant),
            NodeKind::StructPattern(x) => x.type_name.as_deref(),
            _ => None,
        };
        match (payload, head) {
            (Some(want), Some(head)) => {
                if !self.unify(Mode::Assign, want, given) {
                    let variant = self.intern(last_name(head));
                    self.mismatch(Misfit::Fallback(variant), at.into(), want, given);
                }
            }
            _ => self.problem(at.into().start, Problem::NoFallback),
        }
    }

    pub(super) fn defer(&mut self, pos: Pos, x: &'a nomi_syntax::ast::Defer) -> Ty {
        let call = &*x.call;
        if x.on_error {
            self.fails(pos);
        }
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

    /// Reports a `defer on error` at `pos` in a function that cannot fail.
    fn fails(&mut self, pos: Pos) {
        let within = matches!(self.body.boundary, Boundary::Function(_));
        if !within || self.body.unwinds.is_some() {
            return;
        }
        let (Some(function), Some(ty)) = (self.body.function, self.body.ret) else {
            return;
        };
        let ty = self.resolved(ty);
        let is_param = matches!(self.kind(ty), TypeKind::Param(_));
        if !is_param && !self.is_refused(ty) && self.held(ty).is_none() {
            let function = self.name_of(function);
            self.problem(pos, Problem::DeferCannotFail { function, ty });
        }
    }

    /// `concurrent scope … end`, whose name is the scope tasks start in.
    pub(super) fn concurrent(
        &mut self,
        pos: Pos,
        scope: Option<&'a Syntax<nomi_syntax::ast::Ident>>,
        body: &'a Syntax<Block>,
    ) -> Ty {
        if scope.is_none() {
            let at = pos.right("concurrent".len());
            let title = "Name the block's scope `scope`".to_string();
            let edit = (at, at, " scope".to_string());
            self.misshapen_fix(pos, Misshapen::ScopeNotNamed, title, edit);
        }
        let within = upto(&body.head, body.kind.end);
        self.in_scope(within, None, |c| {
            if let Some(name) = scope {
                let ty = c.std(Item::ConcurrentScope, &[]);
                c.define(&name.kind.name, name.head.pos, LocalKind::Binding, ty);
                if let Some(ty) = ty {
                    c.body.values.set(name.head.id, ty);
                }
            }
            c.block(body, None)
        })
    }

    pub(super) fn assertion(&mut self, node: &Node, x: &'a Assertion) -> Ty {
        let pos = node.head.pos;
        let keyword = asserting(x);
        let Some(subject) = x.expr.as_deref() else {
            self.misshapen(pos, Misshapen::AssertsNothing { keyword });
            return None;
        };
        let ty = self.expr(subject);
        self.note_assertion(node.head.id, ty);
        let what = if x.refute { "`refute`" } else { "`assert`" };
        let gives = self.assertable(pos, what, ty);
        self.asserts(pos, keyword);
        gives
    }

    /// Notes that `at` asserts something of a value of `ty`.
    pub(super) fn note_assertion(&mut self, at: NodeId, ty: Ty) {
        if let (Some(ty), Some(within)) = (ty, self.within()) {
            self.note(at, Step::Assertion(Asserted { ty, within }));
        }
    }

    /// What an assertion about a value of `ty` gives.
    pub(super) fn assertable(&mut self, at: impl Into<Extent>, what: &'static str, ty: Ty) -> Ty {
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
            self.problem(at, Problem::NotAssertable { what, ty });
        }
        Some(self.unit())
    }

    /// Whether `ty` implements `interface`.
    pub(super) fn implements(&mut self, ty: super::TypeId, interface: super::DeclId) -> bool {
        let ty = self.resolved(ty);
        let infer = &mut self.body.infer;
        infer.implements(&mut self.declared.program, ty, interface, &mut Vec::new())
    }

    pub(super) fn returned(&mut self, pos: Pos, value: Option<&'a Node>) -> Ty {
        if self.cannot_leave(pos, "return") {
            if let Some(value) = value {
                self.expr(value);
            }
            return self.never();
        }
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
                        self.mismatch("return type mismatch", value, want, have);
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

    pub(super) fn continued(&mut self, pos: Pos, value: Option<&'a Node>) -> Ty {
        let cannot = self.cannot_leave(pos, "continue");
        if let Some(value) = value {
            self.expr(value);
            if !cannot {
                self.misshapen(pos, Misshapen::ContinueValue);
            }
        }
        self.never()
    }

    pub(super) fn broken(&mut self, pos: Pos, value: Option<&'a Node>) -> Ty {
        if self.cannot_leave(pos, "break") {
            if let Some(value) = value {
                self.expr(value);
            }
            return self.never();
        }
        if let Some(value) = value {
            let ty = self.expr(value);
            if self.body.no_state && self.body.break_ty.is_some() {
                self.without_state(value, ty, false);
            } else if let (Some(want), Some(have)) = (self.body.break_ty, ty) {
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

    /// Reports a value of `ty` at `node`, which an `Iter.loop` without a
    /// state would end with, or go on with.
    pub(super) fn without_state(&mut self, node: &'a Node, ty: Ty, ends: bool) -> bool {
        let Some(ty) = ty.map(|x| self.resolved(x)) else {
            return true;
        };
        let nothing = self.is_unit(ty) || self.is_never(ty) || self.is_refused(ty);
        if !nothing && !self.open(ty) {
            self.problem(node, Problem::LoopWithoutState { ends, ty });
            return false;
        }
        true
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
                (variant, Some(pattern))
            }
            _ => return None,
        };
        let held = self.payload_of(variant, ty)?;
        let always = payload.is_none_or(|x| self.always(x, Some(held)));
        always.then_some(held)
    }

    // Tests.

    /// A test or a group. `context` is what the group's `setup` gives.
    pub(super) fn test(&mut self, at: NodeId, x: &'a TestDecl, context: super::TypeId) {
        let own = match x.group {
            true => Boundary::Setup(at),
            false => Boundary::Test(at),
        };
        let boundary = std::mem::replace(&mut self.body.boundary, own);
        let body = x.body.as_ref();
        let within = body.map_or(Span::default(), |x| upto(&x.head, x.kind.end));
        self.in_scope(within, None, |c| {
            if !x.group {
                if let Some(pattern) = &x.context_pattern {
                    c.must_match(pattern, Some(context), Matched::Context);
                }
                if let Some(body) = &x.body {
                    c.block(body, None);
                }
                return;
            }
            match &x.subtests {
                Some(rows) => {
                    let (rows_at, of) = (rows.head.id, &rows.kind);
                    let rows = c.expr(&of.rows);
                    let rows = rows.and_then(|x| c.row_of(rows_at, Some(&of.rows), x));
                    c.rows(
                        within,
                        rows,
                        of.pattern.as_deref(),
                        of.name.as_deref(),
                        true,
                        |c| c.group(x),
                    );
                }
                None => c.group(x),
            }
        });
        self.body.boundary = boundary;
    }

    /// What a group gives its tests, and the tests.
    fn group(&mut self, x: &'a TestDecl) {
        if let Some(clock) = &x.clock {
            self.clock(clock, x.clock_pos);
        }
        if let Some(boot) = &x.boot {
            self.test_boot(boot, x.boot_pos);
        }
        let mut context = self.unit();
        if let Some(setup) = &x.setup {
            let exits = self.body.exits.replace(Vec::new());
            let ty = self.expr(setup);
            let left = std::mem::replace(&mut self.body.exits, exits).unwrap_or_default();
            if let Some(ty) = self.result_of(setup.head.pos, ty, left) {
                context = ty;
            }
        }
        for stmt in x.body.iter().flat_map(|x| &x.kind.stmts) {
            if let NodeKind::TestDecl(child) = &stmt.kind {
                self.test(stmt.head.id, child, context);
            }
        }
    }

    /// `clock` of a group, which is one that the file names.
    fn clock(&mut self, clock: &'a Node, pos: Pos) {
        let scope = self.body.env.scope;
        let program = self.program();
        let seen = program
            .find_type(scope, None, "Clock")
            .or_else(|| program.find_type(scope, Some("testing"), "Clock"));
        let Some(ty) = seen.and(self.std(Item::Clock, &[])) else {
            return self.problem(pos, Problem::Mistested(Mistested::NoClock));
        };
        if let Some(have) = self.expr_as(clock, ty) {
            if !self.attempt(Mode::Same, ty, have) {
                let ty = self.resolved(have);
                let at = Pos::new(clock.head.pos.line, pos.col);
                self.problem(at, Problem::Mistested(Mistested::NotAClock { ty }));
            }
        }
    }

    /// `boot` of a group: a call of an entry's.
    fn test_boot(&mut self, boot: &'a Node, pos: Pos) {
        let NodeKind::Call(call) = &boot.kind else {
            self.problem(pos, Problem::GroupBoot { called: None });
            self.expr(boot);
            return;
        };
        self.expr(boot);
        let named = At::node(&call.func);
        let used = named.name_pos().map(|x| (self.file(), x));
        let done = &self.declared.program.uses;
        let used = used.and_then(|x| self.body.uses.get(x.1).or(done.get(&x)));
        let decl = used.and_then(|x| match x.means {
            Means::Decl(decl) => Some(decl),
            _ => None,
        });
        let is = decl.is_some_and(|decl| {
            let program = &self.declared.program;
            let tree = &self.declared.sources[program.decls[decl].file].tree;
            entry::is_entry_boot(program, tree, decl)
        });
        if !is {
            let called = Some(named.name_text().into());
            self.problem(pos, Problem::GroupBoot { called });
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

/// The word the assertion `x` begins with.
pub(crate) fn asserting(x: &Assertion) -> &'static str {
    match x.refute {
        true => "refute",
        false => "assert",
    }
}
