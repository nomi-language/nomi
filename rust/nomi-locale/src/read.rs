//! Reading the numbers a locale's reader writes (internal/stdformat,
//! parse.go).
//!
//! Strict reading takes what the formatter writes for the locale, with three
//! allowances: the group separators may be left out, any space stands for
//! one the locale writes, and ASCII digits stand for the locale's. Lenient
//! reading also takes group separators anywhere before the decimal point,
//! space around the text, a plus sign, a minus sign on either side or
//! parentheses, ASCII signs, the percent sign on either side, and marks of
//! direction.

use nomi_num::Int;
use nomi_text::codepoint::{is_separator, is_white_space};
use nomi_text::grapheme;

use crate::data::Data;
use crate::number::{Digits, Numbers};
use crate::pattern::Pattern;

/// Why text is no number: std's `NumberParseError`. A place is a count of
/// graphemes in the text as given.
#[derive(Clone, Debug, PartialEq)]
pub enum NumberParseError {
    Empty,
    /// `text` is the grapheme there, or "" at the end.
    Unexpected {
        at: usize,
        text: String,
    },
    Grouping {
        at: usize,
    },
    OutOfRange,
    TooManyFractionDigits {
        max: i64,
    },
    WrongCurrency {
        expected: String,
        found: String,
    },
}

type Read<T> = Result<T, NumberParseError>;

/// A grapheme of a text and its place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Item<'a> {
    pub text: &'a str,
    pub at: usize,
}

pub(crate) fn items(text: &str) -> Vec<Item<'_>> {
    let mut rest = text;
    let clusters = grapheme::graphemes(text.as_bytes());
    let item = |(at, cluster): (usize, &[u8])| {
        let (text, after) = rest.split_at_checked(cluster.len()).unwrap_or((rest, ""));
        rest = after;
        Item { text, at }
    };
    clusters.enumerate().map(item).collect()
}

pub(crate) fn join(items: &[Item]) -> String {
    items.iter().map(|item| item.text).collect()
}

/// Go's `strings.TrimSpace`.
pub(crate) fn go_trim(text: &str) -> &str {
    text.trim_matches(is_white_space)
}

/// Whether a grapheme is one space.
pub(crate) fn is_space(text: &str) -> bool {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return false;
    };
    c == '\t' || (is_separator(c) && !matches!(c, '\u{2028}' | '\u{2029}'))
}

/// Whether a grapheme is a mark that only sets the direction of the text.
pub(crate) fn is_mark(text: &str) -> bool {
    matches!(text, "\u{200e}" | "\u{200f}" | "\u{61c}")
}

pub(crate) fn without_marks(text: &str) -> String {
    let mut items = items(text);
    items.retain(|item| !is_mark(item.text));
    join(&items)
}

pub(crate) fn alike(a: &str, b: &str) -> bool {
    a == b || (is_space(a) && is_space(b))
}

/// The length of `symbol` in graphemes when `items` start with it, and 0
/// when they do not.
fn starts(items: &[Item], symbol: &str) -> usize {
    let symbol = self::items(symbol);
    let same =
        items.len() >= symbol.len() && symbol.iter().zip(items).all(|(a, b)| alike(a.text, b.text));
    if same {
        symbol.len()
    } else {
        0
    }
}

/// Where `symbol` starts when `items` end with it.
fn ends(items: &[Item], symbol: &str) -> Option<usize> {
    let length = self::items(symbol).len();
    let start = items.len().checked_sub(length)?;
    (length == 0 || starts(&items[start..], symbol) == length).then_some(start)
}

pub(crate) fn trim<'a, 'b>(mut items: &'b [Item<'a>]) -> &'b [Item<'a>] {
    while let [first, rest @ ..] = items {
        if !is_space(first.text) {
            break;
        }
        items = rest;
    }
    while let [rest @ .., last] = items {
        if !is_space(last.text) {
            break;
        }
        items = rest;
    }
    items
}

