//! A parsed pattern written for the `regex` crate, in the part of its syntax
//! whose meaning is the same: code points and ranges by number, groups without
//! names, the anchors, and the repetitions. Everything else the two read
//! differently has been worked out by the parser.

use std::fmt::Write;

use crate::class::{self, Range, MAX_RUNE};
use crate::parse::{Id, Kind, Tree, FOLD_CASE, NON_GREEDY};

/// The crate's pattern for `tree`, and the pattern's own number of each group
/// in it. The two number a group differently after one that `{0}` takes away.
pub(crate) fn emit(tree: &Tree) -> (String, Vec<usize>) {
    let mut out = Emitter {
        tree,
        text: String::new(),
        groups: Vec::new(),
    };
    out.piece(tree.root);
    (out.text, out.groups)
}

struct Emitter<'t> {
    tree: &'t Tree,
    text: String,
    groups: Vec<usize>,
}

impl Emitter<'_> {
    fn piece(&mut self, id: Id) {
        let node = &self.tree.nodes[id];
        match &node.kind {
            Kind::Empty => {}
            Kind::Literal(runes) => {
                for &rune in runes {
                    if node.flags & FOLD_CASE == 0 {
                        self.class([(rune, rune)]);
                    } else {
                        self.class(class::orbit(rune).map(|c| (c, c)));
                    }
                }
            }
            Kind::Class(ranges) => self.class(ranges.iter().copied()),
            Kind::AnyNotNl => self.class([(0, 0x9), (0xb, MAX_RUNE)]),
            Kind::Any => self.class([(0, MAX_RUNE)]),
            Kind::BeginLine => self.text.push_str("(?m:^)"),
            Kind::EndLine => self.text.push_str("(?m:$)"),
            Kind::BeginText => self.text.push_str(r"\A"),
            Kind::EndText => self.text.push_str(r"\z"),
            Kind::WordBoundary => self.text.push_str(r"(?-u:\b)"),
            Kind::NoWordBoundary => self.text.push_str(r"(?-u:\B)"),
            Kind::Capture(number, sub) => {
                self.groups.push(*number);
                self.text.push('(');
                self.piece(*sub);
                self.text.push(')');
            }
            Kind::Star(sub) => self.repeat(*sub, "*", node.flags),
            Kind::Plus(sub) => self.repeat(*sub, "+", node.flags),
            Kind::Quest(sub) => self.repeat(*sub, "?", node.flags),
            // What is repeated no times is not there at all.
            Kind::Repeat(0, 0, _) => {}
            Kind::Repeat(min, -1, sub) => self.repeat(*sub, &format!("{{{min},}}"), node.flags),
            Kind::Repeat(min, max, sub) => {
                self.repeat(*sub, &format!("{{{min},{max}}}"), node.flags);
            }
            Kind::Concat(subs) => {
                for &sub in subs {
                    self.piece(sub);
                }
            }
            Kind::Alternate(subs) => {
                self.text.push_str("(?:");
                for (i, &sub) in subs.iter().enumerate() {
                    if i > 0 {
                        self.text.push('|');
                    }
                    self.piece(sub);
                }
                self.text.push(')');
            }
            // Only the parser's stack holds the last two.
            Kind::NoMatch | Kind::LeftParen(_) | Kind::VerticalBar => self.class([]),
        }
    }

    fn repeat(&mut self, sub: Id, operator: &str, flags: u8) {
        self.text.push_str("(?:");
        self.piece(sub);
        self.text.push(')');
        self.text.push_str(operator);
        if flags & NON_GREEDY != 0 {
            self.text.push('?');
        }
    }

    /// One code point of `ranges`. The crate refuses a surrogate, and no text
    /// holds one, so they are left out; a class with nothing in it matches
    /// nothing.
    fn class(&mut self, ranges: impl IntoIterator<Item = Range>) {
        let start = self.text.len();
        self.text.push('[');
        for (lo, hi) in ranges {
            for (lo, hi) in [(lo, hi.min(0xd7ff)), (lo.max(0xe000), hi)] {
                if lo <= hi {
                    // Writing to a String does not fail.
                    let _ = write!(self.text, r"\x{{{lo:x}}}-\x{{{hi:x}}}");
                }
            }
        }
        if self.text.len() == start + 1 {
            self.text.push_str(r"^\x{0}-\x{10ffff}");
        }
        self.text.push(']');
    }
}
