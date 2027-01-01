//! Bodies, blocks, statements and the regions that branch.
//!
//! A region is an `if` or a `case`. Each of its arms writes the same
//! temporary, the frame's `result`, and goes to one exit block. What is
//! around it says which temporary that is: the function's own, or a slot
//! made for the region.

use std::rc::Rc;

use nomi_image::{StmtKind, *};

use super::exits::{self, Node};
use super::{Builder, Frame, Place, Scope, Signal, Val};
use crate::body::{Bind, Block, *};
use crate::input::{gap, FnDecl, Home, Point, Result, Str, Ty, Type};

/// What the arms of a region answer.
#[derive(Clone, Copy)]
pub(super) struct Sig {
    pub result: Ty,
    /// An `if` with no `else`: an arm's assertion or `dbg` is a statement.
    pub bare: bool,
    /// Every arm must leave.
    pub leaves: bool,
    /// The arms are statements of a test.
    pub test: bool,
}

impl Sig {
    pub fn of(result: Ty) -> Sig {
        Sig {
            result,
            bare: false,
            leaves: false,
            test: false,
        }
    }
}

impl Builder<'_> {
    /// The function `body` is of, but for its symbol.
    pub(super) fn declared(&mut self, decl: &FnDecl, body: &Body, returns: Ty) -> Result<Func> {
        self.open(decl.pos, "fn", returns);
        let patterns = self.params(decl, body)?;
        let result = self.slot(decl.pos, returns);
        self.frame().result = result;
        self.frame().unrun = decl.boot;
        self.guard_yield(decl, result)?;
        let (mut lead, mut tail) = exits::split(&body.block);
        let unit = self.is(returns, &Type::Unit);
        if let Node::Expr(e) = tail {
            let block =
                matches!(e.kind, ExprKind::Block(_)) && exits::leaving_block(tail).is_none();
            if unit && (block || exits::ends_in_dbg(tail)) {
                lead.push(tail);
                tail = Node::Unit(e.pos);
            }
        }
        for (p, v) in patterns {
            self.pattern(p, v, None)?;
        }
        self.frame().scopes.push(Scope {
            root: true,
            ..Scope::default()
        });
        self.leading(&lead)?;
        // A `return` that ends a body with deferred calls is its value: they
        // run after it is worked out.
        if let Node::Expr(e) = tail {
            let open = self
                .frame()
                .scopes
                .last()
                .is_some_and(|s| !s.defers.is_empty());
            match &e.kind {
                ExprKind::Return(Some(v)) if open => tail = Node::Expr(v),
                ExprKind::Return(None) if open => tail = Node::Unit(e.pos),
                _ => {}
            }
        }
        if let Some(v) = self.tail(tail, returns)? {
            let at = tail.pos();
            self.copy_to(at, result, v.t);
            self.close_scope(at, result);
            self.give_back(at, Some(result), Ctl::None);
        }
        Ok(self.close())
    }

    /// Opens an `each_while?` the program writes: called with a `yield` that
    /// may be called again once it has answered False, it walks its source
    /// through the machine's view, which guards one.
    fn guard_yield(&mut self, decl: &FnDecl, result: Temp) -> Result<()> {
        let Home::Impl(id) = decl.home else {
            return Ok(());
        };
        let of = self.tables.implementation(id).interface.clone();
        if &*decl.name != "each_while?" || of.as_deref() != Some("Iter") {
            return Ok(());
        }
        let params = &self.frame().params;
        let [source, yields] = [0, 1].map(|i| params.get(i).map_or(Temp::NONE, |p| p.temp));
        let at = decl.pos;
        let bool = self.bool();
        let guarded = self.host(at, "vm.yield_guarded?", vec![yields], bool);
        let walk = self.block(at, "each_while");
        let guard = self.block(at, "guard yield");
        self.branch(at, guarded.t, walk, guard);
        self.enter(guard);
        let Some(ty) = decl.params.first().map(|p| self.plain(p.ty)) else {
            return gap("an `each_while?` of nothing");
        };
        let source = Val { t: source, ty };
        let elem = self.element(ty)?;
        let seq = self.user_view(at, source, elem, false)?;
        let args = vec![seq.t, yields];
        let v = self.iter(at, IterOp::EachWhile, IterDomain::Seq, args, bool);
        self.copy_to(at, result, v.t);
        self.give_back(at, Some(result), Ctl::None);
        self.enter(walk);
        Ok(())
    }

    /// The parameters of a declared function, and the patterns that take some
    /// apart.
    pub(super) fn params<'b>(
        &mut self,
        decl: &FnDecl,
        body: &'b Body,
    ) -> Result<Vec<(&'b Pattern, Val)>> {
        let mut patterns = Vec::new();
        for (param, own) in decl.params.iter().zip(&body.params) {
            let ty = self.plain(param.ty);
            let (sym, temp) = self.param(&param.name, ty);
            self.frame().places.insert(own.local, Place::Param(sym, ty));
            match &own.pattern {
                Some(p) => patterns.push((p, Val { t: temp, ty })),
                None => {
                    let site = self.name_pos(&param.name, param.pos);
                    self.show(&param.name, temp, ty, param.pos, site);
                }
            }
        }
        Ok(patterns)
    }

    // --- scopes ------------------------------------------------------------

    fn open_scope(&mut self) {
        self.frame().scopes.push(Scope::default());
    }

    /// `val`: what the function or a loop's callback returns as the scope ends,
    /// if it does.
    pub(super) fn run_defers(&mut self, at: Point, ids: &[i64], val: Temp) {
        let pos = self.pos(at);
        for &id in ids.iter().rev() {
            self.emit(Instr::RunDefer(RunDefer { pos, id, val }));
        }
    }

    /// Runs what the block deferred and gives back its app fields. `val` as in
    /// [`Self::run_defers`].
    pub(super) fn close_scope(&mut self, at: Point, val: Temp) {
        let Some(scope) = self.frame().scopes.pop() else {
            return;
        };
        if !(scope.root && self.frame().unrun) {
            self.run_defers(at, &scope.defers, val);
        }
        if let Some(saved) = scope.saved {
            self.restore_scope(at, saved);
        }
    }

    /// Notes that the function, or the callback being lowered, returns `e`.
    pub(super) fn returns(&mut self, e: &Expr) {
        self.frame().returned.extend(exits::ending_blocks(e));
    }

    /// `val`, the value of `block`, when it is returned as the block ends.
    fn returned(&mut self, block: &Block, val: Temp) -> Temp {
        match self.frame().returned.contains(&std::ptr::from_ref(block)) {
            true => val,
            false => Temp::NONE,
        }
    }

    /// Lowers what `inside` does and leaves the scopes as they were, for
    /// code that may leave before it closes its own.
    pub(super) fn scoped<T>(&mut self, inside: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let depth = self.frame().scopes.len();
        let out = inside(self)?;
        self.frame().scopes.truncate(depth);
        Ok(out)
    }

    /// `node`, or what the blocks that always leave end in.
    pub(super) fn unwrapped<'a>(&mut self, mut node: Node<'a>) -> Result<Node<'a>> {
        while let Some((scope, block)) = exits::leaving_block(node) {
            if let Some(name) = scope {
                self.open_concurrent(node.pos(), name)?;
            }
            let (lead, tail) = exits::split(block);
            self.open_scope();
            self.leading(&lead)?;
            node = tail;
        }
        Ok(node)
    }

    // --- a body's end ------------------------------------------------------

    /// The value a body ends in, or none when the end is written already.
    pub(super) fn tail(&mut self, node: Node<'_>, result: Ty) -> Result<Option<Val>> {
        let node = self.unwrapped(node)?;
        self.mark(node.mark(), StmtKind::Statement);
        let Node::Expr(e) = node else {
            return self.node(node, result).map(Some);
        };
        self.returns(e);
        match &e.kind {
            ExprKind::Return(_) => self.leave(e)?,
            ExprKind::Break(_) | ExprKind::Continue => self.signal(e)?,
            ExprKind::If(i) => self.tail_if(e, i, result)?,
            ExprKind::Case(_) => {
                self.region(e, Sig::of(result))?;
                self.exit_return(e.pos);
            }
            _ if exits::never_ends(node) => self.endless(e)?,
            _ => return self.want(e, result).map(Some),
        }
        Ok(None)
    }

    /// The value of a node where `result` is wanted.
    pub(super) fn node(&mut self, node: Node<'_>, result: Ty) -> Result<Val> {
        match node {
            Node::Expr(e) => self.want(e, result),
            Node::Unit(at) => {
                let v = self.unit_const(at);
                match self.is(result, &Type::Unit) {
                    true => Ok(v),
                    false => gap("a block with no value where one is wanted"),
                }
            }
            _ => gap("a statement where a value is wanted"),
        }
    }

    fn exit_return(&mut self, at: Point) {
        let here = self.frame().at;
        if self.reachable(here) {
            let result = self.frame().result;
            self.give_back(at, Some(result), Ctl::None);
        } else {
            self.stuck(at);
        }
    }

    /// An `if` whose arms are blocks that end in `return` branches to two
    /// returns, with no exit.
    fn tail_if(&mut self, e: &Expr, i: &If, result: Ty) -> Result<()> {
        fn returned(arm: &Expr) -> Option<(&Block, Node<'_>)> {
            let ExprKind::Block(b) = &arm.kind else {
                return None;
            };
            let end = exits::split(b).1;
            let is = matches!(end, Node::Expr(e) if matches!(e.kind, ExprKind::Return(_)));
            is.then_some((b, end))
        }
        let arms = i
            .otherwise
            .as_ref()
            .and_then(|o| Some((returned(&i.then)?, returned(o)?, o)));
        let (Cond::Holds(cond), Some((then, other, els))) = (&i.cond, arms) else {
            self.region(e, Sig::of(result))?;
            self.exit_return(e.pos);
            return Ok(());
        };
        let test = self.lower(cond)?;
        let yes = self.block(i.then.pos, "return then");
        let no = self.block(els.pos, "return else");
        self.branch(cond.pos, test.t, yes, no);
        for (at, (block, end)) in [(yes, then), (no, other)] {
            self.enter(at);
            self.scoped(|b| {
                b.frame().scopes.push(Scope {
                    root: true,
                    ..Scope::default()
                });
                b.leading(&exits::split(block).0)?;
                match end {
                    Node::Expr(end) => b.leave(end),
                    _ => Ok(()),
                }
            })?;
        }
        Ok(())
    }

    /// Whether nothing is left to do after `c`.
    pub(super) fn is_tail(&self, c: &crate::body::Call) -> bool {
        self.last.contains(&std::ptr::from_ref(c))
    }

    /// `return value`
    pub(super) fn leave(&mut self, e: &Expr) -> Result<()> {
        if let Some(around) = self.frame().loops {
            return self.loop_leave(e, around);
        }
        let (at, ExprKind::Return(value)) = (e.pos, &e.kind) else {
            return gap("a return that is none");
        };
        if self.frame().test {
            return self.test_return(at, value.as_deref());
        }
        let Some(value) = value else {
            self.give_back(at, None, Ctl::None);
            return Ok(());
        };
        self.returns(value);
        let returns = self.frame().returns;
        let v = self.want(value, returns)?;
        match self.is(v.ty, &Type::Never) {
            true => self.stuck(at),
            false => self.give_back(at, Some(v.t), Ctl::None),
        }
        Ok(())
    }

    /// `break` or `continue` in a callback that tells its iteration.
    pub(super) fn signal(&mut self, e: &Expr) -> Result<()> {
        if let Some(around) = self.frame().loops {
            return self.loop_leave(e, around);
        }
        let signal = self.frame().signal;
        let stop = match &e.kind {
            ExprKind::Continue => false,
            ExprKind::Break(None) => true,
            ExprKind::Break(Some(value)) => {
                let returns = self.frame().returns;
                let v = self.want(value, returns)?;
                match self.is(v.ty, &Type::Never) {
                    true => self.stuck(e.pos),
                    false => self.give_back(e.pos, Some(v.t), Ctl::EmitStop),
                }
                return Ok(());
            }
            _ => return gap("a `break` or `continue` outside a callback"),
        };
        match (signal, stop) {
            (Signal::Reduce(acc), false) => self.give_back(e.pos, Some(acc), Ctl::None),
            (Signal::Reduce(acc), true) => self.give_back(e.pos, Some(acc), Ctl::EmitStop),
            // A function may signal for what calls it.
            (Signal::Plain | Signal::None, false) => self.give_back(e.pos, None, Ctl::Skip),
            (Signal::Plain | Signal::None, true) => self.give_back(e.pos, None, Ctl::Stop),
        }
        Ok(())
    }

    /// A call that never answers, and a block after it that goes nowhere.
    pub(super) fn endless(&mut self, e: &Expr) -> Result<()> {
        self.lower(e)?;
        self.stuck(e.pos);
        Ok(())
    }

    // --- regions -----------------------------------------------------------

    pub(super) fn region(&mut self, e: &Expr, sig: Sig) -> Result<()> {
        match &e.kind {
            ExprKind::If(i) => self.if_region(e, i, sig),
            ExprKind::Case(c) => self.case_region(e, c, sig),
            _ => gap("a region that is no `if` or `case`"),
        }
    }

    fn if_region(&mut self, e: &Expr, i: &If, mut sig: Sig) -> Result<()> {
        let unit = self.is(sig.result, &Type::Unit);
        if unit && !sig.test {
            let mut last = i;
            loop {
                match last.otherwise.as_ref().map(|o| &o.kind) {
                    None => sig.bare = true,
                    Some(ExprKind::If(next)) => {
                        last = next;
                        continue;
                    }
                    Some(_) => {}
                }
                break;
            }
        }
        let els_at = i.otherwise.as_ref().map_or(e.pos, |o| o.pos);
        let (then, els, exit) = match &i.cond {
            Cond::Holds(cond) => {
                let test = self.lower(cond)?;
                let then = self.block(i.then.pos, "then");
                let els = self.block(els_at, "else");
                let exit = self.block(e.pos, "exit");
                self.branch(e.pos, test.t, then, els);
                (then, els, exit)
            }
            Cond::Matches(pattern, value) => {
                let v = self.subject(value, std::iter::once(pattern))?;
                self.note_prefix();
                let els = self.block(els_at, "pattern else");
                let exit = self.block(e.pos, "exit");
                self.pattern(pattern, v, Some(els))?;
                (self.frame().at, els, exit)
            }
        };
        self.arm(then, exit, &i.then, sig)?;
        match &i.otherwise {
            Some(other) => self.arm(els, exit, other, sig)?,
            None if sig.test => {
                self.enter(els);
                self.jump(e.pos, exit);
            }
            None if unit => {
                self.enter(els);
                let v = self.unit_const(e.pos);
                let result = self.frame().result;
                self.copy_to(e.pos, result, v.t);
                self.jump(e.pos, exit);
            }
            None => return gap("an `if` with no `else` where a value is wanted"),
        }
        self.enter(exit);
        Ok(())
    }

    /// Notes where the slot of a dropped region goes: after its subject.
    fn note_prefix(&mut self) {
        let at = self.frame().at;
        let n = self.here().instrs.len();
        self.frame().prefix.insert(at, n);
    }

    fn case_region(&mut self, e: &Expr, c: &Case, sig: Sig) -> Result<()> {
        let subject = match &c.subject {
            None => None,
            Some(s) => {
                let patterns = c.arms.iter().filter_map(|arm| match &arm.test {
                    Test::Pattern(p) => Some(p),
                    _ => None,
                });
                let v = self.subject(s, patterns)?;
                if c.arms.is_empty() {
                    let exit = self.block(e.pos, "exit");
                    let pos = self.pos(e.pos);
                    self.emit(Instr::NoMatch(NoMatch { pos }));
                    self.jump(e.pos, exit);
                    self.enter(exit);
                    return Ok(());
                }
                if !matches!(s.kind, ExprKind::Piped(..)) {
                    self.record_operand(s, v.t, true);
                }
                Some(v)
            }
        };
        self.note_prefix();
        let exit = self.block(e.pos, "exit");
        let nomatch = self.nomatch(e.pos, exit);
        for (i, arm) in c.arms.iter().enumerate() {
            let last = i + 1 == c.arms.len();
            let (to, next) = self.arm_test(e.pos, arm, subject, last, nomatch)?;
            self.arm(to, exit, &arm.body, sig)?;
            match next {
                Some(next) => self.enter(next),
                None => break,
            };
        }
        self.enter(exit);
        Ok(())
    }

    /// The block a `case` with no arm for its value ends in.
    fn nomatch(&mut self, at: Point, exit: BlockId) -> BlockId {
        let nomatch = self.block(at, "nomatch");
        let from = self.enter(nomatch);
        let pos = self.pos(at);
        self.emit(Instr::NoMatch(NoMatch { pos }));
        self.jump(at, exit);
        self.enter(from);
        nomatch
    }

    /// Lowers the test of an arm. The block the arm is lowered in, and the
    /// one the next arm's test is in: none after an arm that takes every
    /// value.
    fn arm_test(
        &mut self,
        at: Point,
        arm: &Arm,
        subject: Option<Val>,
        last: bool,
        nomatch: BlockId,
    ) -> Result<(BlockId, Option<BlockId>)> {
        let always = match &arm.test {
            Test::Pattern(p) => p.always,
            Test::Holds(_) => false,
            Test::Always(_) => true,
        };
        let next = match always && arm.guard.is_none() {
            true => None,
            false if last => Some(nomatch),
            false => Some(self.block(at, "next")),
        };
        let failed = next.unwrap_or(nomatch);
        match &arm.test {
            Test::Pattern(p) => {
                let Some(v) = subject else {
                    return gap("a `case` arm's pattern with nothing to match");
                };
                self.pattern(p, v, Some(failed))?;
            }
            Test::Holds(cond) => {
                let test = self.lower(cond)?;
                self.pass(cond.pos, test.t, Some(failed));
            }
            Test::Always(_) => {}
        }
        let mut to = self.frame().at;
        if let Some(guard) = &arm.guard {
            let test = self.lower(guard)?;
            to = self.block(arm.body.pos, "arm");
            self.branch(guard.pos, test.t, to, failed);
        }
        Ok((to, next))
    }

    /// Lowers `body` in `at`: its value goes to the region's result, and it
    /// goes on to `exit` unless it leaves.
    pub(super) fn arm(&mut self, at: BlockId, exit: BlockId, body: &Expr, sig: Sig) -> Result<()> {
        let from = self.enter(at);
        self.scoped(|b| b.arm_body(exit, body, sig))?;
        self.enter(from);
        Ok(())
    }

    fn arm_body(&mut self, exit: BlockId, body: &Expr, sig: Sig) -> Result<()> {
        if sig.test {
            if !matches!(body.kind, ExprKind::Block(_)) {
                self.mark(Node::Expr(body).mark(), StmtKind::Arm);
            }
            return self.test_arm(exit, body, sig.leaves);
        }
        let result = self.frame().result;
        let unit = self.is(sig.result, &Type::Unit);
        let mut node = Node::Expr(body);
        // The block of its own this arm has, whose scope it closes.
        let mut own = None;
        if let ExprKind::Block(block) = &body.kind {
            if block.stmts.is_empty() && unit {
                let v = self.unit_const(body.pos);
                self.copy_to(body.pos, result, v.t);
                self.jump(body.pos, exit);
                return Ok(());
            }
            let (lead, tail) = exits::split(block);
            self.open_scope();
            own = Some(block);
            self.leading(&lead)?;
            node = tail;
        } else {
            self.mark(node.mark(), StmtKind::Arm);
            if let Some((prefix, region)) = exits::leaving_operand(body) {
                if !std::ptr::eq(region, body) {
                    let prefix: Vec<_> = prefix.into_iter().map(Node::Expr).collect();
                    self.leading(&prefix)?;
                    node = Node::Expr(region);
                }
            }
        }
        let node = self.unwrapped(node)?;
        self.mark(node.mark(), StmtKind::Statement);
        let at = node.pos();
        let Node::Expr(e) = node else {
            let v = self.node(node, sig.result)?;
            return self.arm_value(at, exit, v, own);
        };
        if exits::never_ends(node) {
            return self.endless(e);
        }
        match &e.kind {
            ExprKind::Return(_) => return self.leave(e),
            ExprKind::Break(_) | ExprKind::Continue => return self.signal(e),
            ExprKind::If(_) | ExprKind::Case(_) => {
                self.region(e, sig)?;
                let here = self.frame().at;
                if !self.reachable(here) {
                    self.stuck(at);
                    return Ok(());
                }
                if let Some(block) = own {
                    let val = self.returned(block, result);
                    self.close_scope(at, val);
                }
                self.jump(at, exit);
                return Ok(());
            }
            ExprKind::Todo(_) | ExprKind::Unreachable(_) if sig.leaves => {
                self.lower(e)?;
                self.stuck(at);
                return Ok(());
            }
            _ => {}
        }
        let v = match sig.bare && matches!(e.kind, ExprKind::Dbg(..)) {
            true => {
                self.lower(e)?;
                self.unit_const(at)
            }
            false => self.want(e, sig.result)?,
        };
        self.arm_value(at, exit, v, own)
    }

    fn arm_value(&mut self, at: Point, exit: BlockId, v: Val, own: Option<&Block>) -> Result<()> {
        let result = self.frame().result;
        self.copy_to(at, result, v.t);
        if let Some(block) = own {
            let val = self.returned(block, result);
            self.close_scope(at, val);
        }
        self.jump(at, exit);
        Ok(())
    }

    /// Lowers a region whose value goes to `result`.
    pub(super) fn with_result<T>(
        &mut self,
        result: Temp,
        inside: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let outer = std::mem::replace(&mut self.frame().result, result);
        let out = inside(self)?;
        self.frame().result = outer;
        Ok(out)
    }

    /// An `if`, a `case` or a block used for its value, of a type the place
    /// it is in gives: its slot is declared first.
    pub(super) fn region_value(&mut self, e: &Expr, ty: Ty) -> Result<Val> {
        if let ExprKind::Block(block) = &e.kind {
            return self.block_slot(block, ty);
        }
        let slot = self.slot(e.pos, ty);
        self.with_result(slot, |b| b.region(e, Sig::of(ty)))?;
        self.still(slot, ty)
    }

    /// A block used for its value, whose slot is declared first.
    pub(super) fn block_slot(&mut self, block: &Block, ty: Ty) -> Result<Val> {
        let slot = self.slot(block.pos, ty);
        self.with_result(slot, |b| b.block_into(block, ty))?;
        self.still(slot, ty)
    }

    /// The value of a region's slot.
    fn still(&mut self, t: Temp, ty: Ty) -> Result<Val> {
        let here = self.frame().at;
        match self.reachable(here) {
            true => Ok(Val { t, ty }),
            false => gap("an `if` or `case` whose every arm leaves, used for its value"),
        }
    }

    /// An `if` or a `case` of the type the checker found it to have. Its slot
    /// goes where the region starts, or after its subject when a statement
    /// drops it.
    pub(super) fn found_region(&mut self, e: &Expr, statement: bool) -> Result<Val> {
        let from = self.frame().at;
        let mut index = self.here().instrs.len();
        let ty = self.plain(e.ty);
        let result = self.temp(ty);
        self.with_result(result, |b| b.region(e, Sig::of(ty)))?;
        let v = self.still(result, ty)?;
        if statement {
            if let Some(&at) = self.frame().prefix.get(&from) {
                index = at;
            }
        }
        let slot = Instr::Slot(Slot {
            pos: self.pos(e.pos),
            slot: result,
            ty: self.slot_type(ty),
        });
        let block = &mut self.frame().blocks[from.0 as usize];
        block.instrs.insert(index, slot);
        for m in &mut block.marks {
            m.index += u32::from(m.index as usize > index);
        }
        if let Some(at) = self.frame().prefix.get_mut(&from) {
            *at += 1;
        }
        Ok(v)
    }

    /// Lowers a block whose value goes to the frame's result.
    fn block_into(&mut self, block: &Block, ty: Ty) -> Result<()> {
        self.scoped(|b| {
            let (lead, tail) = exits::split(block);
            b.open_scope();
            b.leading(&lead)?;
            b.mark(tail.mark(), StmtKind::Statement);
            match tail {
                Node::Expr(e) => match &e.kind {
                    ExprKind::If(_) | ExprKind::Case(_) => b.region(e, Sig::of(ty))?,
                    ExprKind::Block(inner) => b.block_into(inner, ty)?,
                    _ => {
                        let v = b.want(e, ty)?;
                        let result = b.frame().result;
                        b.copy_to(e.pos, result, v.t);
                    }
                },
                _ => {
                    let v = b.node(tail, ty)?;
                    let result = b.frame().result;
                    b.copy_to(tail.pos(), result, v.t);
                }
            }
            let result = b.frame().result;
            let val = b.returned(block, result);
            b.close_scope(tail.pos(), val);
            Ok(())
        })
    }

    /// A block used for its value, with no slot: its end's temporary is it.
    pub(super) fn block_value(&mut self, block: &Block, ty: Option<Ty>) -> Result<Val> {
        self.scoped(|b| {
            let (lead, tail) = exits::split(block);
            b.open_scope();
            b.leading(&lead)?;
            if !matches!(tail, Node::Expr(e) if b.is(e.ty, &Type::Never)) {
                b.mark(tail.mark(), StmtKind::Statement);
            }
            let v = match (tail, ty) {
                (Node::Expr(e), Some(ty)) => b.typed(e, ty)?,
                (Node::Expr(e), None) => b.lower(e)?,
                (Node::Unit(at), _) => b.unit_const(at),
                _ => return gap("a block that ends in a statement"),
            };
            let val = b.returned(block, v.t);
            b.close_scope(tail.pos(), val);
            Ok(v)
        })
    }

    // --- statements --------------------------------------------------------

    pub(super) fn leading(&mut self, nodes: &[Node<'_>]) -> Result<()> {
        for &node in nodes {
            self.mark(node.mark(), StmtKind::Statement);
            match node {
                Node::Unit(at) => drop(self.unit_const(at)),
                Node::Guard(e, i) => self.guard(e, i)?,
                Node::Expr(e) => self.statement(e)?,
                Node::Stmt(s) => self.stmt(s)?,
            }
        }
        Ok(())
    }

    fn statement(&mut self, e: &Expr) -> Result<()> {
        match &e.kind {
            ExprKind::If(i)
                if self.frame().loops.is_some() && i.otherwise.is_none() && self.is_guard_of(i) =>
            {
                self.loop_guard(e, i)
            }
            ExprKind::If(i) if self.is_guard(i) => self.guard(e, i),
            ExprKind::If(_) | ExprKind::Case(_) => self.found_region(e, true).map(drop),
            ExprKind::Block(block) => self.scoped(|b| {
                let (mut lead, tail) = exits::split(block);
                lead.push(tail);
                b.open_scope();
                b.leading(&lead)?;
                b.close_scope(e.pos, Temp::NONE);
                Ok(())
            }),
            _ => self.lower(e).map(drop),
        }
    }

    /// `if test … return value end`, whose code after it is what runs when
    /// the test fails.
    fn is_guard(&self, i: &If) -> bool {
        if i.otherwise.is_some() || !matches!(i.cond, Cond::Holds(_)) {
            return false;
        }
        let end = match &i.then.kind {
            ExprKind::Block(b) => exits::split(b).1,
            _ => Node::Expr(&i.then),
        };
        let Node::Expr(end) = end else {
            return false;
        };
        matches!(
            end.kind,
            ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue
        )
    }

    fn guard(&mut self, e: &Expr, i: &If) -> Result<()> {
        let (Cond::Holds(cond), ExprKind::Block(block)) = (&i.cond, &i.then.kind) else {
            return gap("a guard that is no block");
        };
        let test = self.lower(cond)?;
        let to = self.block(i.then.pos, "return");
        let next = self.block(e.pos, "next");
        self.branch(cond.pos, test.t, to, next);
        self.enter(to);
        self.scoped(|b| {
            let (lead, end) = exits::split(block);
            b.frame().scopes.push(Scope {
                root: true,
                ..Scope::default()
            });
            b.leading(&lead)?;
            b.mark(end.mark(), StmtKind::Statement);
            match end {
                Node::Expr(end) if matches!(end.kind, ExprKind::Return(_)) => b.leave(end),
                Node::Expr(end) => b.signal(end),
                _ => gap("a guard that does not leave"),
            }
        })?;
        self.enter(next);
        self.unit_const(e.pos);
        Ok(())
    }

    pub(super) fn stmt(&mut self, s: &Stmt) -> Result<()> {
        match &s.kind {
            crate::body::StmtKind::Expr(e) => self.statement(e),
            crate::body::StmtKind::Nothing => Ok(()),
            crate::body::StmtKind::Bind(b) => self.binding(s.pos, b),
            crate::body::StmtKind::Match(m) => self.match_binding(s.pos, m),
            crate::body::StmtKind::AssertMatch(m) => self.assert_match(s.pos, m),
            crate::body::StmtKind::Subtests(rows) => self.subtests(s.pos, rows),
            crate::body::StmtKind::Func(local, l) if !l.type_params.is_empty() => {
                self.generics.insert(*local, Rc::clone(l));
                Ok(())
            }
            crate::body::StmtKind::Func(local, lambda) => {
                let v = self.lambda(lambda)?;
                self.bind(s.pos, *local, v)
            }
            crate::body::StmtKind::Defer { call, on_error } => self.defer(s.pos, call, *on_error),
            crate::body::StmtKind::With { field, value } => self.with(s.pos, field, value),
        }
    }

    fn binding(&mut self, at: Point, b: &Bind) -> Result<()> {
        let unread = match b.local {
            Some(_) => None,
            None => exits::unread_call(&b.value).map(std::ptr::from_ref),
        };
        let outer = std::mem::replace(&mut self.unread, unread);
        let bound = self.bound_value(at, b);
        self.unread = outer;
        bound
    }

    fn bound_value(&mut self, at: Point, b: &Bind) -> Result<()> {
        let ty = self.plain(b.ty);
        let region = matches!(
            b.value.kind,
            ExprKind::If(_) | ExprKind::Case(_) | ExprKind::Block(_)
        );
        let v = if !b.stages.is_empty() {
            let v = self.staged_binding(b)?;
            match b.annotated {
                true => self.convert(&b.value, v, ty)?,
                false => v,
            }
        } else if b.local.is_some() && region {
            self.region_value(&b.value, ty)?
        } else if b.annotated {
            self.want(&b.value, ty)?
        } else {
            self.lower(&b.value)?
        };
        match b.local {
            Some(local) => self.bind(at, local, v),
            None => {
                self.unit_const(at);
                Ok(())
            }
        }
    }

    fn match_binding(&mut self, at: Point, m: &MatchBind) -> Result<()> {
        let v = self.subject(&m.value, std::iter::once(&m.pattern))?;
        let Some((els, otherwise)) = &m.otherwise else {
            return self.pattern(&m.pattern, v, None);
        };
        let test = self.frame().test;
        if !m.falls_back || test && super::tests::only_leaves(otherwise) {
            let failed = self.block(*els, "pattern mismatch");
            self.pattern(&m.pattern, v, Some(failed))?;
            let go_on = self.frame().at;
            let exit = self.block(at, "else exit");
            let sig = Sig {
                leaves: true,
                test: test && self.frame().loops.is_none(),
                ..Sig::of(self.unit())
            };
            self.otherwise(*els, otherwise, v, failed, exit, sig)?;
            self.enter(exit);
            self.jump(at, go_on);
            self.enter(go_on);
            return Ok(());
        }
        let (success, binds) = self.fallback(&m.pattern)?;
        // The `else` answers what the pattern would have read.
        let head = self.frame().at;
        let test = self.variant_test(m.pattern.pos, v, &success)?;
        let matched = self.block(m.pattern.pos, "variant matched");
        let failed = self.block(*els, "pattern mismatch");
        let join = self.block(at, "else join");
        self.enter(matched);
        let read = self.variant_value(m.pattern.pos, v, &success)?;
        self.enter(head);
        let slot = self.slot(at, read.ty);
        self.branch(m.pattern.pos, test, matched, failed);
        self.enter(matched);
        self.copy_to(m.pattern.pos, slot, read.t);
        self.jump(m.pattern.pos, join);
        self.with_result(slot, |b| {
            b.otherwise(*els, otherwise, v, failed, join, Sig::of(read.ty))
        })?;
        self.enter(join);
        let v = Val {
            t: slot,
            ty: read.ty,
        };
        match binds {
            Bound::Nothing => Ok(()),
            Bound::Name(local) => self.bind(m.pattern.pos, local, v),
            Bound::Pattern(p) => self.pattern(&p, v, None),
        }
    }

    /// Lowers the block or the arms of a binding's `else`, from `failed`.
    fn otherwise(
        &mut self,
        at: Point,
        other: &Otherwise,
        v: Val,
        failed: BlockId,
        exit: BlockId,
        sig: Sig,
    ) -> Result<()> {
        let from = self.enter(failed);
        match other {
            Otherwise::Block(b) => self.arm(failed, exit, b, sig)?,
            Otherwise::Arms(arms) => {
                let nomatch = self.nomatch(at, exit);
                for (i, arm) in arms.iter().enumerate() {
                    let last = i + 1 == arms.len();
                    let (to, next) = self.arm_test(at, arm, Some(v), last, nomatch)?;
                    self.arm(to, exit, &arm.body, sig)?;
                    match next {
                        Some(next) => self.enter(next),
                        None => break,
                    };
                }
            }
        }
        self.enter(from);
        Ok(())
    }

    fn defer(&mut self, at: Point, call: &Expr, on_error: bool) -> Result<()> {
        self.lower(call)?;
        self.register_defer(at, on_error)?;
        self.unit_const(at);
        Ok(())
    }

    /// The call that was made last, as one the scope makes when it is left.
    pub(super) fn register_defer(&mut self, at: Point, on_error: bool) -> Result<()> {
        let f = self.frame();
        f.defers += 1;
        let id = f.defers;
        let Some(Instr::Call(call)) = self.here().instrs.pop() else {
            return gap("a deferred call that is no one call");
        };
        let pos = self.pos(at);
        self.emit(Instr::Defer(Defer {
            pos,
            id,
            on_error,
            call,
        }));
        if let Some(scope) = self.frame().scopes.last_mut() {
            scope.defers.push(id);
        }
        Ok(())
    }

    fn with(&mut self, at: Point, field: &str, value: &Expr) -> Result<()> {
        let pos = self.pos(at);
        let save = self
            .frame()
            .scopes
            .last()
            .is_some_and(|s| !s.root && s.saved.is_none());
        if save {
            let saved = self.save_scope(at);
            if let Some(scope) = self.frame().scopes.last_mut() {
                scope.saved = Some(saved);
            }
        }
        let ty = self.plain(value.steps.last().map_or(value.ty, |s| match s {
            Step::View(ty) | Step::As(ty) => *ty,
        }));
        let v = self.want(value, ty)?;
        let sym = self.pool.plain("app", &format!("${field}"));
        self.emit(Instr::Store(Store {
            pos,
            kind: StoreKind::AppField,
            sym,
            src: v.t,
        }));
        self.unit_const(at);
        Ok(())
    }

    // --- functions in a body -----------------------------------------------

    pub(super) fn lambda(&mut self, lambda: &Rc<Lambda>) -> Result<Val> {
        let mut supplied = Vec::new();
        for made in &lambda.defaults {
            supplied.push(match made {
                Some(made) => Some(self.lambda(made)?),
                None => None,
            });
        }
        let v = self.lambda_with(lambda, Signal::None)?;
        if supplied.iter().any(Option::is_some) {
            self.frame().supplied.insert(v.t, supplied);
        }
        Ok(v)
    }

    /// The generic function `id` of the body, made here at `args`.
    pub(super) fn instance(&mut self, at: Point, id: LocalId, args: &[(Str, Ty)]) -> Result<Val> {
        let plain = |(n, t): &(Str, Ty)| (n.clone(), self.plain(*t));
        let args: Vec<_> = args.iter().map(plain).collect();
        if let Some((_, own)) = self.instancing.iter().find(|(of, _)| *of == id) {
            return match *own == args {
                true => self.read(at, id),
                false => gap("a function in a body that calls itself at another type"),
            };
        }
        let Some(lambda) = self.generics.get(&id).cloned() else {
            return gap("a generic function read before it is declared");
        };
        let outer = self.args.clone();
        self.args.splice(0..0, args.iter().cloned());
        self.instancing.push((id, args));
        let made = self.lambda(&lambda);
        self.instancing.pop();
        self.args = outer;
        made
    }

    /// `signal`: how a `break` or a `continue` in it tells what calls it.
    pub(super) fn lambda_with(&mut self, l: &Rc<Lambda>, signal: Signal) -> Result<Val> {
        let returns = self.plain(l.result);
        let types: Vec<Ty> = l.param_types.iter().map(|&t| self.plain(t)).collect();
        self.open(l.pos, "lambda", returns);
        self.frame().unrun = true;
        self.frame().inside = l.inside;
        let locals = self.body.clone();
        let mut patterns = Vec::new();
        for (own, &ty) in l.params.iter().zip(&types) {
            let local = locals
                .as_ref()
                .and_then(|b| b.locals.get(own.local.0 as usize));
            let Some(local) = local else {
                return gap("a parameter the body does not list");
            };
            let (_, temp) = self.param(&local.name, ty);
            let v = Val { t: temp, ty };
            match &own.pattern {
                Some(p) => {
                    self.pattern(p, v, None)?;
                    patterns.push(p);
                }
                None => {
                    self.frame().places.insert(own.local, Place::Temp(temp, ty));
                    let site = self.name_pos(&local.name, local.pos);
                    self.show(&local.name, temp, ty, local.pos, site);
                }
            }
        }
        self.frame().signal = match (signal, self.frame().params.first()) {
            (Signal::Reduce(_), Some(acc)) => Signal::Reduce(acc.temp),
            _ => signal,
        };
        let itself = l.itself.map(|id| {
            let name = locals
                .as_ref()
                .and_then(|b| b.locals.get(id.0 as usize))
                .map(|l| l.name.clone());
            let ty = self.tables.ty(Type::Func(types.clone().into(), returns));
            let (_, temp) = self.param(&name.unwrap_or_else(|| "".into()), ty);
            self.frame().places.insert(id, Place::Temp(temp, ty));
        });
        let (mut lead, mut tail) = exits::split(&l.block);
        if self.is(returns, &Type::Unit) && exits::ends_in_dbg(tail) {
            lead.push(tail);
            tail = Node::Unit(tail.pos());
        }
        if signal != Signal::None {
            (lead, tail) = signal_guard(lead, tail);
        }
        self.frame().scopes.push(Scope {
            root: true,
            ..Scope::default()
        });
        self.leading(&lead)?;
        if let Node::Expr(Expr {
            kind: ExprKind::If(_) | ExprKind::Case(_),
            ..
        }) = tail
        {
            let result = self.temp(returns);
            self.frame().result = result;
        }
        if let Some(v) = self.tail(tail, returns)? {
            self.close_scope(tail.pos(), v.t);
            self.give_back(tail.pos(), Some(v.t), Ctl::None);
        }
        let captures = std::mem::take(&mut self.frame().captures);
        let func = self.close();
        let body = self.built(func)?;
        let ty = self.tables.ty(Type::Func(types.into(), returns));
        Ok(self.closure(l.pos, body, ty, captures, itself.is_some()))
    }

    /// The value of a function made here.
    pub(super) fn closure(
        &mut self,
        at: Point,
        body: FuncId,
        ty: Ty,
        captures: Vec<Temp>,
        self_capture: bool,
    ) -> Val {
        self.function_value(at, body, ty, captures, self_capture, true)
    }

    /// A function the builder writes to change what another takes or answers.
    /// It is the caller's own: it keeps no app fields.
    pub(super) fn func_of(
        &mut self,
        at: Point,
        body: FuncId,
        ty: Ty,
        captures: Vec<Temp>,
        self_capture: bool,
    ) -> Val {
        self.function_value(at, body, ty, captures, self_capture, false)
    }

    fn function_value(
        &mut self,
        at: Point,
        body: FuncId,
        ty: Ty,
        captures: Vec<Temp>,
        self_capture: bool,
        keeps: bool,
    ) -> Val {
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::FuncValue(FuncValue {
            pos,
            dst,
            body,
            self_capture,
            keeps,
            captures: match captures.is_empty() {
                true => List::NIL,
                false => List::from(captures),
            },
        }));
        Val { t: dst, ty }
    }

    /// The function `value` names, which the function at `depth` captures.
    pub(super) fn outer(&mut self, depth: usize, name: &Str, value: &Expr) -> Result<Val> {
        let Some(around) = depth.checked_sub(1) else {
            return self.lower(value);
        };
        if let Some((_, v)) = self.frame_ref().outer.iter().find(|(n, _)| n == name) {
            return Ok(*v);
        }
        let inner = self.frames.pop();
        let src = self.outer(around, name, value);
        self.frames.extend(inner);
        let src = src?;
        let (_, t) = self.param(name, src.ty);
        let v = Val { t, ..src };
        self.frame().captures.push(src.t);
        self.frame().outer.push((name.clone(), v));
        let inside = self.frame().inside;
        self.show(name, t, src.ty, inside, Pos::default());
        Ok(v)
    }

    /// The value of a name.
    pub(super) fn read(&mut self, at: Point, id: LocalId) -> Result<Val> {
        self.read_in(self.frames.len() - 1, at, id)
    }

    /// `v` of the function at `depth`, captured by each one inside it and
    /// then by the one being written, where it is a parameter called `name`.
    pub(super) fn carry(&mut self, depth: usize, v: Val, name: &str) -> Val {
        let inner: Vec<Frame> = self.frames.drain(depth + 1..).collect();
        let mut t = v.t;
        for frame in inner {
            self.frames.push(frame);
            t = self.carried(t, name, v.ty);
        }
        Val { t, ty: v.ty }
    }

    /// A parameter that is `t` of the function around.
    fn carried(&mut self, t: Temp, name: &str, ty: Ty) -> Temp {
        let own = self.param(name, ty).1;
        self.frame().captures.push(t);
        own
    }

    /// The value of a name in the function at `depth`, which captures it from
    /// the one around when it is not its own.
    fn read_in(&mut self, depth: usize, at: Point, id: LocalId) -> Result<Val> {
        // The functions inside are put aside, so that what is added here goes
        // to the one at `depth`.
        let inner: Vec<Frame> = self.frames.drain(depth + 1..).collect();
        let v = self.read_here(depth, at, id);
        self.frames.extend(inner);
        v
    }

    fn read_here(&mut self, depth: usize, at: Point, id: LocalId) -> Result<Val> {
        match self.frame().places.get(&id).copied() {
            Some(Place::Temp(t, ty)) => return Ok(Val { t, ty }),
            Some(Place::Param(sym, ty)) => {
                let t = self.temp(ty);
                let pos = self.pos(at);
                self.emit(Instr::Ref(Ref {
                    pos,
                    dst: t,
                    kind: RefKind::Local,
                    sym,
                    keeps: false,
                }));
                return Ok(Val { t, ty });
            }
            None => {}
        }
        let Some(outer) = depth.checked_sub(1) else {
            return gap("a name read before it is bound");
        };
        let src = self.read_in(outer, at, id)?;
        if self.is(src.ty, &Type::Unit) {
            return Ok(self.unit_const(at));
        }
        let name = self
            .body
            .as_ref()
            .and_then(|b| b.locals.get(id.0 as usize))
            .map(|l| l.name.clone());
        let name = name.unwrap_or_else(|| "".into());
        let (_, t) = self.param(&name, src.ty);
        self.frame().captures.push(src.t);
        self.frame().places.insert(id, Place::Temp(t, src.ty));
        // The functions that make what a call of it leaves out come with it.
        if let Some(all) = self.frames[outer].supplied.get(&src.t).cloned() {
            let mut supplied = Vec::new();
            for (i, made) in all.into_iter().enumerate() {
                supplied.push(made.map(|made| {
                    let name = format!("{name}\0default{i}");
                    let t = self.carried(made.t, &name, made.ty);
                    Val { t, ..made }
                }));
            }
            self.frame().supplied.insert(t, supplied);
        }
        let text = self.pool.str(&name);
        let decl = self.frames[outer]
            .vars
            .iter()
            .rev()
            .find(|v| v.name == text && v.temp == src.t)
            .map(|v| v.decl);
        let inside = self.frame().inside;
        self.show(&name, t, src.ty, inside, decl.unwrap_or_default());
        Ok(Val { t, ty: src.ty })
    }
}

/// `if test break … else rest end` at the end of a callback as a guard and
/// the rest after it.
fn signal_guard<'a>(mut lead: Vec<Node<'a>>, tail: Node<'a>) -> (Vec<Node<'a>>, Node<'a>) {
    let Node::Expr(e) = tail else {
        return (lead, tail);
    };
    let ExprKind::If(i) = &e.kind else {
        return (lead, tail);
    };
    let (Cond::Holds(_), ExprKind::Block(then)) = (&i.cond, &i.then.kind) else {
        return (lead, tail);
    };
    let Some(Expr {
        kind: ExprKind::Block(other),
        ..
    }) = &i.otherwise
    else {
        return (lead, tail);
    };
    match exits::split(then).1 {
        Node::Expr(Expr {
            kind: ExprKind::Break(_) | ExprKind::Continue,
            ..
        }) => {
            let (rest, end) = exits::split(other);
            lead.push(Node::Guard(e, i));
            lead.extend(rest);
            (lead, end)
        }
        _ => (lead, tail),
    }
}

/// What the pattern of a binding with a fallback binds.
pub(super) enum Bound {
    Nothing,
    Name(LocalId),
    Pattern(Pattern),
}
