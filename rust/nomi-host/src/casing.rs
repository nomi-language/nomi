//! `String`'s case functions that map a letter to more than one, read its
//! neighbors or follow a language (internal/stdstrings/casing.go and
//! wordcase.go): Unicode's full mappings, the final sigma, and the rules of
//! Turkish, Azeri and Lithuanian.

use std::cmp::Ordering;

use nomi_text::codepoint::{is_decimal_digit, is_lower, is_title, is_upper, is_white_space};
use nomi_text::grapheme::graphemes;
use nomi_text::normalize::{beside_above, normalize, Form};

use crate::text::{to_lower, to_upper};
use crate::text_tables as tables;
use crate::value::Locale;

/// For a function that follows no language.
pub(crate) const NO_LOCALE: Locale = Locale("");

const DOT_ABOVE: char = '\u{307}';

/// What the word break rules let stand inside a word.
const WORD_MIDDLE: &str = "'.:\u{b7}\u{387}\u{55f}\u{5f4}\u{2018}\u{2019}\u{2024}\u{2027}\
    \u{fe13}\u{fe52}\u{fe55}\u{ff07}\u{ff0e}\u{ff1a}";

/// The languages with rules of their own.
#[derive(Clone, Copy, PartialEq)]
enum Rules {
    Common,
    /// Turkish and Azeri, which pair dotted and dotless i.
    Turkic,
    /// Lithuanian, which keeps the dot of an i under an accent.
    Lithuanian,
}

impl Rules {
    /// Those of a locale's language.
    fn of(locale: Locale) -> Rules {
        let language = locale.0.split('-').next().unwrap_or_default();
        match &crate::text::lowercase(language)[..] {
            "tr" | "az" => Rules::Turkic,
            "lt" => Rules::Lithuanian,
            _ => Rules::Common,
        }
    }
}

/// Writes `c`'s mapping in a table of those that are not one to one, or its
/// `simple` one.
fn push_mapped(
    out: &mut String,
    table: &[(char, &str)],
    c: char,
    simple: impl FnOnce(char) -> char,
) {
    match table.binary_search_by_key(&c, |row| row.0) {
        Ok(at) => out.push_str(table[at].1),
        Err(_) => out.push(simple(c)),
    }
}

/// `String.uppercase_in`.
pub(crate) fn uppercase(s: &str, locale: Locale) -> String {
    let text: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    push_capitals(&mut out, tables::FULL_UPPER, &text, Rules::of(locale));
    out
}

/// Writes `text` in upper or title case, as `table` has it.
fn push_capitals(out: &mut String, table: &[(char, &str)], text: &[char], rules: Rules) {
    for (i, &c) in text.iter().enumerate() {
        match (rules, c) {
            (Rules::Turkic, 'i') => out.push('İ'),
            (Rules::Lithuanian, DOT_ABOVE) if after(&text[..i], is_soft_dotted) => {}
            _ => push_mapped(out, table, c, to_upper),
        }
    }
}

/// `String.capitalize` and `String.capitalize_in`: the first cluster in title
/// case and the rest in lower case, with the whole text around it.
pub(crate) fn capitalize(s: &str, locale: Locale) -> String {
    let rules = Rules::of(locale);
    let head = graphemes(s.as_bytes()).next().map_or(0, <[u8]>::len);
    let head = s[..head].chars().count();
    let text: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    push_capitals(&mut out, tables::FULL_TITLE, &text[..head], rules);
    push_lower(&mut out, &text, head, rules);
    out
}

/// `String.lowercase_in`.
pub(crate) fn lowercase(s: &str, locale: Locale) -> String {
    let text: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    push_lower(&mut out, &text, 0, Rules::of(locale));
    out
}

/// Writes `text` after its first `from` code points in lower case.
fn push_lower(out: &mut String, text: &[char], from: usize, rules: Rules) {
    for (i, &c) in text.iter().enumerate().skip(from) {
        let (before, rest) = (&text[..i], &text[i + 1..]);
        match (rules, c) {
            (Rules::Turkic, 'İ') => out.push('i'),
            (Rules::Turkic, DOT_ABOVE) if after(before, |c| c == 'I') => {}
            (Rules::Turkic, 'I') if !before_dot(rest) => out.push('ı'),
            (Rules::Lithuanian, 'I' | 'J' | 'Į') if more_above(rest) => {
                out.extend([to_lower(c), DOT_ABOVE]);
            }
            (_, 'Σ') => out.push(if is_final(before, rest) { 'ς' } else { 'σ' }),
            _ => {
                let dotted = match rules {
                    Rules::Lithuanian => lithuanian_dotted(c, rest),
                    _ => None,
                };
                match dotted {
                    Some(text) => out.push_str(&text),
                    None => push_mapped(out, tables::FULL_LOWER, c, to_lower),
                }
            }
        }
    }
}

