//! What the formatter changes in the tree before it lays it out.
//!
//! Two rewrites say the same in fewer words ([`strip_tail_returns`] with
//! [`flatten_bodies`], and [`strip_annotations`]). Two move a comment to a
//! place a layout can write it ([`hoist_pattern_comments`],
//! [`gather_lambda_comments`]).

use nomi_syntax::ast::{
    Binary, BindingElse, Block, Case, CaseBranch, ExprStmt, ExternFunc, FuncDef, GroupSubtests,
    Head, If, InterfaceMethod, Is, ItemComments, KeywordDecl, Lambda, Node, NodeKind, Param,
    PatternBinding, PatternDestructure, StructPattern, Subtests, Syntax, TestDecl, Trivia,
    TypeKind,
};
use nomi_syntax::shape::{cast_mut, walk_mut, Field, Shape};

use crate::tree::{has_comment, holds_comment, is_blank, node_has_comment, type_text};

pub(crate) fn rewrite(nodes: &mut [Node]) {
    let mut each = |change: &mut dyn FnMut(&mut Head, &mut dyn Shape)| {
        for n in nodes.iter_mut() {
            walk_mut(&mut n.head, n.kind.inner_mut(), change);
        }
    };
    each(&mut |_, shape| strip_tail_returns(shape));
    each(&mut |_, shape| flatten_bodies(shape));
    each(&mut |_, shape| strip_annotations(shape));
    for n in nodes.iter_mut() {
        hoist_to_leading(&mut n.head, n.kind.inner_mut());
    }
    for n in nodes.iter_mut() {
        walk_mut(&mut n.head, n.kind.inner_mut(), &mut |_, shape| {
            gather_lambda_comments(shape);
        });
    }
}

/// Removes each `return` that is the last thing a function, a lambda or a
/// test does: the last expression of a body is its value.
fn strip_tail_returns(shape: &mut dyn Shape) {
    let function = Tail {
        in_test: false,
        keeps_values: false,
    };
    if let Some(v) = cast_mut::<FuncDef>(shape) {
        if let Some(body) = &mut v.body {
            function.block(&mut body.kind);
        }
    } else if let Some(v) = cast_mut::<Lambda>(shape) {
        function.block(&mut v.body.kind);
    } else if let Some(v) = cast_mut::<InterfaceMethod>(shape) {
        if let Some(NodeKind::Block(body)) = v.body.as_deref_mut().map(|n| &mut n.kind) {
            function.block(body);
        }
    } else if let Some(v) = cast_mut::<TestDecl>(shape) {
        if let (Some(body), false) = (&mut v.body, v.group) {
            let test = Tail {
                in_test: true,
                ..function
            };
            test.block(&mut body.kind);
        }
    }
}

/// The end of a body.
#[derive(Clone, Copy)]
struct Tail {
    /// A test has no result type, so its returns may differ in type.
    in_test: bool,
    /// Whether a `return` with a value stays: in the branches of a test's
    /// last `if`, which would have to agree on a type, and in an `if`
    /// without an `else`, which has no value.
    keeps_values: bool,
}

impl Tail {
    fn block(self, block: &mut Block) {
        while let Some(last) = block.stmts.last_mut() {
            match &mut last.kind {
                NodeKind::Return(v) if v.value.is_some() => {
                    if self.keeps_values {
                        return;
                    }
                    if let Some(mut expr) = v.value.take() {
                        self.expr(&mut expr);
                        last.kind = ExprStmt { expr }.into();
                    }
                    return;
                }
                NodeKind::Return(_) => {
                    let commented = node_has_comment(&last.head);
                    let before = block.stmts.iter().rev().nth(1);
                    if commented || !before.is_some_and(|n| self.is_unit(n)) {
                        return;
                    }
                    // The statement before is the last.
                    block.stmts.pop();
                }
                NodeKind::ExprStmt(v) => return self.expr(&mut v.expr),
                _ => return,
            }
        }
    }

