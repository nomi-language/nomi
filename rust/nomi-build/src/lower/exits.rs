//! Which code leaves the function, and what is still run before it does.
//!
//! `return`, `break`, `continue` and a call that never answers leave from
//! wherever they stand: in `f(a(), return 1)` the call to `f` is never made.
//! So a block is cut at the first statement with such an operand. What the
//! statement evaluates before it is kept as statements of their own, and the
//! part that leaves becomes the block's end.

use std::collections::HashSet;

use crate::body::*;
use crate::input::Point;

/// A thing a block holds, where it is lowered.
#[derive(Clone, Copy, Debug)]
pub enum Node<'a> {
    Expr(&'a Expr),
    Stmt(&'a Stmt),
    /// `if` with its `else` left out: what is in the `else` follows it.
    Guard(&'a Expr, &'a If),
    /// The Unit a block answers when it ends in no value.
    Unit(Point),
}

impl Node<'_> {
    pub fn pos(&self) -> Point {
        match self {
            Node::Expr(e) | Node::Guard(e, _) => e.pos,
            Node::Stmt(s) => s.pos,
            Node::Unit(p) => *p,
        }
    }

    /// Where a debugger stops for it.
    pub fn mark(&self) -> Option<Point> {
        match self {
            Node::Expr(e) | Node::Guard(e, _) => e.span.map(|s| s.start),
            Node::Stmt(s) => s.mark,
            Node::Unit(_) => None,
        }
    }
}

/// What is evaluated whenever `e` is, in the order it is.
pub fn operands(e: &Expr) -> Vec<&Expr> {
    let seqs = |s: &'_ Seqs| -> Vec<usize> { s.spreads.iter().map(|&(at, _)| at).collect() };
    match &e.kind {
        ExprKind::Interp(parts) => holes(parts),
        ExprKind::Group(e)
        | ExprKind::Tagged(e)
        | ExprKind::Not(e)
        | ExprKind::Negate(e)
        | ExprKind::BitNot(e)
        | ExprKind::Is(e, _)
        | ExprKind::Field(e, _)
        | ExprKind::Piped(e, ..)
        | ExprKind::In(e, _)
        | ExprKind::Try(e, ..)
        | ExprKind::Must(e, _)
        | ExprKind::Dbg(e, _)
        | ExprKind::Tap(e, ..)
        | ExprKind::Held(_, e, _)
        | ExprKind::Ascribe(e) => vec![e],
        ExprKind::Assert(a) => vec![&a.value],
        ExprKind::After(first, e) => vec![first, e],
        ExprKind::Pipe(e, ..) => match e.kind {
            // A pipe into a call evaluates the call's arguments, and any
            // other stage is one of the value alone.
            ExprKind::Call(_) | ExprKind::Make(_) => operands(e),
            _ => vec![e],
        },
        ExprKind::And(l, _) | ExprKind::Or(l, _) => vec![l],
        ExprKind::Arith(_, l, r)
        | ExprKind::Join(l, r)
        | ExprKind::Operator(_, _, l, r)
        | ExprKind::Compare(_, _, l, r) => vec![l, r],
        ExprKind::If(i) => match &i.cond {
            Cond::Holds(c) | Cond::Matches(_, c) => vec![c],
        },
        ExprKind::Case(c) => c.subject.iter().collect(),
        ExprKind::Call(c) => {
            let mut out: Vec<&Expr> = Vec::new();
            if let Callee::Value(f) = &c.callee {
                if !matches!(f.0.kind, ExprKind::Local(_) | ExprKind::Instance(..)) {
                    out.push(&f.0);
                }
            }
            for &i in &c.order {
                if let Arg::Value(e) = &c.args[i] {
                    out.push(e);
                }
            }
            out
        }
        ExprKind::Make(m) => match &**m {
            Make::Struct(_, fields, _) | Make::VariantFields(_, _, fields, _) => {
                fields.iter().map(|(_, e)| e).collect()
            }
            Make::Bare(..) => Vec::new(),
            Make::Variant(_, _, args) | Make::Wrapper(args) => args.iter().collect(),
        },
        ExprKind::Update(u) => {
            let mut out = vec![&u.base];
            out.extend(u.fields.iter().map(|(_, e)| e));
            out
        }
        ExprKind::Tuple(items) => items.iter().collect(),
        ExprKind::Record(fields) => fields.iter().map(|(_, e)| e).collect(),
        ExprKind::List(s) | ExprKind::Vector(s) | ExprKind::Set(s) => {
            let at = seqs(s);
            let mut out = Vec::new();
            for i in 0..=s.items.len() {
                out.extend(
                    at.iter()
                        .zip(&s.spreads)
                        .filter(|(&a, _)| a == i)
                        .map(|(_, (_, e))| e),
                );
                out.extend(s.items.get(i));
            }
            out
        }
        ExprKind::Map(entries, spreads, _) => {
            let mut out = Vec::new();
            for i in 0..=entries.len() {
                out.extend(spreads.iter().filter(|(at, _)| *at == i).map(|(_, e)| e));
                out.extend(entries.get(i).into_iter().flat_map(|(k, v)| [k, v]));
            }
            out
        }
        ExprKind::Rule(rule, value) => vec![rule, value],
        ExprKind::Literal(l) => holes(&l.parts),
        ExprKind::Range(a, b, _) => a.iter().chain(b).map(|e| &**e).collect(),
        ExprKind::Return(v) | ExprKind::Break(v) => v.iter().map(|e| &**e).collect(),
        _ => Vec::new(),
    }
}

