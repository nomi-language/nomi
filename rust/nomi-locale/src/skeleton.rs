//! CLDR's date patterns (UTS #35 Part 4, "Date Format Patterns"), and the
//! pattern a skeleton of fields takes in a locale (internal/cldrdata's
//! date.go and internal/stdformat's skeleton.go).

use std::collections::BTreeMap;

use crate::data::Records;

/// The letters that write a field, those with no [`Part`] among them.
const LETTERS: &str = "GyYuUrQqMLlwWdDFgEecabBhHKkjJCmsSAzZOvVXx";

/// A piece of a pattern.
#[derive(Clone, Debug)]
pub enum Piece {
    /// A letter, this many times.
    Field(char, usize),
    Text(String),
}

/// What a letter says of a moment, the parts of a date first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Era,
    Year,
    Quarter,
    Month,
    Day,
    DayOfYear,
    Weekday,
    Period,
    Hour,
    Minute,
    Second,
    Fraction,
    Zone,
}

impl Part {
    pub fn of(letter: char) -> Option<Part> {
        Some(match letter {
            'G' => Part::Era,
            'y' | 'Y' | 'u' | 'U' | 'r' => Part::Year,
            'Q' | 'q' => Part::Quarter,
            'M' | 'L' => Part::Month,
            'd' => Part::Day,
            'D' => Part::DayOfYear,
            'E' | 'c' | 'e' => Part::Weekday,
            'a' | 'b' | 'B' => Part::Period,
            'h' | 'H' | 'K' | 'k' | 'j' | 'J' | 'C' => Part::Hour,
            'm' => Part::Minute,
            's' => Part::Second,
            'S' | 'A' => Part::Fraction,
            'z' | 'Z' | 'O' | 'v' | 'V' | 'X' | 'x' => Part::Zone,
            _ => return None,
        })
    }

    pub fn is_date(self) -> bool {
        self <= Part::Weekday
    }

    /// What English calls it.
    pub fn name(self) -> &'static str {
        match self {
            Part::Era => "era",
            Part::Year => "year",
            Part::Quarter => "quarter",
            Part::Month => "month",
            Part::Day => "day",
            Part::DayOfYear => "day of the year",
            Part::Weekday => "weekday",
            Part::Period => "period",
            Part::Hour => "hour",
            Part::Minute => "minute",
            Part::Second => "second",
            Part::Fraction => "fraction of a second",
            Part::Zone => "zone",
        }
    }
}

/// Whether a field writes a word and not a number.
pub(crate) fn is_word(letter: char, count: usize) -> bool {
    match Part::of(letter) {
        Some(Part::Era | Part::Weekday | Part::Period | Part::Zone) => true,
        Some(Part::Month | Part::Quarter) => count >= 3,
        _ => false,
    }
}

/// Why a text is no pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPattern {
    /// A quote in it has no end.
    Unclosed,
    /// This letter, outside quotes, writes no field.
    Letter(char),
}

/// Reads a pattern. Text that is none is itself, literally.
pub(crate) fn parse(pattern: &str) -> Vec<Piece> {
    pieces(pattern).unwrap_or_else(|_| vec![Piece::Text(pattern.to_string())])
}

/// The pieces of a pattern.
pub fn pieces(pattern: &str) -> Result<Vec<Piece>, NoPattern> {
    let mut out = Vec::new();
    let literal = |out: &mut Vec<Piece>, c: char| match out.last_mut() {
        Some(Piece::Text(text)) => text.push(c),
        _ => out.push(Piece::Text(c.to_string())),
    };
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_some() {
                literal(&mut out, c);
                continue;
            }
            loop {
                match chars.next().ok_or(NoPattern::Unclosed)? {
                    '\'' if chars.next_if_eq(&'\'').is_none() => break,
                    c => literal(&mut out, c),
                }
            }
        } else if !c.is_ascii_alphabetic() {
            literal(&mut out, c);
        } else if LETTERS.contains(c) {
            let count = 1 + std::iter::from_fn(|| chars.next_if_eq(&c)).count();
            out.push(Piece::Field(c, count));
        } else {
            return Err(NoPattern::Letter(c));
        }
    }
    Ok(out)
}

