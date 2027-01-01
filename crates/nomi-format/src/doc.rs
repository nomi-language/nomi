//! The document algebra: what the emitter writes and [`crate::layout`]
//! chooses the line breaks of.
//!
//! It is Wadler's, with a [`Doc::Group`] as the one place a choice is made:
//! flat when it fits the line, with what follows it on the line counted, and
//! broken otherwise. The other documents say what a choice cannot see
//! ([`local_broken`], [`hidden`]), are built from the place they are written
//! at ([`with_indent`], [`with_column`], [`at_line_indent`]), or place a
//! comment ([`comment_after`], [`comment_before`]).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use nomi_syntax::ast::NodeId;

use crate::align::Mark;

/// The spaces of one level of indentation.
pub(crate) const INDENT: isize = 4;
/// The columns of a line.
pub(crate) const WIDTH: isize = 100;
/// A width no line reaches: what a document is built at when it is measured
/// flat.
pub(crate) const UNBOUNDED: isize = 1 << 30;

/// A document built from an indent and a width.
type FromIndent<'a> = dyn Fn(isize, isize) -> Doc<'a> + 'a;
/// A document built from a column, an indent and a width.
type FromColumn<'a> = dyn Fn(isize, isize, isize) -> Doc<'a> + 'a;
/// A document built from whether it starts its line.
type FromLineStart<'a> = dyn Fn(bool) -> Doc<'a> + 'a;

