//! `String`'s functions that are neither the clusters of `nomi-text` nor
//! Unicode's segments (rt/stdlib.go).

use std::cell::RefCell;

use nomi_num::{Int, MAX_SHIFT};
use nomi_rt::{Halt, Str};
use nomi_text::codepoint::{self, is_lower, is_title, is_upper};
use nomi_text::grapheme::{self, graphemes, Index};

use crate::fault;
use crate::tables;

/// The most bytes `String.repeat` and `Bytes.fill` make.
pub(crate) const MAX_BYTES: i64 = MAX_SHIFT / 8;

/// `String.find_all_in`: `needle` once for each place it is in `s`.
pub(crate) fn find_all<'a>(needle: &'a str, s: &str) -> Vec<&'a str> {
    vec![needle; s.matches(needle).count()]
}

/// `String.split_in`. An empty separator splits between codepoints.
pub(crate) fn split<'a>(separator: &str, s: &'a str) -> Vec<&'a str> {
    if separator.is_empty() && !s.is_empty() {
        return s
            .char_indices()
            .map(|(i, c)| &s[i..i + c.len_utf8()])
            .collect();
    }
    if s.is_empty() {
        return vec![""];
    }
    s.split(separator).collect()
}

/// `String.upper?` and `String.lower?`: whether `s` has a letter with a case
/// and every such letter is `in_case`.
pub(crate) fn all_cased(s: &str, in_case: fn(char) -> bool) -> bool {
    let mut cased = s
        .chars()
        .filter(|&c| is_upper(c) || is_lower(c) || is_title(c))
        .peekable();
    cased.peek().is_some() && cased.all(in_case)
}

/// `String.uppercase`: each code point's one-to-one uppercase, as Go's
/// `unicode.ToUpper` has it. `ß` has none and stays.
pub(crate) fn uppercase(s: &str) -> String {
    s.chars().map(to_upper).collect()
}

/// `String.lowercase`, by the same rule.
pub(crate) fn lowercase(s: &str) -> String {
    s.chars().map(to_lower).collect()
}

pub(crate) fn to_upper(c: char) -> char {
    recase(tables::UPPERCASE, c)
}

pub(crate) fn to_lower(c: char) -> char {
    recase(tables::LOWERCASE, c)
}

fn recase(table: &[(u32, u32, (u32, i32))], c: char) -> char {
    let code = u32::from(c);
    let mapped = crate::find_range(table, c)
        .filter(|(first, (step, _))| (code - first) % step == 0)
        .and_then(|(_, (_, distance))| char::from_u32(code.wrapping_add_signed(distance)));
    mapped.unwrap_or(c)
}

/// `String.repeat`.
pub(crate) fn repeat(s: &str, count: &Int) -> Result<String, Halt> {
    if s.is_empty() {
        return Ok(String::new());
    }
    let most = MAX_BYTES / s.len() as i64;
    let Some(n) = count.as_i64().filter(|&n| n <= most) else {
        return Err(fault(format!(
            "String.repeat: {count} copies of a {}-byte string are more than memory holds",
            s.len()
        )));
    };
    Ok(s.repeat(length(n)?))
}

/// The cluster indexes of the long Strings that were asked about last, the
/// latest first.
///
/// `String.length`, `slice`, `take` and `drop` name clusters by number, and
/// where a cluster is follows only from a walk of the String from its start,
/// or from a look at every byte that finds it all ASCII. A program that reads
/// a String a cluster at a time asks about the same one each time, so the
/// walk is done once and its index kept. An entry holds its String, so no
/// other String has that address while the entry is there.
struct Indexes(Vec<(Str, Index)>);

/// Answers for a String of fewer bytes than this are worked out each time.
/// That costs no more than a call does, and the entries are left to the
/// Strings that need them.
const KEPT_FROM: usize = 256;

/// How many Strings of a thread's are kept from being freed at most.
const KEPT_MOST: usize = 8;

thread_local! {
    static INDEXES: RefCell<Indexes> = const { RefCell::new(Indexes(Vec::new())) };
}

impl Indexes {
    fn of(&mut self, s: &Str) -> &Index {
        let Indexes(kept) = self;
        let same = |(of, _): &(Str, Index)| std::ptr::eq::<str>(&**of, &**s);
        match kept.iter().position(same) {
            Some(0) => {}
            Some(at) => kept[..=at].rotate_right(1),
            None => {
                kept.truncate(KEPT_MOST - 1);
                kept.insert(0, (s.clone(), Index::new(s.as_bytes())));
            }
        }
        &kept[0].1
    }
}

