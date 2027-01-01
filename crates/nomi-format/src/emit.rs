//! Writes the tree as a [`Doc`]: the file, statements and bodies, and the
//! dispatch over a node's kind. The other emitters are a module each.

use nomi_syntax::ast::{Head, Node, NodeKind, Op, StringLit, Syntax, Trivia};

use crate::control::{
    arms, emit_case, emit_failing, emit_if, emit_lambda, emit_tap, emit_then, CaseView, IfView,
};
use crate::decl::{emit_decl, emit_test};
use crate::doc::{
    cat, comment_after, comment_before, concat, group, if_broken, indent, line, text, with_indent,
    BodyBelow, Doc, Hard, Nil, WIDTH,
};
use crate::expr::{
    emit_ascription, emit_binary, emit_call, emit_dbg, emit_field_access, emit_grouped, emit_is,
    emit_list, emit_map, emit_named_arg, emit_range, emit_struct, emit_tuple, emit_unary, Next,
};
use crate::import::{emit_import, emit_import_block};
use crate::layout::{fits, render, Layout};
use crate::list::{has_line_break, same_line_comment};
use crate::pattern::{emit_items, emit_pattern};
use crate::pipe::{emit_pipe, emit_prefixed_pipe, pipe_dangling, with_pipe_dangling, Stacking};
use crate::string::{emit_string, emit_string_interp, emit_tagged, quoted};
use crate::tree::{
    body, comments, expr_stmt, has_comment, has_leading_blank, is_blank, is_block, is_comment,
    node_has_comment, outer_trailing, pipe, Body,
};
use crate::types::type_doc;

/// The file: its declarations and the comments after the last.
pub(crate) fn emit_file<'a>(nodes: &'a [Node], end: &'a [Trivia]) -> String {
    if nodes.is_empty() && end.is_empty() {
        return String::new();
    }
    let mut parts = Vec::with_capacity(nodes.len() * 3 + 2);
    for (i, n) in nodes.iter().enumerate() {
        let mut leading = Leading::Kept;
        if i > 0 {
            let prev = &nodes[i - 1];
            parts.push(Hard);
            if wants_blank_between(prev, n) && !has_leading_blank(&n.head) {
                parts.push(Hard);
            }
            if joins_derive_run(prev, n) {
                leading = Leading::WithoutBlanks;
            }
        }
        parts.push(with_trivia(n, emit_top_level(n), leading));
    }
    // The first comment of a file without declarations starts the file.
    let mut starts_line = nodes.is_empty();
    for t in without_blank_after_comment(end) {
        if is_blank(t) || !starts_line {
            parts.push(Hard);
        }
        if is_comment(t) {
            parts.push(text(&*t.text));
            starts_line = false;
        }
    }
    parts.push(Hard);
    render(&concat(parts), WIDTH)
}

/// Whether a blank line always stands between two declarations.
pub(crate) fn wants_blank_between(prev: &Node, next: &Node) -> bool {
    !(is_import(prev) && is_import(next) || in_one_run(prev, next))
}

pub(crate) fn is_import(n: &Node) -> bool {
    matches!(n.kind, NodeKind::ImportStmt(_) | NodeKind::ImportBlock(_))
}

/// A kind of declaration that can stand on lines one after another.
#[derive(PartialEq, Eq)]
enum Run {
    Once,
    Type,
    Alias,
    HostType,
    HostFn,
    /// The type the derived implementations are for.
    Derive(String),
}

fn run(n: &Node) -> Option<Run> {
    match &n.kind {
        NodeKind::OnceBinding(v) if v.doc.is_empty() => Some(Run::Once),
        NodeKind::TypeDef(v)
            if v.doc.is_empty()
                && v.rule.is_none()
                && v.items.is_empty()
                && !has_comment(&v.end_trivia) =>
        {
            Some(Run::Type)
        }
        NodeKind::TypeAlias(v) if v.doc.is_empty() => Some(Run::Alias),
        NodeKind::ExternType(v)
            if v.doc.is_empty() && v.items.is_empty() && !has_comment(&v.end_trivia) =>
        {
            Some(Run::HostType)
        }
        NodeKind::ExternFunc(v) if v.doc.is_empty() => Some(Run::HostFn),
        NodeKind::ImplConformance(v)
            if v.derive && v.doc.is_empty() && v.attached_tests.is_empty() =>
        {
            let receiver = v.receiver.as_deref()?;
            Some(Run::Derive(crate::tree::type_text(receiver)))
        }
        _ => None,
    }
}