/// Writes a pattern's text.
fn text_of(pieces: &[Piece]) -> String {
    let piece = |piece: &Piece| match piece {
        Piece::Field(letter, count) => letter.to_string().repeat(*count),
        Piece::Text(text) if text.contains(|c: char| c.is_ascii_alphabetic() || c == '\'') => {
            format!("'{}'", text.replace('\'', "''"))
        }
        Piece::Text(text) => text.clone(),
    };
    pieces.iter().map(piece).collect()
}

/// Puts a date's pattern and a time's where a date-time format has `{1}` and
/// `{0}`.
pub(crate) fn glue(format: &str, date: &[Piece], time: &[Piece]) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut rest = format;
    while !rest.is_empty() {
        let at = rest.find('{');
        let (text, inner) = match at.map(|at| (at, rest.get(at..at + 3))) {
            Some((at, Some(place))) if place.ends_with('}') => (&rest[..at], Some(place)),
            _ => (rest, None),
        };
        if !text.is_empty() {
            out.push(Piece::Text(unquoted(text)));
        }
        match inner {
            Some("{1}") => out.extend_from_slice(date),
            Some("{0}") => out.extend_from_slice(time),
            _ => {}
        }
        rest = &rest[text.len() + inner.map_or(0, str::len)..];
    }
    out
}

/// A date-time format's text with its quotes read. A letter outside quotes
/// is itself.
fn unquoted(text: &str) -> String {
    let piece = |piece: Piece| match piece {
        Piece::Field(letter, count) => letter.to_string().repeat(count),
        Piece::Text(text) => text,
    };
    parse(text).into_iter().map(piece).collect()
}

/// The fields of a skeleton: the letter and the width of each part.
type Fields = BTreeMap<Part, (char, usize)>;

/// Reads a skeleton. `hour` is the letter `j` stands for, the locale's own
/// clock.
fn read(skeleton: &str, hour: char) -> Fields {
    let mut fields = Fields::new();
    let mut chars = skeleton.chars().peekable();
    while let Some(c) = chars.next() {
        let count = 1 + std::iter::from_fn(|| chars.next_if_eq(&c)).count();
        let letter = if matches!(c, 'j' | 'J' | 'C') {
            hour
        } else {
            c
        };
        if let Some(part) = Part::of(c) {
            fields.insert(part, (letter, count));
        }
    }
    fields
}

/// One of a locale's formats.
struct Format<'a> {
    fields: Fields,
    pattern: &'a str,
}

/// How far a format is from the fields asked for: how many it lacks, and how
/// much the others differ.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Distance {
    missing: usize,
    cost: usize,
}

impl Format<'_> {
    /// `None` when the format has a field that is not asked for.
    fn distance(&self, want: &Fields) -> Option<Distance> {
        if self.fields.keys().any(|part| !want.contains_key(part)) {
            return None;
        }
        let mut distance = Distance {
            missing: 0,
            cost: 0,
        };
        for (part, &(letter, count)) in want {
            let Some(&(own, own_count)) = self.fields.get(part) else {
                distance.missing += 1;
                continue;
            };
            let half_day = |letter| matches!(letter, 'h' | 'K');
            if *part == Part::Hour && half_day(letter) != half_day(own) {
                distance.cost += 0x1000;
            }
            if is_word(letter, count) != is_word(own, own_count) {
                distance.cost += 0x100;
            }
            distance.cost += count.abs_diff(own_count);
        }
        Some(distance)
    }

    /// The format's pattern with its fields as wide as asked. An hour, minute
    /// or second is only widened, and a field the locale writes in another
    /// form than its skeleton names is left (ja writes `MMMd` as `M月d日`).
    fn adjusted(&self, want: &Fields) -> Vec<Piece> {
        let mut pieces = parse(self.pattern);
        for piece in &mut pieces {
            let Piece::Field(letter, count) = piece else {
                continue;
            };
            let Some(part) = Part::of(*letter) else {
                continue;
            };
            let named = self.fields.get(&part);
            let same_form = named.is_none_or(|(l, n)| is_word(*l, *n) == is_word(*letter, *count));
            match (part, want.get(&part)) {
                (Part::Period | Part::Zone, _) => {}
                (Part::Hour | Part::Minute | Part::Second, Some((_, width))) if same_form => {
                    *count = (*count).max(*width);
                }
                (_, Some((_, width))) if same_form => *count = *width,
                _ => {}
            }
        }
        pieces
    }
}