    fn expr(self, n: &mut Node) {
        let branch = Tail {
            keeps_values: self.keeps_values || self.in_test,
            ..self
        };
        match &mut n.kind {
            NodeKind::Block(v) => self.block(v),
            NodeKind::If(v) => {
                let branch = Tail {
                    keeps_values: branch.keeps_values || lacks_else(v),
                    ..self
                };
                branch.block(&mut v.then.kind);
                if let Some(otherwise) = &mut v.otherwise {
                    branch.expr(otherwise);
                }
            }
            NodeKind::Case(v) => {
                for arm in &mut v.branches {
                    branch.arm(&mut arm.kind.body);
                }
            }
            _ => {}
        }
    }

    /// The body of an arm. `return value` as a whole body is `value`, with
    /// the comments of both.
    fn arm(self, body: &mut Node) {
        let NodeKind::Return(v) = &mut body.kind else {
            return self.expr(body);
        };
        let above = !body.head.comments().leading.is_empty();
        let both = |value: &mut Box<Node>| above && !value.head.comments().leading.is_empty();
        if self.keeps_values {
            return;
        }
        let Some(mut value) = v.value.take_if(|value| !both(value)) else {
            return;
        };
        let c = body.head.comments();
        if !c.leading.is_empty() || !c.trailing.is_empty() {
            let own = value.head.comments_mut();
            own.leading.extend(c.leading.iter().cloned());
            own.trailing.extend(c.trailing.iter().cloned());
        }
        self.expr(&mut value);
        *body = *value;
    }

    /// Whether a statement can be the body's value in place of a bare
    /// `return` after it. Any expression there is a `Unit` already, but for
    /// a `dbg` and an assertion. A test may end in an assertion.
    fn is_unit(self, n: &Node) -> bool {
        match &n.kind {
            NodeKind::Assertion(_) => self.in_test,
            NodeKind::ExprStmt(v) => match &v.expr.kind {
                NodeKind::Assertion(_) => self.in_test,
                _ => !ends_in_dbg(&v.expr),
            },
            _ => false,
        }
    }
}

fn ends_in_dbg(n: &Node) -> bool {
    match &n.kind {
        NodeKind::Dbg(_) => true,
        NodeKind::Binary(v) => v.op.0 == "|>" && ends_in_dbg(&v.right),
        _ => false,
    }
}

/// Whether an `if`, with each `else if`, has no last `else`.
fn lacks_else(v: &If) -> bool {
    match v.otherwise.as_deref().map(|n| &n.kind) {
        Some(NodeKind::If(next)) => lacks_else(next),
        otherwise => otherwise.is_none(),
    }
}

/// Makes a body whose only statement is a block that block's statements.
fn flatten_bodies(shape: &mut dyn Shape) {
    fn typed(block: &mut Syntax<Block>) {
        flatten(&mut block.head, &mut block.kind);
    }
    fn node(n: Option<&mut Box<Node>>) {
        if let Some(n) = n {
            if let NodeKind::Block(block) = &mut n.kind {
                flatten(&mut n.head, block);
            }
        }
    }
    if let Some(v) = cast_mut::<FuncDef>(shape) {
        if let Some(body) = &mut v.body {
            typed(body);
        }
    } else if let Some(v) = cast_mut::<Lambda>(shape) {
        typed(&mut v.body);
    } else if let Some(v) = cast_mut::<InterfaceMethod>(shape) {
        node(v.body.as_mut());
    } else if let Some(v) = cast_mut::<TestDecl>(shape) {
        match &mut v.body {
            _ if v.group => node(v.setup.as_mut()),
            Some(body) => typed(body),
            None => {}
        }
    } else if let Some(v) = cast_mut::<If>(shape) {
        typed(&mut v.then);
        node(v.otherwise.as_mut());
    } else if let Some(v) = cast_mut::<CaseBranch>(shape) {
        node(Some(&mut v.body));
    }
}