fn in_one_run(prev: &Node, next: &Node) -> bool {
    !has_comment(&next.head.comments().leading) && run(prev).is_some() && run(prev) == run(next)
}

/// Whether two `derive`s of one type follow each other, between which no
/// blank line stays.
fn joins_derive_run(prev: &Node, next: &Node) -> bool {
    in_one_run(prev, next) && matches!(run(prev), Some(Run::Derive(_)))
}

/// Which of the trivia above a node are written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leading {
    Kept,
    /// The comments, without the blank lines around and between them.
    WithoutBlanks,
    /// The trivia from the first comment on.
    FromComment,
}

impl Leading {
    pub(crate) fn of(self, trivia: &[Trivia]) -> Vec<&Trivia> {
        match self {
            Leading::Kept => trivia.iter().collect(),
            Leading::WithoutBlanks => trivia.iter().filter(|t| is_comment(t)).collect(),
            Leading::FromComment => trivia.iter().skip_while(|t| is_blank(t)).collect(),
        }
    }
}

/// `trivia` without the blank lines that directly follow a comment. The
/// lexer keeps none after a line that is a comment, so one that moves to a
/// line of its own would lose it on the next format.
fn without_blank_after_comment<'a>(
    trivia: impl IntoIterator<Item = &'a Trivia>,
) -> Vec<&'a Trivia> {
    let mut out: Vec<&Trivia> = Vec::new();
    for t in trivia {
        if !(is_blank(t) && out.last().is_some_and(|last| is_comment(last))) {
            out.push(t);
        }
    }
    out
}

/// The comments above a member, each on its line, and the blank lines.
pub(crate) fn leading_comments<'a>(
    trivia: impl IntoIterator<Item = &'a Trivia>,
) -> impl Iterator<Item = Doc<'a>> {
    without_blank_after_comment(trivia)
        .into_iter()
        .flat_map(|t| {
            is_comment(t)
                .then(|| text(&*t.text))
                .into_iter()
                .chain([Hard])
        })
}

/// `doc` between the trivia above it and the comments after it.
pub(crate) fn with_trivia_parts<'a>(
    doc: Doc<'a>,
    leading: Vec<&'a Trivia>,
    trailing: &'a [Trivia],
) -> Doc<'a> {
    let mut parts = Vec::new();
    // A `//#` comment is the module's, so a blank line always follows it.
    let mut in_module_comment = false;
    for t in without_blank_after_comment(leading) {
        if !is_comment(t) {
            in_module_comment = false;
            parts.push(Hard);
            continue;
        }
        let is_module_comment = t.text.starts_with("//#");
        if in_module_comment && !is_module_comment {
            parts.push(Hard);
        }
        in_module_comment = is_module_comment;
        parts.extend([text(&*t.text), Hard]);
    }
    if in_module_comment {
        parts.push(Hard);
    }
    parts.push(doc);
    parts.extend(comments(trailing).map(same_line_comment));
    concat(parts)
}

/// `doc`, which is `n`, with the comments above `n` and after it.
pub(crate) fn with_trivia<'a>(n: &'a Node, doc: Doc<'a>, leading: Leading) -> Doc<'a> {
    let above = leading.of(&n.head.comments().leading);
    with_trivia_parts(doc, above, outer_trailing(n))
}

/// `n` with the comments above it and after it.
pub(crate) fn emit_with_trivia(n: &Node) -> Doc<'_> {
    with_trivia(n, emit(n), Leading::Kept)
}

/// The comments before a closing `end` or bracket, each on a line of its
/// own.
pub(crate) fn end_trivia<'a>(trivia: impl IntoIterator<Item = &'a Trivia>) -> Doc<'a> {
    let mut trivia: Vec<&Trivia> = trivia.into_iter().collect();
    while trivia.last().is_some_and(|t| is_blank(t)) {
        trivia.pop();
    }
    let mut parts = Vec::new();
    for t in without_blank_after_comment(trivia) {
        parts.push(Hard);
        if is_comment(t) {
            parts.push(text(&*t.text));
        }
    }
    concat(parts)
}

