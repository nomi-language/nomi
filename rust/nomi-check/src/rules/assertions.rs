//! An `assert` or a `refute` whose value something else takes.
//!
//! One stands as its own statement, as a binding's value or as the body of a
//! `case`'s arm. The operand of an operator, a stage of a pipe and what is
//! worked out where no function runs have rules of their own.

use nomi_syntax::ast::{
    Assertion, Binary, Binding, Block, Case, ExprStmt, Node, NodeId, NodeKind, OnceBinding, Param,
    PatternBinding, PatternDestructure, StructField, Subtests, Unary,
};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::body::{asserting, ungrouped};
use crate::diagnostic::Problem;
use crate::misshapen::Misshapen;
use crate::table::{HashMap, HashSet};

use super::Rules;

impl Rules<'_, '_> {
    pub(super) fn assertions(&mut self) {
        let mut stands: HashSet<NodeId> = HashSet::default();
        // The word of the assertion that each is the subject of.
        let mut within: HashMap<NodeId, &'static str> = HashMap::default();
        let mut found = Vec::new();
        for node in self.tree() {
            stands.insert(node.head.id);
            walk(node.view(), &mut |head, shape| {
                let mut stand = |x: Option<&Node>| stands.extend(x.map(|x| x.head.id));
                // `ok = (assert x)` makes an operand of it.
                if let Some(x) = cast::<Block>(shape) {
                    x.stmts.iter().for_each(|x| stand(Some(x)));
                } else if let Some(x) = cast::<ExprStmt>(shape) {
                    stand(Some(&x.expr));
                } else if let Some(x) = cast::<Binding>(shape) {
                    stand(Some(&x.value));
                } else if let Some(x) = cast::<PatternBinding>(shape) {
                    stand(Some(&x.value));
                } else if let Some(x) = cast::<PatternDestructure>(shape) {
                    stand(Some(&*x.value).filter(|_| x.assert_pos == Pos::default()));
                } else if let Some(x) = cast::<Case>(shape) {
                    x.branches.iter().for_each(|x| stand(Some(&x.kind.body)));
                } else if let Some(x) = cast::<Unary>(shape) {
                    stand(Some(ungrouped(&x.right)));
                } else if let Some(x) = cast::<Binary>(shape) {
                    stand(Some(ungrouped(&x.left)).filter(|_| x.op.0 != "|>"));
                    stand(Some(ungrouped(&x.right)));
                } else if let Some(x) = cast::<Subtests>(shape) {
                    stand(x.name.as_deref().map(ungrouped));
                } else if let Some(x) = cast::<Param>(shape) {
                    stand(x.default.as_deref().map(ungrouped));
                } else if let Some(x) = cast::<StructField>(shape) {
                    stand(x.default.as_deref().map(ungrouped));
                } else if let Some(x) = cast::<OnceBinding>(shape) {
                    stand(Some(ungrouped(&x.value)));
                } else if let (Some(x), Some(head)) = (cast::<Assertion>(shape), head) {
                    let subject = x.expr.as_deref().map(ungrouped);
                    if let Some(NodeKind::Assertion(_)) = subject.map(|x| &x.kind) {
                        within.extend(subject.map(|of| (of.head.id, asserting(x))));
                    }
                    if !stands.contains(&head.id) {
                        let within = within.get(&head.id).copied();
                        let keyword = asserting(x);
                        found.push((head.pos, Misshapen::AssertionValue { keyword, within }));
                    }
                }
                true
            });
        }
        for (pos, what) in found {
            self.report(pos, Problem::Misshapen(what));
        }
    }
}
