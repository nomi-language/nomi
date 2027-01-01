//! Questions about the tree that more than one emitter asks.

use nomi_syntax::ast::{
    Binary, Block, GroupedExpr, Head, If, ItemComments, Lambda, Node, NodeKind, Syntax, Trivia,
    TriviaKind, TypeExpr, TypeKind,
};
use nomi_syntax::shape::{Shape, View};
use nomi_syntax::token::Pos;

/// A block, whichever node holds it.
#[derive(Clone, Copy)]
pub(crate) struct Body<'a> {
    pub(crate) head: &'a Head,
    pub(crate) stmts: &'a [Node],
    pub(crate) end: Pos,
}

pub(crate) fn body(block: &Syntax<Block>) -> Body<'_> {
    Body {
        head: &block.head,
        stmts: &block.kind.stmts,
        end: block.kind.end,
    }
}

impl<'a> Body<'a> {
    pub(crate) fn of(n: &'a Node) -> Option<Body<'a>> {
        match &n.kind {
            NodeKind::Block(b) => Some(Body {
                head: &n.head,
                stmts: &b.stmts,
                end: b.end,
            }),
            _ => None,
        }
    }

    /// The comments and blank lines after the last statement.
    pub(crate) fn trailing(self) -> &'a [Trivia] {
        &self.head.comments().trailing
    }

    /// The one statement, when it is an expression, and that expression.
    pub(crate) fn sole_expr(self) -> Option<(&'a Node, &'a Node)> {
        match self.stmts {
            [stmt] => expr_stmt(stmt).map(|e| (stmt, e)),
            _ => None,
        }
    }
}

pub(crate) fn expr_stmt(n: &Node) -> Option<&Node> {
    match &n.kind {
        NodeKind::ExprStmt(s) => Some(&s.expr),
        _ => None,
    }
}

/// The pipeline `n` is.
pub(crate) fn pipe(n: &Node) -> Option<&Binary> {
    match &n.kind {
        NodeKind::Binary(b) if b.op.0 == "|>" => Some(b),
        _ => None,
    }
}

pub(crate) fn grouped(n: &Node) -> Option<&Node> {
    match &n.kind {
        NodeKind::GroupedExpr(g) => Some(&g.expr),
        _ => None,
    }
}

/// `n` inside any parentheses around it.
pub(crate) fn without_parens(mut n: &Node) -> &Node {
    while let Some(inner) = grouped(n) {
        n = inner;
    }
    n
}

pub(crate) fn is_block(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Block(_))
}

/// The line the first token of `head`'s node is on.
pub(crate) fn start_line(head: &Head) -> u32 {
    if head.span.is_known() {
        head.span.start.line
    } else {
        head.pos.line
    }
}

/// The line the last token of `head`'s node is on.
pub(crate) fn end_line(head: &Head) -> u32 {
    if head.span.is_known() {
        head.span.end.line
    } else {
        head.pos.line
    }
}

pub(crate) fn is_comment(t: &Trivia) -> bool {
    t.kind == TriviaKind::Comment
}

pub(crate) fn is_blank(t: &Trivia) -> bool {
    t.kind == TriviaKind::BlankLine
}

pub(crate) fn has_comment(trivia: &[Trivia]) -> bool {
    trivia.iter().any(is_comment)
}

/// The text of each comment.
pub(crate) fn comments(trivia: &[Trivia]) -> impl Iterator<Item = &str> {
    trivia.iter().filter(|t| is_comment(t)).map(|t| &*t.text)
}

/// The trivia that go after `n`: none for a `case` or a block, which write
/// theirs, the comments before their `end`, themselves.
pub(crate) fn outer_trailing(n: &Node) -> &[Trivia] {
    match n.kind {
        NodeKind::Case(_) | NodeKind::Block(_) => &[],
        _ => &n.head.comments().trailing,
    }
}

/// Whether a comment is above or after the node.
pub(crate) fn node_has_comment(head: &Head) -> bool {
    has_comment(&head.comments().leading) || has_comment(&head.comments().trailing)
}