/// `doc`, which is the node of `head`, with the comments the grammar has no
/// place for around it.
pub(crate) fn with_dangling<'a>(head: &'a Head, doc: Doc<'a>) -> Doc<'a> {
    let c = head.comments();
    if c.dangling_before.is_empty() && c.dangling_after.is_empty() {
        return doc;
    }
    let before = c.dangling_before.iter().map(|t| comment_before(&t.text));
    let after = c.dangling_after.iter().map(|t| comment_after(&t.text));
    concat(before.chain([doc]).chain(after).collect())
}

/// `doc`, which is `n` and may break onto the lines below a `=` or a `:`,
/// and the same comments after it: none may stand between the `=` and the
/// value.
pub(crate) fn with_dangling_after<'a>(n: &'a Node, doc: Doc<'a>) -> Doc<'a> {
    let (before, after) = match pipe(n) {
        Some(_) => pipe_dangling(n),
        None => {
            let c = n.head.comments();
            (
                c.dangling_before.iter().collect(),
                c.dangling_after.iter().collect(),
            )
        }
    };
    let comments = before.into_iter().chain(after);
    concat(
        [doc]
            .into_iter()
            .chain(comments.map(|t: &Trivia| comment_after(&t.text)))
            .collect(),
    )
}

/// A statement of the file. The name `group` alone goes in parentheses: a
/// line that is `group` alone opens a group of tests.
fn emit_top_level(n: &Node) -> Doc<'_> {
    fn group_name(n: &Node) -> Option<Doc<'_>> {
        let doc = match &n.kind {
            NodeKind::Ident(v) if &*v.name == "group" => text("(group)"),
            NodeKind::GroupedExpr(v) if !crate::tree::has_item_comments(&v.expr.head) => {
                group_name(&v.expr)?
            }
            _ => return None,
        };
        Some(with_dangling(&n.head, doc))
    }
    match expr_stmt(n).and_then(group_name) {
        Some(doc) => with_dangling(&n.head, doc),
        None => emit(n),
    }
}

pub(crate) fn emit(n: &Node) -> Doc<'_> {
    let doc = emit_node(n);
    if pipe(n).is_some() {
        with_pipe_dangling(n, doc)
    } else {
        with_dangling(&n.head, doc)
    }
}

/// `word` and the value after it, when there is one.
fn emit_jump<'a>(word: &'static str, value: Option<&'a Node>) -> Doc<'a> {
    match value {
        Some(value) => cat![word, " ", emit(value)],
        None => text(word),
    }
}

