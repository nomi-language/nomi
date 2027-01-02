//! Every bracketed, comma-separated sequence: a literal, a call's arguments,
//! parameters, a pattern.

use std::borrow::Cow;

use nomi_syntax::ast::{ItemComments, Node, NodeId, NodeKind, Syntax, Trivia};

use crate::doc::{
    cat, concat, group, hidden, if_broken, indent, line, line_or_empty, local_broken, text,
    with_indent, Doc, Hard, Nil, UNBOUNDED,
};
use crate::emit::{emit, end_trivia};
use crate::layout::{text_width, Layout};
use crate::tree::{is_blank, is_commented, start_line, without_parens};

/// How a list is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// On one line when it fits, and otherwise one element to a line, with a
    /// comma after the last.
    ByWidth,
    /// One element to a line, and the groups around it break as they do
    /// around a list too wide for its line.
    Broken,
    /// One element to a line, and the groups around it stay as they are.
    BrokenAlone,
}

/// The comments around one element.
#[derive(Clone, Default)]
pub(crate) struct Around<'a> {
    pub(crate) before: Vec<&'a str>,
    pub(crate) trailing: Vec<&'a str>,
    pub(crate) after: Vec<&'a str>,
}

fn texts(trivia: &[Trivia]) -> Vec<&str> {
    trivia.iter().map(|t| &*t.text).collect()
}

impl<'a> Around<'a> {
    pub(crate) fn new(c: &'a ItemComments) -> Around<'a> {
        Around {
            before: texts(&c.before),
            trailing: texts(&c.trailing),
            after: texts(&c.after),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.before.is_empty() && self.trailing.is_empty() && self.after.is_empty()
    }
}

/// The comments around each of `nodes`.
pub(crate) fn around<'a>(items: impl IntoIterator<Item = &'a ItemComments>) -> Vec<Around<'a>> {
    items.into_iter().map(Around::new).collect()
}

pub(crate) fn around_nodes<'a, K: 'a>(
    nodes: impl IntoIterator<Item = &'a Syntax<K>>,
) -> Vec<Around<'a>> {
    around(nodes.into_iter().map(|n| &n.head.comments().item))
}

pub(crate) fn any_comments(around: &[Around]) -> bool {
    around.iter().any(|c| !c.is_empty())
}

pub(crate) fn nodes_have_comments<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> bool {
    nodes
        .into_iter()
        .any(|n| is_commented(&n.head.comments().item))
}

/// A list to write.
pub(crate) struct List<'a> {
    open: Cow<'a, str>,
    close: &'static str,
    elements: Vec<Doc<'a>>,
    shape: Shape,
    around: Vec<Around<'a>>,
    /// The comments before the closing bracket.
    end: &'a [Trivia],
    /// The pipeline or operator chain each element ends with.
    chains: Vec<Option<NodeId>>,
    last_comma: bool,
}