/// The pattern of a skeleton in a locale. A program that names its skeletons
/// carries the pattern of each. Another carries the locale's formats: the
/// pattern is the nearest one's (UTS #35 Part 4, "Matching Skeletons"), or a
/// date's and a time's put together when none has fields of both.
pub(crate) fn resolve(records: &Records, skeleton: &str) -> String {
    let own = records.get(&format!("skeleton\t{skeleton}"));
    if !own.is_empty() {
        return own.to_string();
    }
    let short_time = parse(records.get("time-format\tshort"));
    let hour = short_time.iter().find_map(|piece| match piece {
        Piece::Field(letter @ ('h' | 'H' | 'K' | 'k'), _) => Some(*letter),
        _ => None,
    });
    let hour = hour.unwrap_or('H');
    let want = read(skeleton, hour);
    let formats = records.all("skeleton").into_iter();
    let formats: Vec<Format> = formats
        .filter(|(_, pattern)| !pattern.is_empty())
        .map(|(skeleton, pattern)| Format {
            fields: read(skeleton, hour),
            pattern,
        })
        .collect();
    let (date, time): (Fields, Fields) = want.iter().partition(|(part, _)| part.is_date());
    let whole = nearest(&formats, &want).is_some_and(|(_, distance)| distance.missing == 0);
    if whole || date.is_empty() || time.is_empty() {
        return text_of(&laid_out(&formats, &want));
    }
    let month = date.get(&Part::Month).map_or(0, |(_, count)| *count);
    let style = match month {
        4.. if date.contains_key(&Part::Weekday) => "full",
        4.. => "long",
        3 => "medium",
        _ => "short",
    };
    let format = match records.get(&format!("datetime-format\t{style}")) {
        "" => "{1} {0}",
        format => format,
    };
    // Each pattern is read again, as the bundle's writer does with it.
    let [date, time] = [date, time].map(|half| parse(&text_of(&laid_out(&formats, &half))));
    text_of(&glue(format, &date, &time))
}

/// The format nearest the fields asked for, the first of several.
fn nearest<'a, 'b>(formats: &'b [Format<'a>], want: &Fields) -> Option<(&'b Format<'a>, Distance)> {
    let near = formats.iter().filter_map(|format| {
        let distance = format.distance(want)?;
        (distance.missing < want.len()).then_some((format, distance))
    });
    near.min_by_key(|(_, distance)| *distance)
}

/// The pattern of the nearest format, with each field it lacks after a space.
fn laid_out(formats: &[Format], want: &Fields) -> Vec<Piece> {
    let format = nearest(formats, want).map(|(format, _)| format);
    let mut pieces = format.map_or(Vec::new(), |format| format.adjusted(want));
    for (part, (letter, count)) in want {
        if format.is_some_and(|format| format.fields.contains_key(part)) {
            continue;
        }
        if !pieces.is_empty() {
            pieces.push(Piece::Text(" ".to_string()));
        }
        pieces.push(Piece::Field(*letter, *count));
    }
    pieces
}