fn holes(parts: &[Part]) -> Vec<&Expr> {
    let mut out = Vec::new();
    for p in parts {
        if let Part::Hole(e) = p {
            out.push(e);
        }
    }
    out
}

/// The values the statements of `block` work out.
pub fn values(block: &Block) -> Vec<&Expr> {
    block.stmts.iter().flat_map(values_of).collect()
}

fn values_of(s: &Stmt) -> Vec<&Expr> {
    let mut out: Vec<&Expr> = stmt_value(s).into_iter().collect();
    if let StmtKind::Match(m) = &s.kind {
        match &m.otherwise {
            Some((_, Otherwise::Block(e))) => out.push(e),
            Some((_, Otherwise::Arms(arms))) => out.extend(arms_of(arms)),
            None => {}
        }
    }
    out
}

fn arms_of(arms: &[Arm]) -> Vec<&Expr> {
    let mut out = Vec::new();
    for a in arms {
        if let Test::Holds(e) = &a.test {
            out.push(e);
        }
        out.extend(a.guard.iter().chain([&a.body]));
    }
    out
}

/// The calls of `body` after which nothing is left to do: what a function
/// answers with no deferred call still to run. `answers`: the body is a
/// function's own.
pub fn last_calls(body: &Body, answers: bool) -> HashSet<*const Call> {
    let mut found = Last(HashSet::new());
    for before in &body.before {
        match before {
            Before::Row(_, e, _) => found.of(e, false, false),
            Before::Setup(s) => found.block(&s.block, false, false),
            Before::Context(_) => {}
        }
    }
    found.block(&body.block, answers, false);
    found.0
}

/// Whether `e` is the condition of the arm `a`.
fn is_test(a: &Arm, e: &Expr) -> bool {
    matches!(&a.test, Test::Holds(test) if std::ptr::eq(test, e))
}

struct Last(HashSet<*const Call>);

impl Last {
    /// `end`: the function answers what the block does. `waits`: a deferred
    /// call is still to run.
    fn block(&mut self, block: &Block, end: bool, mut waits: bool) {
        for (i, s) in block.stmts.iter().enumerate() {
            match &s.kind {
                StmtKind::Expr(e) => self.of(e, end && i + 1 == block.stmts.len(), waits),
                StmtKind::Func(_, l) => self.block(&l.block, true, false),
                // A call in what is asserted is no last call.
                StmtKind::AssertMatch(_) => {}
                _ => values_of(s)
                    .into_iter()
                    .for_each(|e| self.of(e, false, waits)),
            }
            match &s.kind {
                StmtKind::Subtests(rows) => {
                    let name = rows.name.iter();
                    name.for_each(|(e, _)| self.of(e, false, waits));
                    self.block(&rows.body, false, waits);
                }
                StmtKind::Defer { .. } => waits = true,
                _ => {}
            }
        }
    }

    fn of(&mut self, e: &Expr, end: bool, waits: bool) {
        match &e.kind {
            ExprKind::Group(e) => return self.of(e, end, waits),
            ExprKind::Pipe(stage, ..) => return self.of(stage, end, waits),
            ExprKind::Block(b) => return self.block(b, end, waits),
            ExprKind::Lambda(l) => return self.block(&l.block, true, false),
            ExprKind::Return(value) => {
                return value.iter().for_each(|v| self.of(v, true, waits));
            }
            // None of these is looked in, so a function written in one has no
            // last call.
            ExprKind::Concurrent(..)
            | ExprKind::Assert(_)
            | ExprKind::Break(_)
            | ExprKind::Tagged(_)
            | ExprKind::Literal(_) => return,
            ExprKind::Call(c) if end && !waits && c.through != Through::Unnamed => {
                self.0.insert(std::ptr::from_ref(c));
            }
            _ => {}
        }
        for part in parts(e) {
            // The condition of an arm is not looked in.
            if matches!(&e.kind, ExprKind::Case(c) if c.arms.iter().any(|a| is_test(a, part))) {
                continue;
            }
            let ends = ends(e).into_iter().any(|x| std::ptr::eq(part, x));
            self.of(part, end && ends, waits);
        }
    }
}

