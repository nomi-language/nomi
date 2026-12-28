//! What always leaves a block, and what stands where nothing reaches it.
//!
//! A statement leaves when it is a `return`, a `break` or a `continue`, a
//! loop that nothing ends, a block, an `if` or a `case` every path of which
//! leaves, or one that always evaluates something that does. The body stage
//! asks the same of a block's last statement, whose block has no value.

use nomi_syntax::ast::{Block, If, Node, NodeId, NodeKind, TestDecl};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::body::syntax::{operands, starts_at};
use crate::diagnostic::Problem;

use super::{At, Rules};

/// How a statement that always leaves may do so. Empty when it may not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exits(u8);

impl Exits {
    const NONE: Exits = Exits(0);
    const RETURN: Exits = Exits(1);
    const BREAK: Exits = Exits(2);
    const CONTINUE: Exits = Exits(4);
    pub(crate) const NEVER: Exits = Exits(8);
    const TRAP: Exits = Exits(16);

    pub fn any(self) -> bool {
        self != Exits::NONE
    }

    /// Whether a `return`, a `break` or a `continue` is among them.
    pub fn jumps(self) -> bool {
        self.0 & (Exits::RETURN.0 | Exits::BREAK.0 | Exits::CONTINUE.0) != 0
    }

    /// All that `paths` leave by, when each of them does.
    fn every(paths: impl IntoIterator<Item = Exits>) -> Exits {
        let mut all = Exits::NONE;
        for path in paths {
            if !path.any() {
                return Exits::NONE;
            }
            all.0 |= path.0;
        }
        all
    }
}

/// How `node` always leaves. `never` says which calls do not return, and
/// `traps` whether an `unreachable` counts, which it does as a statement and
/// not as a value.
pub(crate) fn leaves(node: &Node, traps: bool, never: &dyn Fn(NodeId) -> bool) -> Exits {
    if let NodeKind::ExprStmt(x) = &node.kind {
        return leaves(&x.expr, traps, never);
    }
    let itself = region(node, traps, never);
    if itself.any() {
        return itself;
    }
    let operands = operands(node).into_iter();
    let mut found = operands.map(|x| leaves(x, false, never));
    found.find(|x| x.any()).unwrap_or(Exits::NONE)
}

/// Whether a block always leaves.
pub(crate) fn block_leaves(block: &Block, never: &dyn Fn(NodeId) -> bool) -> bool {
    block.stmts.iter().any(|x| leaves(x, true, never).any())
}

/// [`leaves`], for what itself is a way out and not only holds one.
fn region(node: &Node, traps: bool, never: &dyn Fn(NodeId) -> bool) -> Exits {
    let within = |x: &Block| {
        let mut found = x.stmts.iter().map(|x| leaves(x, traps, never));
        found.find(|x| x.any()).unwrap_or(Exits::NONE)
    };
    match &node.kind {
        NodeKind::ExprStmt(x) => region(&x.expr, traps, never),
        NodeKind::Return(_) => Exits::RETURN,
        NodeKind::Break(_) => Exits::BREAK,
        NodeKind::Continue(_) => Exits::CONTINUE,
        NodeKind::Unreachable(_) if traps => Exits::TRAP,
        NodeKind::Call(_) if never(node.head.id) => Exits::NEVER,
        NodeKind::ConcurrentBlock(x) => within(&x.body.kind),
        NodeKind::Block(x) => within(x),
        NodeKind::If(If {
            then,
            otherwise: Some(otherwise),
            ..
        }) => Exits::every([within(&then.kind), leaves(otherwise, traps, never)]),
        NodeKind::Case(x) => Exits::every(
            x.branches
                .iter()
                .map(|x| leaves(&x.kind.body, traps, never)),
        ),
        _ => Exits::NONE,
    }
}

