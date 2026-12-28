//! Lists, lengths of time and times from now, as a locale writes them
//! (internal/stdformat, list.go and relative.go).

use nomi_num::Int;

use crate::data::{Data, Records};
use crate::number::Numbers;
use crate::plural::Count;

/// `String.join_list`: `style` is std's `ListStyle` (and, or, unit) and
/// `width` its `ListWidth` (wide, short, narrow), each from 1.
pub fn join_list_raw<S: AsRef<str>>(
    data: &Data,
    locale: &str,
    items: &[S],
    style: i64,
    width: i64,
) -> String {
    let style = match style {
        2 => "or",
        3 => "unit",
        _ => "standard",
    };
    let width = match width {
        2 => "-short",
        3 => "-narrow",
        _ => "",
    };
    join(
        &Records::of(data, locale),
        items,
        &format!("{style}{width}"),
    )
}

/// Joins items with the locale's patterns for one kind of list: one for the
/// first two of several, one for the last two, one between, and one for a
/// list of two (UTS #35 Part 2, "List Patterns").
fn join<S: AsRef<str>>(records: &Records, items: &[S], kind: &str) -> String {
    let patterns: Vec<&str> = records.get(&format!("list\t{kind}")).split('\t').collect();
    let [start, middle, end, two] = patterns[..] else {
        const PLAIN: &str = "{0}, {1}";
        return items
            .iter()
            .map(|item| item.as_ref().to_string())
            .reduce(|all, item| fill(PLAIN, &all, &item))
            .unwrap_or_default();
    };
    let Some((last, before)) = items.split_last() else {
        return String::new();
    };
    let mut out = last.as_ref().to_string();
    for (i, item) in before.iter().enumerate().rev() {
        let pattern = match (i, before.len()) {
            (0, 1) => two,
            (0, _) => start,
            (_, n) if i == n - 1 => end,
            _ => middle,
        };
        out = fill(pattern, item.as_ref(), &out);
    }
    out
}

/// Puts two texts where a pattern has `{0}` and `{1}`.
pub(crate) fn fill(pattern: &str, first: &str, second: &str) -> String {
    let mut out = String::with_capacity(pattern.len() + first.len() + second.len());
    let mut rest = pattern;
    while let Some(at) = rest.find('{') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let (text, length) = match from.get(..3) {
            Some("{0}") => (first, 3),
            Some("{1}") => (second, 3),
            _ => ("{", 1),
        };
        out.push_str(text);
        rest = &from[length..];
    }
    out + rest
}

/// `TimeUnit.format_relative`: `n` of the unit at `unit` in std's `TimeUnit`
/// from now, or without `numeric` the locale's word for it when it has one
/// (`yesterday`).
pub fn relative_format_raw(data: &Data, locale: &str, n: &Int, unit: i64, numeric: bool) -> String {
    const UNITS: [&str; 8] = [
        "second", "minute", "hour", "day", "week", "month", "quarter", "year",
    ];
    let unit = usize::try_from(unit).ok().and_then(|i| UNITS.get(i));
    let unit = unit.unwrap_or(&"day");
    let numbers = Numbers::of(data, locale);
    if !numeric {
        // The words for two before to two after.
        let words = numbers.records.get(&format!("relative\t{unit}"));
        let place = n
            .as_i64()
            .and_then(|n| usize::try_from(n.checked_add(2)?).ok());
        let word = place.and_then(|i| words.split('\t').nth(i));
        if let Some(word) = word.filter(|word| !word.is_empty()) {
            return word.to_string();
        }
    }
    let kind = match n.is_negative() {
        true => "relative-past",
        false => "relative-future",
    };
    let count = n.abs().to_string();
    let form = Count::of(data, locale, &count).form(&numbers.records, &format!("{kind}\t{unit}"));
    let form = if form.is_empty() { "{0}" } else { form };
    fill(form, &numbers.count(&count, false), "")
}

/// `Duration.format`: each unit the length has, from hours down, with a
/// negative one's sign before its first number. `width` is std's
/// `DurationWidth` (long, short, narrow), from 1.
pub fn duration_format_raw(data: &Data, locale: &str, nanos: &Int, width: i64) -> String {
    let (width, list) = match width {
        2 => ("short", "unit-short"),
        3 => ("narrow", "unit-narrow"),
        _ => ("long", "unit"),
    };
    // Each unit under an hour and its length.
    const UNITS: [(&str, u64); 5] = [
        ("minute", 60_000_000_000),
        ("second", 1_000_000_000),
        ("millisecond", 1_000_000),
        ("microsecond", 1_000),
        ("nanosecond", 1),
    ];
    const HOUR: i64 = 3_600_000_000_000;
    let length = nanos.abs();
    let Ok((hours, rest)) = length.quo_rem(&Int::from(HOUR)) else {
        return String::new();
    };
    let mut parts = Vec::new();
    if !hours.is_zero() {
        parts.push(("hour", hours.to_string()));
    }
    let mut rest = rest.low64();
    for (unit, size) in UNITS {
        if rest >= size {
            parts.push((unit, (rest / size).to_string()));
        }
        rest %= size;
    }
    if parts.is_empty() {
        parts.push(("second", "0".to_string()));
    }
    let numbers = Numbers::of(data, locale);
    let write = |(i, (unit, count)): (usize, &(&str, String))| {
        let key = format!("duration-unit\t{unit}-{width}");
        let number = numbers.count(count, i == 0 && nanos.is_negative());
        match Count::of(data, locale, count).form(&numbers.records, &key) {
            "" => format!("{number} {unit}"),
            form => fill(form, &number, ""),
        }
    };
    let parts: Vec<String> = parts.iter().enumerate().map(write).collect();
    join(&numbers.records, &parts, list)
}
