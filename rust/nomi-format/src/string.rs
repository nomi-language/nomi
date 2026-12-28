//! String literals of every form.

use nomi_syntax::ast::{Head, Node, StringInterp, StringLit, StringPart, TaggedString};
use nomi_text::literal::string_literal_body;

use crate::doc::{
    at_line_indent, cat, concat, in_string, indent, nest, text, with_column, Doc, Hard, Nil,
    UNBOUNDED,
};
use crate::emit::emit;
use crate::layout::{render, text_width};
use crate::pipe::{emit_pipe, with_pipe_dangling, Stacking};
use crate::tree::{end_line, pipe, start_line};

/// A part of a string: its text or the expression of a `${…}`.
#[derive(Clone, Copy)]
enum Piece<'a> {
    Text(&'a str),
    Expr(&'a Node),
}

fn pieces<'a>(parts: &'a [StringPart]) -> Vec<Piece<'a>> {
    let piece = |p: &'a StringPart| match p {
        StringPart::Text(t) => Piece::Text(&t.value),
        StringPart::Expr(e) => Piece::Expr(&e.expr),
    };
    parts.iter().map(piece).collect()
}

/// `s` with each `${` written `\${`, which is read as text.
fn escape_slots(s: &str) -> String {
    s.replace("${", "\\${")
}

fn escaped(s: &str) -> String {
    escape_slots(&string_literal_body(s.as_bytes()))
}

/// `s` as a string literal.
pub(crate) fn quoted(s: &str) -> String {
    format!("\"{}\"", escaped(s))
}

pub(crate) fn emit_string<'a>(head: &'a Head, v: &'a StringLit) -> Doc<'a> {
    let on_one_line = v.end.line == head.pos.line;
    match (v.triple, v.raw) {
        (true, true) => multi_line("", vec![Piece::Text(&v.value)], true, false),
        (false, true) => cat!["`", &*v.value, "`"],
        // In the form on lines of its own a last `\r` would end a line, and
        // the lexer drops one before a line feed.
        (true, false) if v.value.ends_with('\r') && !v.value.contains('\n') => {
            text(format!("\"\"\"{}\"\"\"", escape_slots(&v.value)))
        }
        (true, false) => multi_line("", vec![Piece::Text(&v.value)], false, on_one_line),
        (false, false) => text(quoted(&v.value)),
    }
}

pub(crate) fn emit_string_interp<'a>(head: &'a Head, v: &'a StringInterp) -> Doc<'a> {
    if v.triple {
        return multi_line("", pieces(&v.parts), false, v.end.line == head.pos.line);
    }
    one_line("", &pieces(&v.parts))
}

pub(crate) fn emit_tagged<'a>(head: &'a Head, v: &'a TaggedString) -> Doc<'a> {
    let pieces = pieces(&v.parts);
    if v.triple {
        let span = head.span;
        let on_one_line = span.is_known() && span.start.line == span.end.line;
        return multi_line(&v.tag, pieces, v.raw, on_one_line);
    }
    if !v.raw {
        return one_line(&v.tag, &pieces);
    }
    let body = pieces.into_iter().map(|p| match p {
        Piece::Text(s) => text(s),
        Piece::Expr(_) => Nil,
    });
    cat![&*v.tag, "`", concat(body.collect()), "`"]
}

fn one_line<'a>(tag: &'a str, pieces: &[Piece<'a>]) -> Doc<'a> {
    let mut parts = vec![text(tag), text("\"")];
    for piece in pieces {
        parts.push(match *piece {
            Piece::Text(s) => text(escaped(s)),
            Piece::Expr(n) => cat!["${", emit_slot(n), "}"],
        });
    }
    parts.push(text("\""));
    concat(parts)
}

/// The expression of a `${…}`. The text around it cannot break, so one
/// written on one line stays on it, however long that is.
fn emit_slot(n: &Node) -> Doc<'_> {
    let doc = match pipe(n) {
        Some(_) => with_pipe_dangling(n, emit_pipe(n, Stacking::AsWritten)),
        None => emit(n),
    };
    if start_line(&n.head) == end_line(&n.head) {
        let flat = render(&doc, UNBOUNDED);
        if !flat.contains('\n') {
            return text(flat);
        }
    }
    doc
}

/// A triple-quoted literal, or a multi-line raw one: its text on the lines
/// below its opening delimiter. One written on one line stays on it when it
/// fits.
fn multi_line<'a>(tag: &'a str, pieces: Vec<Piece<'a>>, raw: bool, on_one_line: bool) -> Doc<'a> {
    let delimiter = if raw { "`" } else { "\"\"\"" };
    let slots: Vec<Option<Doc>> = pieces
        .iter()
        .map(|p| match p {
            Piece::Text(_) => None,
            Piece::Expr(n) => Some(emit_slot(n)),
        })
        .collect();
    let mut body = Vec::with_capacity(pieces.len());
    for (i, piece) in pieces.iter().enumerate() {
        match (piece, &slots[i]) {
            (Piece::Text(s), _) if raw => body_lines(s, i + 1 == pieces.len(), &mut body),
            (Piece::Text(s), _) => {
                body_lines(&escape_slots(s), i + 1 == pieces.len(), &mut body);
            }
            // The lines of an expression continue from the column of its
            // `${`, with the text around it.
            (_, Some(slot)) => {
                let slot = slot.clone();
                body.push(with_column(move |col, indent, _| {
                    cat!["${", nest(col - indent, slot.clone()), "}"]
                }));
            }
            _ => {}
        }
    }
    let framed = framed(cat![
        tag,
        delimiter,
        in_string(cat![Hard, concat(body), Hard, delimiter]),
    ]);
    let breaks = |p: &Piece| matches!(p, Piece::Text(s) if s.contains('\n') || s.ends_with('\r'));
    if raw || !on_one_line || pieces.iter().any(breaks) {
        return framed;
    }
    let mut parts = vec![text(tag), text(delimiter)];
    for (piece, slot) in pieces.iter().zip(slots) {
        match (piece, slot) {
            (Piece::Text(s), _) => parts.push(Doc::Verbatim(escape_slots(s).into())),
            (_, Some(slot)) => parts.push(cat!["${", slot, "}"]),
            _ => {}
        }
    }
    parts.push(text(delimiter));
    let one = in_string(concat(parts));
    let flat = render(&one, UNBOUNDED);
    if flat.contains('\n') {
        return framed;
    }
    let width_of = text_width(&flat);
    with_column(move |col, _, width| {
        if col + width_of > width {
            framed.clone()
        } else {
            one.clone()
        }
    })
}

/// A literal whose text and closing delimiter are at the indent of the line
/// it opens on, or one level in when something is before it there.
fn framed(literal: Doc<'_>) -> Doc<'_> {
    at_line_indent(move |starts_line| {
        if starts_line {
            literal.clone()
        } else {
            indent(literal.clone())
        }
    })
}

/// Text of a multi-line literal, whose lines each start at the indent. With
/// `ends_body` the closing delimiter's line break follows it. The lexer
/// drops the `\r` right before a line feed, so a line that ends in one gets
/// another.
fn body_lines(s: &str, ends_body: bool, out: &mut Vec<Doc<'_>>) {
    if s.is_empty() {
        return;
    }
    let mut lines = s.split('\n').peekable();
    let mut first = true;
    while let Some(line) = lines.next() {
        if !first {
            out.push(Hard);
        }
        first = false;
        let mut line = line.to_string();
        if line.ends_with('\r') && (ends_body || lines.peek().is_some()) {
            line.push('\r');
        }
        if !line.is_empty() {
            out.push(Doc::Verbatim(line.into()));
        }
    }
}