/// Takes one of the signs, and the space next to it, off the front of `rest`,
/// and answers whether one was there.
fn strip_front(rest: &mut &[Item], signs: &[&str]) -> bool {
    let lengths = signs.iter().map(|sign| starts(rest, sign));
    let length = lengths.into_iter().find(|n| *n > 0).unwrap_or(0);
    if length > 0 {
        *rest = trim(&rest[length..]);
    }
    length > 0
}

/// [`strip_front`] off the end.
fn strip_back(rest: &mut &[Item], signs: &[&str]) -> bool {
    let signs = signs.iter().filter(|sign| !sign.is_empty());
    let start = signs.filter_map(|sign| ends(rest, sign)).next();
    if let Some(start) = start {
        *rest = trim(&rest[..start]);
    }
    start.is_some()
}

fn unexpected(item: &Item) -> NumberParseError {
    NumberParseError::Unexpected {
        at: item.at,
        text: item.text.to_string(),
    }
}

/// The text ends where more was due.
fn ended(text: &str) -> NumberParseError {
    NumberParseError::Unexpected {
        at: grapheme::length(text.as_bytes()),
        text: String::new(),
    }
}

/// The error at the first item that is not `want`'s.
fn mismatch(found: &[Item], want: &str, text: &str) -> NumberParseError {
    let want = items(want);
    let differs = |(i, item): &(usize, &Item)| {
        let want: Option<&Item> = want.get(*i);
        !want.is_some_and(|want| alike(item.text, want.text))
    };
    let mut found = found.iter().enumerate();
    found
        .find(differs)
        .map_or_else(|| ended(text), |(_, item)| unexpected(item))
}

/// What a text says, without its sign.
enum Value {
    Infinity,
    NaN,
    /// `point` is whether it has a decimal separator.
    Number {
        digits: Digits,
        point: bool,
    },
}

/// A number read, before it is made one of a type.
pub(crate) struct Parsed {
    negative: bool,
    value: Value,
}

