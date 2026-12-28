//! Chooses the line breaks of a [`Doc`] and writes it.
//!
//! A group is flat when its flat text and what follows it on its line fit
//! the width ([`fits`]). A comment that ends a line is held back until the
//! line ends ([`Layout::flush_comments`]), and goes elsewhere when the line
//! cannot take it. The places alignment pads at are kept beside the text,
//! and [`crate::align`] pads them once every break is chosen, so alignment
//! never moves one.

use std::collections::HashSet;

use nomi_host::{find, HostFn};
use nomi_rt::Value;
use nomi_syntax::ast::NodeId;

use crate::align::{align, Mark, Marked};
use crate::doc::{Doc, UNBOUNDED};

/// The columns `s` takes, as a terminal shows it.
pub(crate) fn text_width(s: &str) -> isize {
    if s.is_ascii() {
        return s.len() as isize;
    }
    let width = match find("strings.String.display_width") {
        Some(HostFn::Pure(width)) => width(&[Value::string(s)]).ok(),
        _ => None,
    };
    match width {
        Some(Value::Int(n)) => n.as_i64().map_or(0, |n| n as isize),
        _ => s.chars().count() as isize,
    }
}

/// `doc` laid out at `width` and aligned.
pub(crate) fn render(doc: &Doc, width: isize) -> String {
    let mut out = Layout::default();
    out.write(doc, 0, 0, width);
    align(out.finish(), width)
}

/// What follows a document on its line: the rest of each concatenation
/// around it.
#[derive(Clone, Copy)]
pub(crate) struct Tail<'t, 'a> {
    docs: &'t [Doc<'a>],
    /// Whether the concatenation is of a broken group.
    broken: bool,
    next: Option<&'t Tail<'t, 'a>>,
}

impl<'t, 'a> Tail<'t, 'a> {
    /// `docs`, of a flat group, and nothing after them.
    pub(crate) fn new(docs: &'t [Doc<'a>]) -> Tail<'t, 'a> {
        Tail {
            docs,
            broken: false,
            next: None,
        }
    }
}

/// Whether `doc` written flat, with the part of `tail` on its line, takes at
/// most `room` columns.
pub(crate) fn fits(doc: &Doc, tail: Option<&Tail>, room: isize) -> bool {
    if room < 0 {
        return false;
    }
    let mut room = room;
    if !fits_flat(doc, &mut room) {
        return false;
    }
    let mut tail = tail;
    while let Some(t) = tail {
        for doc in t.docs {
            if !fits_tail(doc, &mut room, t.broken) {
                return false;
            }
            if ends_line(doc, t.broken) {
                return true;
            }
        }
        tail = t.next;
    }
    true
}

fn take(room: &mut isize, width: isize) -> bool {
    *room -= width;
    *room >= 0
}

/// Takes the flat width of `doc` from `room`, and answers whether it fits. A
/// line break in `doc` does not.
fn fits_flat(doc: &Doc, room: &mut isize) -> bool {
    match doc {
        Doc::Text(s) | Doc::Verbatim(s) => take(room, text_width(s)),
        Doc::Line(alt) => take(room, alt.len() as isize),
        Doc::Hard => false,
        Doc::Concat(docs) => docs.iter().all(|d| fits_flat(d, room)),
        Doc::Nest(_, d) | Doc::Group(d) | Doc::InString(d) => fits_flat(d, room),
        Doc::IfBroken(branches) => fits_flat(&branches.0, room),
        Doc::LocalBroken {
            doc,
            first_line: true,
        } => first_line(doc, room).0,
        // What follows a literal kept across lines is after its closing
        // bracket, so that line counts.
        Doc::LocalBroken { doc, .. } => match last_line(doc) {
            (width, true) => take(room, width),
            _ => true,
        },
        Doc::WithIndent(f) => fits_flat(&f(0, UNBOUNDED), room),
        Doc::WithColumn(f) => fits_flat(&f(0, 0, UNBOUNDED), room),
        Doc::AtLineIndent(f) => fits_flat(&f(true), room),
        Doc::Nil
        | Doc::Hidden(_)
        | Doc::Comment { .. }
        | Doc::Mark(_)
        | Doc::BodyBelow
        | Doc::OperatorAt(_) => true,
    }
}

