//! How many terminal cells a text takes (`runeWidth` in uniseg's width.go).

use nomi_text::grapheme::graphemes;

use crate::{class, tables};

const TEXT_STYLE: char = '\u{fe0e}';
const EMOJI_STYLE: char = '\u{fe0f}';

/// What a code point does to the width of its cluster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cells {
    /// It adds this many.
    Adds(u8),
    /// A cluster it starts is this wide, whatever follows it.
    Whole(u8),
    /// A cluster it starts is this wide unless a style selector follows.
    Emoji(u8),
}

fn cells(c: char) -> Cells {
    class(tables::CELLS, c).unwrap_or(Cells::Adds(1))
}

/// `String.display_width`.
pub(crate) fn width(s: &str) -> usize {
    let clusters = graphemes(s.as_bytes()).scan(0, |at, cluster| {
        let start = *at;
        *at += cluster.len();
        Some(&s[start..*at])
    });
    clusters.map(cluster_width).sum()
}

/// The width of one cluster.
pub(crate) fn cluster_width(cluster: &str) -> usize {
    let Some(first) = cluster.chars().next() else {
        return 0;
    };
    match cells(first) {
        Cells::Whole(width) => width.into(),
        Cells::Emoji(width) => {
            let styles = [TEXT_STYLE, EMOJI_STYLE];
            match cluster.chars().rev().find(|c| styles.contains(c)) {
                Some(TEXT_STYLE) => 1,
                Some(_) => 2,
                None => width.into(),
            }
        }
        Cells::Adds(_) => cluster
            .chars()
            .map(|c| match cells(c) {
                Cells::Adds(width) | Cells::Whole(width) | Cells::Emoji(width) => {
                    usize::from(width)
                }
            })
            .sum(),
    }
}