/// Whether the leading trivia begin with a blank line.
pub(crate) fn has_leading_blank(head: &Head) -> bool {
    head.comments().leading.first().is_some_and(is_blank)
}

pub(crate) fn has_dangling(head: &Head) -> bool {
    let c = head.comments();
    !c.dangling_before.is_empty() || !c.dangling_after.is_empty()
}

/// Whether there is a comment around an item of a list. One in the
/// parentheses around a pattern is not among them.
pub(crate) fn is_commented(c: &ItemComments) -> bool {
    !c.before.is_empty() || !c.trailing.is_empty() || !c.after.is_empty()
}

pub(crate) fn has_item_comments(n: &Head) -> bool {
    is_commented(&n.comments().item)
}

/// Whether the parentheses, or others directly inside them, hold a comment.
pub(crate) fn parens_have_comments(g: &GroupedExpr) -> bool {
    has_item_comments(&g.expr.head)
        || matches!(&g.expr.kind, NodeKind::GroupedExpr(g) if parens_have_comments(g))
}

/// Whether the source breaks the line between a literal's opening bracket and
/// its first element, on line `first` (0 when it has none). A literal broken
/// there stays broken whatever its width; the author joins it again by
/// deleting that one break.
pub(crate) fn broken_after_open(open: u32, first: u32) -> bool {
    open > 0 && first > open
}

pub(crate) fn items_broken_after_open(open: u32, items: &[Node]) -> bool {
    items
        .first()
        .is_some_and(|first| broken_after_open(open, start_line(&first.head)))
}

/// Whether a lambda's body was written below its `->` and closed by `end`,
/// and not on its line.
pub(crate) fn is_written_as_block(lambda: &Lambda) -> bool {
    lambda.body.kind.end.is_known()
}

/// [`is_written_as_block`] with the first statement on a line below the
/// `->`. That body stays a block, however short.
pub(crate) fn keeps_block(lambda: &Lambda) -> bool {
    let body = body(&lambda.body);
    is_written_as_block(lambda)
        && body
            .stmts
            .first()
            .is_some_and(|s| start_line(&s.head) > body.head.pos.line)
}

/// A triple-quoted literal or a multi-line raw one, which puts its text on
/// the lines below its opening delimiter.
pub(crate) fn is_multiline_literal(n: &Node) -> bool {
    match &n.kind {
        NodeKind::StringLit(s) => s.triple,
        NodeKind::StringInterp(s) => s.triple,
        NodeKind::TaggedString(s) => s.triple,
        _ => false,
    }
}

/// Whether an `if` returns, breaks or continues from a branch.
pub(crate) fn has_jump(v: &If) -> bool {
    fn body_jumps(stmts: &[Node]) -> bool {
        stmts.iter().any(jumps)
    }
    fn jumps(n: &Node) -> bool {
        match &n.kind {
            NodeKind::Break(_) | NodeKind::Continue(_) | NodeKind::Return(_) => true,
            NodeKind::Block(b) => body_jumps(&b.stmts),
            NodeKind::ExprStmt(s) => jumps(&s.expr),
            NodeKind::If(v) => has_jump(v),
            NodeKind::Case(v) => v.branches.iter().any(|b| jumps(&b.kind.body)),
            _ => false,
        }
    }
    body_jumps(&v.then.kind.stmts) || v.otherwise.as_deref().is_some_and(jumps)
}

/// The most levels a literal or a pattern has on one line.
const MAX_DEPTH: usize = 3;

/// Whether a literal or pattern with elements breaks for its depth, whatever
/// its width: three brackets in a row close too far from where they open.
pub(crate) fn too_deep(n: &Node, elements: usize) -> bool {
    elements > 0 && depth(n) >= MAX_DEPTH
}