/// Takes the width of `doc`, a part of a tail, up to its first line break.
/// With `broken` it is a part of a broken group, so an [`Doc::IfBroken`] is
/// its second document.
fn fits_tail(doc: &Doc, room: &mut isize, broken: bool) -> bool {
    match doc {
        Doc::Text(s) | Doc::Verbatim(s) => take(room, text_width(s)),
        Doc::Concat(docs) => {
            for d in docs.iter() {
                if !fits_tail(d, room, broken) {
                    return false;
                }
                if ends_line(d, broken) {
                    return true;
                }
            }
            true
        }
        Doc::Nest(_, d) | Doc::InString(d) => fits_tail(d, room, broken),
        // A group whose flat text does not fit the line is broken there, so
        // its line is what its broken form writes first.
        Doc::Group(d) => {
            let mut flat = *room;
            let fits = fits_flat(d, &mut flat);
            fits_tail(d, room, !fits)
        }
        Doc::IfBroken(branches) => {
            let (flat, wide) = &**branches;
            fits_tail(if broken { wide } else { flat }, room, broken)
        }
        Doc::LocalBroken { doc, .. } => first_line(doc, room).0,
        Doc::WithIndent(f) => fits_tail(&f(0, UNBOUNDED), room, false),
        Doc::WithColumn(f) => fits_tail(&f(0, 0, UNBOUNDED), room, false),
        Doc::AtLineIndent(f) => fits_tail(&f(true), room, false),
        Doc::Line(_)
        | Doc::Hard
        | Doc::Nil
        | Doc::Hidden(_)
        | Doc::Comment { .. }
        | Doc::Mark(_)
        | Doc::BodyBelow
        | Doc::OperatorAt(_) => true,
    }
}

/// Takes the flat width of `doc` up to its first [`Doc::Hard`]. The second
/// answer says it has one.
fn first_line(doc: &Doc, room: &mut isize) -> (bool, bool) {
    match doc {
        Doc::Hard => (true, true),
        Doc::Concat(docs) => {
            for d in docs.iter() {
                let (fits, ended) = first_line(d, room);
                if !fits || ended {
                    return (fits, ended);
                }
            }
            (true, false)
        }
        Doc::Nest(_, d) | Doc::Group(d) | Doc::InString(d) | Doc::LocalBroken { doc: d, .. } => {
            first_line(d, room)
        }
        Doc::IfBroken(branches) => first_line(&branches.0, room),
        Doc::WithIndent(f) => first_line(&f(0, UNBOUNDED), room),
        Doc::WithColumn(f) => first_line(&f(0, 0, UNBOUNDED), room),
        Doc::AtLineIndent(f) => first_line(&f(true), room),
        _ => (fits_flat(doc, room), false),
    }
}

/// The flat width of `doc` after its last [`Doc::Hard`]. The second answer
/// says it has one.
fn last_line(doc: &Doc) -> (isize, bool) {
    match doc {
        Doc::Text(s) | Doc::Verbatim(s) => (text_width(s), false),
        Doc::Line(alt) => (alt.len() as isize, false),
        Doc::Hard => (0, true),
        Doc::Concat(docs) => {
            let mut width = 0;
            for d in docs.iter().rev() {
                let (w, ended) = last_line(d);
                width += w;
                if ended {
                    return (width, true);
                }
            }
            (width, false)
        }
        Doc::Nest(_, d) | Doc::Group(d) | Doc::InString(d) | Doc::LocalBroken { doc: d, .. } => {
            last_line(d)
        }
        Doc::IfBroken(branches) => last_line(&branches.0),
        Doc::WithIndent(f) => last_line(&f(0, UNBOUNDED)),
        Doc::WithColumn(f) => last_line(&f(0, 0, UNBOUNDED)),
        Doc::AtLineIndent(f) => last_line(&f(true)),
        _ => (0, false),
    }
}