impl Numbers<'_> {
    /// Whether a grapheme is a digit, and which one in ASCII.
    pub fn digit_of(&self, text: &str) -> Option<char> {
        let mut chars = text.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return None;
        };
        if c.is_ascii_digit() {
            return Some(c);
        }
        let digit = self.digits.iter().position(|d| *d == c)?;
        char::from_digit(digit as u32, 10)
    }

    /// Reads text written by a pattern, with `currency` where the pattern
    /// puts a currency's sign.
    pub fn read(&self, text: &str, pattern: &Pattern, currency: &str) -> Read<Parsed> {
        let all = items(text);
        if all.is_empty() {
            return Err(NumberParseError::Empty);
        }
        let [negative, positive] = [true, false].map(|n| self.affixes(pattern, n, currency));
        let mut forms = vec![(true, &negative), (false, &positive)];
        // With no sign to tell the two apart a number is positive.
        forms.retain(|(minus, affixes)| !minus || **affixes != positive);
        // The first form whose prefix the text starts with, or a later one
        // whose suffix also ends it.
        let mut best = None;
        for (minus, (prefix, suffix)) in forms {
            let length = items(prefix).len();
            if starts(&all, prefix) != length {
                continue;
            }
            let number = &all[length..];
            if let Some(end) = ends(number, suffix) {
                best = Some((minus, suffix, &number[..end], &number[end..], true));
                break;
            }
            best = best.or(Some((minus, suffix, number, &[], false)));
        }
        let Some((minus, suffix, number, after, whole)) = best else {
            return Err(mismatch(&all, &positive.0, text));
        };
        let Some(first) = number.first() else {
            return Err(after.first().map_or_else(|| ended(text), unexpected));
        };
        let (value, rest) = self.value(first, number, Some(pattern))?;
        match rest.first() {
            _ if !whole => Err(mismatch(rest, suffix, text)),
            Some(item) => Err(unexpected(item)),
            None => Ok(Parsed {
                negative: minus,
                value,
            }),
        }
    }

    /// Reads text leniently, and with `percent` one that has a percent sign.
    pub fn read_lenient(&self, text: &str, percent: bool) -> Read<Parsed> {
        let mut all = items(text);
        all.retain(|item| !is_mark(item.text));
        let mut rest = trim(&all);
        let mut negative = false;
        match rest {
            [] => return Err(NumberParseError::Empty),
            [open, inner @ .., close] if (open.text, close.text) == ("(", ")") => {
                rest = trim(inner);
                negative = true;
            }
            _ => {}
        }
        // The text has lost its marks, so the signs are read without theirs.
        let symbols = &self.symbols;
        let [minus, plus, percent_sign] =
            [symbols.minus, symbols.plus, symbols.percent].map(without_marks);
        let percents = [percent_sign.as_str(), "%"];
        let minuses = [minus.as_str(), "-", "\u{2212}"];
        let mut found =
            !percent || strip_front(&mut rest, &percents) || strip_back(&mut rest, &percents);
        if strip_front(&mut rest, &minuses) || strip_back(&mut rest, &minuses) {
            negative = true;
        } else {
            strip_front(&mut rest, &[&plus, "+"]);
        }
        found = found || strip_front(&mut rest, &percents) || strip_back(&mut rest, &percents);
        let first = rest.first().filter(|_| found).ok_or_else(|| ended(text))?;
        let (value, rest) = self.value(first, rest, None)?;
        match rest.first() {
            Some(item) => Err(unexpected(item)),
            None => Ok(Parsed { negative, value }),
        }
    }

    /// Reads the number `items` start with, and answers the items after it.
    /// `first` is the first of them, and `strict` is the pattern whose groups
    /// it must have, or `None` for lenient reading.
    fn value<'i, 't>(
        &self,
        first: &Item,
        items: &'i [Item<'t>],
        strict: Option<&Pattern>,
    ) -> Read<(Value, &'i [Item<'t>])> {
        let symbols = &self.symbols;
        let special = [
            (symbols.infinity, Value::Infinity),
            (symbols.nan, Value::NaN),
        ];
        for (symbol, value) in special {
            let length = starts(items, symbol);
            if length > 0 {
                return Ok((value, &items[length..]));
            }
        }
        let (mut whole, mut fraction) = (String::new(), String::new());
        // How many digits each group has, and the separators between them.
        let mut groups = vec![0];
        let mut separators: Vec<&Item> = Vec::new();
        let mut point: Option<&Item> = None;
        let mut rest = items;
        while let [item, after @ ..] = rest {
            if let Some(digit) = self.digit_of(item.text) {
                match (point, groups.last_mut()) {
                    (None, Some(digits)) => {
                        whole.push(digit);
                        *digits += 1;
                    }
                    _ => fraction.push(digit),
                }
                rest = after;
                continue;
            }
            let (group, decimal) = (starts(rest, symbols.group), starts(rest, symbols.decimal));
            if group > 0 {
                if point.is_some() || (strict.is_some() && whole.is_empty()) {
                    return Err(unexpected(item));
                }
                separators.push(item);
                groups.push(0);
                rest = &rest[group..];
            } else if decimal > 0 && point.is_none() {
                point = Some(item);
                rest = &rest[decimal..];
            } else {
                break;
            }
        }
        if whole.is_empty() && (strict.is_some() || fraction.is_empty()) {
            return Err(unexpected(first));
        }
        if let Some(pattern) = strict {
            if let Some(point) = point.filter(|_| fraction.is_empty()) {
                return Err(unexpected(point));
            }
            if let Some(at) = misplaced(&groups, pattern) {
                return Err(NumberParseError::Grouping {
                    at: separators[at].at,
                });
            }
        }
        let digits = Digits {
            negative: false,
            whole: whole.trim_start_matches('0').to_string(),
            fraction,
        };
        let point = point.is_some();
        Ok((Value::Number { digits, point }, rest))
    }
}

/// The first separator that is not where a pattern puts one, given how many
/// digits stand between the separators.
fn misplaced(groups: &[usize], pattern: &Pattern) -> Option<usize> {
    let [first, middle @ .., last] = groups else {
        return None;
    };
    let secondary = pattern.secondary;
    if pattern.primary == 0 || !(1..=secondary).contains(first) {
        return Some(0);
    }
    let wrong = middle.iter().position(|digits| *digits != secondary);
    wrong.or((*last != pattern.primary).then_some(middle.len()))
}

