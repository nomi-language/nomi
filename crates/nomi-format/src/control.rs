//! `if`, `case` and lambdas.

use nomi_syntax::ast::{
    Case, CaseBranch, Head, If, Lambda, Node, NodeKind, Param, Syntax, Tap, Then, Trivia,
};
use nomi_syntax::precedence::Side;
use nomi_syntax::shape::Field;

use crate::align::{Block as AlignBlock, Item, Kind};
use crate::doc::{
    cat, comment_after, comment_before, concat, group, if_broken, indent, line, line_or_empty,
    text, with_indent, BodyBelow, Doc, Hard, Nil, WIDTH,
};
use crate::emit::{
    emit, emit_block, emit_body_lines, emit_with_trivia, end_trivia, with_trivia, Leading,
};
use crate::expr::{emit_operand, Next};
use crate::layout::fits;
use crate::list::{keeps_broken_lines, same_line_comment, Around, List};
use crate::pattern::emit_pattern;
use crate::pipe::emit_stage;
use crate::tree::{
    body, comments, end_line, expr_stmt, has_comment, has_jump, holds_comment, is_block,
    is_multiline_literal, keeps_block, node_has_comment, pipe, start_line, without_parens, Body,
};
use crate::types::type_doc;

/// The widest an `if` with two branches is on one line. It limits how much
/// is read at once, so it does not depend on the width of a line.
const TWO_BRANCHES_WIDTH: isize = 50;

/// An `if` as it is written: an [`If`], or in a pipe's stage one whose
/// condition is the stage before it.
#[derive(Clone, Copy)]
pub(crate) struct IfView<'a> {
    cond: Option<&'a Node>,
    pattern: Option<&'a Node>,
    then: Body<'a>,
    otherwise: Option<&'a Node>,
    is_stage: bool,
}

impl<'a> IfView<'a> {
    pub(crate) fn new(v: &'a If) -> IfView<'a> {
        IfView {
            cond: v.cond.as_deref(),
            pattern: v.cond_pattern.as_deref(),
            then: body(&v.then),
            otherwise: v.otherwise.as_deref(),
            is_stage: v.stage_prefix,
        }
    }

    pub(crate) fn of_stage(v: &'a If, cond: &'a Node) -> IfView<'a> {
        IfView {
            cond: Some(cond),
            pattern: None,
            is_stage: true,
            ..IfView::new(v)
        }
    }

    /// `if` and the condition.
    fn head(self) -> Doc<'a> {
        let Some(cond) = self.cond else {
            return text("if");
        };
        let cond = match self.pattern {
            Some(pattern) => cat![emit_pattern(pattern), " = ", emit(cond)],
            // A pipe's stage keeps its parentheses.
            None if self.is_stage => emit_stage(cond, false),
            None => emit(cond),
        };
        cat!["if ", cond]
    }

    /// The branches of the form on one line, when each can stand in it, and
    /// that form's widest.
    fn inline_branches(self) -> Option<(&'a Node, Option<&'a Node>, isize)> {
        let then = inline_statement(self.then)?;
        let Some(otherwise) = self.otherwise else {
            return Some((then, None, WIDTH));
        };
        let otherwise = inline_statement(Body::of(otherwise)?)?;
        // An `else` that is one word only closes the line.
        let width = if is_atom(otherwise) {
            WIDTH
        } else {
            TWO_BRANCHES_WIDTH
        };
        Some((then, Some(otherwise), width))
    }
}