/// `String.length`: how many clusters there are.
pub(crate) fn length_of(s: &Str) -> usize {
    if s.len() < KEPT_FROM {
        return grapheme::length(s.as_bytes());
    }
    INDEXES.with_borrow_mut(|indexes| indexes.of(s).count())
}

/// `String.slice`: the clusters from `start` up to `end`.
pub(crate) fn slice<'a>(s: &'a Str, start: &Int, end: &Int) -> &'a str {
    let octets = s.as_bytes();
    let (start, end) = (start.saturated(), end.saturated());
    let cut = if s.len() < KEPT_FROM {
        Index::new(octets).range(octets, start, end)
    } else {
        INDEXES.with_borrow_mut(|indexes| indexes.of(s).range(octets, start, end))
    };
    &s[cut]
}

/// `String.reverse`: the clusters in the opposite order.
pub(crate) fn reverse(s: &str) -> String {
    clusters(s).into_iter().rev().collect()
}

/// The clusters of `s` in order.
pub(crate) fn clusters(s: &str) -> Vec<&str> {
    let mut start = 0;
    let cut = |cluster: &[u8]| {
        let end = start + cluster.len();
        let text = &s[start..end];
        start = end;
        text
    };
    graphemes(s.as_bytes()).map(cut).collect()
}

/// The String of these octets, which a Go one could hold though they are not
/// UTF-8.
pub(crate) fn utf8(octets: Vec<u8>) -> Result<String, Halt> {
    String::from_utf8(octets).map_err(|_| Halt::unsupported("a String that is not UTF-8"))
}

/// The code point of a line that one of its octets is in, both from 1. An
/// octet that is no UTF-8 is one, and octet 0 is before the line.
pub(crate) fn column(text: &[u8], line: usize, octet: usize) -> usize {
    let Some(before) = octet.checked_sub(1) else {
        return 0;
    };
    let line = text.split(|&b| b == b'\n').nth(line.saturating_sub(1));
    let line = line.unwrap_or_default();
    codepoint::codepoints(&line[..line.len().min(before)]).count() + 1
}

/// A count that is a `NonNegativeInt`, which the type checker holds it to.
pub(crate) fn length(n: i64) -> Result<usize, Halt> {
    usize::try_from(n).map_err(|_| Halt::malformed(format!("a count of {n}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_string_is_indexed_once() {
        let mut indexes = Indexes(Vec::new());
        let text = "e\u{301}".repeat(200);
        let (one, twin) = (Str::from(&*text), Str::from(&*text));
        for _ in 0..3 {
            assert_eq!(indexes.of(&one).count(), 200);
        }
        assert_eq!(indexes.0.len(), 1);
        // The same text elsewhere is another String.
        assert_eq!(indexes.of(&twin).count(), 200);
        assert_eq!(indexes.of(&one).count(), 200);
        assert_eq!(indexes.0.len(), 2);
    }

    #[test]
    fn the_strings_asked_about_last_are_kept() {
        let mut indexes = Indexes(Vec::new());
        let text = |n: usize| Str::from("a".repeat(KEPT_FROM + n));
        let first = text(0);
        for n in 1..100 {
            assert_eq!(indexes.of(&text(n)).count(), KEPT_FROM + n);
            assert_eq!(indexes.of(&first).count(), KEPT_FROM);
        }
        let kept: Vec<usize> = indexes.0.iter().map(|(s, _)| s.len() - KEPT_FROM).collect();
        assert_eq!(kept, [0, 99, 98, 97, 96, 95, 94, 93]);
    }

    #[test]
    fn a_kept_index_answers_as_a_new_one() {
        let units = [
            "a",
            "\r\n",
            "e\u{301}",
            "\u{1F1EB}",
            "\u{1F468}\u{200D}\u{1F469}",
        ];
        for unit in units {
            let s = Str::from(unit.repeat(KEPT_FROM));
            let clusters = clusters(&s);
            let n = clusters.len();
            for _ in 0..2 {
                assert_eq!(length_of(&s), n);
                for i in [0, 1, 31, 32, 33, n - 1, n] {
                    for j in [0, i, i + 1, i + 40, n, n + 1] {
                        let want = clusters[i.min(j).min(n)..j.min(n)].concat();
                        let cut = slice(&s, &(i as i64).into(), &(j as i64).into());
                        assert_eq!(cut, want, "{unit:?} {i} {j}");
                    }
                }
            }
        }
    }
}