/// What the statement above one that nothing reaches is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Above {
    /// `return`, or `unreachable` with its marks.
    Exit(&'static str),
    Loop,
    /// `if`, every branch of which leaves.
    Branches(&'static str, &'static str),
    Block,
    /// One that holds what leaves.
    Statement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Useless {
    Unreachable {
        above: Above,
        exits: Exits,
    },
    /// A `with` that ends its block.
    With,
}

impl Useless {
    pub fn code(&self) -> &'static str {
        match self {
            Useless::Unreachable { .. } => "unreachable-code",
            Useless::With => "useless-with",
        }
    }

    pub fn message(&self) -> String {
        let Useless::Unreachable { above, exits } = self else {
            return "this `with` has nothing after it in its block to apply to".into();
        };
        let verb = match *exits {
            Exits::RETURN => "returns",
            Exits::BREAK => "breaks",
            Exits::CONTINUE => "continues",
            Exits::NEVER => "loops forever",
            Exits::TRAP => "traps",
            _ => "exits",
        };
        match above {
            Above::Exit(what) => format!("unreachable code after {what}"),
            Above::Loop => "unreachable code after a loop that never breaks".into(),
            Above::Branches(what, each) => {
                format!("unreachable code: the `{what}` above {verb} in every {each}")
            }
            Above::Block => format!("unreachable code: the block above always {verb}"),
            Above::Statement => format!("unreachable code: the statement above always {verb}"),
        }
    }
}

/// What `stmt` is to the statement after it. `itself` is whether it is a way
/// out and not only holds one.
fn above(stmt: &Node, itself: bool) -> Above {
    if !itself {
        return Above::Statement;
    }
    match &stmt.kind {
        NodeKind::ExprStmt(x) => above(&x.expr, itself),
        NodeKind::Return(_) => Above::Exit("return"),
        NodeKind::Break(_) => Above::Exit("break"),
        NodeKind::Continue(_) => Above::Exit("continue"),
        NodeKind::Unreachable(_) => Above::Exit("`unreachable`"),
        NodeKind::Call(_) => Above::Loop,
        NodeKind::If(_) => Above::Branches("if", "branch"),
        NodeKind::Case(_) => Above::Branches("case", "arm"),
        _ => Above::Block,
    }
}

impl<'a> Rules<'_, 'a> {
    /// Reports in each block the first statement that nothing reaches, or
    /// else a `with` that ends it. A block comes after those it holds.
    pub(super) fn block_statements(&mut self) {
        let mut found = Vec::new();
        for node in self.tree() {
            self.blocks(At::node(node), None, &mut found);
        }
        for (pos, what) in found {
            self.report(pos, Problem::Useless(what));
        }
    }

    /// `setup` is the block of a group's `setup`, whose `with` is for the
    /// tests after it.
    fn blocks(&self, at: At<'a>, setup: Option<NodeId>, found: &mut Vec<(Pos, Useless)>) {
        let setup = match cast::<TestDecl>(at.shape) {
            Some(x) => x.setup.as_ref().map(|x| x.head.id),
            None => setup,
        };
        at.below(&mut |x| {
            self.blocks(x, setup, found);
            if let Some(block) = cast::<Block>(x.shape) {
                let of_setup = x.head.is_some_and(|x| Some(x.id) == setup);
                found.extend(self.useless(block, of_setup));
            }
        });
    }

    fn useless(&self, block: &Block, of_setup: bool) -> Option<(Pos, Useless)> {
        let calls = &self.program().elaboration.calls;
        let never = |id| {
            let call = calls.get(&(self.file, id));
            call.is_some_and(|x| x.never_returns)
        };
        let mut stmts = block.stmts.iter().enumerate();
        let first = stmts.find_map(|(i, x)| {
            let exits = leaves(x, true, &never);
            exits.any().then_some((i, x, exits))
        });
        if let Some((i, stmt, exits)) = first {
            if let Some(next) = block.stmts.get(i + 1) {
                let above = above(stmt, region(stmt, true, &never).any());
                let pos = match &next.kind {
                    NodeKind::ExprStmt(x) => starts_at(&x.expr),
                    _ => next.head.pos,
                };
                return Some((pos, Useless::Unreachable { above, exits }));
            }
        }
        let last = block.stmts.last()?;
        let ends = matches!(last.kind, NodeKind::With(_)) && !of_setup;
        ends.then_some((last.head.pos, Useless::With))
    }
}
