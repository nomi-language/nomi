//! `Iter.loop`, whose callback runs in the function the call is in, and
//! `concurrent`, whose block does.
//!
//! A loop holds its state in one temporary. The callback's value is the next
//! state, and so is what `return` gives; `break` copies its value, or the
//! state, to the loop's answer and goes to its exit.

use nomi_image::*;

use super::exits::{self, Node};
use super::flow::Sig;
use super::{discarded, Place, Scope, Val};
use crate::body::{self, Arg, Block, Cond, Expr, ExprKind, If, LocalId};
use crate::input::{gap, Point, Result, Ty, Type};

/// The loop whose callback is being lowered.
#[derive(Clone, Copy)]
pub(super) struct Loop {
    state: Temp,
    answer: Temp,
    head: BlockId,
    exit: BlockId,
    ty: Ty,
    /// The app fields as they were, when the callback may change them.
    saved: Option<Temp>,
    /// How many scopes are around the callback's own.
    depth: usize,
}

/// Whether `block` changes app fields, or opens a scope of its own.
fn writes(block: &Block) -> bool {
    fn inside(e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Concurrent(..) => true,
            ExprKind::Block(b) => writes(b),
            _ => exits::parts(e).into_iter().any(inside),
        }
    }
    let with = |s: &body::Stmt| matches!(s.kind, body::StmtKind::With { .. });
    block.stmts.iter().any(with) || exits::values(block).into_iter().any(inside)
}

/// Whether `end` leaves the callback it is in.
fn jumps(end: Node<'_>) -> bool {
    matches!(
        end,
        Node::Expr(Expr {
            kind: ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue,
            ..
        })
    )
}

/// The lambda a callback is written as.
fn lambda(e: &Expr) -> Option<&body::Lambda> {
    match &e.kind {
        ExprKind::Lambda(l) => Some(l),
        ExprKind::Group(inner) => lambda(inner),
        _ => None,
    }
}

