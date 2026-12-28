//! Patterns.
//!
//! The comments in the parentheses around a pattern are above its statement
//! before anything is emitted ([`crate::rewrite`]), so none is written here.

use nomi_syntax::ast::{ListPattern, MapPattern, Node, NodeKind, OrPattern, StructPattern};

use crate::doc::{cat, comment_after, concat, group, indent, line, text, Doc, Hard, Nil};
use crate::emit::{emit, with_dangling};
use crate::list::{
    any_comments, around, around_nodes, flat_list, keeps_broken_lines, nodes_have_comments,
    plain_list, Around, List,
};
use crate::tree::{
    broken_after_open, comments, end_line, has_comment, has_dangling, has_item_comments,
    items_broken_after_open, start_line, too_deep, type_text,
};
use crate::types::type_open;

fn is_pattern(n: &Node) -> bool {
    matches!(
        n.kind,
        NodeKind::WildcardPattern(_)
            | NodeKind::IdentPattern(_)
            | NodeKind::AsPattern(_)
            | NodeKind::OrPattern(_)
            | NodeKind::EnumPattern(_)
            | NodeKind::StructPattern(_)
            | NodeKind::TuplePattern(_)
            | NodeKind::ListPattern(_)
            | NodeKind::MapPattern(_)
    )
}

pub(crate) fn emit_pattern(n: &Node) -> Doc<'_> {
    if is_pattern(n) {
        return with_dangling(&n.head, emit_pattern_node(n));
    }
    emit_pattern_node(n)
}

/// `n` without the comments the grammar has no place for.
pub(crate) fn emit_pattern_node(n: &Node) -> Doc<'_> {
    match &n.kind {
        NodeKind::IdentPattern(v) => text(&*v.name),
        NodeKind::WildcardPattern(_) => text("_"),
        NodeKind::AsPattern(v) => cat![emit_pattern(&v.pattern), " as ", &*v.name],
        NodeKind::OrPattern(v) => emit_or(v),
        NodeKind::TuplePattern(v) => emit_tuple(&v.patterns),
        NodeKind::StructPattern(v) => emit_struct(n, v),
        NodeKind::EnumPattern(v) => {
            let name = type_text(&v.variant);
            match v.payload.as_deref() {
                _ if !v.binding.is_empty() => cat![name, "(", &*v.binding, ")"],
                None => text(name),
                // A variant over a tuple holds its elements bare.
                Some(payload) => match &payload.kind {
                    NodeKind::TuplePattern(v) if v.flat => cat![name, emit_tuple(&v.patterns)],
                    _ => cat![name, emit_tuple(std::slice::from_ref(payload))],
                },
            }
        }
        NodeKind::ListPattern(v) => emit_list(n, v),
        NodeKind::MapPattern(v) => emit_map(n, v),
        // `"/users/" + id`
        NodeKind::Binary(v) => match &v.right.kind {
            NodeKind::IdentPattern(name) => {
                cat![emit_pattern(&v.left), " ", v.op.0, " ", &*name.name]
            }
            _ => emit(n),
        },
        // A literal.
        _ => emit(n),
    }
}

/// The items of a pattern's brackets, and the comments around each. The
/// comments the grammar has no place for are written as the item's.
pub(crate) fn emit_items<'a>(
    items: impl IntoIterator<Item = &'a Node>,
) -> (Vec<Doc<'a>>, Vec<Around<'a>>) {
    let item = |n: &'a Node| {
        let c = n.head.comments();
        let mut around = Around::new(&c.item);
        if is_pattern(n) {
            around
                .before
                .extend(c.dangling_before.iter().map(|t| &*t.text));
            around
                .after
                .splice(0..0, c.dangling_after.iter().map(|t| &*t.text));
        }
        (emit_pattern_node(n), around)
    };
    items.into_iter().map(item).unzip()
}

/// Patterns in parentheses, whose syntax has no comma after the last.
fn emit_tuple(patterns: &[Node]) -> Doc<'_> {
    let (elements, around) = emit_items(patterns);
    plain_list("(", ")", elements, around)
}

