//! Pipelines: the source and each stage.

use nomi_syntax::ast::{Node, NodeKind, Trivia};

use crate::control::{emit_case, emit_if, emit_if_broken, CaseView, IfView};
use crate::doc::{
    cat, comment_after, comment_before, concat, group, indent, line, local_broken_block, text, Doc,
    Hard,
};
use crate::emit::{emit, emit_with_trivia, with_trivia, with_trivia_parts, Leading};
use crate::tree::{
    comments, end_line, outer_trailing, parens_have_comments, pipe, start_line, without_parens,
};

/// When a pipeline has each stage on a line of its own whatever its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stacking {
    /// When it was written on more than one line, or has a `then` or `tap`
    /// stage with a lambda, whose body ends at the next `|>`.
    AsRead,
    /// Always: an argument of a call.
    Always,
    /// Only when it was written on more than one line: the expression of a
    /// `${…}`, where a line break would split the string.
    AsWritten,
}

/// The source of the pipeline `n` and its stages.
fn stages(n: &Node) -> (&Node, Vec<&Node>) {
    let mut source = n;
    let mut stages = Vec::new();
    while let Some(v) = pipe(source) {
        stages.push(&*v.right);
        source = &v.left;
    }
    stages.reverse();
    (source, stages)
}

fn is_stacked(source: &Node, stages: &[&Node], stacking: Stacking) -> bool {
    let has_lambda = |n: &&Node| match &n.kind {
        NodeKind::Then(_) => true,
        NodeKind::Tap(v) => v.lambda.is_some(),
        _ => false,
    };
    if stacking == Stacking::Always || stacking == Stacking::AsRead && stages.iter().any(has_lambda)
    {
        return true;
    }
    let mut end = end_line(&source.head);
    stages.iter().any(|stage| {
        let on_next = start_line(&stage.head) > end;
        end = end.max(end_line(&stage.head));
        on_next
    })
}

/// The comments the grammar has no place for of a pipeline and of each
/// pipeline it continues, which are not emitted on their own.
pub(crate) fn pipe_dangling(n: &Node) -> (Vec<&Trivia>, Vec<&Trivia>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    let mut n = n;
    while let Some(v) = pipe(n) {
        before.extend(&n.head.comments().dangling_before);
        after.extend(&n.head.comments().dangling_after);
        n = &v.left;
    }
    before.sort_by_key(|t| t.pos);
    after.sort_by_key(|t| t.pos);
    (before, after)
}

/// `doc`, which is the pipeline `n`, with its [`pipe_dangling`] comments.
pub(crate) fn with_pipe_dangling<'a>(n: &'a Node, doc: Doc<'a>) -> Doc<'a> {
    let (before, after) = pipe_dangling(n);
    let before = before.into_iter().map(|t| comment_before(&t.text));
    let after = after.into_iter().map(|t| comment_after(&t.text));
    concat(before.chain([doc]).chain(after).collect())
}

/// The pipeline `n`: its stages below its source, in the source's column, or
/// on one line.
pub(crate) fn emit_pipe(n: &Node, stacking: Stacking) -> Doc<'_> {
    let (source, stages) = stages(n);
    let head = match &source.kind {
        // The last branch of an `if` on one line would take in the pipe.
        NodeKind::If(v) => with_trivia(source, emit_if(IfView::new(v), true), Leading::Kept),
        _ => emit_with_trivia(source),
    };
    let stacked = is_stacked(source, &stages, stacking);
    stack(stacked, cat![head, emit_stages(n, &stages, stacked)])
}

/// `prefix` and the pipeline `n` after it on its line, with the stages one
/// indent in.
pub(crate) fn emit_prefixed_pipe<'a>(prefix: Doc<'a>, n: &'a Node) -> Doc<'a> {
    let (source, stages) = stages(n);
    let stacked = is_stacked(source, &stages, Stacking::AsRead);
    let stages = indent(emit_stages(n, &stages, stacked));
    stack(stacked, cat![prefix, emit_with_trivia(source), stages])
}

fn stack(stacked: bool, doc: Doc<'_>) -> Doc<'_> {
    if stacked {
        doc
    } else {
        group(doc)
    }
}

fn emit_stages<'a>(n: &Node, stages: &[&'a Node], stacked: bool) -> Doc<'a> {
    let separator = if stacked { Hard } else { line() };
    let mut parts = Vec::with_capacity(stages.len() * 4);
    let mut rest = stages;
    while !rest.is_empty() {
        let stage = Stage::first(rest);
        rest = &rest[stage.taken..];
        let mut before = separator.clone();
        for comment in stage.above.into_iter().flat_map(comments) {
            // A line break follows a comment.
            parts.extend([separator.clone(), text(comment)]);
            before = Hard;
        }
        parts.extend([before, Doc::OperatorAt(n.head.id), text("|> "), stage.doc]);
    }
    concat(parts)
}

/// A stage as it is written after `|> `.
struct Stage<'a> {
    doc: Doc<'a>,
    /// The comments above it.
    above: Vec<&'a [Trivia]>,
    /// How many stages of the tree it is written from. A `try` after a stage
    /// is written before it, and so is the keyword of a `case` or an `if`
    /// that was: `|> try case f()` is three.
    taken: usize,
}

