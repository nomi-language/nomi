//! Where two versions of a text have the same.

use nomi_syntax::token::Pos;

use crate::text::Offsets;

/// Leads from a place in the text that an editor has to the same place in the
/// text that was checked, which may be an earlier one. The two are compared as
/// one change between a common start and a common end.
pub(crate) struct Positions(Option<Change>);

struct Change {
    new: Offsets,
    old: Offsets,
    /// Where the line that the change starts on starts.
    line: usize,
    /// Where the change ends in the new text.
    end: usize,
    /// How much longer the new text is.
    longer: isize,
    /// Where the change starts in the old text.
    at: Pos,
}

impl Positions {
    pub fn new(old: &str, new: &str) -> Positions {
        if old == new {
            return Positions(None);
        }
        let same = |x: &(u8, u8)| x.0 == x.1;
        let start = old.bytes().zip(new.bytes()).take_while(same).count();
        let most = old.len().min(new.len()) - start;
        let ends = old.bytes().rev().zip(new.bytes().rev()).take(most);
        let same_end = ends.take_while(same).count();
        let (offsets, old_offsets) = (Offsets::new(new), Offsets::new(old));
        Positions(Some(Change {
            line: offsets.line_start(start),
            end: new.len() - same_end,
            longer: new.len() as isize - old.len() as isize,
            at: old_offsets.pos(start),
            new: offsets,
            old: old_offsets,
        }))
    }

    /// The same place in the checked text. None in the change and before it on
    /// its line, where the checked text may have another node.
    pub fn same(&self, pos: Pos) -> Option<Pos> {
        let Some(change) = &self.0 else {
            return Some(pos);
        };
        let offset = change.new.of(pos)?;
        if offset < change.line {
            return Some(pos);
        }
        let old = offset.checked_add_signed(-change.longer)?;
        (offset >= change.end).then(|| change.old.pos(old))
    }

    /// The place in the checked text that sees what `pos` does: the same, or
    /// where the change starts.
    pub fn around(&self, pos: Pos) -> Pos {
        let start = self.0.as_ref().map_or(pos, |x| x.at);
        self.same(pos).unwrap_or(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_outside_a_change_is_the_same_in_both_texts() {
        let positions = Positions::new("a\nx = Dat\nb\nc\n", "a\nx = Date\nn\nb\nc\n");
        assert_eq!(positions.same(Pos::new(1, 1)), Some(Pos::new(1, 1)));
        assert_eq!(positions.same(Pos::new(2, 1)), None);
        assert_eq!(positions.same(Pos::new(5, 1)), Some(Pos::new(4, 1)));
        assert_eq!(positions.around(Pos::new(2, 9)), Pos::new(2, 8));
    }
}
