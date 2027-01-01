//! Character classes as `regexp/syntax` builds them: ranges of code points,
//! each holding its last one. A code point is a `u32`, since a pattern may
//! name a surrogate, which no text holds.

use crate::tables::{FOLDS, UNICODE_CLASSES};

pub(crate) type Range = (u32, u32);
pub(crate) type Class = Vec<Range>;

pub(crate) const MAX_RUNE: u32 = 0x10ffff;

/// The first and last code points that have another case.
const MIN_FOLD: u32 = 0x41;
const MAX_FOLD: u32 = 0x1e943;

const DIGIT: &[Range] = &[(0x30, 0x39)];
const SPACE: &[Range] = &[(0x9, 0xa), (0xc, 0xd), (0x20, 0x20)];
const WORD: &[Range] = &[(0x30, 0x39), (0x41, 0x5a), (0x5f, 0x5f), (0x61, 0x7a)];

/// The class `\d` and its like name, and whether the letter asks for its
/// complement.
pub(crate) fn perl(letter: u8) -> Option<(&'static [Range], bool)> {
    let class = match letter.to_ascii_lowercase() {
        b'd' => DIGIT,
        b's' => SPACE,
        b'w' => WORD,
        _ => return None,
    };
    Some((class, letter.is_ascii_uppercase()))
}

/// The class `[:name:]` names, and whether the name asks for its complement.
pub(crate) fn posix(name: &str) -> Option<(&'static [Range], bool)> {
    let bare = name.strip_prefix('^');
    let class: &[Range] = match bare.unwrap_or(name) {
        "alnum" => &[(0x30, 0x39), (0x41, 0x5a), (0x61, 0x7a)],
        "alpha" => &[(0x41, 0x5a), (0x61, 0x7a)],
        "ascii" => &[(0x0, 0x7f)],
        "blank" => &[(0x9, 0x9), (0x20, 0x20)],
        "cntrl" => &[(0x0, 0x1f), (0x7f, 0x7f)],
        "digit" => DIGIT,
        "graph" => &[(0x21, 0x7e)],
        "lower" => &[(0x61, 0x7a)],
        "print" => &[(0x20, 0x7e)],
        "punct" => &[(0x21, 0x2f), (0x3a, 0x40), (0x5b, 0x60), (0x7b, 0x7e)],
        "space" => &[(0x9, 0xd), (0x20, 0x20)],
        "upper" => &[(0x41, 0x5a)],
        "word" => WORD,
        "xdigit" => &[(0x30, 0x39), (0x41, 0x46), (0x61, 0x66)],
        _ => return None,
    };
    Some((class, bare.is_some()))
}

/// The class `\p{name}` names, with the other cases of its members when
/// `fold` is set. Case, spaces, hyphens and underscores in a name do not
/// count.
pub(crate) fn unicode(name: &str, fold: bool) -> Option<&'static [Range]> {
    let mut key = String::with_capacity(name.len());
    for c in name.chars().filter(|c| !matches!(c, '_' | '-' | ' ')) {
        key.push(if key.is_empty() {
            c.to_ascii_uppercase()
        } else {
            c.to_ascii_lowercase()
        });
    }
    let at = UNICODE_CLASSES
        .binary_search_by_key(&key.as_str(), |entry| entry.0)
        .ok()?;
    let (_, plain, folded) = UNICODE_CLASSES[at];
    Some(if fold { folded } else { plain })
}

/// The next code point that differs from `c` in case alone, around to the
/// first again: `c` itself when there is none.
pub(crate) fn simple_fold(c: u32) -> u32 {
    match FOLDS.binary_search_by_key(&c, |pair| pair.0) {
        Ok(at) => FOLDS[at].1,
        Err(_) => c,
    }
}

/// `c` and what differs from it in case alone.
pub(crate) fn orbit(c: u32) -> impl Iterator<Item = u32> {
    std::iter::successors(Some(c), move |&at| {
        Some(simple_fold(at)).filter(|&next| next != c)
    })
}

/// Adds a range, into one of the last two when it meets them, so a class
/// built in order stays short.
pub(crate) fn append_range(class: &mut Class, lo: u32, hi: u32) {
    for range in class.iter_mut().rev().take(2) {
        if lo <= range.1 + 1 && range.0 <= hi + 1 {
            *range = (range.0.min(lo), range.1.max(hi));
            return;
        }
    }
    class.push((lo, hi));
}

/// Adds a range and the other cases of its members.
pub(crate) fn append_folded_range(class: &mut Class, mut lo: u32, mut hi: u32) {
    if (lo <= MIN_FOLD && hi >= MAX_FOLD) || hi < MIN_FOLD || lo > MAX_FOLD {
        return append_range(class, lo, hi);
    }
    if lo < MIN_FOLD {
        append_range(class, lo, MIN_FOLD - 1);
        lo = MIN_FOLD;
    }
    if hi > MAX_FOLD {
        append_range(class, MAX_FOLD + 1, hi);
        hi = MAX_FOLD;
    }
    for c in lo..=hi {
        for same in orbit(c) {
            append_range(class, same, same);
        }
    }
}

/// Adds a class whose ranges are in order and apart, or its complement.
pub(crate) fn append_class(class: &mut Class, ranges: &[Range], negated: bool) {
    if !negated {
        for &(lo, hi) in ranges {
            append_range(class, lo, hi);
        }
        return;
    }
    let mut next = 0;
    for &(lo, hi) in ranges {
        if next < lo {
            append_range(class, next, lo - 1);
        }
        next = hi + 1;
    }
    if next <= MAX_RUNE {
        append_range(class, next, MAX_RUNE);
    }
}

/// Puts the ranges in order, and joins those that overlap or meet.
pub(crate) fn clean(class: &mut Class) {
    class.sort_unstable();
    class.dedup_by(|range, last| {
        let joined = range.0 <= last.1 + 1;
        if joined {
            last.1 = last.1.max(range.1);
        }
        joined
    });
}
