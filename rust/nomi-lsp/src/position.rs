//! Places in a text, as the protocol counts them.
//!
//! The syntax tree and the checker have a line and a byte column, both from
//! 1 ([`Pos`]). The protocol has both from 0, and its column counts UTF-16
//! units.

use nomi_syntax::ast::Span;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

/// A line and a UTF-16 column, both from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Range {
    pub fn json(self) -> Value {
        let position = |x: Position| json!({"line": x.line, "character": x.character});
        json!({"start": position(self.start), "end": position(self.end)})
    }
}

/// A text, with where each of its lines starts.
pub struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    pub fn new(text: &'t str) -> Lines<'t> {
        let ends = text.bytes().enumerate().filter(|x| x.1 == b'\n');
        let starts = std::iter::once(0).chain(ends.map(|x| x.0 + 1)).collect();
        Lines { text, starts }
    }

    /// The line `n`, from 0, without its line feed.
    fn line(&self, n: u32) -> Option<&'t str> {
        let n = n as usize;
        let start = *self.starts.get(n)?;
        let end = self.starts.get(n + 1).map_or(self.text.len(), |x| x - 1);
        self.text.get(start..end)
    }

    /// Where `pos` is. A column inside a character is after it, and one past
    /// the line's end is at its end.
    pub fn position(&self, pos: Pos) -> Position {
        let line = pos.line.saturating_sub(1);
        let bytes = pos.col.saturating_sub(1) as usize;
        let chars = self.line(line).unwrap_or_default().char_indices();
        let before = chars.take_while(|x| x.0 < bytes);
        Position {
            line,
            character: before.map(|x| x.1.len_utf16() as u32).sum(),
        }
    }

    /// Where the character at `pos` ends, or None when the text ends there.
    pub fn after(&self, pos: Pos) -> Option<Pos> {
        let line = self.line(pos.line.saturating_sub(1))?;
        let rest = line.get(pos.col.saturating_sub(1) as usize..)?;
        match rest.chars().next() {
            Some(c) => Some(pos.right(c.len_utf8())),
            None => (self.starts.len() > pos.line as usize).then(|| Pos::new(pos.line + 1, 1)),
        }
    }

    pub fn range(&self, start: Pos, end: Pos) -> Range {
        Range {
            start: self.position(start),
            end: self.position(end),
        }
    }

    pub fn span(&self, span: Span) -> Range {
        self.range(span.start, span.end)
    }

    /// The place that `position` is, the inverse of [`Lines::position`].
    pub fn pos(&self, position: Position) -> Pos {
        let line = self.line(position.line).unwrap_or_default();
        let (mut units, mut bytes) = (0, 0);
        for c in line.chars() {
            if units >= position.character {
                break;
            }
            units += c.len_utf16() as u32;
            bytes += c.len_utf8() as u32;
        }
        Pos::new(position.line + 1, bytes + 1)
    }

    /// How many bytes are before `pos`. One past the line's end is at it.
    pub fn offset(&self, pos: Pos) -> usize {
        let line = pos.line.saturating_sub(1);
        let Some(&start) = self.starts.get(line as usize) else {
            return self.text.len();
        };
        let len = self.line(line).unwrap_or_default().len();
        start + len.min(pos.col.saturating_sub(1) as usize)
    }

    /// Where the byte `offset` is, the inverse of [`Lines::offset`].
    pub fn at(&self, offset: usize) -> Pos {
        let line = self.starts.partition_point(|x| *x <= offset).max(1);
        let col = offset - self.starts[line - 1] + 1;
        Pos::new(line as u32, col as u32)
    }

    /// The range of the whole text.
    pub fn whole(&self) -> Range {
        let last = self.starts.len() as u32;
        Range {
            start: Position::default(),
            end: self.position(Pos::new(last, u32::MAX)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn columns_count_utf16_units() {
        let lines = Lines::new("a—b\n🎉 x\n");
        // The dash is 3 bytes and 1 unit, the emoji 4 bytes and 2 units.
        for (pos, position) in [
            (Pos::new(1, 1), at(0, 0)),
            (Pos::new(1, 2), at(0, 1)),
            (Pos::new(1, 5), at(0, 2)),
            (Pos::new(1, 6), at(0, 3)),
            (Pos::new(2, 5), at(1, 2)),
            (Pos::new(2, 6), at(1, 3)),
            (Pos::new(3, 1), at(2, 0)),
        ] {
            assert_eq!(lines.position(pos), position);
            assert_eq!(lines.pos(position), pos);
        }
        assert_eq!(lines.position(Pos::new(1, 99)), at(0, 3));
        assert_eq!(lines.position(Pos::new(9, 4)), at(8, 0));
        assert_eq!(lines.pos(at(0, 99)), Pos::new(1, 6));
        assert_eq!(lines.whole().end, at(2, 0));
        for (pos, offset) in [
            (Pos::new(1, 1), 0),
            (Pos::new(1, 6), 5),
            (Pos::new(2, 5), 10),
            (Pos::new(3, 1), 13),
        ] {
            assert_eq!((lines.offset(pos), lines.at(offset)), (offset, pos));
        }
        assert_eq!(lines.after(Pos::new(2, 1)), Some(Pos::new(2, 5)));
        assert_eq!(lines.after(Pos::new(2, 7)), Some(Pos::new(3, 1)));
        assert_eq!(lines.after(Pos::new(3, 1)), None);
    }
}