/// The parts of `e` that are evaluated last, whose value is its own.
fn ends(e: &Expr) -> Vec<&Expr> {
    match &e.kind {
        ExprKind::Group(e) | ExprKind::Pipe(e, ..) => vec![e],
        ExprKind::And(_, r) | ExprKind::Or(_, r) => vec![r],
        ExprKind::If(i) => std::iter::once(&i.then).chain(&i.otherwise).collect(),
        ExprKind::Case(c) => c.arms.iter().map(|a| &a.body).collect(),
        _ => Vec::new(),
    }
}

/// The blocks that `e` is or ends in. When a function returns `e`, it returns
/// as each of them ends.
pub fn ending_blocks(e: &Expr) -> Vec<*const Block> {
    let mut found = Vec::new();
    let mut left = vec![e];
    while let Some(e) = left.pop() {
        match &e.kind {
            ExprKind::Block(b) | ExprKind::Concurrent(_, b) => {
                found.push(std::ptr::from_ref(b));
                if let Some(StmtKind::Expr(e)) = b.stmts.last().map(|s| &s.kind) {
                    left.push(e);
                }
            }
            ExprKind::Ascribe(e) | ExprKind::After(_, e) => left.push(e),
            _ => left.extend(ends(e)),
        }
    }
    found
}

/// The call whose answer `value`, one that nothing reads, is.
pub fn unread_call(value: &Expr) -> Option<&Call> {
    match &value.kind {
        ExprKind::Call(c) => Some(c),
        ExprKind::Group(e)
        | ExprKind::Pipe(e, ..)
        | ExprKind::Piped(e, ..)
        | ExprKind::Try(e, ..) => unread_call(e),
        _ => None,
    }
}

/// Every part of `e` but a function's body: what [`operands`] has, and what
/// is evaluated only sometimes.
pub fn parts(e: &Expr) -> Vec<&Expr> {
    if let ExprKind::Pipe(stage, ..) = &e.kind {
        return vec![stage];
    }
    let mut out = operands(e);
    match &e.kind {
        ExprKind::And(_, r) | ExprKind::Or(_, r) => out.push(r),
        ExprKind::If(i) => out.extend(std::iter::once(&i.then).chain(&i.otherwise)),
        ExprKind::Case(c) => out.extend(arms_of(&c.arms)),
        ExprKind::Block(b) | ExprKind::Concurrent(_, b) => out.extend(values(b)),
        ExprKind::Tap(_, _, call) => out.push(call),
        _ => {}
    }
    out
}

/// Whether a `break` or a `continue` in `block` is for what calls it.
pub fn block_signals(block: &Block) -> bool {
    fn signals(e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Break(_) | ExprKind::Continue)
            || parts(e).into_iter().any(signals)
    }
    values(block).into_iter().any(signals)
}

/// Whether `e` leaves every time: it is what leaves, or each of its arms
/// ends in it.
pub fn exits(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue => true,
        ExprKind::Call(c) => c.never,
        ExprKind::Block(b) | ExprKind::Concurrent(_, b) => b.stmts.iter().any(stmt_leaves),
        ExprKind::If(i) => match &i.otherwise {
            Some(other) => leaves(&i.then) && leaves(other),
            None => false,
        },
        ExprKind::Case(c) => !c.arms.is_empty() && c.arms.iter().all(|a| leaves(&a.body)),
        _ => false,
    }
}

fn leaves(e: &Expr) -> bool {
    exits(e) || operands(e).into_iter().any(leaves)
}

pub fn stmt_value(s: &Stmt) -> Option<&Expr> {
    match &s.kind {
        StmtKind::Expr(e) => Some(e),
        StmtKind::Bind(b) => Some(&b.value),
        StmtKind::Match(m) => Some(&m.value),
        StmtKind::Defer { call, .. } => Some(call),
        StmtKind::With { value, .. } => Some(value),
        StmtKind::AssertMatch(m) => Some(&m.value),
        StmtKind::Subtests(s) => Some(&s.rows),
        StmtKind::Func(..) | StmtKind::Nothing => None,
    }
}