fn flatten(head: &mut Head, outer: &mut Block) {
    while let [stmt] = &mut *outer.stmts {
        let NodeKind::ExprStmt(expr) = &mut stmt.kind else {
            return;
        };
        let inner_head = &expr.expr.head;
        let NodeKind::Block(inner) = &mut expr.expr.kind else {
            return;
        };
        // What lasts to the end of its block, or names something in it, stays
        // in it.
        let is_bound = |n: &Node| {
            matches!(
                n.kind,
                NodeKind::Defer(_)
                    | NodeKind::With(_)
                    | NodeKind::FuncDef(_)
                    | NodeKind::ImportStmt(_)
                    | NodeKind::ImportBlock(_)
            )
        };
        if inner.stmts.is_empty()
            || inner.stmts.iter().any(is_bound)
            || has_comment(&stmt.head.comments().trailing)
            || has_comment(&inner_head.comments().leading)
        {
            return;
        }
        let comments = |trivia: &[Trivia]| -> Vec<Trivia> {
            trivia.iter().filter(|t| !is_blank(t)).cloned().collect()
        };
        let above = comments(&stmt.head.comments().leading);
        let below = comments(&inner_head.comments().trailing);
        let mut stmts = std::mem::take(&mut inner.stmts);
        if let (Some(first), false) = (stmts.first_mut(), above.is_empty()) {
            first.head.comments_mut().leading.splice(0..0, above);
        }
        if !below.is_empty() {
            head.comments_mut().trailing.splice(0..0, below);
        }
        outer.stmts = stmts;
    }
}

/// The parameters of a node that takes them, and whether it is a
/// declaration, which starts a line.
fn params(shape: &mut dyn Shape) -> (&mut [Param], bool) {
    // Each cast is asked for first, since a borrow it answers would last.
    macro_rules! params_of {
        ($($ty:ident $declares:literal),*) => {
            $(if cast_mut::<$ty>(shape).is_some() {
                return match cast_mut::<$ty>(shape) {
                    Some(v) => (&mut v.params, $declares),
                    None => (&mut [], false),
                };
            })*
        };
    }
    params_of!(
        FuncDef true,
        InterfaceMethod true,
        ExternFunc true,
        KeywordDecl true,
        Lambda false
    );
    (&mut [], false)
}

/// Removes a parameter's type when its pattern names it: `Dur(x): Dur`.
fn strip_annotations(shape: &mut dyn Shape) {
    if cast_mut::<KeywordDecl>(shape).is_some() {
        return;
    }
    for p in params(shape).0 {
        let named = p.destructure.as_deref().and_then(pattern_type);
        let is_named = p.type_annotation.as_deref().is_some_and(|ty| {
            named.as_deref() == Some(&*type_text(ty)) && !holds_comment(ty.view())
        });
        if is_named {
            p.type_annotation = None;
        }
    }
}

/// The type a pattern names. A name alone, `Label: Label`, is none: without
/// its annotation it is a parameter written as its type.
fn pattern_type(n: &Node) -> Option<String> {
    match &n.kind {
        NodeKind::EnumPattern(v) => match &v.variant.kind {
            TypeKind::SimpleType(t) if v.payload.is_some() || !v.binding.is_empty() => {
                Some(t.name.to_string())
            }
            TypeKind::QualifiedType(t) => Some(t.module.to_string()),
            _ => None,
        },
        NodeKind::StructPattern(v) => v.type_name.as_deref().map(type_text),
        _ => None,
    }
}

