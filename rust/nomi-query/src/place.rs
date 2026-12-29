//! The text and the syntax at a place.

use nomi_check::source::Source;
use nomi_syntax::ast::{Case, Head, If};
use nomi_syntax::shape::{cast, Field, Shape, View};
use nomi_syntax::token::Pos;

/// A node around a place.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub head: &'a Head,
    /// Its kind, whose fields a walk reads. `nomi_syntax::shape::cast` gives
    /// it by its type.
    pub shape: &'a dyn Shape,
}

/// The line that `pos` is on, without its line feed.
pub(crate) fn line(source: &Source, pos: Pos) -> Option<&str> {
    let before = pos.line.checked_sub(1)?;
    source.text.split('\n').nth(before as usize)
}

/// The name that `pos` is in, and where it starts. A place after a name's
/// last byte is not in it.
pub fn name_at(source: &Source, pos: Pos) -> Option<(Pos, &str)> {
    let line = line(source, pos)?;
    let at = pos.col.checked_sub(1)? as usize;
    let bytes = line.as_bytes();
    let in_name = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    // A name may end in one `?`.
    let is_mark = bytes.get(at) == Some(&b'?');
    let last = if is_mark { at.checked_sub(1)? } else { at };
    if !bytes.get(last).is_some_and(in_name) {
        return None;
    }
    let before = bytes[..last].iter().rev().take_while(|b| in_name(b));
    let start = last - before.count();
    let mut end = last + bytes[last..].iter().take_while(|b| in_name(b)).count();
    end += usize::from(bytes.get(end) == Some(&b'?'));
    let name = line.get(start..end)?;
    Some((Pos::new(pos.line, start as u32 + 1), name))
}

/// The nodes that `pos` is in, from the declaration to the innermost.
///
/// The parser gives a node its end where a message needs one. A node without
/// one goes on to the next that starts after it.
pub fn nodes_at(source: &Source, pos: Pos) -> Vec<Around<'_>> {
    let mut out = Vec::new();
    let mut held = Vec::new();
    for node in &source.tree {
        below(node.view(), &mut held);
    }
    while let Some(next) = holding(&held, pos) {
        out.push(next);
        held.clear();
        next.shape.fields(&mut |_, view| below(view, &mut held));
    }
    out
}

/// The one of `nodes` that `pos` is in: of those that do, the one that starts
/// last.
fn holding<'a>(nodes: &[Around<'a>], pos: Pos) -> Option<Around<'a>> {
    let mut best: Option<(Pos, Around)> = None;
    for &node in nodes {
        let end = node.head.span.end;
        let Some(start) = starts(node).filter(|&x| x <= pos) else {
            continue;
        };
        if end.is_known() && end < pos {
            continue;
        }
        if best.is_none_or(|x| x.0 <= start) {
            best = Some((start, node));
        }
    }
    best.map(|x| x.1)
}

/// Where the text of a node starts. A node's own place may be further in, as
/// that of `a + b` is at its operator, and the tests above a declaration are
/// before its extent. The keyword of `x |> case f()` is before `f()`, which is
/// the stage above the `case` and no part of it.
fn starts(node: Around<'_>) -> Option<Pos> {
    let mut held = Vec::new();
    node.shape.fields(&mut |_, view| below(view, &mut held));
    let extent = node.head.span;
    let is_after = cast::<Case>(node.shape).is_some_and(|x| x.stage_prefix)
        || cast::<If>(node.shape).is_some_and(|x| x.stage_prefix);
    if is_after {
        return held.into_iter().filter_map(starts).min();
    }
    if extent.is_known() {
        let pos = held.iter().map(|x| x.head.pos).filter(|x| x.is_known());
        return pos.chain([extent.start]).min();
    }
    let inner = held.into_iter().filter_map(starts).min();
    // A block is where its statements are: its own place is that of what it is
    // the block of. A statement around a value has a line and no column.
    let own = Some(node.head.pos).filter(|x| x.is_known() && x.col > 0);
    match node.shape.name() {
        "Block" => inner.or(own),
        _ => inner.into_iter().chain(own).min(),
    }
}

/// The nodes a field holds, past the lists and the records around them.
fn below<'a>(view: View<'a>, out: &mut Vec<Around<'a>>) {
    match view {
        View::Node(head, shape) => out.push(Around { head, shape }),
        View::Record(shape) => shape.fields(&mut |_, view| below(view, out)),
        View::List(list) => list.each(&mut |view| below(view, out)),
        _ => {}
    }
}
