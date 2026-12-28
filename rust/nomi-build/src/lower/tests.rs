//! Tests: a `test`'s body, what its groups run before it, its assertions and
//! its `subtests`.
//!
//! A test answers nothing, so its statements are lowered for what they do
//! alone, and an `if` or a `case` among them has no slot. An assertion
//! records the values its operands had, each just before or after what uses
//! them, for the report of one that fails.

use std::collections::HashMap;
use std::rc::Rc;

use nomi_image::*;

use super::exits::{self, Node};
use super::flow::Sig;
use super::{Builder, Scope, Val};
use crate::body::{
    self, Arg, AssertMatch, Assertion, Before, Bind, Block, Body, Defined, Expr, ExprKind, Form,
    Keyword, Otherwise, Setup, Stmt,
};
use crate::input::{gap, Point, Result, Ty, Type};

/// The values of the operands of the assertion being lowered.
#[derive(Clone, Default)]
pub(super) struct Watch {
    pub on: bool,
    /// By the operand's address in the body.
    values: HashMap<usize, Temp>,
    /// Where a value was copied to.
    moved: HashMap<Temp, Temp>,
}

/// A pipe whose every stage's value is kept.
#[derive(Default)]
pub(super) struct Spine {
    pub parts: Vec<usize>,
    pub values: Vec<Temp>,
}

/// What a group's setup answers with when a `return` in it does.
#[derive(Clone, Copy)]
pub(super) struct Answer {
    exit: BlockId,
    slot: Option<Temp>,
    ty: Ty,
    /// The scopes that are open around it.
    depth: usize,
}

fn address(e: &Expr) -> usize {
    std::ptr::from_ref(e) as usize
}