impl<'a> List<'a> {
    pub(crate) fn new(
        open: impl Into<Cow<'a, str>>,
        close: &'static str,
        elements: Vec<Doc<'a>>,
    ) -> List<'a> {
        List {
            open: open.into(),
            close,
            elements,
            shape: Shape::ByWidth,
            around: Vec::new(),
            end: &[],
            chains: Vec::new(),
            last_comma: true,
        }
    }

    /// Says the node each element ends with: a named argument's value, an
    /// entry's.
    pub(crate) fn ends<'n>(mut self, nodes: impl IntoIterator<Item = &'n Node>) -> Self {
        self.chains = nodes.into_iter().map(chain).collect();
        self
    }

    /// Whether the last element of the broken form has a comma.
    pub(crate) fn last_comma(mut self, last_comma: bool) -> Self {
        self.last_comma = last_comma;
        self
    }

    /// The list one element to a line, as one too wide for its line is.
    pub(crate) fn broken(mut self) -> Self {
        self.shape = Shape::Broken;
        self
    }

    /// The list one element to a line, with the comments around its elements
    /// and before its closing bracket, without breaking what is around it.
    pub(crate) fn commented(mut self, around: Vec<Around<'a>>, end: &'a [Trivia]) -> Self {
        self.shape = Shape::BrokenAlone;
        self.around = around;
        self.end = end;
        self
    }

    pub(crate) fn doc(self) -> Doc<'a> {
        let by_width = self.shape == Shape::ByWidth;
        if by_width && self.elements.is_empty() {
            return text(format!("{}{}", self.open, self.close));
        }
        let (edge, separator) = if by_width {
            (line_or_empty(), line())
        } else {
            (Hard, Hard)
        };
        let final_comma = match (self.last_comma, by_width) {
            (false, _) => Nil,
            (true, true) => if_broken(Nil, text(",")),
            (true, false) => text(","),
        };
        let mut gaps = self.gaps().into_iter();
        let mut around = self.around.into_iter();
        let last = self.elements.len().saturating_sub(1);
        let mut body = Vec::with_capacity(self.elements.len() * 4 + 1);
        for (i, element) in self.elements.into_iter().enumerate() {
            if i == 0 {
                body.push(edge.clone());
            } else {
                body.push(separator.clone());
                body.extend(gaps.next());
            }
            let c = around.next().unwrap_or_default();
            for comment in c.before {
                body.extend([text(comment), Hard]);
            }
            body.push(element);
            body.push(if i < last {
                text(",")
            } else {
                final_comma.clone()
            });
            body.extend(c.trailing.into_iter().map(same_line_comment));
            for comment in c.after {
                body.extend([Hard, text(comment)]);
            }
        }
        body.push(end_trivia(self.end.iter().filter(|t| !is_blank(t))));
        let doc = cat![text(self.open), indent(concat(body)), edge, self.close];
        match self.shape {
            Shape::BrokenAlone => local_broken(doc),
            _ => group(doc),
        }
    }

    /// What is written between each two elements after the line break: a
    /// second break, which leaves a blank line, when either is a chain that
    /// breaks at its operator, since nothing else shows where such an element
    /// ends. In a list on one line the second break writes nothing.
    fn gaps(&self) -> Vec<Doc<'a>> {
        let count = self.elements.len();
        let element = |i: usize| {
            let chain = self.chains.get(i).copied().flatten()?;
            let comma = i + 1 < count || self.last_comma;
            let element = self.elements[i].clone();
            Some((if comma { cat![element, ","] } else { element }, chain))
        };
        let between = |i: usize| {
            let pair = [element(i - 1), element(i)];
            if pair.iter().all(Option::is_none) {
                return Nil;
            }
            with_indent(move |indent, width| {
                let breaks = |(doc, chain): &(Doc<'a>, NodeId)| {
                    let mut out = Layout::default();
                    out.write(doc, indent, indent, width);
                    out.chain_starts_line(*chain)
                };
                if pair.iter().flatten().any(breaks) {
                    line_or_empty()
                } else {
                    Nil
                }
            })
        };
        (1..count).map(between).collect()
    }
}

/// The chain an element that ends with `n` ends with. Any other node closes
/// what it opens.
fn chain(n: &Node) -> Option<NodeId> {
    match &n.kind {
        NodeKind::Binary(_) => Some(n.head.id),
        NodeKind::NamedArg(v) => chain(&v.value),
        _ => None,
    }
}

/// A comment after an element or a member, on its line, which breaks no
/// group.
pub(crate) fn same_line_comment(comment: &str) -> Doc<'_> {
    hidden(cat![" ", comment])
}

/// The elements on one line between brackets.
pub(crate) fn flat_list<'a>(
    open: impl Into<Cow<'a, str>>,
    close: &'static str,
    elements: Vec<Doc<'a>>,
) -> Doc<'a> {
    cat![text(open), crate::doc::join(&text(", "), elements), close]
}

/// `flat_list`, or with a comment around an element, one to a line. The
/// syntax has no comma after the last.
pub(crate) fn plain_list<'a>(
    open: impl Into<Cow<'a, str>>,
    close: &'static str,
    elements: Vec<Doc<'a>>,
    around: Vec<Around<'a>>,
) -> Doc<'a> {
    if !any_comments(&around) {
        return flat_list(open, close, elements);
    }
    List::new(open, close, elements)
        .last_comma(false)
        .commented(around, &[])
        .doc()
}