/// Whether `doc`, a part of a tail, has a line break, after which nothing is
/// on the line.
fn ends_line(doc: &Doc, broken: bool) -> bool {
    match doc {
        Doc::Line(_) | Doc::Hard => true,
        Doc::Concat(docs) => docs.iter().any(|d| ends_line(d, broken)),
        Doc::Nest(_, d) | Doc::InString(d) => ends_line(d, broken),
        Doc::Group(d) => ends_line(d, false),
        Doc::IfBroken(branches) if broken => ends_line(&branches.1, true),
        Doc::IfBroken(branches) => ends_line(&branches.0, false),
        Doc::LocalBroken { doc, .. } => first_line(doc, &mut { UNBOUNDED }).1,
        Doc::WithIndent(f) => ends_line(&f(0, UNBOUNDED), false),
        Doc::WithColumn(f) => ends_line(&f(0, 0, UNBOUNDED), false),
        Doc::AtLineIndent(f) => ends_line(&f(true), false),
        _ => false,
    }
}

/// A comment waiting for the end of its line.
struct Waiting<'a> {
    text: &'a str,
    /// The indent its document was written at.
    indent: isize,
}

/// The text a layout writes. Spaces before a line break are dropped as the
/// break is written, back to the end of the last verbatim text.
#[derive(Default)]
pub(crate) struct Layout<'a> {
    text: Marked,
    /// Where the last verbatim text ends.
    kept: usize,
    waiting: Vec<Waiting<'a>>,
    /// Whether the line being written ends in a comment.
    line_comment: bool,
    /// The comments that could not end their line, for lines of their own
    /// above the next line with content, and the indent of the line.
    own_line: Vec<&'a str>,
    own_line_indent: isize,
    /// Whether the line they could not end ended in an opening bracket.
    own_line_opener: bool,
    in_string: u32,
    /// The indent of the body, while a header's line is being written.
    body_below: Option<isize>,
    /// The marks waiting for the next content, so that a mark is never among
    /// spaces that are dropped.
    marks: Vec<Mark>,
    chains: HashSet<NodeId>,
}

/// Where a document is written.
#[derive(Clone, Copy)]
struct At {
    indent: isize,
    /// The indent where the flat group around it started. A document broken
    /// on its own there is nested from it, since the group's own nesting is
    /// for a form it does not have.
    flat_base: Option<isize>,
    width: isize,
    broken: bool,
}

impl<'a> Layout<'a> {
    /// Writes `doc` from column `col`.
    pub(crate) fn write(&mut self, doc: &Doc<'a>, col: isize, indent: isize, width: isize) {
        let at = At {
            indent,
            flat_base: None,
            width,
            broken: false,
        };
        self.doc(doc, col, at, None);
    }

    /// Whether an operator of `chain` starts a line.
    pub(crate) fn chain_starts_line(&self, chain: NodeId) -> bool {
        self.chains.contains(&chain)
    }