impl super::Builder<'_> {
    pub(super) fn iter_loop(&mut self, e: &Expr, c: &body::Call, ty: Ty) -> Result<Val> {
        let given = |i: usize| match c.args.get(i) {
            Some(Arg::Value(v)) => Some(v),
            _ => None,
        };
        let (from, Some(callback)) = (given(0), given(1)) else {
            return gap("an `Iter.loop` with no callback");
        };
        let written = lambda(callback);
        let at = written.map_or(callback.pos, |l| l.pos);
        // A function that is no name is worked out once, before the state.
        let held = match &callback.kind {
            _ if written.is_some() => None,
            ExprKind::Func(_) | ExprKind::Forward(_) => None,
            ExprKind::Outer(_, f) if matches!(f.kind, ExprKind::Func(_)) => None,
            _ => Some(self.lower(callback)?),
        };
        let seed = match from {
            Some(from) => self.want(from, ty)?,
            None => self.unit_const(at),
        };
        let param = written.and_then(|l| l.params.first());
        let locals = self.body.clone();
        let name = param
            .filter(|p| p.pattern.is_none())
            .and_then(|p| locals.as_ref()?.locals.get(p.local.0 as usize))
            .map(|l| l.name.clone());
        let state = self.bound(e.pos, name.as_deref().unwrap_or("$state"), seed);
        let answer = self.slot(e.pos, ty);
        let head = self.block(e.pos, "loop head");
        let exit = self.block(e.pos, "loop exit");
        self.jump(e.pos, head);
        self.enter(head);
        self.mark(callback.span.map(|s| s.start), StmtKind::Iteration);
        let saved = match written {
            Some(l) if writes(&l.block) => Some(self.save_scope(at)),
            _ => None,
        };
        let around = Loop {
            state: state.t,
            answer,
            head,
            exit,
            ty,
            saved,
            depth: self.frame().scopes.len(),
        };
        if let Some(p) = param {
            let takes = written.and_then(|l| l.param_types.first());
            let state = match takes {
                Some(&takes) => {
                    let takes = self.plain(takes);
                    self.converted(at, state, takes)?
                }
                None => state,
            };
            match &p.pattern {
                Some(pattern) => {
                    let v = self.bound(pattern.pos, "$state", state);
                    self.pattern(pattern, v, None)?;
                }
                None if discarded(name.as_deref().unwrap_or("_")) => {}
                None => self.bind(at, p.local, state)?,
            }
        }
        let tail = self.slot(at, ty);
        let outer = self.frame().loops.replace(around);
        self.frame().scopes.push(Scope {
            root: true,
            ..Scope::default()
        });
        match written {
            Some(l) => {
                let (lead, end) = exits::split(&l.block);
                self.loop_body(lead, end, around, tail)?;
            }
            None => {
                let mut v = self.step(callback, held, state)?;
                if self.named_signals(callback)? {
                    v = self.signaled(at, around, v);
                }
                self.advance(at, around, tail, v)?;
            }
        }
        let frame = self.frame();
        frame.loops = outer;
        frame.scopes.truncate(around.depth);
        self.enter(exit);
        Ok(Val { t: answer, ty })
    }

    /// A temporary that holds `v` by `name`.
    pub(super) fn bound(&mut self, at: Point, name: &str, v: Val) -> Val {
        let sym = self.pool.local(name);
        let dst = self.temp(v.ty);
        let pos = self.pos(at);
        self.emit(Instr::Bind(Bind {
            pos,
            dst,
            src: v.t,
            sym,
        }));
        Val { t: dst, ty: v.ty }
    }

    /// The next state a callback that is no lambda answers.
    fn step(&mut self, callback: &Expr, held: Option<Val>, state: Val) -> Result<Val> {
        match (&callback.kind, held) {
            (_, Some(f)) => {
                let out = super::call::Out::value(f.t);
                Ok(self.emit_call(callback.pos, out, vec![state.t], state.ty))
            }
            (ExprKind::Func(callee), _) => self.call_with(callback.pos, callee, vec![state]),
            (ExprKind::Outer(_, f), _) => self.step(f, None, state),
            (ExprKind::Forward(f), _) => {
                if let Some(&id) = f.params.first() {
                    let place = Place::Temp(state.t, state.ty);
                    self.frame().places.insert(id, place);
                }
                self.want(&f.value, state.ty)
            }
            _ => gap("an `Iter.loop` callback that is no function"),
        }
    }

    /// The next state that `called`, the answer of a function with a `break`
    /// or a `continue`, holds. Where it holds one of those instead, the loop
    /// goes on as if its own callback did.
    fn signaled(&mut self, at: Point, around: Loop, called: Val) -> Val {
        // It is a signal or a value of the type, so it is held as neither.
        if let Some(ty) = self.frame().types.get_mut(called.t.0 as usize) {
            *ty = None;
        }
        let int = self.tables.ty(Type::Int);
        let code = self.ctl_part(at, called.t, CtlPart::Code, int);
        let next = self.block(at, "call answered");
        let signaled = self.block(at, "call signaled");
        self.branch_on(at, code, Ctl::None, next, signaled);
        self.enter(signaled);
        let skips = self.block(at, "call continued");
        let breaks = self.block(at, "call broke");
        self.branch_on(at, code, Ctl::Skip, skips, breaks);
        self.enter(skips);
        self.again(at, around, around.head, Temp::NONE);
        self.enter(breaks);
        let stops = self.block(at, "call stopped");
        let gives = self.block(at, "call broke with a value");
        self.branch_on(at, code, Ctl::Stop, stops, gives);
        self.enter(stops);
        self.copy_to(at, around.answer, around.state);
        self.again(at, around, around.exit, Temp::NONE);
        self.enter(gives);
        let answer = self.ctl_part(at, called.t, CtlPart::Value, around.ty);
        self.copy_to(at, around.answer, answer.t);
        self.again(at, around, around.exit, Temp::NONE);
        self.enter(next);
        self.ctl_part(at, called.t, CtlPart::Value, called.ty)
    }

    fn ctl_part(&mut self, at: Point, src: Temp, part: CtlPart, ty: Ty) -> Val {
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::CtlRead(CtlRead {
            pos,
            dst,
            src,
            part,
        }));
        Val { t: dst, ty }
    }

    /// Goes to `is` when `code` is `ctl`, and to `other` when it is not.
    fn branch_on(&mut self, at: Point, code: Val, ctl: Ctl, is: BlockId, other: BlockId) {
        let of = self.int_const(at, ctl as i64);
        let same = self.compare(at, body::CompareOp::Eq, ValShape::Int, code.t, of.t, false);
        self.branch(at, same.t, is, other);
    }

    fn loop_body(
        &mut self,
        lead: Vec<Node<'_>>,
        end: Node<'_>,
        around: Loop,
        tail: Temp,
    ) -> Result<()> {
        self.leading(&lead)?;
        let end = self.unwrapped(end)?;
        self.mark(end.mark(), StmtKind::Statement);
        let Node::Expr(e) = end else {
            let v = self.node(end, around.ty)?;
            return self.advance(end.pos(), around, tail, v);
        };
        self.returns(e);
        if exits::never_ends(end) {
            return self.endless(e);
        }
        match &e.kind {
            ExprKind::Break(_) | ExprKind::Continue => return self.signal(e),
            ExprKind::Return(value) => {
                let v = match value {
                    Some(value) => {
                        self.returns(value);
                        self.want(value, around.ty)?
                    }
                    None => self.unit_const(e.pos),
                };
                let at = value.as_ref().map_or(e.pos, |v| v.pos);
                return self.advance(at, around, tail, v);
            }
            ExprKind::If(i) => {
                let guard = self.is_guard_of(i);
                match (&i.otherwise, guard) {
                    (None, _) if self.is(around.ty, &Type::Unit) => {
                        self.leading(&[end])?;
                        let v = self.unit_const(e.pos);
                        return self.advance(e.pos, around, tail, v);
                    }
                    (Some(rest), true) => {
                        self.loop_guard(e, i)?;
                        return match &rest.kind {
                            ExprKind::Block(b) => {
                                let (lead, end) = exits::split(b);
                                self.loop_body(lead, end, around, tail)
                            }
                            _ => self.loop_body(Vec::new(), Node::Expr(rest), around, tail),
                        };
                    }
                    _ => {}
                }
                self.with_result(tail, |b| b.region(e, Sig::of(around.ty)))?;
            }
            ExprKind::Case(_) => {
                self.with_result(tail, |b| b.region(e, Sig::of(around.ty)))?;
            }
            _ => {
                let v = self.want(e, around.ty)?;
                return self.advance(e.pos, around, tail, v);
            }
        }
        let here = self.frame().at;
        if !self.reachable(here) {
            self.stuck(e.pos);
            return Ok(());
        }
        self.copy_to(e.pos, around.state, tail);
        self.again(e.pos, around, around.head, around.state);
        Ok(())
    }

    /// Goes round with `v`.
    fn advance(&mut self, at: Point, around: Loop, tail: Temp, v: Val) -> Result<()> {
        self.copy_to(at, tail, v.t);
        self.copy_to(at, around.state, tail);
        self.again(at, around, around.head, around.state);
        Ok(())
    }

    /// Goes to the loop's `head` or its `exit`: what the callback deferred
    /// runs, and its app fields are as they were. `val` is what the callback
    /// returns, unless a `break` or a `continue` leaves it.
    fn again(&mut self, at: Point, around: Loop, to: BlockId, val: Temp) {
        let open = &self.frame().scopes[around.depth..];
        let defers: Vec<i64> = open.iter().flat_map(|s| &s.defers).copied().collect();
        self.run_defers(at, &defers, val);
        if let Some(saved) = around.saved {
            self.restore_scope(at, saved);
        }
        self.jump(at, to);
    }

    /// `return`, `break` or `continue` in a loop's callback.
    pub(super) fn loop_leave(&mut self, e: &Expr, around: Loop) -> Result<()> {
        let (value, dst) = match &e.kind {
            ExprKind::Continue => {
                self.again(e.pos, around, around.head, Temp::NONE);
                return Ok(());
            }
            ExprKind::Break(value) => (value, around.answer),
            ExprKind::Return(value) => (value, around.state),
            _ => return gap("a jump that is none"),
        };
        let breaks = dst == around.answer;
        match value {
            Some(value) => {
                if !breaks {
                    self.returns(value);
                }
                let v = self.want(value, around.ty)?;
                self.copy_to(value.pos, dst, v.t);
            }
            None if breaks => self.copy_to(e.pos, dst, around.state),
            None => {
                let v = self.unit_const(e.pos);
                self.copy_to(e.pos, dst, v.t);
            }
        }
        let (to, val) = match breaks {
            true => (around.exit, Temp::NONE),
            false => (around.head, dst),
        };
        self.again(e.pos, around, to, val);
        Ok(())
    }

    /// Whether the `then` of `i` ends in what leaves the callback.
    pub(super) fn is_guard_of(&self, i: &If) -> bool {
        match &i.then.kind {
            ExprKind::Block(b) => jumps(exits::split(b).1),
            _ => jumps(Node::Expr(&i.then)),
        }
    }

    /// `if test … break end` in a loop's callback, and the code after it in
    /// the block that runs when the test fails.
    pub(super) fn loop_guard(&mut self, e: &Expr, i: &If) -> Result<()> {
        let ExprKind::Block(block) = &i.then.kind else {
            return gap("a guard that is no block");
        };
        let next = match &i.cond {
            Cond::Holds(cond) => {
                let test = self.lower(cond)?;
                let next = self.block(e.pos, "next");
                let arm = self.block(i.then.pos, "loop guard");
                self.branch(cond.pos, test.t, arm, next);
                self.enter(arm);
                next
            }
            Cond::Matches(pattern, value) => {
                let v = self.lower(value)?;
                let next = self.block(e.pos, "next");
                self.pattern(pattern, v, Some(next))?;
                next
            }
        };
        self.scoped(|b| {
            b.frame().scopes.push(Scope {
                root: true,
                ..Scope::default()
            });
            let (lead, end) = exits::split(block);
            b.leading(&lead)?;
            b.mark(end.mark(), StmtKind::Statement);
            match (end, b.frame().loops) {
                (Node::Expr(end), Some(around)) => b.loop_leave(end, around),
                _ => gap("a guard that does not leave"),
            }
        })?;
        self.enter(next);
        self.unit_const(e.pos);
        Ok(())
    }

    // --- `concurrent` ------------------------------------------------------

    /// Opens the scope of a `concurrent` block, which ends what the block
    /// started as it is left.
    pub(super) fn open_concurrent(&mut self, at: Point, name: LocalId) -> Result<()> {
        let saved = self.save_scope(at);
        self.frame().scopes.push(Scope {
            saved: Some(saved),
            ..Scope::default()
        });
        let unit = self.unit();
        let handle = self.host(at, "concurrent", Vec::new(), unit).t;
        self.handle_type(handle);
        self.host(at, "concurrent.end", vec![handle], unit);
        self.register_defer(at, false)?;
        self.restore_scope(at, handle);
        let locals = self.body.clone();
        let local = locals.as_ref().and_then(|b| b.locals.get(name.0 as usize));
        let Some(local) = local.filter(|l| !discarded(&l.name)) else {
            return Ok(());
        };
        let ty = self.plain(local.ty);
        let scope = self.host(at, "concurrent.scope", vec![handle], ty);
        self.bind(local.pos, name, scope)
    }

    pub(super) fn concurrent(&mut self, e: &Expr, name: LocalId, block: &Block) -> Result<Val> {
        let ty = self.plain(e.ty);
        self.scoped(|b| {
            b.open_concurrent(e.pos, name)?;
            let v = b.block_slot(block, ty)?;
            b.close_scope(e.pos, Temp::NONE);
            Ok(v)
        })
    }

    /// The app fields as they are.
    pub(super) fn save_scope(&mut self, at: Point) -> Temp {
        let unit = self.unit();
        let dst = self.temp(unit);
        let sym = self.handle_type(dst);
        let pos = self.pos(at);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind: RefKind::Scope,
            sym,
            keeps: false,
        }));
        dst
    }

    pub(super) fn restore_scope(&mut self, at: Point, src: Temp) {
        let (pos, sym) = (self.pos(at), self.pool.plain("scope", "Scope"));
        self.emit(Instr::Store(Store {
            pos,
            kind: StoreKind::Scope,
            sym,
            src,
        }));
    }

    /// `t` holds a scope of the machine's, which no type of the program is.
    fn handle_type(&mut self, t: Temp) -> SymbolId {
        let handle = self.pool.plain("scope", "Scope");
        let (val, _) =
            self.pool
                .val_type(ValKind::Handle, Some(handle), Vec::new(), Vec::new(), None);
        self.frame().types[t.0 as usize] = Some(val);
        handle
    }
}