impl Parsed {
    /// The digits, when the text is a number and not infinity or NaN.
    pub fn digits(self) -> Read<Digits> {
        match self.value {
            Value::Number { digits, .. } => Ok(Digits {
                negative: self.negative,
                ..digits
            }),
            _ => Err(NumberParseError::OutOfRange),
        }
    }
}

/// The text of a Decimal: every digit read, over ten to the `shift`.
pub(crate) fn decimal_text(digits: &Digits, shift: usize) -> String {
    let whole = format!("{:0>width$}", digits.whole, width = shift + 1);
    let (whole, moved) = whole.split_at(whole.len() - shift);
    let whole = match whole.trim_start_matches('0') {
        "" => "0",
        whole => whole,
    };
    let sign = if digits.negative { "-" } else { "" };
    match format!("{moved}{}", digits.fraction).as_str() {
        "" => format!("{sign}{whole}"),
        fraction => format!("{sign}{whole}.{fraction}"),
    }
}

fn parsed(data: &Data, text: &str, locale: &str, lenient: bool, percent: bool) -> Read<Parsed> {
    let numbers = Numbers::of(data, locale);
    match (lenient, percent) {
        (true, _) => numbers.read_lenient(text, percent),
        (false, true) => numbers.read(text, &numbers.percent, ""),
        (false, false) => numbers.read(text, &numbers.decimal, ""),
    }
}

/// `Int.parse_in`.
pub fn int_parse_in(data: &Data, text: &str, locale: &str, lenient: bool) -> Read<Int> {
    let parsed = parsed(data, text, locale, lenient, false)?;
    if let Value::Number { point: true, .. } = parsed.value {
        // An Int has no fraction, not even a zero one.
        let decimal = Numbers::of(data, locale).symbols.decimal;
        let all = items(text);
        let at = (0..all.len()).find(|i| starts(&all[*i..], decimal) > 0);
        let point = all.get(at.unwrap_or(0));
        return Err(point.map_or(NumberParseError::Empty, unexpected));
    }
    let text = decimal_text(&parsed.digits()?, 0);
    Int::parse(&text).ok_or(NumberParseError::OutOfRange)
}

fn float(parsed: Parsed, shift: usize) -> Read<f64> {
    let negative = parsed.negative;
    let value = match parsed.value {
        Value::NaN => nomi_num::float::NAN,
        Value::Infinity => f64::INFINITY,
        Value::Number { digits, .. } => {
            let value = decimal_text(&digits, shift).parse().ok();
            value
                .filter(|value: &f64| value.is_finite())
                .ok_or(NumberParseError::OutOfRange)?
        }
    };
    Ok(if negative { -value } else { value })
}

/// `Float.parse_in`.
pub fn float_parse_in(data: &Data, text: &str, locale: &str, lenient: bool) -> Read<f64> {
    float(parsed(data, text, locale, lenient, false)?, 0)
}

/// `Float.parse_percent_in`: the percentage as a fraction.
pub fn float_parse_percent_in(data: &Data, text: &str, locale: &str, lenient: bool) -> Read<f64> {
    float(parsed(data, text, locale, lenient, true)?, 2)
}

/// `Decimal.parse_in`: the text of a Decimal with every digit read.
pub fn decimal_parse_in(data: &Data, text: &str, locale: &str, lenient: bool) -> Read<String> {
    let digits = parsed(data, text, locale, lenient, false)?.digits()?;
    Ok(decimal_text(&digits, 0))
}

/// `Decimal.parse_percent_in`: the percentage as a fraction.
pub fn decimal_parse_percent_in(
    data: &Data,
    text: &str,
    locale: &str,
    lenient: bool,
) -> Read<String> {
    let digits = parsed(data, text, locale, lenient, true)?.digits()?;
    Ok(decimal_text(&digits, 2))
}