/// The Lithuanian lower case of a capital I or J with a mark above in its
/// decomposition: the small letter, its marks below, a dot, and the rest.
fn lithuanian_dotted(c: char, rest: &[char]) -> Option<String> {
    if c.is_ascii() {
        return None;
    }
    let parts: Vec<char> = normalize(c.encode_utf8(&mut [0; 4]), Form::Nfd)
        .chars()
        .collect();
    let (&letter, marks) = parts.split_first()?;
    if marks.is_empty() || !matches!(letter, 'I' | 'J') {
        return None;
    }
    if !more_above(&[marks, rest].concat()) {
        return None;
    }
    let below = |&&mark: &&char| {
        !matches!(
            beside_above(mark),
            Some(Ordering::Equal | Ordering::Greater)
        )
    };
    let below = marks.iter().take_while(below).count();
    let mut out = String::from(to_lower(letter));
    out.extend(&marks[..below]);
    out.push(DOT_ABOVE);
    out.extend(&marks[below..]);
    Some(out)
}

/// `String.fold_case`.
pub(crate) fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        push_mapped(&mut out, tables::FULL_FOLD, c, to_lower);
    }
    out
}

/// Whether `c` is no mark, or a mark above: what ends each search below.
fn ends_marks(c: char) -> bool {
    matches!(beside_above(c), None | Some(Ordering::Equal))
}

/// Whether one that `is` it comes before, with neither a letter nor a mark
/// above between.
fn after(before: &[char], is: impl Fn(char) -> bool) -> bool {
    let stop = before.iter().rev().find(|&&c| is(c) || ends_marks(c));
    stop.is_some_and(|&c| is(c))
}

fn before_dot(rest: &[char]) -> bool {
    rest.iter().find(|&&c| ends_marks(c)) == Some(&DOT_ABOVE)
}

/// Whether the marks after a letter have one above it.
fn more_above(rest: &[char]) -> bool {
    let stop = rest.iter().find(|&&c| ends_marks(c));
    stop.is_some_and(|&c| beside_above(c).is_some())
}

/// Whether a sigma between these is the last letter of a word of several.
fn is_final(before: &[char], rest: &[char]) -> bool {
    let decides = |c: &&char| is_cased(**c) || !is_case_ignorable(**c);
    let cased = |c: Option<&char>| c.is_some_and(|&c| is_cased(c));
    cased(before.iter().rev().find(decides)) && !cased(rest.iter().find(decides))
}

fn is_soft_dotted(c: char) -> bool {
    crate::class(tables::SOFT_DOTTED, c).is_some()
}

fn is_cased(c: char) -> bool {
    is_lower(c) || is_capital(c) || crate::class(tables::OTHER_CASED, c).is_some()
}

fn is_case_ignorable(c: char) -> bool {
    WORD_MIDDLE.contains(c) || crate::class(tables::CASE_IGNORABLE, c).is_some()
}

fn is_capital(c: char) -> bool {
    is_upper(c) || is_title(c)
}

/// The words a case style joins. One ends at `_`, `-` or white space, before
/// a capital after a small letter or a digit, and before the last of a run of
/// capitals that a small letter follows.
fn words(s: &str) -> Vec<String> {
    let text: Vec<char> = s.chars().collect();
    let separates = |c: char| matches!(c, '_' | '-') || is_white_space(c);
    let mut words: Vec<String> = Vec::new();
    let mut previous = None;
    for (i, &c) in text.iter().enumerate() {
        if separates(c) {
            previous = None;
            continue;
        }
        let begins = previous.is_none_or(|previous| {
            let acronym_ends = || {
                let next = text.get(i + 1);
                is_capital(previous) && next.is_some_and(|&next| is_lower(next))
            };
            is_capital(c) && (is_lower(previous) || is_decimal_digit(previous) || acronym_ends())
        });
        previous = Some(c);
        match words.last_mut() {
            Some(word) if !begins => word.push(c),
            _ => words.push(c.into()),
        }
    }
    words
}

/// `String.snake_case` and `String.kebab_case`.
pub(crate) fn lowercase_words(s: &str, separator: &str) -> String {
    let words: Vec<String> = words(s)
        .iter()
        .map(|word| lowercase(word, NO_LOCALE))
        .collect();
    words.join(separator)
}

/// `String.pascal_case`.
pub(crate) fn pascal(s: &str) -> String {
    words(s)
        .iter()
        .map(|word| capitalize(word, NO_LOCALE))
        .collect()
}

/// `String.camel_case`.
pub(crate) fn camel(s: &str) -> String {
    let word = |(i, word): (usize, &String)| match i {
        0 => lowercase(word, NO_LOCALE),
        _ => capitalize(word, NO_LOCALE),
    };
    words(s).iter().enumerate().map(word).collect()
}
