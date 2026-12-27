//! Canonical decomposition (NFD), as golang.org/x/text/unicode/norm makes it:
//! past 30 combining marks in a row it puts in a U+034F.

use crate::tables::{DECOMPOSED, MARKS};

const JOINER: char = '\u{34f}';
/// The most non-starters in a row.
const MOST_MARKS: u8 = 30;

const HANGUL: u32 = 0xac00;
const HANGUL_END: u32 = 0xd7a4;
const VOWELS: u32 = 21;
/// The trailing consonants, and none.
const TRAILING: u32 = 28;

/// A code point's combining class, 0 for a starter.
pub(crate) fn class(c: char) -> u8 {
    mark(c).0
}

/// The class, and how many non-starters `c` starts and ends with.
fn mark(c: char) -> (u8, u8, u8) {
    let c = u32::from(c);
    let at = MARKS.partition_point(|&(_, last, _)| last < c);
    let row = MARKS.get(at).filter(|&&(first, ..)| first <= c);
    row.map_or((0, 0, 0), |&(.., mark)| mark)
}

/// The code points of a text's NFD.
pub(crate) fn nfd(text: &str) -> Vec<char> {
    // No code point before U+00C0 decomposes or is a mark on another.
    if text.chars().all(|c| c < '\u{c0}') {
        return text.chars().collect();
    }
    let mut out = Vec::with_capacity(text.len());
    // The non-starters since the last starter.
    let mut run = 0;
    for c in text.chars() {
        let row = DECOMPOSED.binary_search_by_key(&u32::from(c), |row| row.0);
        let whole = row.ok().map(|at| DECOMPOSED[at]);
        let (leading, trailing) = match whole {
            Some((_, leading, trailing, _)) => (leading, trailing),
            None => (mark(c).1, mark(c).2),
        };
        run += leading;
        if run > MOST_MARKS {
            out.push(JOINER);
            run = leading;
        } else if leading == 0 {
            run = trailing;
        }
        match whole {
            Some((.., text)) => text.chars().for_each(|c| place(&mut out, c)),
            None if (HANGUL..HANGUL_END).contains(&u32::from(c)) => jamo(&mut out, c),
            None => place(&mut out, c),
        }
    }
    out
}

/// Adds a code point, a mark before the marks of a higher class.
fn place(out: &mut Vec<char>, c: char) {
    let own = class(c);
    let after = out
        .iter()
        .rev()
        .take_while(|c| own != 0 && class(**c) > own);
    let at = out.len() - after.count();
    out.insert(at, c);
}

fn jamo(out: &mut Vec<char>, syllable: char) {
    let index = u32::from(syllable) - HANGUL;
    let (pair, trailing) = (index / TRAILING, index % TRAILING);
    let trailing = (trailing > 0).then_some(0x11a7 + trailing);
    let codes = [
        Some(0x1100 + pair / VOWELS),
        Some(0x1161 + pair % VOWELS),
        trailing,
    ];
    out.extend(codes.into_iter().flatten().filter_map(char::from_u32));
}
