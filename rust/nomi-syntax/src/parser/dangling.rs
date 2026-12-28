//! Comments the grammar has no place for, such as one between a call's name
//! and its parenthesis. The parser passes over them, and each is attached to
//! the nearest node, for the formatter to print.

use std::collections::HashSet;

use super::*;
use crate::shape::{walk_mut, Field, Shape, View};

/// Attaches each comment of `tokens` that no node of `file` has.
pub(super) fn attach(file: &mut File, tokens: &[Token]) {
    let mut stray = tokens
        .iter()
        .filter(|t| t.kind == T::Comment && t.text.trim_end_matches([' ', '\t', '\r']) != "//")
        .peekable();
    if stray.peek().is_none() {
        return;
    }
    let mut claimed = HashSet::new();
    note_comments(file.nodes.view(), &mut claimed);
    note_comments(file.end.view(), &mut claimed);
    let mut stray = stray.filter(|t| !claimed.contains(&t.pos)).peekable();
    if stray.peek().is_none() {
        return;
    }
    let targets = targets(&file.nodes);
    let mut chosen = Vec::new();
    for t in stray {
        let comment = Trivia {
            kind: TriviaKind::Comment,
            text: (&*t.text).into(),
            pos: t.pos,
        };
        let last = file.nodes.last().map(|n| (n.head.id, Side::After));
        chosen.extend(nearest(&targets, t.pos).or(last).map(|at| (at, comment)));
    }
    let mut give = |head: &mut Head, _: &mut dyn Shape| {
        for ((id, side), comment) in &chosen {
            if *id == head.id {
                let comments = head.comments_mut();
                match side {
                    Side::Before => comments.dangling_before.push(comment.clone()),
                    Side::After => comments.dangling_after.push(comment.clone()),
                }
            }
        }
    };
    for node in &mut file.nodes {
        node.nodes_mut(&mut |head, shape| walk_mut(head, shape, &mut give));
    }
}

/// Notes the place of every comment under `view`.
fn note_comments(view: View, claimed: &mut HashSet<Pos>) {
    match view {
        View::Trivia(t) if t.kind == TriviaKind::Comment => {
            claimed.insert(t.pos);
        }
        View::Comments(c) => {
            for list in [&c.before, &c.trailing, &c.after, &c.parens] {
                note_comments(list.view(), claimed);
            }
        }
        View::List(list) => list.each(&mut |x| note_comments(x, claimed)),
        View::Record(shape) => shape.fields(&mut |_, x| note_comments(x, claimed)),
        View::Node(head, shape) => {
            let c = head.comments();
            for x in [c.leading.view(), c.trailing.view(), c.item.view()] {
                note_comments(x, claimed);
            }
            shape.fields(&mut |_, x| note_comments(x, claimed));
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// A node a comment can go to.
#[derive(Clone, Copy)]
struct Target {
    id: NodeId,
    span: Span,
    /// How many of the targets hold this one.
    depth: u32,
}

/// Every node with a span, a node before those it holds.
fn targets(nodes: &Vec<Node>) -> Vec<Target> {
    fn collect(view: View, depth: u32, seen: &mut HashSet<NodeId>, out: &mut Vec<Target>) {
        let (shape, depth) = match view {
            View::List(list) => return list.each(&mut |x| collect(x, depth, seen, out)),
            View::Record(shape) => (shape, depth),
            View::Node(head, shape) => {
                if !seen.insert(head.id) {
                    return;
                }
                let is_target = shape.is_node() && head.span.is_known();
                if is_target {
                    out.push(Target {
                        id: head.id,
                        span: head.span,
                        depth,
                    });
                }
                (shape, depth + u32::from(is_target))
            }
            _ => return,
        };
        shape.fields(&mut |_, x| collect(x, depth, seen, out));
    }
    let mut out = Vec::new();
    collect(nodes.view(), 0, &mut HashSet::new(), &mut out);
    out
}

/// The node of `targets` a comment at `at` goes to: within the innermost
/// node around the comment, the one that ends last before it, or else the
/// one that starts first after it, or else that innermost node.
fn nearest(targets: &[Target], at: Pos) -> Option<(NodeId, Side)> {
    let best = |of: &mut dyn Iterator<Item = &Target>, better: &dyn Fn(&Target, &Target) -> bool| {
        of.copied()
            .reduce(|best, t| if better(&t, &best) { t } else { best })
    };
    let around = best(
        &mut targets
            .iter()
            .filter(|t| t.span.start <= at && at < t.span.end),
        &|a, b| {
            let key = |t: &Target| (std::cmp::Reverse(t.span.start), t.span.end);
            key(a) < key(b) || key(a) == key(b) && a.depth > b.depth
        },
    );
    let inside = |t: &&Target| {
        around.is_none_or(|o| {
            t.id != o.id && t.span.start >= o.span.start && t.span.end <= o.span.end
        })
    };
    let before = best(
        &mut targets
            .iter()
            .filter(inside)
            .filter(|t| t.span.end <= at),
        &|a, b| {
            let key = |t: &Target| (std::cmp::Reverse(t.span.end), t.span.start, t.depth);
            key(a) < key(b)
        },
    );
    if let Some(t) = before {
        return Some((t.id, Side::After));
    }
    let after = best(
        &mut targets
            .iter()
            .filter(inside)
            .filter(|t| at < t.span.start),
        &|a, b| {
            let key = |t: &Target| (t.span.start, std::cmp::Reverse(t.span.end), t.depth);
            key(a) < key(b)
        },
    );
    if let Some(t) = after {
        return Some((t.id, Side::Before));
    }
    around.map(|t| (t.id, Side::After))
}