/// `A or B or C`: one alternative to a line when it does not fit, each `or`
/// ending the line before the next.
fn emit_or(v: &OrPattern) -> Doc<'_> {
    let alternative = |n| {
        let doc = emit_pattern(n);
        // `as` binds looser than `or`.
        match n.kind {
            NodeKind::AsPattern(_) => cat!["(", doc, ")"],
            _ => doc,
        }
    };
    let docs: Vec<Doc> = v.alternatives.iter().map(alternative).collect();
    let rest = v.alternatives.get(1..).unwrap_or_default();
    let commented = rest.iter().any(|n| has_comment(&n.head.comments().leading));
    let broken = commented
        || matches!(&*v.alternatives, [first, second, ..]
            if keeps_broken_lines(end_line(&first.head), start_line(&second.head), &docs));
    let mut parts = Vec::with_capacity(docs.len());
    for (i, (n, doc)) in v.alternatives.iter().zip(docs).enumerate() {
        if i == 0 {
            parts.push(doc);
            continue;
        }
        let mut step = vec![text(" or")];
        step.extend(comments(&n.head.comments().leading).map(comment_after));
        step.extend([if broken { Hard } else { line() }, doc]);
        parts.push(indent(concat(step)));
    }
    group(concat(parts))
}

fn emit_struct<'a>(n: &'a Node, v: &'a StructPattern) -> Doc<'a> {
    let mut elements = Vec::with_capacity(v.fields.len() + 1);
    for f in &v.fields {
        let name = &*f.name;
        elements.push(match f.pattern.as_deref() {
            // `name: (name)` is the name itself, and is written `name:`.
            Some(n)
                if matches!(&n.kind, NodeKind::IdentPattern(v) if *v.name == *name)
                    && !has_item_comments(&n.head)
                    && !has_dangling(&n.head) =>
            {
                cat![name, ":"]
            }
            Some(pattern) => cat![name, ": ", emit_pattern(pattern)],
            None if !f.binding.is_empty() && *f.binding != *name => {
                cat![name, ": ", &*f.binding]
            }
            None => cat![name, ":"],
        });
    }
    if v.rest {
        elements.push(text(".."));
    }
    let rest = v.rest.then_some(&v.rest_comments);
    let around = around(v.fields.iter().map(|f| &f.comments).chain(rest));
    let first = v
        .fields
        .first()
        .map_or(v.rest_pos.line, |f| f.name_pos.line);
    let forced = any_comments(&around)
        || too_deep(n, elements.len())
        || broken_after_open(n.head.pos.line, first);
    let list = List::new(type_open(v.type_name.as_deref(), "{"), "}", elements);
    if forced {
        list.commented(around, &[])
    } else {
        list
    }
    .doc()
}

fn emit_list<'a>(n: &'a Node, v: &'a ListPattern) -> Doc<'a> {
    let open = type_open(v.type_name.as_deref(), "[");
    let items = v
        .heads
        .iter()
        .chain(v.tail_spread.as_deref())
        .chain(&v.tails);
    let (mut elements, around) = emit_items(items);
    let commented = any_comments(&around);
    if v.tail_spread.is_some() {
        if let Some(rest) = elements.get_mut(v.heads.len()) {
            let name = if v.bare_rest {
                Nil
            } else {
                std::mem::replace(rest, Nil)
            };
            *rest = cat!["..", name];
        }
    }
    let end_comment = has_comment(&v.end_trivia);
    if v.tail_spread.is_some() || !v.tails.is_empty() {
        // A pattern with a rest is on one line whatever its width.
        let ends_in_rest = v.tails.is_empty();
        if !commented && (ends_in_rest || !end_comment) {
            return flat_list(open, "]", elements);
        }
        let end = if ends_in_rest { &[] } else { &*v.end_trivia };
        return List::new(open, "]", elements)
            .last_comma(!ends_in_rest)
            .commented(around, end)
            .doc();
    }
    let list = List::new(open, "]", elements);
    if end_comment
        || commented
        || too_deep(n, v.heads.len())
        || items_broken_after_open(n.head.pos.line, &v.heads)
    {
        return list.commented(around, &v.end_trivia).doc();
    }
    list.doc()
}

fn emit_map<'a>(n: &'a Node, v: &'a MapPattern) -> Doc<'a> {
    let entry = |(key, pattern)| cat![emit(key), " => ", emit_pattern(pattern)];
    let entries = v.entries.iter().map(|e| (&*e.key, &*e.pattern));
    let list = List::new(
        type_open(v.type_name.as_deref(), "{"),
        "}",
        entries.map(entry).collect(),
    );
    let keys = || v.entries.iter().map(|e| &*e.key);
    let first = keys().next().map_or(0, |key| start_line(&key.head));
    if has_comment(&v.end_trivia)
        || nodes_have_comments(keys())
        || too_deep(n, v.entries.len())
        || broken_after_open(n.head.pos.line, first)
    {
        return list.commented(around_nodes(keys()), &v.end_trivia).doc();
    }
    list.doc()
}