/// An `if`: on one line when its branches are one statement each and it
/// fits, and otherwise each branch on the lines below its `then` or `else`.
/// One with an `else if` is always broken. With `parens` the form on one line
/// is in parentheses, since its last branch would take in what follows it.
pub(crate) fn emit_if(v: IfView<'_>, parens: bool) -> Doc<'_> {
    let Some((then, otherwise, width)) = v.inline_branches() else {
        return emit_if_broken(v);
    };
    let mut inline = match otherwise {
        None => cat![v.head(), " then ", last_branch(then)],
        Some(otherwise) => cat![
            v.head(),
            " then ",
            emit_with_trivia(then),
            " else ",
            last_branch(otherwise),
        ],
    };
    if parens {
        inline = cat!["(", inline, ")"];
    }
    if keeps_block_broken(v.then, &inline) || !fits(&inline, None, width) {
        return emit_if_broken(v);
    }
    group(if_broken(inline, emit_if_broken(v)))
}

pub(crate) fn emit_if_broken(v: IfView<'_>) -> Doc<'_> {
    cat![broken_branches(v), Hard, "end"]
}

fn broken_branches(v: IfView<'_>) -> Doc<'_> {
    let then = cat![v.head(), " then", emit_body_lines(v.then)];
    let Some(otherwise) = v.otherwise else {
        return then;
    };
    let rest = match &otherwise.kind {
        NodeKind::If(next) => cat![" ", broken_branches(IfView::new(next))],
        _ => match Body::of(otherwise) {
            Some(block) => emit_body_lines(block),
            None => indent(cat![Hard, emit(otherwise)]),
        },
    };
    cat![then, Hard, "else", rest]
}

/// The statement of the last branch of an `if` on one line, where the parser
/// takes no pipeline without parentheses.
fn last_branch(stmt: &Node) -> Doc<'_> {
    let mut n = expr_stmt(stmt).unwrap_or(stmt);
    while let NodeKind::Ascription(v) = &n.kind {
        n = &v.value;
    }
    let doc = emit_with_trivia(stmt);
    if pipe(n).is_some() {
        cat!["(", doc, ")"]
    } else {
        doc
    }
}

/// The one statement of a block that may be written on its header's line: an
/// expression or a jump, without a comment.
pub(crate) fn inline_statement(block: Body<'_>) -> Option<&Node> {
    let [stmt] = block.stmts else {
        return None;
    };
    let commented = has_comment(block.trailing())
        || has_comment(&stmt.head.comments().leading)
        || ends_in_comment(stmt);
    (!commented && is_inline(stmt)).then_some(stmt)
}

fn ends_in_comment(n: &Node) -> bool {
    has_comment(&n.head.comments().trailing) || expr_stmt(n).is_some_and(ends_in_comment)
}

/// Whether a statement may be a branch on its header's line. An `if` there
/// would take the outer `else` as its own.
fn is_inline(stmt: &Node) -> bool {
    !matches!(
        expr_stmt(stmt).unwrap_or(stmt).kind,
        NodeKind::If(_)
            | NodeKind::Binding(_)
            | NodeKind::PatternDestructure(_)
            | NodeKind::PatternBinding(_)
            | NodeKind::With(_)
            | NodeKind::Defer(_)
            | NodeKind::Assertion(_)
            | NodeKind::FuncDef(_)
            | NodeKind::StructDef(_)
            | NodeKind::EnumDef(_)
            | NodeKind::TypeDef(_)
            | NodeKind::TypeAlias(_)
            | NodeKind::InterfaceDef(_)
            | NodeKind::ImplBlock(_)
            | NodeKind::ImportStmt(_)
            | NodeKind::ImportBlock(_)
            | NodeKind::Subtests(_)
            | NodeKind::Block(_)
    )
}

/// Whether a branch is a name, a number, an empty string or an empty
/// collection.
fn is_atom(n: &Node) -> bool {
    match &n.kind {
        NodeKind::ExprStmt(v) => is_atom(&v.expr),
        NodeKind::Ident(_)
        | NodeKind::TypeIdent(_)
        | NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_)
        | NodeKind::DotVariant(_) => true,
        NodeKind::StringLit(v) => v.value.is_empty(),
        NodeKind::FieldAccess(v) => {
            matches!(v.object.kind, NodeKind::Ident(_) | NodeKind::TypeIdent(_))
        }
        NodeKind::Unary(v) => v.op.0 == "-" && is_atom(&v.right),
        NodeKind::ListLit(v) => v.items.is_empty() && v.spreads.is_empty(),
        NodeKind::MapLit(v) => v.entries.is_empty() && v.spreads.is_empty(),
        _ => false,
    }
}

/// Whether a block the short form could write on one line stays broken: its
/// first statement is on a line below its header, and `short` holds an
/// element broken whatever the width.
pub(crate) fn keeps_block_broken(block: Body, short: &Doc) -> bool {
    block.stmts.first().is_some_and(|first| {
        let open = block.head.pos.line;
        keeps_broken_lines(open, start_line(&first.head), std::slice::from_ref(short))
    })
}

/// `try` or `must` and its operand.
pub(crate) fn emit_failing<'a>(word: &'static str, operand: &'a Node, next: Next) -> Doc<'a> {
    cat![word, " ", emit_operand(operand, word, Side::Prefix, next)]
}

/// A `case` as it is written: a [`Case`], or in a pipe's stage one whose
/// subject is the stage before it.
#[derive(Clone, Copy)]
pub(crate) struct CaseView<'a> {
    subject: Option<&'a Node>,
    arms: &'a [Syntax<CaseBranch>],
    /// The comments between the last arm and the `end`.
    end: &'a [Trivia],
    is_stage: bool,
}