/// `n` without the comments the grammar has no place for.
pub(crate) fn emit_node(n: &Node) -> Doc<'_> {
    match &n.kind {
        // The spread's `..` is written by the literal, and nothing follows.
        NodeKind::CurrentValue(_) => Nil,
        NodeKind::ExprStmt(v) => emit(&v.expr),
        NodeKind::IntLit(v) => text(&*v.lexeme),
        NodeKind::FloatLit(v) => text(&*v.lexeme),
        NodeKind::DecimalLit(v) => text(&*v.lexeme),
        NodeKind::PercentLit(v) => text(&*v.lexeme),
        NodeKind::CodepointLit(v) => cat!["'", &*v.lexeme, "'"],
        NodeKind::StringLit(v) => emit_string(&n.head, v),
        NodeKind::StringInterp(v) => emit_string_interp(&n.head, v),
        NodeKind::TaggedString(v) => emit_tagged(&n.head, v),
        // `concurrent` that ends its line opens a block, and a line may
        // break after any expression.
        NodeKind::Ident(v) if &*v.name == "concurrent" => text("(concurrent)"),
        NodeKind::Ident(v) => text(&*v.name),
        NodeKind::TypeIdent(v) => text(&*v.name),
        NodeKind::SelfExpr(_) => text("self"),
        NodeKind::DotVariant(v) => cat![".", &*v.name],
        NodeKind::FilePath(v) => {
            let segments: Vec<&str> = v.segments.iter().map(|s| &*s.name).collect();
            text(segments.join("::"))
        }
        NodeKind::RangeLit(v) => emit_range(v),
        NodeKind::ListLit(v) => emit_list(n, v),
        NodeKind::MapLit(v) => emit_map(n, v),
        NodeKind::TupleLit(v) => emit_tuple(&n.head, v, v.items.iter().map(emit).collect()),
        NodeKind::StructLit(v) => emit_struct(n, v),
        NodeKind::Binary(v) if v.op == Op("|>") => emit_pipe(n, Stacking::AsRead),
        NodeKind::Binary(v) => emit_binary(&n.head, v, Next::Other),
        NodeKind::Unary(v) => emit_unary(v, Next::Other),
        NodeKind::GroupedExpr(v) => emit_grouped(v),
        NodeKind::Is(v) => emit_is(&n.head, v),
        NodeKind::Ascription(v) => emit_ascription(v),
        NodeKind::FieldAccess(v) => emit_field_access(v),
        NodeKind::NamedArg(v) => emit_named_arg(v),
        NodeKind::Call(v) => emit_call(v),
        NodeKind::Lambda(v) => emit_lambda(v),
        NodeKind::Then(v) => emit_then(v),
        NodeKind::Tap(v) => emit_tap(v),
        NodeKind::If(v) => emit_if(IfView::new(v), false),
        NodeKind::Case(v) => emit_case(CaseView::new(&n.head, v)),
        // `begin`, the statements on the lines below, and `end`.
        NodeKind::Block(v) => cat![
            "begin",
            emit_block(Body {
                head: &n.head,
                stmts: &v.stmts,
                end: v.end,
            })
        ],
        NodeKind::Dbg(v) => emit_dbg(v),
        NodeKind::Unwrap(v) => emit_failing("must", &v.expr, Next::Other),
        // A `try` stage is written in front of the stage before it.
        NodeKind::TryOp(v) => match v.expr.as_deref() {
            Some(expr) => emit_failing("try", expr, Next::Other),
            None => text("try"),
        },
        NodeKind::Todo(v) => match v.reason.as_deref() {
            Some(reason) => cat!["todo ", emit_string_node(reason)],
            None => text("todo"),
        },
        NodeKind::Unreachable(v) => match v.reason.as_deref() {
            Some(reason) => cat!["unreachable ", emit_string_node(reason)],
            None => text("unreachable "),
        },
        NodeKind::ConcurrentBlock(v) => {
            let name = v.scope.as_deref().map(|s| cat![" ", &*s.kind.name]);
            cat!["concurrent", name.unwrap_or(Nil), emit_block(body(&v.body))]
        }
        NodeKind::Return(v) => emit_jump("return", v.value.as_deref()),
        NodeKind::Break(v) => emit_jump("break", v.value.as_deref()),
        NodeKind::Continue(v) => emit_jump("continue", v.value.as_deref()),

        NodeKind::Binding(v) => {
            let ty = v.type_annotation.as_deref();
            let ty = ty.map(|ty| cat![": ", type_doc(ty)]);
            emit_binding(cat![&*v.name, ty.unwrap_or(Nil)], &v.value)
        }
        NodeKind::PatternBinding(_) => emit_pattern_binding(n),
        NodeKind::PatternDestructure(v) => {
            let head = cat!["assert ", emit_pattern(&v.pattern), " = "];
            match pipe(&v.value) {
                Some(_) => with_pipe_dangling(&v.value, emit_prefixed_pipe(head, &v.value)),
                None => cat![head, emit(&v.value)],
            }
        }
        NodeKind::Assertion(v) => {
            let word = if v.refute { "refute" } else { "assert" };
            match v.expr.as_deref() {
                None => text(word),
                Some(expr) if pipe(expr).is_some() => {
                    with_pipe_dangling(expr, emit_prefixed_pipe(cat![word, " "], expr))
                }
                Some(expr) => group(cat![word, " ", emit(expr)]),
            }
        }
        // A struct literal needs no parentheses here.
        NodeKind::With(v) => {
            let mut inner = &*v.value;
            while let NodeKind::GroupedExpr(g) = &inner.kind {
                if crate::tree::parens_have_comments(g) {
                    break;
                }
                inner = &g.expr;
            }
            let value = match inner.kind {
                NodeKind::StructLit(_) => inner,
                _ => &v.value,
            };
            let target = with_dangling(&v.target.head, emit_field_access(&v.target.kind));
            group(cat!["with ", target, " = ", emit(value)])
        }
        NodeKind::Defer(v) => {
            let word = if v.on_error {
                "defer on error "
            } else {
                "defer "
            };
            group(cat![word, emit(&v.call)])
        }
        NodeKind::Subtests(v) => {
            let name = v.name.as_deref();
            let header = subtests_header(v.pattern.as_deref(), name);
            let rows = v.rows.as_deref();
            let block = emit_block(body(&v.body));
            if !v.piped {
                return cat!["subtests ", rows.map_or(Nil, emit), ", ", header, block];
            }
            let rows = rows.map(|rows| match pipe(rows) {
                Some(_) => with_trivia(rows, emit_pipe(rows, Stacking::Always), Leading::Kept),
                None => emit_with_trivia(rows),
            });
            let mut parts = vec![rows.unwrap_or(Nil)];
            for t in &v.stage_leading {
                parts.extend([Hard, if is_comment(t) { text(&*t.text) } else { Hard }]);
            }
            parts.extend([Hard, text("|> subtests "), header, block]);
            concat(parts)
        }
        NodeKind::ImportStmt(v) => emit_import(v),
        NodeKind::ImportBlock(v) => emit_import_block(v),
        NodeKind::TestDecl(v) => emit_test(v),
        NodeKind::WildcardPattern(_)
        | NodeKind::IdentPattern(_)
        | NodeKind::AsPattern(_)
        | NodeKind::OrPattern(_)
        | NodeKind::EnumPattern(_)
        | NodeKind::StructPattern(_)
        | NodeKind::TuplePattern(_)
        | NodeKind::ListPattern(_)
        | NodeKind::MapPattern(_) => crate::pattern::emit_pattern_node(n),
        // `parse_file` gives no tree with an error in it, and the others are
        // written by what holds them.
        NodeKind::ErrorNode(_) | NodeKind::BindingElse(_) | NodeKind::GroupSubtests(_) => {
            text("<syntax error>")
        }
        NodeKind::StructDef(_)
        | NodeKind::EnumDef(_)
        | NodeKind::TypeDef(_)
        | NodeKind::TypeAlias(_)
        | NodeKind::InterfaceDef(_)
        | NodeKind::ImplBlock(_)
        | NodeKind::ImplConformance(_)
        | NodeKind::OnceBinding(_)
        | NodeKind::KeywordDecl(_)
        | NodeKind::EmbedDecl(_)
        | NodeKind::FuncDef(_)
        | NodeKind::ExternFunc(_)
        | NodeKind::ExternType(_) => emit_decl(n),
    }
}

