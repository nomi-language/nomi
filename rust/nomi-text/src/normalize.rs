//! The four normalization forms of UAX #15 (`String.normalize`), as
//! golang.org/x/text/unicode/norm makes them (composition.go,
//! normalize.go).
//!
//! That package makes stream-safe text: past 30 combining marks in a row it
//! puts in a U+034F, which UAX #15 leaves out of the forms themselves.

use std::cmp::Ordering;

use crate::{ranges, tables};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Nfc,
    Nfd,
    Nfkc,
    Nfkd,
}

/// What normalization knows of a code point: its combining class, how many
/// non-starters it starts and ends with, and whether it composes with a code
/// point before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Info(pub(crate) u8, pub(crate) u8, pub(crate) u8, pub(crate) bool);

const JOINER: char = '\u{34f}';
/// The most non-starters in a row.
const MOST_MARKS: u8 = 30;

const HANGUL: u32 = 0xac00;
const JAMO_L: u32 = 0x1100;
const JAMO_V: u32 = 0x1161;
/// One before the first trailing consonant.
const JAMO_T: u32 = 0x11a7;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const SYLLABLES: u32 = 19 * V_COUNT * T_COUNT;

/// `s` in a form.
pub fn normalize(s: &str, form: Form) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let mut segment = Segment {
        composes: matches!(form, Form::Nfc | Form::Nfkc),
        marks: vec![],
        out: String::with_capacity(s.len()),
    };
    let compatible = matches!(form, Form::Nfkc | Form::Nfkd);
    // The non-starters since the last starter.
    let mut run = 0;
    for c in s.chars() {
        let decomposed = decomposition(c, compatible);
        let (leading, trailing) = match decomposed {
            Some((leading, trailing, _)) => (leading, trailing),
            None => {
                let Info(_, leading, trailing, _) = info(c);
                (leading, trailing)
            }
        };
        run += leading;
        if run > MOST_MARKS {
            segment.marks.push(Mark::starter(JOINER));
            segment.flush();
            run = leading;
        } else if leading == 0 {
            segment.flush();
            run = trailing;
        }
        if let Some((_, _, text)) = decomposed {
            for d in text.chars() {
                let mark = Mark::of(d);
                if mark.class == 0 && !mark.composes_back {
                    segment.flush();
                }
                segment.insert(mark);
            }
        } else if let Some(jamo) = hangul_jamo(c) {
            segment
                .marks
                .extend(jamo.into_iter().flatten().map(Mark::starter));
        } else {
            segment.insert(Mark::of(c));
        }
    }
    segment.flush();
    segment.out
}

/// The combining class of a code point that has no decomposition, 0 for a
/// starter. It is x/text's number of the class, which orders as the classes
/// do.
pub fn class(c: char) -> u8 {
    info(c).0
}

/// Where a code point's combining class puts it: `None` for a starter, and
/// otherwise how it orders beside the class of the marks above a letter.
pub fn beside_above(c: char) -> Option<Ordering> {
    let class = match decomposition(c, false) {
        // Tibetan's vowel signs of two marks are starters.
        Some(_) if matches!(c, '\u{f73}' | '\u{f75}' | '\u{f81}') => 0,
        Some((_, _, text)) => text.chars().next().map_or(0, |first| info(first).0),
        None => info(c).0,
    };
    (class != 0).then(|| class.cmp(&info('\u{300}').0))
}

fn info(c: char) -> Info {
    ranges::class(tables::INFO, c).unwrap_or_default()
}