impl<'a> CaseView<'a> {
    pub(crate) fn new(head: &'a Head, v: &'a Case) -> CaseView<'a> {
        CaseView {
            subject: v.value.as_deref(),
            arms: &v.branches,
            end: &head.comments().trailing,
            is_stage: v.stage_prefix,
        }
    }

    pub(crate) fn of_stage(head: &'a Head, v: &'a Case, subject: &'a Node) -> CaseView<'a> {
        CaseView {
            subject: Some(subject),
            is_stage: true,
            ..CaseView::new(head, v)
        }
    }
}

/// A `case`: always one arm to a line.
pub(crate) fn emit_case(v: CaseView<'_>) -> Doc<'_> {
    let subject = v.subject.map(|n| {
        let subject = match n.kind {
            // A pipe's stage keeps its parentheses.
            NodeKind::GroupedExpr(_) if v.is_stage => emit_stage(n, false),
            _ => emit(n),
        };
        cat![" ", subject]
    });
    let head = cat!["case", subject.unwrap_or(Nil)];
    if v.arms.is_empty() && !has_comment(v.end) {
        return cat![head, " end"];
    }
    cat![head, indent(arms(v.arms, v.end)), Hard, "end"]
}

/// The arms of a `case`, each after a line break. When every arm fits its
/// line and none is a block they stand on lines one after another, and their
/// `->`s align. Otherwise each body goes below its `->`, and a blank line
/// separates every two arms.
pub(crate) fn arms<'a>(arms: &'a [Syntax<CaseBranch>], end: &'a [Trivia]) -> Doc<'a> {
    with_indent(move |indent_of, width| {
        let fits_line = |arm: &Syntax<CaseBranch>| {
            let b = &arm.kind;
            if is_block(&b.body) || is_multiline_literal(&b.body) || body_has_comments(&b.body) {
                return false;
            }
            let line = arm_line(b, false, Item::NONE);
            let head = end_line(&b.guard.as_ref().unwrap_or(&b.pattern).head);
            let body = start_line(&b.body.head);
            !keeps_broken_lines(head, body, std::slice::from_ref(&line))
                && fits(&line, None, width - indent_of)
        };
        let flat = arms.iter().all(fits_line);
        let block = AlignBlock::new(Kind::Arms);
        let mut parts = vec![BodyBelow];
        for (i, arm) in arms.iter().enumerate() {
            if i > 0 && !flat {
                parts.push(Hard);
            }
            parts.push(Hard);
            let c = arm.head.comments();
            for comment in comments(&c.leading) {
                parts.extend([text(comment), Hard]);
            }
            let item = if flat { block.item() } else { Item::NONE };
            parts.push(arm_line(&arm.kind, !flat, item));
            parts.extend(comments(&c.trailing).map(same_line_comment));
        }
        let below = !flat
            && arms
                .last()
                .is_some_and(|last| !is_multiline_literal(&last.kind.body));
        // The lines after the last arm's body are read as the body's.
        let end = end_trivia(end);
        parts.push(if below { indent(end) } else { end });
        concat(parts)
    })
}

/// One arm, without its comments. With `broken` a body that is not a
/// multi-line literal goes below the `->`.
fn arm_line(b: &CaseBranch, broken: bool, item: Item) -> Doc<'_> {
    let mut head = emit_pattern(&b.pattern);
    if let Some(guard) = b.guard.as_deref() {
        head = cat![head, " when ", emit(guard)];
    }
    if let Some(block) = Body::of(&b.body) {
        return cat![head, " ->", emit_body_lines(block)];
    }
    if body_has_comments(&b.body) {
        let body = with_trivia(&b.body, emit(&b.body), Leading::WithoutBlanks);
        return cat![head, " ->", indent(cat![Hard, body])];
    }
    if broken && !is_multiline_literal(&b.body) {
        return cat![head, " ->", indent(cat![Hard, emit_body_expr(&b.body)])];
    }
    item.wrap(cat![head, item.column(0), " -> ", emit(&b.body)])
}