impl Builder<'_> {
    // --- the operands of an assertion --------------------------------------

    /// Notes what the operand `e` left.
    pub(super) fn saw(&mut self, e: &Expr, v: Val) {
        let watch = &mut self.frame().watch;
        if watch.on && e.shown.is_some() {
            watch.values.insert(address(e), v.t);
        }
    }

    pub(super) fn moved(&mut self, from: Temp, to: Temp) {
        let watch = &mut self.frame().watch;
        if watch.on {
            watch.moved.insert(from, to);
        }
    }

    pub(super) fn watching(&self) -> bool {
        self.frame_ref().watch.on
    }

    /// Records `t` as what the operand `e` was.
    pub(super) fn record_operand(&mut self, e: &Expr, t: Temp, suppress: bool) {
        let Some(shown) = e.shown.as_ref().filter(|_| self.watching()) else {
            return;
        };
        let pos = match (&e.kind, e.span) {
            (body::ExprKind::Interp(_), Some(s)) => self.span(s.start, s.end),
            (body::ExprKind::Text(_), Some(s)) if s.end.line > s.start.line => {
                self.span(s.start, s.end)
            }
            _ => self.pos(e.pos),
        };
        let text = self.pool.str(&shown.text);
        let (before, after) = match &shown.around {
            Some((before, after)) => (self.pool.str(before), self.pool.str(after)),
            None => (StrId::default(), StrId::default()),
        };
        self.emit(Instr::Record(Record {
            pos,
            val: t,
            kind: RecordKind::Operand,
            text,
            suppress,
            before,
            after,
        }));
    }

    /// Records the arguments of `c`, a call that answers a `result`.
    pub(super) fn record_arguments(&mut self, c: &body::Call, result: Ty) {
        let literals = self.is(result, &Type::Bool);
        let mut order = c.order.clone();
        if c.member {
            order.reverse();
        }
        for i in order {
            let Some(Arg::Value(e)) = c.args.get(i) else {
                continue;
            };
            let Some(shown) = &e.shown else {
                continue;
            };
            let kept = match shown.form {
                Form::Value => true,
                Form::Literal => literals,
                Form::Silent => false,
            };
            let watch = &self.frame_ref().watch;
            let Some(&(mut t)) = watch.values.get(&address(e)).filter(|_| kept) else {
                continue;
            };
            while let Some(&to) = watch.moved.get(&t) {
                t = to;
            }
            self.record_operand(e, t, !literals);
        }
    }

    // --- assertions --------------------------------------------------------

    pub(super) fn assertion(&mut self, a: &Assertion, ty: Ty) -> Result<Val> {
        let outer = std::mem::replace(
            &mut self.frame().watch,
            Watch {
                on: true,
                ..Watch::default()
            },
        );
        let lowered = match a.stages.is_empty() {
            true => self.lower(&a.value).map(|v| (v, Vec::new())),
            false => self.staged(&a.value),
        };
        self.frame().watch = outer;
        let (v, stages) = lowered?;
        for (text, val) in a.stages.iter().zip(stages) {
            let (pos, text) = (self.pos(a.value.pos), self.pool.str(text));
            self.emit(Instr::Record(Record {
                pos,
                val,
                kind: RecordKind::Stage,
                text,
                suppress: false,
                before: StrId::default(),
                after: StrId::default(),
            }));
        }
        let v = self.settled(a.value.pos, v);
        let kind = self.tables.kind(v.ty);
        let own = match &*kind {
            Type::Bool => true,
            Type::Named(id, _) => {
                matches!(&*self.tables.decl(*id).module, "std/option" | "std/results")
            }
            _ => false,
        };
        let dst = match a.keyword {
            Keyword::Check => self.temp(ty, super::Def::Other),
            _ => Temp::NONE,
        };
        let answer = match own {
            true => Temp::NONE,
            false => {
                let of = self.wanted("Assertable", &[], "failure", v.ty)?;
                let decl = self.tables.func(of.func);
                let result = self.tables.substitute(decl.result, &of.args);
                let result = self.tables.plain(result);
                let sym = self.callee(of);
                let out = super::call::Out::direct(sym, false);
                self.emit_call(a.value.pos, out, vec![v.t], result).t
            }
        };
        let assert = Assert {
            pos: self.pos(a.pos),
            dst,
            subj: v.t,
            kw: match a.keyword {
                Keyword::Assert => AssertKeyword::Assert,
                Keyword::Refute => AssertKeyword::Refute,
                Keyword::Check => AssertKeyword::Check,
            },
            text: self.pool.str(&a.text),
            mismatch: false,
            answer,
            binding: self.defined_as(a.defined.as_ref(), v.t),
        };
        self.emit(Instr::Assert(assert));
        Ok(match a.keyword {
            Keyword::Check => Val {
                t: dst,
                ty,
                steady: false,
            },
            _ => v,
        })
    }

    /// How the name an assertion is about was bound.
    fn defined_as(&mut self, d: Option<&Defined>, val: Temp) -> Option<AssertBinding> {
        let d = d?;
        let stages = self.frame().staged.get(&d.local).cloned();
        let stages: Vec<_> = stages
            .into_iter()
            .flatten()
            .map(|(text, val)| AssertStage {
                text: self.pool.str(&text),
                val,
            })
            .collect();
        Some(AssertBinding {
            name: self.pool.str(&d.name),
            expr: self.pool.str(&d.text),
            val,
            stages: match stages.is_empty() {
                true => List::NIL,
                false => List::from(stages),
            },
        })
    }

    /// Lowers a pipe and keeps what each of its stages answered.
    pub(super) fn staged(&mut self, e: &Expr) -> Result<(Val, Vec<Temp>)> {
        let mut parts = Vec::new();
        let mut at = e;
        while let ExprKind::Pipe(stage, ..) = &at.kind {
            let Some(value) = piped(stage) else {
                break;
            };
            parts.push(address(value));
            at = value;
        }
        let spine = Spine {
            parts,
            values: Vec::new(),
        };
        let outer = std::mem::replace(&mut self.frame().spine, spine);
        let v = self.lower(e);
        let spine = std::mem::replace(&mut self.frame().spine, outer);
        let v = self.settled(e.pos, v?);
        let mut values = spine.values;
        values.push(v.t);
        Ok((v, values))
    }

    /// The value a pipe passes on, kept when its stages are.
    pub(super) fn passed(&mut self, e: &Expr, v: Val) -> Val {
        if !self.frame().spine.parts.contains(&address(e)) {
            return v;
        }
        let v = self.settled(e.pos, v);
        self.frame().spine.values.push(v.t);
        v
    }

    /// Binds a name to a pipe an assertion shows the stages of.
    pub(super) fn staged_binding(&mut self, b: &Bind) -> Result<Val> {
        let (pipes, seen) = (self.frame().pipes.len(), self.frame().stages.len());
        let (v, stages) = self.staged(&b.value)?;
        // The assertion of it shows its stages.
        if self.frame().pipes.len() > pipes {
            self.frame().pipes.pop();
        }
        self.frame().stages.truncate(seen);
        if let Some(local) = b.local {
            let stages = b.stages.iter().cloned().zip(stages).collect();
            self.frame().staged.insert(local, stages);
        }
        Ok(v)
    }

    /// `assert pattern = value`
    pub(super) fn assert_match(&mut self, at: Point, m: &AssertMatch) -> Result<()> {
        let v = self.lower(&m.value)?;
        let binding = self.defined_as(m.defined.as_ref(), v.t);
        let failed = self.block(at, "pattern mismatch");
        self.pattern(&m.pattern, v, Some(failed))?;
        let go_on = self.enter(failed);
        let pos = self.pos(at);
        if !m.pattern.always {
            let text = self.pool.str(&m.text);
            self.emit(Instr::Assert(Assert {
                pos,
                dst: Temp::NONE,
                subj: v.t,
                kw: AssertKeyword::Assert,
                text,
                mismatch: true,
                answer: Temp::NONE,
                binding,
            }));
        }
        self.give_back(at, None, Ctl::None);
        self.enter(go_on);
        Ok(())
    }

    // --- subtests ----------------------------------------------------------

    pub(super) fn subtests(&mut self, at: Point, s: &body::Subtests) -> Result<()> {
        let ty = self.plain(s.row);
        let rows = self.lower(&s.rows)?;
        let rows = self.view(s.rows.pos, rows, ty)?;
        let name = match &s.name {
            None => Temp::NONE,
            Some((name, _)) => {
                let text = self.string();
                self.row_function(name.pos, "row_name", s, ty, text, |b| {
                    let v = b.lower(name)?;
                    b.give_back(name.pos, Some(v.t), Ctl::None);
                    Ok(())
                })?
            }
        };
        let unit = self.unit();
        let row = self.row_function(s.body.pos, "row", s, ty, unit, |b| {
            b.frame().test = true;
            b.test_body(&s.body, true)
        })?;
        let row = Subtests {
            pos: self.pos(at),
            rows: rows.t,
            row,
            text: self.pool.str(&s.text),
            name,
            name_line: s.name.as_ref().map_or(0, |(n, _)| n.pos.line as u32),
            name_text: match &s.name {
                Some((_, text)) => self.pool.str(text),
                None => StrId::default(),
            },
        };
        self.emit(Instr::Subtests(row));
        Ok(())
    }

    /// A function of a row, whose pattern takes it apart.
    fn row_function(
        &mut self,
        at: Point,
        label: &'static str,
        s: &body::Subtests,
        ty: Ty,
        returns: Ty,
        inside: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<Temp> {
        self.open(at, label, returns);
        self.frame().inside = at;
        self.frame().within = Some(at);
        let (_, t) = self.param("|row", ty);
        let v = Val {
            t,
            ty,
            steady: true,
        };
        self.pattern(&s.pattern, v, None)?;
        self.frame().scopes.push(Scope {
            root: true,
            ..Scope::default()
        });
        inside(self)?;
        let captures = std::mem::take(&mut self.frame().captures);
        let func = self.close();
        let body = self.pool.func(func);
        let ty = self.tables.ty(Type::Func([ty].into(), returns));
        Ok(self.func_of(at, body, ty, captures, false).t)
    }

    // --- a test ------------------------------------------------------------

    pub(super) fn test(&mut self, body: &Rc<Body>) -> Result<Func> {
        let unit = self.unit();
        self.open(body.block.pos, "test", unit);
        self.frame().test = true;
        self.frame().scopes.push(Scope {
            root: true,
            ..Scope::default()
        });
        let mut context = None;
        self.row(body)?;
        for step in &body.before {
            match step {
                Before::Row(..) => {}
                Before::Setup(setup) => context = Some(self.setup(setup)?),
                Before::Context(pattern) => match context {
                    Some(v) => self.pattern(pattern, v, None)?,
                    None => return gap("a test's pattern with no setup"),
                },
            }
        }
        self.test_body(&body.block, true)?;
        Ok(self.close())
    }

    /// Binds the names of the row of a table `body` is for, if it is for one.
    pub(super) fn row(&mut self, body: &Body) -> Result<()> {
        let Some(Before::Row(pattern, value, ty)) = body.before.first() else {
            return Ok(());
        };
        let v = match ty.map(|t| self.plain(t)) {
            Some(ty) => self.want(value, ty)?,
            None => self.lower(value)?,
        };
        self.pattern(pattern, v, None)
    }

    /// The statements of a function that answers nothing, to its end.
    fn test_body(&mut self, block: &Block, tail: bool) -> Result<()> {
        self.test_stmts(&block.stmts, tail)?;
        let last = block.stmts.last().map(|s| s.pos).filter(|p| !p.made);
        let mut at = last.unwrap_or(block.pos);
        self.close_scope(at);
        // The checker gives the statement a value is the line alone.
        if let Some(body::StmtKind::Expr(e)) = block.stmts.last().map(|s| &s.kind) {
            let kept = matches!(&e.kind, ExprKind::Assert(a) if a.keyword != Keyword::Check);
            at.col *= i32::from(kept || last.is_none());
        }
        self.give_back(at, None, Ctl::None);
        Ok(())
    }

    fn setup(&mut self, s: &Setup) -> Result<Val> {
        if s.returns {
            return self.returning_setup(s);
        }
        let Some((last, rest)) = s.block.stmts.split_last() else {
            return Ok(self.unit_const(s.block.pos));
        };
        for stmt in rest {
            self.test_stmt(stmt, false)?;
        }
        match &last.kind {
            body::StmtKind::Expr(e) => {
                let v = self.lower(e)?;
                self.verdict(e, v);
                Ok(v)
            }
            _ => {
                self.test_stmt(last, false)?;
                Ok(self.unit_const(last.pos))
            }
        }
    }

    fn returning_setup(&mut self, s: &Setup) -> Result<Val> {
        let ty = self.plain(s.ty);
        let at = s.block.pos;
        let exit = self.block(at, "setup-exit");
        let unit = self.is(ty, &Type::Unit);
        let slot = (!unit).then(|| self.slot(at, ty));
        let depth = self.frame().scopes.len();
        let answer = Answer {
            exit,
            slot,
            ty,
            depth,
        };
        self.frame().answer = Some(answer);
        self.test_stmts(&s.block.stmts, true)?;
        self.frame().answer = None;
        self.jump(at, exit);
        self.enter(exit);
        Ok(match slot {
            None => self.unit_const(at),
            Some(t) => Val {
                t,
                ty,
                steady: true,
            },
        })
    }

    /// The value a setup answers, which leaves it.
    fn setup_value(&mut self, at: Point, value: Option<&Expr>, to: Answer) -> Result<()> {
        if let Some(e) = value {
            let v = match to.slot {
                None => self.lower(e)?,
                Some(_) => self.want(e, to.ty)?,
            };
            self.verdict(e, v);
            match to.slot {
                None => self.drop_value(e.pos, v),
                Some(slot) => self.copy_to(e.pos, slot, v.t),
            }
        }
        let open: Vec<Scope> = self.frame().scopes[to.depth..].to_vec();
        for scope in open.into_iter().rev() {
            self.run_defers(at, &scope.defers);
            if let Some(saved) = scope.saved {
                self.restore_scope(at, saved);
            }
        }
        self.jump(at, to.exit);
        let after = self.block(at, "after-setup-value");
        self.enter(after);
        Ok(())
    }

    /// Reports the failure a `check` answered, when it is what the test ends
    /// in.
    fn verdict(&mut self, e: &Expr, v: Val) -> bool {
        let kind = self.tables.kind(v.ty);
        let Type::Named(id, args) = &*kind else {
            return false;
        };
        let decl = self.tables.decl(*id);
        let failure = args.get(1).map(|&t| self.tables.kind(t));
        let failure = match failure.as_deref() {
            Some(Type::Named(id, _)) => self.tables.decl(*id).name.clone(),
            _ => return false,
        };
        if &*decl.module != "std/results" || &*failure != "AssertionFailure" {
            return false;
        }
        let text = e.shown.as_ref().map(|s| s.text.clone());
        let attempt = Try {
            pos: self.pos(e.pos),
            src: v.t,
            text: self.pool.str(&text.unwrap_or_else(|| "".into())),
        };
        self.emit(Instr::Try(attempt));
        true
    }

    /// Lowers statements for what they do. `tail`: the last is what the test
    /// ends in.
    fn test_stmts(&mut self, stmts: &[Stmt], tail: bool) -> Result<()> {
        for (i, s) in stmts.iter().enumerate() {
            self.mark(s.mark, StmtKind::Statement);
            if self.test_leaving(s)? {
                return Ok(());
            }
            self.test_stmt(s, tail && i + 1 == stmts.len())?;
            let ends =
                matches!(&s.kind, body::StmtKind::Expr(e) if matches!(e.kind, ExprKind::Return(_)));
            if ends {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Lowers a statement one of whose operands leaves: what it evaluates
    /// before, and the operand.
    fn test_leaving(&mut self, s: &Stmt) -> Result<bool> {
        let Some((before, region)) = exits::stmt_value(s).and_then(exits::leaving_operand) else {
            return Ok(false);
        };
        let endless = exits::never_ends(Node::Expr(region));
        let whole = matches!(&s.kind, body::StmtKind::Expr(e) if std::ptr::eq(e, region));
        if whole && !endless {
            return Ok(false);
        }
        for e in before {
            let v = self.lower(e)?;
            self.drop_value(e.pos, v);
        }
        if endless {
            self.endless(region)?;
            let after = self.block(region.pos, "after-loop");
            self.enter(after);
        } else {
            self.test_expr(region.pos, region, false)?;
        }
        Ok(true)
    }

    fn test_stmt(&mut self, s: &Stmt, tail: bool) -> Result<()> {
        match &s.kind {
            body::StmtKind::Expr(e) => self.test_expr(s.pos, e, tail),
            _ => self.stmt(s),
        }
    }

    /// `return value` in a test, or in the setup of one.
    pub(super) fn test_return(&mut self, at: Point, value: Option<&Expr>) -> Result<()> {
        if let Some(to) = self.frame().answer {
            return self.setup_value(at, value, to);
        }
        if let Some(value) = value {
            let v = self.lower(value)?;
            if !self.verdict(value, v) {
                self.drop_value(value.pos, v);
            }
        }
        self.give_back(at, None, Ctl::None);
        Ok(())
    }

    fn test_expr(&mut self, at: Point, e: &Expr, tail: bool) -> Result<()> {
        let answer = self.frame().answer;
        match &e.kind {
            ExprKind::Return(value) => {
                self.test_return(at, value.as_deref())?;
                if answer.is_none() {
                    let after = self.block(at, "after-return");
                    self.enter(after);
                }
                Ok(())
            }
            ExprKind::If(_) | ExprKind::Case(_) => {
                let sig = Sig {
                    test: true,
                    ..Sig::of(self.unit())
                };
                self.region(e, sig)
            }
            ExprKind::Block(block) => {
                self.test_block(block, tail)?;
                self.close_scope(e.pos);
                Ok(())
            }
            ExprKind::Concurrent(name, block) => {
                self.open_concurrent(e.pos, *name)?;
                self.test_block(block, tail)?;
                self.close_scope(block.pos);
                self.close_scope(e.pos);
                Ok(())
            }
            _ => {
                if let Some(to) = answer.filter(|_| tail) {
                    return self.setup_value(at, Some(e), to);
                }
                let v = self.lower(e)?;
                if matches!(&e.kind, ExprKind::Assert(a) if a.keyword != Keyword::Check)
                    || tail && self.verdict(e, v)
                {
                    return Ok(());
                }
                self.drop_value(e.pos, v);
                Ok(())
            }
        }
    }

    /// Lowers a block's statements in a scope of its own, which is left open.
    fn test_block(&mut self, block: &Block, tail: bool) -> Result<()> {
        self.frame().scopes.push(Scope::default());
        self.test_stmts(&block.stmts, tail)
    }

    /// An arm of an `if` or a `case` that is a statement of a test.
    pub(super) fn test_arm(&mut self, exit: BlockId, body: &Expr, leaves: bool) -> Result<()> {
        let one;
        let stmts = match &body.kind {
            ExprKind::Block(b) => &b.stmts[..],
            _ => {
                one = Stmt {
                    pos: body.pos,
                    mark: body.span.map(|s| s.start),
                    kind: body::StmtKind::Expr(body.clone()),
                };
                std::slice::from_ref(&one)
            }
        };
        self.frame().scopes.push(Scope::default());
        self.test_stmts(stmts, false)?;
        let trap = |s: &Stmt| match &s.kind {
            body::StmtKind::Expr(e) => {
                matches!(e.kind, ExprKind::Todo(_) | ExprKind::Unreachable(_)).then_some(e.pos)
            }
            _ => None,
        };
        if let Some(at) = stmts.last().filter(|_| leaves).and_then(trap) {
            self.stuck(at);
            return Ok(());
        }
        self.close_scope(body.pos);
        self.jump(body.pos, exit);
        Ok(())
    }
}

/// The value a stage of a pipe takes.
fn piped(stage: &Expr) -> Option<&Expr> {
    if let ExprKind::Piped(value, ..) = &stage.kind {
        return Some(value);
    }
    exits::operands(stage)
        .into_iter()
        .find_map(|e| match &e.kind {
            ExprKind::Piped(value, ..) => Some(&**value),
            ExprKind::Call(_) if matches!(stage.kind, ExprKind::Must(..) | ExprKind::Not(_)) => {
                piped(e)
            }
            _ => None,
        })
}

/// Whether each way through an `else` ends in a `return` or a jump.
pub(super) fn only_leaves(o: &Otherwise) -> bool {
    let leaves = |e: &Expr| {
        let last = match &e.kind {
            ExprKind::Block(b) => match b.stmts.last().map(|s| &s.kind) {
                Some(body::StmtKind::Expr(e)) => e,
                _ => return false,
            },
            _ => e,
        };
        matches!(
            last.kind,
            ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue
        )
    };
    match o {
        Otherwise::Block(e) => leaves(e),
        Otherwise::Arms(arms) => arms.iter().all(|a| leaves(&a.body)),
    }
}
