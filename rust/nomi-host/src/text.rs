//! `String`'s functions that are neither the clusters of `nomi-text` nor
//! Unicode's segments (rt/stdlib.go).

use nomi_num::{Int, MAX_SHIFT};
use nomi_rt::{Fault, Halt};
use nomi_text::codepoint::{self, is_lower, is_title, is_upper};
use nomi_text::grapheme::{graphemes, Index};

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
        return Err(Halt::Fault(Fault::new(format!(
            "String.repeat: {count} copies of a {}-byte string are more than memory holds",
            s.len()
        ))));
    };
    Ok(s.repeat(length(n)?))
}

/// `String.slice`: the clusters from `start` up to `end`.
pub(crate) fn slice<'a>(s: &'a str, start: &Int, end: &Int) -> &'a str {
    let cut = Index::new(s.as_bytes()).range(s.as_bytes(), start.saturated(), end.saturated());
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