/// Moves each comment in the parentheses around a pattern to the last of the
/// comments above the line the pattern is on: those of the statement or the
/// arm, of the declaration whose header has it, of a piped `subtests`, and
/// for an `else if` those at the end of the branch before it.
///
/// `into` takes the comments for the line around the node.
fn hoist_pattern_comments(head: &mut Head, shape: &mut dyn Shape, into: &mut Vec<Trivia>) {
    let (params, declares) = params(shape);
    let mut found: Vec<Vec<Trivia>> = Vec::new();
    for p in params {
        let mut comments = std::mem::take(&mut p.comments.parens);
        if let Some(pattern) = &mut p.destructure {
            take_parens(&mut pattern.head, pattern.kind.inner_mut(), &mut comments);
        }
        comments.sort_by_key(|t| t.pos);
        found.push(comments);
    }
    let declares = declares
        || cast_mut::<TestDecl>(shape).is_some()
        || cast_mut::<GroupSubtests>(shape).is_some();
    if declares {
        let mut own: Vec<Trivia> = found.into_iter().flatten().collect();
        hoist_parts(shape, &mut own);
        add_leading(head, own);
    } else {
        into.extend(found.into_iter().flatten());
        hoist_parts(shape, into);
    }
}

fn add_leading(head: &mut Head, comments: Vec<Trivia>) {
    if !comments.is_empty() {
        head.comments_mut().leading.extend(comments);
    }
}

/// [`hoist_pattern_comments`] for a node that starts a line.
fn hoist_to_leading(head: &mut Head, shape: &mut dyn Shape) {
    let mut own = Vec::new();
    hoist_pattern_comments(head, shape, &mut own);
    add_leading(head, own);
}

fn hoist_node(n: &mut Node, into: &mut Vec<Trivia>) {
    hoist_pattern_comments(&mut n.head, n.kind.inner_mut(), into);
}

fn hoist_block(n: &mut Syntax<Block>, into: &mut Vec<Trivia>) {
    hoist_pattern_comments(&mut n.head, &mut n.kind, into);
}

fn hoist_parts(shape: &mut dyn Shape, into: &mut Vec<Trivia>) {
    if let Some(v) = cast_mut::<Block>(shape) {
        for n in &mut v.stmts {
            hoist_to_leading(&mut n.head, n.kind.inner_mut());
        }
        return;
    }
    if let Some(v) = cast_mut::<Subtests>(shape) {
        if v.piped {
            let mut stage = Vec::new();
            v.rows.iter_mut().for_each(|n| hoist_node(n, into));
            take_from(v.pattern.as_mut(), &mut stage);
            v.pattern
                .iter_mut()
                .chain(&mut v.name)
                .for_each(|n| hoist_node(n, &mut stage));
            v.stage_leading.extend(stage);
            hoist_block(&mut v.body, into);
            return;
        }
        take_from(v.pattern.as_mut(), into);
    } else if let Some(v) = cast_mut::<If>(shape) {
        take_from(v.cond_pattern.as_mut(), into);
        if let Some(NodeKind::If(_)) = v.otherwise.as_deref().map(|n| &n.kind) {
            v.cond.iter_mut().for_each(|n| hoist_node(n, into));
            hoist_block(&mut v.then, into);
            let mut above = Vec::new();
            v.otherwise
                .iter_mut()
                .for_each(|n| hoist_node(n, &mut above));
            if !above.is_empty() {
                v.then.head.comments_mut().trailing.extend(above);
            }
            return;
        }
    } else if let Some(v) = cast_mut::<Case>(shape) {
        let has_patterns = v.value.is_some();
        v.value.iter_mut().for_each(|n| hoist_node(n, into));
        return hoist_arms(&mut v.branches, has_patterns);
    } else if let Some(v) = cast_mut::<BindingElse>(shape) {
        v.block.iter_mut().for_each(|n| hoist_block(n, into));
        return hoist_arms(&mut v.arms, true);
    } else if let Some(v) = cast_mut::<Binary>(shape) {
        // A `case` that is a pipe's stage matches the piped value.
        if let (NodeKind::Case(stage), "|>") = (&mut v.right.kind, v.op.0) {
            if stage.value.is_none() {
                hoist_node(&mut v.left, into);
                return hoist_arms(&mut stage.branches, true);
            }
        }
    } else {
        let pattern = if let Some(v) = cast_mut::<TestDecl>(shape) {
            v.context_pattern.as_mut()
        } else if let Some(v) = cast_mut::<GroupSubtests>(shape) {
            v.pattern.as_mut()
        } else if let Some(v) = cast_mut::<PatternBinding>(shape) {
            Some(&mut v.pattern)
        } else if let Some(v) = cast_mut::<PatternDestructure>(shape) {
            Some(&mut v.pattern)
        } else if let Some(v) = cast_mut::<Is>(shape) {
            Some(&mut v.pattern)
        } else {
            None
        };
        take_from(pattern, into);
    }
    shape.nodes_mut(&mut |head, shape| hoist_pattern_comments(head, shape, into));
}