impl<'a> Stage<'a> {
    /// The first of `stages`.
    fn first(stages: &[&'a Node]) -> Stage<'a> {
        let step = stages[0];
        let is_try = |i: usize| matches!(stages.get(i).map(|n| &n.kind), Some(NodeKind::TryOp(v)) if v.expr.is_none());
        let more = stages.len() > 1;
        let above = &*step.head.comments().leading;
        if is_try(1) {
            let doc = cat!["try ", emit_stage(step, stages.len() > 2)];
            let doc = with_trailing(step, as_block(is_block_stage(step), doc));
            return Stage {
                doc: with_trailing(stages[1], doc),
                above: vec![above],
                taken: 2,
            };
        }
        if let (NodeKind::If(v), true) = (&step.kind, more) {
            return Stage {
                doc: with_trailing(step, emit_if_broken(IfView::new(v))),
                above: vec![above],
                taken: 1,
            };
        }
        if more {
            let keyword = stages[1];
            let tried = is_try(2);
            let taken = if tried { 3 } else { 2 };
            if let Some(doc) = emit_decorated(step, keyword, stages.len() > taken) {
                let mut doc = as_block(is_block_stage(step) || is_block_stage(keyword), doc);
                if tried {
                    doc = with_trailing(stages[2], cat!["try ", doc]);
                }
                return Stage {
                    doc,
                    above: vec![above, &keyword.head.comments().leading],
                    taken,
                };
            }
        }
        Stage {
            doc: as_block(
                is_block_stage(step),
                with_trailing(step, emit_stage(step, more)),
            ),
            above: vec![above],
            taken: 1,
        }
    }
}

fn with_trailing<'a>(n: &'a Node, doc: Doc<'a>) -> Doc<'a> {
    with_trivia_parts(doc, Vec::new(), outer_trailing(n))
}

/// An `if` or a `case` as a stage is a block that opens on the line of its
/// `|>`, and only that line counts toward the pipeline's.
fn as_block(is_block: bool, doc: Doc<'_>) -> Doc<'_> {
    if is_block {
        local_broken_block(doc)
    } else {
        doc
    }
}

fn is_block_stage(n: &Node) -> bool {
    match &n.kind {
        NodeKind::If(_) | NodeKind::Case(_) => true,
        NodeKind::Unwrap(v) => is_block_stage(&v.expr),
        _ => false,
    }
}

/// Whether a stage is a keyword the piped value feeds.
fn is_keyword(n: &Node) -> bool {
    match &n.kind {
        NodeKind::If(v) => v.cond.is_none(),
        NodeKind::Case(v) => v.value.is_none(),
        NodeKind::TryOp(v) => v.expr.is_none(),
        NodeKind::Dbg(v) => v.expr.is_none(),
        NodeKind::Assertion(v) => v.expr.is_none(),
        _ => false,
    }
}

/// `stage` with the keyword that was written before it, `|> case f()`, which
/// the tree has as the stage after it. With `more` another stage follows.
fn emit_decorated<'a>(stage: &'a Node, keyword: &'a Node, more: bool) -> Option<Doc<'a>> {
    if let NodeKind::Unwrap(v) = &keyword.kind {
        return Some(cat!["must ", emit_decorated(stage, &v.expr, more)?]);
    }
    if matches!(stage.kind, NodeKind::Then(_) | NodeKind::Tap(_)) || is_keyword(stage) {
        return None;
    }
    match &keyword.kind {
        NodeKind::If(v) if v.stage_prefix && v.cond.is_none() => {
            let view = IfView::of_stage(v, stage);
            Some(if more {
                emit_if_broken(view)
            } else {
                emit_if(view, false)
            })
        }
        NodeKind::Case(v) if v.stage_prefix && v.value.is_none() => {
            Some(emit_case(CaseView::of_stage(&keyword.head, v, stage)))
        }
        _ => None,
    }
}

/// Whether the text of `n` ends in a lambda's body on its line, which takes
/// in what follows.
pub(crate) fn ends_in_lambda(n: &Node) -> bool {
    let operand = match &n.kind {
        NodeKind::Lambda(_) => return true,
        NodeKind::Unary(v) => Some(&v.right),
        NodeKind::Binary(v) => Some(&v.right),
        NodeKind::Unwrap(v) => Some(&v.expr),
        NodeKind::TryOp(v) => v.expr.as_ref(),
        NodeKind::Dbg(v) => v.expr.as_ref(),
        NodeKind::Assertion(v) => v.expr.as_ref(),
        _ => None,
    };
    operand.is_some_and(|n| ends_in_lambda(n))
}

/// A stage. One in parentheses keeps them: `x |> (f())` passes `x` to what
/// `f()` returns, and `x |> f()` to `f`.
pub(crate) fn emit_stage(n: &Node, more: bool) -> Doc<'_> {
    match &n.kind {
        NodeKind::Unwrap(v) => cat!["must ", emit_stage(&v.expr, more)],
        NodeKind::If(v) if more => emit_if_broken(IfView::new(v)),
        NodeKind::GroupedExpr(v) if !parens_have_comments(v) => {
            cat!["(", emit(without_parens(&v.expr)), ")"]
        }
        _ if more && ends_in_lambda(n) => cat!["(", emit(n), ")"],
        _ => emit(n),
    }
}