pub(crate) fn emit_string_node(n: &Syntax<StringLit>) -> Doc<'_> {
    with_dangling(&n.head, emit_string(&n.head, &n.kind))
}

/// The pattern of a `subtests` and the name after it. A tuple pattern breaks
/// one element to a line, as a call breaks its arguments.
pub(crate) fn subtests_header<'a>(pattern: Option<&'a Node>, name: Option<&'a Node>) -> Doc<'a> {
    let pattern = pattern.map(|p| match &p.kind {
        NodeKind::TuplePattern(v) if v.patterns.len() >= 2 => {
            let (elements, around) = emit_items(&v.patterns);
            if crate::list::any_comments(&around) {
                return emit_pattern(p);
            }
            let list = crate::list::List::new("(", ")", elements).last_comma(false);
            with_dangling(&p.head, list.doc())
        }
        _ => emit_pattern(p),
    });
    let name = name.map(|name| cat![", ", emit(name)]);
    cat![pattern.unwrap_or(Nil), name.unwrap_or(Nil)]
}

/// `target = value`. A pipeline that breaks goes below the `=`, one indent
/// in, so that its source and each `|>` are in one column.
pub(crate) fn emit_binding<'a>(target: Doc<'a>, value: &'a Node) -> Doc<'a> {
    let head = cat![target, " ="];
    match pipe(value) {
        Some(_) => group(cat![head, pipe_below(value)]),
        None => emit_value_after(head, Nil, value),
    }
}

fn pipe_below(value: &Node) -> Doc<'_> {
    with_dangling_after(value, below_when_broken(emit_pipe(value, Stacking::AsRead)))
}

/// `value` after `head`, which ends in a binding's `=` or a field's `:`.
/// `column` is the mark the value starts at. A value that `end` closes moves
/// below when it does not fit, so that its keyword and its `end` are in one
/// column. Any other stays, and breaks inside its brackets.
pub(crate) fn emit_value_after<'a>(head: Doc<'a>, column: Doc<'a>, value: &'a Node) -> Doc<'a> {
    if !closed_by_end(value) {
        return cat![head, " ", column, emit(value)];
    }
    let value_doc = below_when_broken(cat![column, emit_node(value)]);
    group(cat![head, with_dangling_after(value, value_doc)])
}