#[derive(Clone)]
pub(crate) enum Doc<'a> {
    Nil,
    Text(Cow<'a, str>),
    /// Text whose trailing spaces stay: a line of a multi-line string.
    Verbatim(Cow<'a, str>),
    /// A line break in a broken group, and this text in a flat one.
    Line(&'static str),
    /// A line break. A group that holds one is broken.
    Hard,
    Concat(Rc<[Doc<'a>]>),
    Nest(isize, Rc<Doc<'a>>),
    Group(Rc<Doc<'a>>),
    /// The first in a flat group and the second in a broken one.
    IfBroken(Rc<(Doc<'a>, Doc<'a>)>),
    LocalBroken {
        doc: Rc<Doc<'a>>,
        first_line: bool,
    },
    Hidden(Rc<Doc<'a>>),
    WithIndent(Rc<FromIndent<'a>>),
    WithColumn(Rc<FromColumn<'a>>),
    AtLineIndent(Rc<FromLineStart<'a>>),
    /// A comment that ends its line, whatever is written after it.
    Comment {
        text: &'a str,
        before: bool,
    },
    /// The lines of a multi-line string, whose breaks end no line of code.
    InString(Rc<Doc<'a>>),
    /// A place alignment pads at. It takes no column.
    Mark(Mark),
    /// The end of a header whose body starts on the line below, at this
    /// indent. A comment that waits for the end of the header's line goes
    /// above the body's first line, since it would read back as the body's.
    BodyBelow,
    /// Where an operator of a chain is written, after a line break the chain
    /// may make. A layout records the chains one of whose operators starts a
    /// line ([`crate::layout::Layout::chain_starts_line`]).
    OperatorAt(NodeId),
}

pub(crate) use Doc::{BodyBelow, Hard, Nil};

/// Text on one line.
pub(crate) fn text<'a>(s: impl Into<Cow<'a, str>>) -> Doc<'a> {
    Doc::Text(s.into())
}

/// A line break, or a space in a flat group.
pub(crate) fn line<'a>() -> Doc<'a> {
    Doc::Line(" ")
}
/// A line break, or nothing in a flat group.
pub(crate) fn line_or_empty<'a>() -> Doc<'a> {
    Doc::Line("")
}

pub(crate) fn concat(docs: Vec<Doc<'_>>) -> Doc<'_> {
    match docs.len() {
        0 => Nil,
        1 => docs.into_iter().next().unwrap_or(Nil),
        _ => Doc::Concat(docs.into()),
    }
}

/// The documents and strings given, one after another.
macro_rules! cat {
    ($($x:expr),* $(,)?) => {
        $crate::doc::concat(vec![$($crate::doc::Doc::from($x)),*])
    };
}
pub(crate) use cat;

impl<'a> From<&'a str> for Doc<'a> {
    fn from(s: &'a str) -> Doc<'a> {
        text(s)
    }
}

impl From<String> for Doc<'_> {
    fn from(s: String) -> Self {
        text(s)
    }
}

pub(crate) fn join<'a>(separator: &Doc<'a>, docs: Vec<Doc<'a>>) -> Doc<'a> {
    let mut out = Vec::with_capacity(docs.len() * 2);
    for (i, d) in docs.into_iter().enumerate() {
        if i > 0 {
            out.push(separator.clone());
        }
        out.push(d);
    }
    concat(out)
}

/// `doc` with its line breaks `n` columns further in.
pub(crate) fn nest(n: isize, doc: Doc<'_>) -> Doc<'_> {
    Doc::Nest(n, Rc::new(doc))
}

/// `doc` one level of indentation further in.
pub(crate) fn indent(doc: Doc<'_>) -> Doc<'_> {
    nest(INDENT, doc)
}

pub(crate) fn group(doc: Doc<'_>) -> Doc<'_> {
    Doc::Group(Rc::new(doc))
}

/// `flat` in a flat group and `broken` in a broken one.
pub(crate) fn if_broken<'a>(flat: Doc<'a>, broken: Doc<'a>) -> Doc<'a> {
    Doc::IfBroken(Rc::new((flat, broken)))
}

/// `doc` broken, whatever the group around it is, without breaking that
/// group: a literal kept across lines in a call that stays on its line.
pub(crate) fn local_broken(doc: Doc<'_>) -> Doc<'_> {
    Doc::LocalBroken {
        doc: Rc::new(doc),
        first_line: false,
    }
}

/// [`local_broken`] for a block that opens on the line it starts on, whose
/// first line counts toward that line's width.
pub(crate) fn local_broken_block(doc: Doc<'_>) -> Doc<'_> {
    Doc::LocalBroken {
        doc: Rc::new(doc),
        first_line: true,
    }
}

/// `doc`, which no choice of a layout counts: a comment after code may pass
/// the width and does not break the code.
pub(crate) fn hidden(doc: Doc<'_>) -> Doc<'_> {
    Doc::Hidden(Rc::new(doc))
}

/// A document built from the indent it is written at and the width, for a
/// choice that measures several lines each on its own. It is built once for
/// each indent and width, since the choices around it ask for it again.
pub(crate) fn with_indent<'a>(f: impl Fn(isize, isize) -> Doc<'a> + 'a) -> Doc<'a> {
    let built: RefCell<HashMap<(isize, isize), Doc<'a>>> = RefCell::default();
    Doc::WithIndent(Rc::new(move |indent, width| {
        if let Some(doc) = built.borrow().get(&(indent, width)) {
            return doc.clone();
        }
        let doc = f(indent, width);
        built.borrow_mut().insert((indent, width), doc.clone());
        doc
    }))
}

/// A document built from the column it starts at, the indent and the width.
/// Its flat text is the same at every column.
pub(crate) fn with_column<'a>(f: impl Fn(isize, isize, isize) -> Doc<'a> + 'a) -> Doc<'a> {
    Doc::WithColumn(Rc::new(f))
}

/// A document built from whether it starts its line, and nested at that
/// line's indent, whatever is around it.
pub(crate) fn at_line_indent<'a>(f: impl Fn(bool) -> Doc<'a> + 'a) -> Doc<'a> {
    Doc::AtLineIndent(Rc::new(f))
}

/// A comment written at the end of the line it falls on.
pub(crate) fn comment_after(text: &str) -> Doc<'_> {
    Doc::Comment {
        text,
        before: false,
    }
}

/// A comment before the document after it: on the line above when that
/// document starts a line, and otherwise at the end of the line.
pub(crate) fn comment_before(text: &str) -> Doc<'_> {
    Doc::Comment { text, before: true }
}

pub(crate) fn in_string(doc: Doc<'_>) -> Doc<'_> {
    Doc::InString(Rc::new(doc))
}