fn stmt_leaves(s: &Stmt) -> bool {
    stmt_value(s).is_some_and(leaves)
}

/// The operand of `e` that leaves, `e` itself when it does, and what is
/// evaluated before it for an effect it may have.
pub fn leaving_operand(e: &Expr) -> Option<(Vec<&Expr>, &Expr)> {
    if let ExprKind::Return(Some(v)) | ExprKind::Break(Some(v)) = &e.kind {
        if !exits(v) && leaves(v) {
            return leaving_operand(v);
        }
    }
    if exits(e) {
        return Some((Vec::new(), e));
    }
    let mut before = Vec::new();
    for operand in operands(e) {
        if let Some((prefix, region)) = leaving_operand(operand) {
            before.extend(prefix);
            return Some((before, region));
        }
        let silent = matches!(
            operand.kind,
            ExprKind::Local(_)
                | ExprKind::Instance(..)
                | ExprKind::Once(_)
                | ExprKind::Func(_)
                | ExprKind::Forward(_)
                | ExprKind::Outer(..)
                | ExprKind::Lambda(_)
                | ExprKind::Int(_)
                | ExprKind::BigInt(_)
                | ExprKind::Embedded(_)
                | ExprKind::Float(_)
                | ExprKind::Bool(_)
                | ExprKind::Unit
                | ExprKind::Marker(_)
                | ExprKind::Witness(_)
        );
        if !silent {
            before.push(operand);
        }
    }
    None
}

/// Adds a statement that is not its block's last to `lead`. The end of the
/// block when the statement leaves.
fn lead<'a>(lead: &mut Vec<Node<'a>>, s: &'a Stmt) -> Option<Node<'a>> {
    let node = match &s.kind {
        StmtKind::Nothing if s.mark.is_none() => return None,
        StmtKind::Expr(e) if matches!(e.kind, ExprKind::Block(_)) => Node::Expr(e),
        StmtKind::Expr(e) => {
            if let Some((prefix, region)) = leaving_operand(e) {
                if !std::ptr::eq(region, e) {
                    lead.extend(prefix.into_iter().map(Node::Expr));
                    return Some(Node::Expr(region));
                }
            }
            Node::Expr(e)
        }
        _ => {
            if let Some((prefix, region)) = stmt_value(s).and_then(leaving_operand) {
                lead.extend(prefix.into_iter().map(Node::Expr));
                return Some(Node::Expr(region));
            }
            Node::Stmt(s)
        }
    };
    lead.push(node);
    None
}

/// The statements a block runs for what they do, and the one it ends in.
pub fn split(block: &Block) -> (Vec<Node<'_>>, Node<'_>) {
    let mut before = Vec::new();
    let Some((last, rest)) = block.stmts.split_last() else {
        return (before, Node::Unit(block.pos));
    };
    for s in rest {
        if let Some(end) = lead(&mut before, s) {
            return (before, end);
        }
    }
    let StmtKind::Expr(e) = &last.kind else {
        let end = lead(&mut before, last).unwrap_or(Node::Unit(last.pos));
        return (before, end);
    };
    if let Some((prefix, region)) = leaving_operand(e) {
        before.extend(prefix.into_iter().map(Node::Expr));
        return (before, Node::Expr(region));
    }
    (before, Node::Expr(e))
}

/// The block of `node`, when it is one and always leaves.
pub fn leaving_block<'a>(node: Node<'a>) -> Option<(Option<LocalId>, &'a Block)> {
    let Node::Expr(e) = node else {
        return None;
    };
    let (scope, block) = match &e.kind {
        ExprKind::Block(b) => (None, b),
        ExprKind::Concurrent(scope, b) => (Some(*scope), b),
        _ => return None,
    };
    match split(block).1 {
        Node::Expr(tail) if exits(tail) => Some((scope, block)),
        _ => None,
    }
}

/// Whether `node` ends in a call that never answers.
pub fn never_ends(node: Node<'_>) -> bool {
    let Node::Expr(e) = node else {
        return false;
    };
    match &e.kind {
        ExprKind::Call(c) => c.never,
        ExprKind::Block(b) | ExprKind::Concurrent(_, b) => never_ends(split(b).1),
        _ => false,
    }
}

/// Whether `node` is a `dbg`, alone or as a pipe's last stage.
pub fn ends_in_dbg(node: Node<'_>) -> bool {
    let Node::Expr(e) = node else {
        return false;
    };
    match &e.kind {
        ExprKind::Dbg(..) => true,
        ExprKind::Pipe(e, ..) => matches!(e.kind, ExprKind::Dbg(..)),
        _ => false,
    }
}