/// Whether an arm's body that is no block has comments of its own, as a jump
/// written below the `->` can.
fn body_has_comments(n: &Node) -> bool {
    !is_block(n) && node_has_comment(&n.head)
}

/// A body's expression on lines of its own, where an `if` that jumps is
/// broken.
fn emit_body_expr(n: &Node) -> Doc<'_> {
    match &n.kind {
        NodeKind::If(v) if has_jump(v) => emit_if_broken(IfView::new(v)),
        _ => emit(n),
    }
}

fn is_jumping_if(n: &Node) -> bool {
    matches!(&n.kind, NodeKind::If(v) if has_jump(v))
}

fn is_struct_literal(n: &Node) -> bool {
    matches!(without_parens(n).kind, NodeKind::StructLit(_))
}

/// A `then` stage. Its lambda keeps the block it was written with: a body on
/// the line ends at the next `|>`.
pub(crate) fn emit_then(v: &Then) -> Doc<'_> {
    cat!["then ", emit_lambda(&v.lambda.kind)]
}

pub(crate) fn emit_tap(v: &Tap) -> Doc<'_> {
    let fun = match (&v.name, &v.lambda) {
        (Some(name), _) => emit(name),
        (None, Some(lambda)) => emit_lambda(&lambda.kind),
        (None, None) => Nil,
    };
    cat!["tap ", fun]
}

/// Whether the body's one statement, or the end of the body, has a comment,
/// which only a block can hold.
fn body_is_commented(block: Body, stmt: &Node) -> bool {
    has_comment(block.trailing())
        || node_has_comment(&stmt.head)
        || expr_stmt(stmt).is_some_and(|e| node_has_comment(&e.head))
}

/// The body of a lambda that stays on the parameters' line and breaks inside
/// itself: a struct literal or a multi-line literal. Such a lambda has no
/// `end`.
pub(crate) fn literal_body(v: &Lambda) -> Option<&Node> {
    if keeps_block(v) {
        return None;
    }
    let block = body(&v.body);
    let (stmt, expr) = block.sole_expr()?;
    let stays = is_struct_literal(expr) || is_multiline_literal(expr);
    (stays && !body_is_commented(block, stmt)).then_some(expr)
}

/// A lambda's body below its parameters in a broken group, and its `end`.
fn body_below<'a>(body: Doc<'a>) -> Doc<'a> {
    cat![
        indent(cat![line(), body]),
        line_or_empty(),
        if_broken(Nil, text("end"))
    ]
}

/// A lambda. A body of one expression stays on the parameters' line when it
/// fits, unless its author wrote it below. One that is a stage of a pipe
/// is written as any other.
pub(crate) fn emit_lambda(v: &Lambda) -> Doc<'_> {
    let header = emit_lambda_header(v);
    let block = body(&v.body);
    let Some(first) = block.stmts.first() else {
        return cat![header, emit_block(block)];
    };
    if let Some(literal) = literal_body(v) {
        return cat![header, " ", emit(literal)];
    }
    let commented = body_is_commented(block, first);
    if let Some((_, expr)) = block.sole_expr() {
        if !commented && is_jumping_if(expr) {
            return cat![
                header,
                indent(cat![Hard, emit_body_expr(expr)]),
                Hard,
                "end"
            ];
        }
    }
    if keeps_block(v) || commented || block.stmts.len() != 1 {
        return cat![header, emit_block(block)];
    }
    match block.sole_expr() {
        Some((_, expr)) if is_block(expr) => cat![header, emit_block(block)],
        Some((_, expr)) => group(cat![header, body_below(emit(expr))]),
        None if is_inline(first) || is_discard(first) => {
            group(cat![header, body_below(emit_with_trivia(first))])
        }
        None => cat![header, emit_block(block)],
    }
}

/// `_ = expr`, the one binding a lambda's body may be on its `->`'s line.
fn is_discard(n: &Node) -> bool {
    matches!(&n.kind, NodeKind::Binding(b) if &*b.name == "_" && b.type_annotation.is_none())
}