fn closed_by_end(n: &Node) -> bool {
    match &n.kind {
        NodeKind::If(_) | NodeKind::Case(_) | NodeKind::Block(_) | NodeKind::ConcurrentBlock(_) => {
            true
        }
        NodeKind::Lambda(v) => crate::control::literal_body(v).is_none(),
        NodeKind::TryOp(v) => v.expr.as_deref().is_some_and(closed_by_end),
        NodeKind::Unwrap(v) => closed_by_end(&v.expr),
        _ => false,
    }
}

/// `value` after a space, or in a broken group on the lines below, one
/// indent in.
fn below_when_broken(value: Doc<'_>) -> Doc<'_> {
    if_broken(cat![" ", value.clone()], indent(cat![line(), value]))
}

/// `pattern = value`, and the `else` for a value that does not match. An
/// `else` of one statement stays on the line when the whole binding fits it.
fn emit_pattern_binding(n: &Node) -> Doc<'_> {
    let NodeKind::PatternBinding(v) = &n.kind else {
        return Nil;
    };
    let target = emit_pattern(&v.pattern);
    let Some(otherwise) = v.otherwise.as_deref() else {
        return emit_binding(target, &v.value);
    };
    let head = guard_head(target, &v.value);
    let Some(block) = otherwise.kind.block.as_deref() else {
        let arms = arms(&otherwise.kind.arms, &otherwise.head.comments().trailing);
        return cat![head, indent(arms), Hard, "end"];
    };
    let block = body(block);
    let broken = cat![head.clone(), emit_block(block)];
    let Some(stmt) = crate::control::inline_statement(block) else {
        return broken;
    };
    if holds_conditional(stmt) {
        return broken;
    }
    let flat = cat![head, emit_with_trivia(stmt)];
    if crate::control::keeps_block_broken(block, &flat) || !fits(&flat, None, WIDTH) {
        return broken;
    }
    group(if_broken(flat, broken))
}

/// Whether a statement holds an `if` or a `case` outside any lambda.
fn holds_conditional(n: &Node) -> bool {
    use nomi_syntax::ast::{Case, If, Lambda};
    use nomi_syntax::shape::{cast, walk, Field};
    let mut found = false;
    walk(n.view(), &mut |_, shape| {
        found |= cast::<If>(shape).is_some() || cast::<Case>(shape).is_some();
        !found && cast::<Lambda>(shape).is_none()
    });
    found
}

/// A binding with an `else`, up to that word. After a pipeline that breaks
/// it is on a line of its own.
fn guard_head<'a>(target: Doc<'a>, value: &'a Node) -> Doc<'a> {
    match pipe(value) {
        Some(_) => group(cat![
            target,
            " =",
            pipe_below(value),
            if_broken(text(" "), Hard),
            "else ",
        ]),
        None => cat![target, " = ", emit(value), " else "],
    }
}

/// A statement of a body.
pub(crate) struct Statement<'a> {
    /// The statement alone, which is what is measured. A binding with an
    /// `else` block is measured by what is before the `else`.
    pub(crate) measured: Doc<'a>,
    /// The statement with its comments.
    pub(crate) full: Doc<'a>,
    pub(crate) is_import: bool,
    /// Whether `full` starts with a blank line the source has.
    pub(crate) has_blank: bool,
    /// Whether a blank line always follows it.
    pub(crate) blank_after: bool,
}

/// What decides whether the statement `n`, written as `doc`, spans lines.
pub(crate) fn measured<'a>(n: &'a Node, doc: &Doc<'a>) -> Doc<'a> {
    match &n.kind {
        NodeKind::PatternBinding(v) if matches!(v.otherwise.as_deref(), Some(e) if e.kind.block.is_some()) => {
            guard_head(emit_pattern(&v.pattern), &v.value)
        }
        _ => doc.clone(),
    }
}

fn statement(n: &Node, leading: Leading) -> Statement<'_> {
    let doc = emit(n);
    Statement {
        measured: measured(n, &doc),
        full: with_trivia(n, doc, leading),
        is_import: is_import(n),
        has_blank: leading == Leading::Kept && has_leading_blank(&n.head),
        blank_after: false,
    }
}