/// The arms of a `case`, whose patterns are conditions when it has no
/// subject.
fn hoist_arms(arms: &mut [Syntax<CaseBranch>], has_patterns: bool) {
    for arm in arms {
        let mut own = Vec::new();
        let v = &mut arm.kind;
        if has_patterns {
            take_from(Some(&mut v.pattern), &mut own);
        }
        hoist_node(&mut v.pattern, &mut own);
        v.guard.iter_mut().for_each(|n| hoist_node(n, &mut own));
        hoist_node(&mut v.body, &mut own);
        add_leading(&mut arm.head, own);
    }
}

/// Moves the comments in the parentheses around `pattern` and those under it
/// to `into`, in source order.
fn take_from(pattern: Option<&mut Box<Node>>, into: &mut Vec<Trivia>) {
    if let Some(n) = pattern {
        let mut comments = Vec::new();
        take_parens(&mut n.head, n.kind.inner_mut(), &mut comments);
        comments.sort_by_key(|t| t.pos);
        into.extend(comments);
    }
}

fn take_parens(head: &mut Head, shape: &mut dyn Shape, out: &mut Vec<Trivia>) {
    let mut take = |c: &mut ItemComments| out.append(&mut c.parens);
    if !head.comments().item.parens.is_empty() {
        take(&mut head.comments_mut().item);
    }
    if let Some(v) = cast_mut::<StructPattern>(shape) {
        v.fields.iter_mut().for_each(|f| take(&mut f.comments));
        take(&mut v.rest_comments);
    }
    shape.nodes_mut(&mut |head, shape| take_parens(head, shape, out));
}

/// Moves each comment between a lambda's parameters that is on a node after
/// them to the body, which has the header's.
///
/// A name alone is no node, so a comment after its comma is before the next
/// node: a later parameter's pattern, type or default, or the body's first.
/// Written there it would be where the grammar takes none.
fn gather_lambda_comments(shape: &mut dyn Shape) {
    let Some(v) = cast_mut::<Lambda>(shape) else {
        return;
    };
    let [_, .., last] = &*v.params else {
        return;
    };
    let last = last.pos;
    let mut moved = Vec::new();
    let mut take = |head: &mut Head| {
        if !head.comments().dangling_before.is_empty() {
            let before = &mut head.comments_mut().dangling_before;
            moved.extend(before.extract_if(.., |t| last >= t.pos));
        }
    };
    for p in &mut v.params {
        p.destructure.iter_mut().for_each(|n| take(&mut n.head));
        p.type_annotation.iter_mut().for_each(|n| take(&mut n.head));
        p.default.iter_mut().for_each(|n| take(&mut n.head));
    }
    if let Some(first) = v.body.kind.stmts.first_mut() {
        take(&mut first.head);
        if let NodeKind::ExprStmt(v) = &mut first.kind {
            take(&mut v.expr.head);
        }
    }
    if !moved.is_empty() {
        v.body.head.comments_mut().dangling_before.extend(moved);
    }
}