    /// Writes `doc`, and answers the column after it.
    fn doc(&mut self, doc: &Doc<'a>, col: isize, at: At, tail: Option<&Tail<'_, 'a>>) -> isize {
        match doc {
            Doc::Nil => col,
            Doc::Text(s) => {
                self.write_text(s);
                col + text_width(s)
            }
            Doc::Verbatim(s) => {
                self.flush_marks();
                self.text.text.push_str(s);
                self.kept = self.text.text.len();
                col + text_width(s)
            }
            Doc::Line(_) if at.broken => {
                self.line_break(at.indent);
                at.indent
            }
            Doc::Line(alt) => {
                self.text.text.push_str(alt);
                col + alt.len() as isize
            }
            Doc::Hard => {
                self.line_break(at.indent);
                at.indent
            }
            Doc::Comment { text, before } => {
                if *before && self.in_string == 0 && self.at_line_start() {
                    self.comment_line(text, col);
                } else {
                    self.waiting.push(Waiting {
                        text,
                        indent: at.indent,
                    });
                }
                col
            }
            Doc::Mark(mark) => {
                self.marks.push(*mark);
                col
            }
            Doc::BodyBelow => {
                self.body_below = Some(at.indent);
                col
            }
            Doc::OperatorAt(chain) => {
                if self.at_line_start() {
                    self.chains.insert(*chain);
                }
                col
            }
            Doc::InString(d) => {
                self.in_string += 1;
                let col = self.doc(d, col, at, tail);
                self.in_string -= 1;
                col
            }
            Doc::Concat(docs) => {
                let mut col = col;
                for (i, d) in docs.iter().enumerate() {
                    let rest = Tail {
                        docs: &docs[i + 1..],
                        broken: at.broken,
                        next: tail,
                    };
                    col = self.doc(d, col, at, Some(&rest));
                }
                col
            }
            Doc::Nest(n, d) => {
                let indent = at.indent + n;
                self.doc(d, col, At { indent, ..at }, tail)
            }
            Doc::Group(d) => {
                let flat = fits(d, tail, at.width - col);
                let at = At {
                    flat_base: flat.then_some(at.indent),
                    broken: !flat,
                    ..at
                };
                self.doc(d, col, at, tail)
            }
            Doc::IfBroken(branches) => {
                let (flat, broken) = &**branches;
                self.doc(if at.broken { broken } else { flat }, col, at, tail)
            }
            Doc::LocalBroken { doc, .. } => {
                let at = At {
                    indent: at.flat_base.unwrap_or(at.indent),
                    flat_base: None,
                    broken: true,
                    ..at
                };
                self.doc(doc, col, at, tail)
            }
            Doc::Hidden(d) => self.doc(d, col, at, tail),
            Doc::WithIndent(f) => self.doc(&f(at.indent, at.width), col, at, tail),
            Doc::WithColumn(f) => self.doc(&f(col, at.indent, at.width), col, at, tail),
            Doc::AtLineIndent(f) => {
                let built = f(self.at_line_start());
                let indent = self.line_indent();
                self.doc(&built, col, At { indent, ..at }, tail)
            }
        }
    }

    fn flush_marks(&mut self) {
        for mark in self.marks.drain(..) {
            self.text.mark(mark);
        }
    }

    /// Writes code or a comment.
    fn write_text(&mut self, s: &str) {
        let content = s.trim_start_matches(' ');
        if !content.is_empty() {
            self.place_own_line(content);
            self.flush_marks();
        }
        if content.starts_with("//") {
            if self.in_string == 0 && !self.at_line_start() {
                self.text.mark(Mark::Comment);
            }
            self.line_comment = true;
        }
        self.text.text.push_str(s);
    }

    /// Writes `comment` as a line of its own, where the line being started
    /// holds only its indentation, and starts that line again below it. The
    /// marks waiting for the line's first text stay waiting.
    fn comment_line(&mut self, comment: &str, indent: isize) {
        let marks = std::mem::take(&mut self.marks);
        self.write_text(comment);
        self.line_break(indent);
        self.marks = marks;
    }

    fn line_break(&mut self, indent: isize) {
        if self.in_string == 0 {
            self.flush_comments();
        }
        self.trim();
        self.flush_marks();
        self.line_comment = false;
        self.body_below = None;
        self.text.text.push('\n');
        self.spaces(indent);
    }

    fn spaces(&mut self, n: isize) {
        self.text.text.extend((0..n).map(|_| ' '));
    }