/// The statements of a body. With `drop_top` the blank lines above the
/// first, among its comments too, are dropped.
pub(crate) fn emit_statements(stmts: &[Node], drop_top: bool) -> Doc<'_> {
    let statements = stmts.iter().enumerate().map(|(i, n)| {
        let leading = if i == 0 && drop_top {
            Leading::WithoutBlanks
        } else {
            Leading::Kept
        };
        statement(n, leading)
    });
    statement_sequence(statements.collect())
}

/// Statements one to a line. A blank line stands between two where the
/// source has one, where either spans lines, and after the last import.
/// Whether one spans lines depends on the column the body starts at.
pub(crate) fn statement_sequence(items: Vec<Statement<'_>>) -> Doc<'_> {
    if items.is_empty() {
        return Nil;
    }
    with_indent(move |indent, width| {
        let mut parts = Vec::with_capacity(items.len() * 3);
        let mut prev: Option<(&Statement, bool)> = None;
        for item in &items {
            let tall = spans_lines(&item.measured, indent, width);
            if let Some((prev, prev_tall)) = prev {
                parts.push(Hard);
                let apart =
                    tall || prev_tall || prev.blank_after || prev.is_import && !item.is_import;
                if apart && !item.has_blank {
                    parts.push(Hard);
                }
            }
            parts.push(item.full.clone());
            prev = Some((item, tall));
        }
        concat(parts)
    })
}

/// Whether `doc` takes more than one line from column `indent`.
fn spans_lines(doc: &Doc, indent: isize, width: isize) -> bool {
    if has_line_break(doc) {
        return true;
    }
    let mut out = Layout::default();
    out.write(doc, indent, indent, width);
    out.finish().text.contains('\n')
}

/// A body after its header, up to its `end`: the statements on the lines
/// below, one indent in. An empty body is ` end` on the header's line.
pub(crate) fn emit_block(block: Body<'_>) -> Doc<'_> {
    close_body(
        block.stmts.is_empty(),
        emit_statements(block.stmts, true),
        block.trailing(),
    )
}

pub(crate) fn close_body<'a>(empty: bool, statements: Doc<'a>, end: &'a [Trivia]) -> Doc<'a> {
    if empty && !has_comment(end) {
        return text(" end");
    }
    cat![body_lines(empty, statements, end), Hard, "end"]
}

fn body_lines<'a>(empty: bool, statements: Doc<'a>, end: &'a [Trivia]) -> Doc<'a> {
    if empty {
        return indent(cat![BodyBelow, end_trivia(end)]);
    }
    indent(cat![BodyBelow, Hard, statements, end_trivia(end)])
}

/// A body that another branch, an arm or an `end` closes.
pub(crate) fn emit_body_lines(block: Body<'_>) -> Doc<'_> {
    body_lines(
        block.stmts.is_empty(),
        emit_statements(block.stmts, true),
        block.trailing(),
    )
}

/// A declaration's members one to a line below its header, and `end`.
pub(crate) fn emit_members<'a>(members: Vec<Doc<'a>>, end: &'a [Trivia]) -> Doc<'a> {
    if members.is_empty() && !has_comment(end) {
        return text(" end");
    }
    let mut parts = vec![BodyBelow];
    for member in members {
        parts.extend([Hard, member]);
    }
    parts.push(end_trivia(end));
    cat![indent(concat(parts)), Hard, "end"]
}

/// A `setup` line of a group. A block of one expression is written without
/// its `begin`.
pub(crate) fn emit_setup<'a>(setup: &'a Node, end: &'a [Trivia]) -> Doc<'a> {
    let Some(block) = Body::of(setup) else {
        return group(cat!["setup ", emit(setup)]);
    };
    match block.sole_expr() {
        Some((stmt, expr))
            if !has_comment(end) && !node_has_comment(&stmt.head) && !is_block(expr) =>
        {
            group(cat!["setup ", emit(expr)])
        }
        _ => cat![
            "setup begin",
            close_body(
                block.stmts.is_empty(),
                emit_statements(block.stmts, true),
                end
            )
        ],
    }
}

/// `name` in quotes.
pub(crate) fn emit_name(name: &str) -> Doc<'_> {
    text(quoted(name))
}