/// The non-starters `c`'s decomposition starts and ends with, and the
/// decomposition, for any but a Hangul syllable.
fn decomposition(c: char, compatible: bool) -> Option<(u8, u8, &'static str)> {
    let look = |table: &[(u32, u8, u8, &'static str)]| {
        let at = table
            .binary_search_by_key(&u32::from(c), |row| row.0)
            .ok()?;
        let (_, leading, trailing, text) = table[at];
        Some((leading, trailing, text))
    };
    let wider = if compatible {
        look(tables::COMPATIBILITY)
    } else {
        None
    };
    wider.or_else(|| look(tables::CANONICAL))
}

fn hangul_jamo(c: char) -> Option<[Option<char>; 3]> {
    let index = u32::from(c)
        .checked_sub(HANGUL)
        .filter(|&i| i < SYLLABLES)?;
    let (rest, t) = (index / T_COUNT, index % T_COUNT);
    let trailing = if t == 0 {
        None
    } else {
        char::from_u32(JAMO_T + t)
    };
    Some([
        char::from_u32(JAMO_L + rest / V_COUNT),
        char::from_u32(JAMO_V + rest % V_COUNT),
        trailing,
    ])
}

/// A code point of a segment.
#[derive(Clone, Copy)]
struct Mark {
    c: char,
    class: u8,
    composes_back: bool,
}

impl Mark {
    fn of(c: char) -> Mark {
        let Info(class, _, _, composes_back) = info(c);
        Mark {
            c,
            class,
            composes_back,
        }
    }

    fn starter(c: char) -> Mark {
        Mark {
            c,
            class: 0,
            composes_back: false,
        }
    }
}

/// A starter and the marks on it, and the text of the segments before.
struct Segment {
    composes: bool,
    marks: Vec<Mark>,
    out: String,
}

impl Segment {
    /// Puts `mark` after every mark of its class or a lower one.
    fn insert(&mut self, mark: Mark) {
        let moved = match mark.class {
            0 => 0,
            class => self
                .marks
                .iter()
                .rev()
                .take_while(|m| m.class > class)
                .count(),
        };
        self.marks.insert(self.marks.len() - moved, mark);
    }

    fn flush(&mut self) {
        if self.composes {
            compose(&mut self.marks);
        }
        self.out.extend(self.marks.drain(..).map(|m| m.c));
    }
}

/// Composes a segment in place. A mark that composes joins the last starter
/// unless a mark between them has its class or a higher one.
fn compose(marks: &mut Vec<Mark>) {
    let mut kept: Vec<Mark> = Vec::with_capacity(marks.len());
    let mut starter = 0;
    // From the first jamo after the start on, only Hangul composes.
    let mut hangul = false;
    for &mark in marks.iter() {
        let Some(last) = kept.last() else {
            kept.push(mark);
            continue;
        };
        hangul = hangul || (JAMO_L..JAMO_L + 0x100).contains(&u32::from(mark.c));
        if (hangul || mark.composes_back) && last.class == 0 {
            starter = kept.len() - 1;
        }
        let blocked = starter != kept.len() - 1 && last.class >= mark.class;
        let first = kept[starter].c;
        let composed = match (blocked, hangul) {
            (true, _) => None,
            (false, true) => compose_hangul(first, mark.c),
            (false, false) if mark.composes_back => compose_pair(first, mark.c),
            (false, false) => None,
        };
        match composed {
            Some(c) => kept[starter] = Mark::starter(c),
            None => kept.push(mark),
        }
    }
    *marks = kept;
}

fn compose_hangul(first: char, second: char) -> Option<char> {
    let (first, second) = (u32::from(first), u32::from(second));
    let consonant = first.wrapping_sub(JAMO_L);
    let vowel = second.wrapping_sub(JAMO_V);
    let syllable = first.wrapping_sub(HANGUL);
    let trailing = second.wrapping_sub(JAMO_T);
    if consonant < 19 && vowel < V_COUNT {
        return char::from_u32(HANGUL + (consonant * V_COUNT + vowel) * T_COUNT);
    }
    let open = syllable < SYLLABLES && syllable % T_COUNT == 0;
    if open && (1..T_COUNT).contains(&trailing) {
        return char::from_u32(first + trailing);
    }
    None
}

/// What two code points compose to. As in x/text, only the low 16 bits of
/// each decide, so U+1099 takes the mark that U+11099 does.
fn compose_pair(first: char, second: char) -> Option<char> {
    let key = (u32::from(first) & 0xffff) << 16 | u32::from(second) & 0xffff;
    let at = tables::COMPOSED
        .binary_search_by_key(&key, |row| row.0)
        .ok()?;
    char::from_u32(tables::COMPOSED[at].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_form_is_its_own() {
        assert_eq!(normalize("e\u{301}", Form::Nfc), "\u{e9}");
        assert_eq!(normalize("\u{e9}", Form::Nfd), "e\u{301}");
        assert_eq!(normalize("\u{fb01}", Form::Nfkc), "fi");
        assert_eq!(
            normalize("\u{ac01}", Form::Nfkd),
            "\u{1100}\u{1161}\u{11a8}"
        );
        assert_eq!(normalize("\u{1100}\u{1161}\u{11a8}", Form::Nfc), "\u{ac01}");
        assert_eq!(normalize("a\u{301}\u{323}", Form::Nfd), "a\u{323}\u{301}");
    }

    #[test]
    fn a_long_run_of_marks_is_cut() {
        let marks = "\u{301}".repeat(31);
        let cut = normalize(&format!("x{marks}"), Form::Nfd);
        assert_eq!(cut.chars().position(|c| c == JOINER), Some(31));
    }
}