/// How many lists, maps and structs are nested in each other from `n` in. A
/// call, a tuple and a variant add no level and pass on what they hold.
fn depth(n: &Node) -> usize {
    fn deepest<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> usize {
        nodes.into_iter().map(depth).max().unwrap_or(0)
    }
    match &n.kind {
        NodeKind::GroupedExpr(g) => depth(&g.expr),
        NodeKind::MapLit(v) => {
            let spreads = v.spreads.iter().map(|s| &*s.head);
            1 + deepest(spreads.chain(v.entries.iter().map(|e| &*e.value)))
        }
        NodeKind::MapPattern(v) => 1 + deepest(v.entries.iter().map(|e| &*e.pattern)),
        // `[head, ..tail]` is short by custom, and no level.
        NodeKind::ListLit(v) if !v.spreads.is_empty() && v.type_name.is_none() => 0,
        NodeKind::ListLit(v) => {
            1 + deepest(v.items.iter().chain(v.spreads.iter().map(|s| &*s.head)))
        }
        NodeKind::ListPattern(v) => {
            1 + deepest(
                v.heads
                    .iter()
                    .chain(v.tail_spread.as_deref())
                    .chain(&v.tails),
            )
        }
        NodeKind::StructLit(v) => {
            1 + deepest(
                v.spread
                    .as_deref()
                    .into_iter()
                    .chain(v.fields.iter().map(|f| &*f.value)),
            )
        }
        NodeKind::StructPattern(v) => {
            1 + deepest(v.fields.iter().filter_map(|f| f.pattern.as_deref()))
        }
        NodeKind::Call(v) => deepest(&v.args),
        NodeKind::EnumPattern(v) => deepest(v.payload.as_deref()),
        NodeKind::AsPattern(v) => depth(&v.pattern),
        NodeKind::OrPattern(v) => deepest(&v.alternatives),
        NodeKind::TupleLit(v) => deepest(&v.items),
        NodeKind::TuplePattern(v) => deepest(&v.patterns),
        _ => 0,
    }
}

/// A type as it is written on one line, without comments.
pub(crate) fn type_text(ty: &TypeExpr) -> String {
    fn list<'a>(types: impl IntoIterator<Item = &'a TypeExpr>, separator: &str) -> String {
        let types: Vec<String> = types.into_iter().map(type_text).collect();
        types.join(separator)
    }
    match &ty.kind {
        TypeKind::SimpleType(t) => t.name.to_string(),
        TypeKind::QualifiedType(t) => format!("{}.{}", t.module, type_text(&t.member)),
        TypeKind::GenericType(t) => format!("{}<{}>", t.name, list(&t.params, ", ")),
        TypeKind::FuncType(t) => {
            let params = list(&t.params, ", ");
            match &t.ret {
                Some(ret) => format!("({params}) -> {}", type_text(ret)),
                None => format!("({params})"),
            }
        }
        TypeKind::ConjunctionType(t) => list(&t.members, " and "),
        TypeKind::SelfType(_) => "self".to_string(),
        TypeKind::AnonStructType(t) => {
            let fields = t.fields.iter().map(|f| {
                let ty = f.kind.type_annotation.as_deref().map(type_text);
                format!("{}: {}", f.kind.name, ty.unwrap_or_default())
            });
            format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
        }
        TypeKind::DotVariantType(t) => format!(".{}", t.name),
    }
}

/// The name an import's segment is.
pub(crate) fn name_of(n: &Node) -> &str {
    match &n.kind {
        NodeKind::Ident(v) => &v.name,
        NodeKind::TypeIdent(v) => &v.name,
        _ => "",
    }
}

/// Whether there is a comment anywhere under `view`.
pub(crate) fn holds_comment(view: View) -> bool {
    let in_item = |c: &ItemComments| {
        [&c.before, &c.trailing, &c.after, &c.parens]
            .into_iter()
            .any(|t| has_comment(t))
    };
    let fields = |shape: &dyn Shape| {
        let mut found = false;
        shape.fields(&mut |_, x| found = found || holds_comment(x));
        found
    };
    match view {
        View::Trivia(t) => is_comment(t),
        View::Comments(c) => in_item(c),
        View::List(list) => {
            let mut found = false;
            list.each(&mut |x| found = found || holds_comment(x));
            found
        }
        View::Record(shape) => fields(shape),
        View::Node(head, shape) => {
            let c = head.comments();
            node_has_comment(head)
                || has_comment(&c.dangling_before)
                || has_comment(&c.dangling_after)
                || in_item(&c.item)
                || fields(shape)
        }
        _ => false,
    }
}