/// Whether a list is written one element to a line because its source is,
/// and one of its elements is broken whatever the width. Such an element
/// does not break the list, so the list would hug it here, and the next
/// format would find it broken.
pub(crate) fn keeps_broken_lines(open: u32, first: u32, elements: &[Doc]) -> bool {
    open > 0 && first > open && elements.iter().any(has_line_break)
}

/// Whether `doc` has a line break that is written whatever its groups do.
/// One in an [`Doc::IfBroken`] is not.
pub(crate) fn has_line_break(doc: &Doc) -> bool {
    match doc {
        Doc::Hard => true,
        Doc::Concat(docs) => docs.iter().any(has_line_break),
        Doc::Nest(_, d)
        | Doc::Group(d)
        | Doc::Hidden(d)
        | Doc::InString(d)
        | Doc::LocalBroken { doc: d, .. } => has_line_break(d),
        Doc::WithIndent(f) => has_line_break(&f(0, UNBOUNDED)),
        Doc::WithColumn(f) => has_line_break(&f(0, 0, UNBOUNDED)),
        Doc::AtLineIndent(f) => has_line_break(&f(true)),
        _ => false,
    }
}

/// The text of each item, when every one is a number without a comment. A
/// broken list packs numbers several to a line.
pub(crate) fn number_texts(items: &[Node]) -> Option<Vec<String>> {
    let is_literal = |n: &Node| {
        matches!(
            n.kind,
            NodeKind::IntLit(_)
                | NodeKind::FloatLit(_)
                | NodeKind::DecimalLit(_)
                | NodeKind::PercentLit(_)
        )
    };
    let is_number = |n: &Node| {
        let n = without_parens(n);
        is_literal(n)
            || matches!(&n.kind, NodeKind::Unary(v) if v.op.0 == "-" && is_literal(without_parens(&v.right)))
    };
    if items.is_empty() || nodes_have_comments(items) || !items.iter().all(is_number) {
        return None;
    }
    items
        .iter()
        .map(|n| {
            let mut out = String::new();
            plain_text(&emit(n), &mut out).then_some(out)
        })
        .collect()
}

/// Writes the text of `doc` when it is only text.
fn plain_text(doc: &Doc, out: &mut String) -> bool {
    match doc {
        Doc::Nil => true,
        Doc::Text(s) => {
            out.push_str(s);
            true
        }
        Doc::Concat(docs) => docs.iter().all(|d| plain_text(d, out)),
        _ => false,
    }
}

/// A list of numbers: on one line when it fits, and otherwise as many to a
/// line as fit. With `broken` it is broken even when it fits.
pub(crate) fn number_list<'a>(open: String, texts: Vec<String>, broken: bool) -> Doc<'a> {
    let widths: Vec<isize> = texts.iter().map(|s| text_width(s)).collect();
    let body = with_indent(move |indent, width| {
        // Each entry is followed by its comma, and by a space on its line.
        let mut parts = Vec::with_capacity(texts.len() * 2);
        let mut column = 0;
        for (i, (entry, width_of)) in texts.iter().zip(&widths).enumerate() {
            if i > 0 {
                if column + 2 + width_of < width - indent {
                    parts.push(text(", "));
                    column += 2;
                } else {
                    parts.extend([text(","), line()]);
                    column = 0;
                }
            }
            parts.push(text(entry.clone()));
            column += width_of;
        }
        concat(parts)
    });
    if broken {
        return local_broken(cat![open, indent(cat![Hard, body]), ",", Hard, "]"]);
    }
    group(cat![
        open,
        indent(cat![line_or_empty(), body]),
        if_broken(Nil, text(",")),
        line_or_empty(),
        "]"
    ])
}

/// The line a list's first element starts on, or 0.
pub(crate) fn first_line(items: &[Node]) -> u32 {
    items.first().map_or(0, |n| start_line(&n.head))
}
