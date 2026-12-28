//! A `return` that ends a body where the body ends anyway.
//!
//! It is read off the text alone, and so are the bodies of what is refused.

use nomi_syntax::ast::{
    Block, Case, FuncDef, If, InterfaceMethod, Lambda, Node, NodeKind, TestDecl,
};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::diagnostic::Problem;

use super::Rules;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Idle {
    /// The last statement of `owner`, as a message names it.
    Return {
        owner: Box<str>,
        /// Whether it is all there is of the body.
        alone: bool,
    },
    /// An `if` or a `case` no branch of which does anything.
    Branches(&'static str),
}

impl Idle {
    pub fn code(&self) -> &'static str {
        match self {
            Idle::Return { .. } => "useless-return",
            Idle::Branches(_) => "",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Idle::Return { owner, .. } => {
                format!("this `return` does nothing: it is the last statement of {owner}")
            }
            Idle::Branches(what) => {
                format!("this `{what}` does nothing: every branch returns and nothing follows it")
            }
        }
    }
}

/// What is last in one body.
struct Tail<'t> {
    owner: Box<str>,
    /// Whether it is a test's, which an assertion gives no value.
    of_test: bool,
    /// Whether the statement being looked at is all there is of the body.
    alone: bool,
    found: &'t mut Vec<(Pos, Idle)>,
}

impl Tail<'_> {
    fn block(&mut self, x: &Block) {
        let Some((last, before)) = x.stmts.split_last() else {
            return;
        };
        match &last.kind {
            // After a statement with a value it is what leaves the value out.
            NodeKind::Return(x) if before.last().is_none_or(|x| !self.has_value(x)) => {
                if x.value.is_none() {
                    self.idle(last.head.pos);
                }
            }
            NodeKind::Return(_) => {}
            NodeKind::ExprStmt(x) => self.expr(&x.expr),
            _ => self.expr(last),
        }
    }

    fn idle(&mut self, pos: Pos) {
        let (owner, alone) = (self.owner.clone(), self.alone);
        self.found.push((pos, Idle::Return { owner, alone }));
    }

    fn has_value(&self, stmt: &Node) -> bool {
        match &stmt.kind {
            NodeKind::ExprStmt(x) => self.has_value(&x.expr),
            NodeKind::Dbg(_) => true,
            NodeKind::Assertion(_) => !self.of_test,
            NodeKind::Binary(x) => x.op.0 == "|>" && self.has_value(&x.right),
            _ => false,
        }
    }

    fn expr(&mut self, node: &Node) {
        self.alone = false;
        let pos = node.head.pos;
        match &node.kind {
            NodeKind::Block(x) => self.block(x),
            NodeKind::If(x) if if_is_idle(x) => self.found.push((pos, Idle::Branches("if"))),
            NodeKind::If(x) => {
                self.block(&x.then.kind);
                if let Some(otherwise) = &x.otherwise {
                    self.expr(otherwise);
                }
            }
            NodeKind::Case(x) if case_is_idle(x) => {
                self.found.push((pos, Idle::Branches("case")));
            }
            NodeKind::Case(x) => {
                for body in x.branches.iter().map(|x| &x.kind.body) {
                    match &body.kind {
                        NodeKind::Return(x) if x.value.is_none() => self.idle(body.head.pos),
                        _ => self.expr(body),
                    }
                }
            }
            _ => {}
        }
    }
}

/// What a branch that does nothing is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Empty {
    Nothing,
    Return,
}

/// None for a branch that does something.
fn emptiness(node: &Node) -> Option<Empty> {
    match &node.kind {
        NodeKind::TypeIdent(x) if &*x.name == "Unit" => Some(Empty::Nothing),
        NodeKind::Return(x) if x.value.is_none() => Some(Empty::Return),
        NodeKind::Block(x) => block_emptiness(x),
        _ => None,
    }
}

fn block_emptiness(x: &Block) -> Option<Empty> {
    match &x.stmts[..] {
        [] => Some(Empty::Nothing),
        [one] => emptiness(one),
        _ => None,
    }
}

/// Whether no branch does anything and one is there only to return.
fn idle(branches: impl IntoIterator<Item = Option<Empty>>) -> bool {
    let all: Option<Vec<Empty>> = branches.into_iter().collect();
    all.is_some_and(|x| x.contains(&Empty::Return))
}

fn if_is_idle(x: &If) -> bool {
    let mut branches = vec![block_emptiness(&x.then.kind)];
    let mut next = x.otherwise.as_deref();
    while let Some(node) = next.take() {
        match &node.kind {
            NodeKind::If(x) => {
                branches.push(block_emptiness(&x.then.kind));
                next = x.otherwise.as_deref();
            }
            NodeKind::Block(x) => branches.push(block_emptiness(x)),
            _ => return false,
        }
    }
    idle(branches)
}

fn case_is_idle(x: &Case) -> bool {
    idle(x.branches.iter().map(|x| emptiness(&x.kind.body)))
}

impl Rules<'_, '_> {
    pub(super) fn idle_returns(&mut self) {
        let mut found = Vec::new();
        self.every(&mut |at| {
            let mut of = |block: &Block, owner: String, of_test| {
                let mut tail = Tail {
                    owner: owner.into(),
                    of_test,
                    alone: block.stmts.len() == 1,
                    found: &mut found,
                };
                tail.block(block);
            };
            if let Some(x) = cast::<FuncDef>(at.shape) {
                if let Some(body) = &x.body {
                    of(&body.kind, format!("`{}`", x.name), false);
                }
            } else if let Some(x) = cast::<InterfaceMethod>(at.shape) {
                if let Some(NodeKind::Block(body)) = x.body.as_ref().map(|x| &x.kind) {
                    of(body, format!("`{}`", x.name), false);
                }
            } else if let Some(x) = cast::<Lambda>(at.shape) {
                of(&x.body.kind, "this lambda".into(), false);
            } else if let Some(x) = cast::<TestDecl>(at.shape).filter(|x| !x.group) {
                if let Some(body) = &x.body {
                    of(&body.kind, format!("test {:?}", x.name), true);
                }
            }
        });
        for (pos, what) in found {
            self.report(pos, Problem::Idle(what));
        }
    }
}