/// The arguments of a call that ends in a lambda, which hugs the
/// parentheses, so that its body is nested once.
pub(crate) fn emit_tail_lambda<'a>(
    leading: Vec<Doc<'a>>,
    n: &'a Node,
    lambda: &'a Lambda,
) -> Doc<'a> {
    let mut open = vec![text("(")];
    for doc in leading {
        open.extend([doc, text(", ")]);
    }
    let open = concat(open);
    let block = body(&lambda.body);
    let bare = block.sole_expr().filter(|(stmt, expr)| {
        let braced_pipe = pipe(expr).is_some() && crate::tree::is_written_as_block(lambda);
        !is_block(expr) && !braced_pipe && !keeps_block(lambda) && !body_is_commented(block, stmt)
    });
    let Some((_, expr)) = bare else {
        return cat![open, emit(n), ")"];
    };
    let header = emit_lambda_header(lambda);
    if is_jumping_if(expr) {
        return cat![
            open,
            header,
            indent(cat![Hard, emit_body_expr(expr)]),
            Hard,
            "end)"
        ];
    }
    if is_struct_literal(expr) || is_multiline_literal(expr) {
        return cat![open, header, " ", emit(expr), ")"];
    }
    // One group breaks the body and writes the `end`.
    group(cat![open, header, body_below(emit(expr)), ")"])
}

/// `fn a, b ->`. Parameters with comments are one to a line, except when
/// each comment ends the line of a parameter other than the last.
fn emit_lambda_header(v: &Lambda) -> Doc<'_> {
    let Some(last) = v.params.len().checked_sub(1) else {
        return text("fn ->");
    };
    // The comments gathered from between the parameters go back after the
    // one each followed.
    let mut after: Vec<Vec<&str>> = vec![Vec::new(); v.params.len()];
    let mut parts = Vec::new();
    for t in &v.body.head.comments().dangling_before {
        match v.params.iter().rposition(|p| p.pos < t.pos) {
            Some(i) if i < last => after[i].push(&t.text),
            _ => parts.push(comment_before(&t.text)),
        }
    }
    let needs_list = v
        .params
        .iter()
        .zip(&after)
        .enumerate()
        .any(|(i, (p, after))| {
            let c = &p.comments;
            let trailing = c.trailing.len();
            !c.before.is_empty()
                || !c.after.is_empty()
                || !after.is_empty()
                || trailing > usize::from(i != last)
                || holds_comment(p.destructure.view())
                || holds_comment(p.type_annotation.view())
                || holds_comment(p.default.view())
        });
    let docs: Vec<Doc> = v.params.iter().map(|p| emit_param(p, Item::NONE)).collect();
    if needs_list {
        let around = v.params.iter().zip(after).map(|(p, after)| {
            let mut around = Around::new(&p.comments);
            around.after.extend(after);
            around
        });
        let list = List::new("fn", "->", docs)
            .last_comma(false)
            .commented(around.collect(), &[]);
        parts.push(list.doc());
        return concat(parts);
    }
    parts.push(text("fn "));
    for (i, (p, doc)) in v.params.iter().zip(docs).enumerate() {
        parts.push(doc);
        if i == last {
            break;
        }
        parts.push(text(","));
        parts.extend(p.comments.trailing.iter().map(|t| comment_after(&t.text)));
        parts.push(if p.comments.trailing.is_empty() {
            text(" ")
        } else {
            indent(Hard)
        });
    }
    parts.push(text(" ->"));
    concat(parts)
}

/// A parameter of a function or a lambda. The type of one with a name aligns
/// with its neighbors'.
pub(crate) fn emit_param(p: &Param, item: Item) -> Doc<'_> {
    let ty = p.type_annotation.as_deref();
    let mut parts = match (ty, p.destructure.as_deref()) {
        (Some(ty), _) if p.type_only => vec![type_doc(ty)],
        (_, Some(pattern)) => vec![emit_pattern(pattern)],
        _ => vec![text(&*p.name)],
    };
    if let Some(ty) = ty.filter(|_| !p.type_only) {
        let column = match p.destructure {
            None => item.column(0),
            Some(_) => Nil,
        };
        parts.extend([text(": "), column, type_doc(ty)]);
    }
    if let Some(default) = p.default.as_deref() {
        parts.extend([text(" = "), emit(default)]);
    }
    item.wrap(concat(parts))
}