    /// Writes the waiting comments at the end of the line being ended. A
    /// line takes none in these cases:
    ///
    /// * It ends in a binding's `=`, which takes no comment on its line or
    ///   on one below, so the comments wait for the end of the next line.
    /// * It ends in an arm's `->`: the comment goes above the arm.
    /// * It is a header whose body starts below: the comment goes above the
    ///   body's first line.
    /// * It ends in a comment or an opening bracket: the comment goes above
    ///   the next line, at the indent of the line it could not end, or of
    ///   its own document when that is less.
    fn flush_comments(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        self.trim();
        if self.ends_in_equals() {
            return;
        }
        for c in std::mem::take(&mut self.waiting) {
            self.trim();
            if self.text.text.ends_with("->") {
                self.insert_above_line(c.text);
            } else if let Some(indent) = self.body_below {
                self.own_line_indent = indent;
                self.own_line_opener = false;
                self.own_line.push(c.text);
            } else if self.line_comment || self.text.text.ends_with(['{', '(', '[', '<']) {
                if self.own_line.is_empty() {
                    self.own_line_indent = self.line_indent().min(c.indent);
                    self.own_line_opener = !self.line_comment;
                }
                self.own_line.push(c.text);
            } else {
                self.flush_marks();
                self.text.mark(Mark::Comment);
                self.text.text.push(' ');
                self.text.text.push_str(c.text);
                self.line_comment = true;
            }
        }
    }

    /// Whether the line ends in a lone `=`, not in an operator such as `==`.
    fn ends_in_equals(&self) -> bool {
        self.text
            .text
            .strip_suffix('=')
            .is_some_and(|before| !before.ends_with(['=', '!', '<', '>']))
    }

    fn line_start(&self) -> usize {
        self.text.text.rfind('\n').map_or(0, |i| i + 1)
    }

    /// Writes `comment` on a line above the one being written, at its indent.
    fn insert_above_line(&mut self, comment: &str) {
        let start = self.line_start();
        let line = format!("{:1$}{comment}\n", "", self.line_indent() as usize);
        self.text.insert(start, &line);
        if self.kept > start {
            self.kept += line.len();
        }
    }

    /// Writes the comments waiting for lines of their own above the line
    /// about to get `content`: at its indent or that of the line they could
    /// not end, whichever is deeper, so that a comment of a body's last line
    /// stays in the body. After an opening bracket they are the first item's
    /// and take its indent.
    fn place_own_line(&mut self, content: &str) {
        if self.own_line.is_empty() || !self.at_line_start() {
            return;
        }
        let indent = self.line_indent();
        let mut at = indent.max(self.own_line_indent);
        if self.own_line_opener && !content.starts_with([')', ']', '}', '>', '|']) {
            at = indent;
        }
        self.trim();
        for comment in std::mem::take(&mut self.own_line) {
            self.spaces(at);
            self.text.text.push_str(comment);
            self.text.text.push('\n');
        }
        self.spaces(indent);
        self.line_comment = false;
    }

    /// The indentation of the line being written.
    fn line_indent(&self) -> isize {
        let line = &self.text.text[self.line_start()..];
        (line.len() - line.trim_start_matches(' ').len()) as isize
    }

    /// Whether the line being written holds only indentation.
    fn at_line_start(&self) -> bool {
        let text = self.text.text.trim_end_matches(' ');
        text.is_empty() || text.ends_with('\n')
    }

    fn trim(&mut self) {
        let end = self.text.text.trim_end_matches(' ').len().max(self.kept);
        self.text.text.truncate(end);
    }

    pub(crate) fn finish(mut self) -> Marked {
        self.flush_comments();
        if !self.own_line.is_empty() {
            self.trim();
            // After the file's last line break each comment is a line, ended
            // as every line of a file is.
            let after_break = self.text.text.ends_with('\n');
            for comment in std::mem::take(&mut self.own_line) {
                if !after_break {
                    self.text.text.push('\n');
                }
                self.spaces(self.own_line_indent);
                self.text.text.push_str(comment);
                if after_break {
                    self.text.text.push('\n');
                }
            }
        }
        self.trim();
        self.flush_marks();
        self.text
    }
}
