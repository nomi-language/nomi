//! std's `calendar`'s fixed patterns (`DatePattern"yyyy-MM-dd"`), which write
//! and read numbers alike in every locale, and the check of the field
//! skeletons a locale lays out (internal/stdformat's dateparse.go and
//! skeleton.go, and internal/cldrdata's date.go).

use nomi_num::Int;
use nomi_rt::Halt;
use nomi_text::codepoint::is_separator;
use nomi_text::quote::quote_char;
use nomi_zones::civil::{Date, Invalid, Naive, Time};

use crate::calendar::Attempt;
use crate::text::clusters;

/// The letters UTS #35 gives a meaning in a date pattern.
const LETTERS: &str = "GyYuUrQqMLlwWdDFgEecabBhHKkjJCmsSAzZOvVXx";

/// What a letter says of a moment, the parts of a date first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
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
    fn of(letter: char) -> Option<Part> {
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

    fn is_date(self) -> bool {
        self <= Part::Weekday
    }

    fn name(self) -> &'static str {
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

/// What a pattern or a skeleton is of, by the number std gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Date,
    Time,
    Both,
}

impl Kind {
    fn of(number: i64) -> Kind {
        match number {
            0 => Kind::Date,
            1 => Kind::Time,
            _ => Kind::Both,
        }
    }
}

/// A piece of a pattern.
enum Piece {
    /// A letter, this many times.
    Field(char, usize),
    Text(String),
}

fn parse(pattern: &str) -> Result<Vec<Piece>, String> {
    let mut pieces = Vec::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_some() {
                text(&mut pieces, '\'');
                continue;
            }
            loop {
                match chars.next() {
                    None => return Err("an unclosed quote".into()),
                    Some('\'') if chars.next_if_eq(&'\'').is_none() => break,
                    Some(c) => text(&mut pieces, c),
                }
            }
        } else if !c.is_ascii_alphabetic() {
            text(&mut pieces, c);
        } else if LETTERS.contains(c) {
            let count = 1 + std::iter::from_fn(|| chars.next_if_eq(&c)).count();
            pieces.push(Piece::Field(c, count));
        } else {
            return Err(format!("{} is not a date pattern letter", quote_char(c)));
        }
    }
    Ok(pieces)
}

/// Adds to the text the pattern ends in so far.
fn text(pieces: &mut Vec<Piece>, c: char) {
    match pieces.last_mut() {
        Some(Piece::Text(text)) => text.push(c),
        _ => pieces.push(Piece::Text(c.into())),
    }
}

fn repeated(letter: char, count: usize) -> String {
    String::from(letter).repeat(count)
}

/// Why `pattern` is no fixed pattern of a kind, or "".
pub(crate) fn check_pattern(kind: i64, pattern: &str) -> String {
    refuse_pattern(Kind::of(kind), pattern)
        .err()
        .unwrap_or_default()
}

fn refuse_pattern(kind: Kind, pattern: &str) -> Result<Vec<Piece>, String> {
    let pieces = parse(pattern)?;
    let mut seen = Vec::new();
    for piece in &pieces {
        if let Piece::Field(letter, count) = *piece {
            let part = refuse_field(kind, letter, count)?;
            if seen.contains(&part) {
                return Err(format!("the pattern names the {} twice", part.name()));
            }
            seen.push(part);
        }
    }
    if seen.is_empty() {
        return Err("a pattern names at least one field".into());
    }
    Ok(pieces)
}

fn refuse_field(kind: Kind, letter: char, count: usize) -> Result<Part, String> {
    let skeleton = match kind {
        Kind::Date => r#"Date.format_fields(date, locale, DateFields"yMMMd")"#,
        Kind::Time => r#"Time.format_fields(time, locale, TimeFields"jm")"#,
        Kind::Both => r#"DateTime.format_fields(moment, locale, DateTimeFields"yMMMdjm")"#,
    };
    let word = |what: &str| {
        let field = repeated(letter, count);
        Err(format!("`{field}` writes {what}, which is a word of a language: a fixed pattern writes numbers, the same in every locale; write it for a reader with a skeleton and a locale, as {skeleton}"))
    };
    let part = Part::of(letter);
    match (letter, part) {
        ('M' | 'L', _) if count >= 3 => return word("the month's name"),
        ('L', _) => {
            return Err(
                "`L` is the stand-alone month, which a fixed pattern writes as `M` or `MM`".into(),
            )
        }
        (_, Some(Part::Weekday)) => return word("the day of the week"),
        (_, Some(Part::Period)) => return word("AM or PM"),
        (_, Some(Part::Era)) => return word("the era"),
        ('h' | 'K' | 'k', _) => return Err(format!("`{letter}` is an hour of a 12-hour clock, which needs AM or PM, a word: a fixed pattern writes the 24-hour `HH`")),
        (_, Some(Part::Zone)) => {
            return Err(format!(
                "`{letter}` writes a time zone, which a fixed pattern does not hold"
            ))
        }
        _ => {}
    }
    let most = match letter {
        'y' | 'S' => 9,
        'M' | 'd' | 'H' | 'm' | 's' => 2,
        'D' => 3,
        _ => 0,
    };
    match part.filter(|_| most > 0) {
        None => Err(format!("`{letter}` is not a field a fixed pattern holds: it holds y, M, d and D for the date and H, m, s and S for the time")),
        Some(part) if kind == Kind::Date && !part.is_date() => Err(format!("`{letter}` is a time of day, which a DatePattern does not hold: use TimePattern or DateTimePattern")),
        Some(part) if kind == Kind::Time && part.is_date() => Err(format!("`{letter}` is part of a date, which a TimePattern does not hold: use DatePattern or DateTimePattern")),
        Some(_) if count > most => {
            let field = repeated(letter, count);
            Err(format!("`{field}` is wider than a fixed pattern writes `{letter}`, at most {most}"))
        }
        Some(part) => Ok(part),
    }
}

/// Why `skeleton` names no fields of a kind, or "".
pub(crate) fn check_skeleton(kind: i64, skeleton: &str) -> String {
    refuse_skeleton(Kind::of(kind), skeleton)
        .err()
        .unwrap_or_default()
}

fn refuse_skeleton(kind: Kind, skeleton: &str) -> Result<(), String> {
    if skeleton.is_empty() {
        return Err("a skeleton names at least one field".into());
    }
    let named = match kind {
        Kind::Date => "G (era), y (year), M or L (month), d (day) and E (weekday)",
        Kind::Time => "j (hour as the locale writes it), h or H (12- or 24-hour), m (minute), s (second) and S (fraction)",
        Kind::Both => "G, y, M, L, d and E for the date and j, h, H, m, s and S for the time",
    };
    let mut seen: Vec<(Part, char)> = Vec::new();
    let mut chars = skeleton.chars().peekable();
    while let Some(letter) = chars.next() {
        let count = 1 + std::iter::from_fn(|| chars.next_if_eq(&letter)).count();
        let most = match letter {
            'G' | 'M' | 'L' | 'E' => 5,
            'y' => 4,
            'd' | 'j' | 'h' | 'H' | 'm' | 's' => 2,
            'S' => 9,
            _ => 0,
        };
        let Some(part) = Part::of(letter) else {
            return Err(format!(
                "`{letter}` is not a field letter: a skeleton names fields with {named}"
            ));
        };
        if most == 0 {
            return Err(format!(
                "`{letter}` is not a field a skeleton here names: it names fields with {named}"
            ));
        }
        if kind == Kind::Date && !part.is_date() {
            return Err(format!("`{letter}` is a time of day, which a DateFields does not hold: use TimeFields or DateTimeFields"));
        }
        if kind == Kind::Time && part.is_date() {
            return Err(format!("`{letter}` is part of a date, which a TimeFields does not hold: use DateFields or DateTimeFields"));
        }
        if count > most {
            let field = repeated(letter, count);
            return Err(format!(
                "`{field}` is wider than a skeleton writes `{letter}`, at most {most}"
            ));
        }
        if let Some((_, first)) = seen.iter().find(|(named, _)| *named == part) {
            let name = part.name();
            return Err(format!(
                "`{first}` and `{letter}` both name the {name}; a skeleton names each field once"
            ));
        }
        seen.push((part, letter));
    }
    Ok(())
}

/// The pieces of a pattern std has checked.
fn checked(kind: Kind, pattern: &str) -> Result<Vec<Piece>, Halt> {
    refuse_pattern(kind, pattern)
        .map_err(|why| Halt::malformed(format!("the pattern {pattern:?}: {why}")))
}

/// A moment by a pattern. `parts` are the fields after the year, as
/// `fields_of` in `calendar.nomi` has them.
pub(crate) fn write(year: &Int, parts: Vec<i64>, pattern: &str) -> Result<String, Halt> {
    let made = match parts[..] {
        [month, day, hour, minute, second, nano, ..] => Date::new(year.clone(), month, day)
            .and_then(|date| Ok((date, Time::new(hour, minute, second, nano)?)))
            .ok(),
        _ => None,
    };
    let (date, time) =
        made.ok_or_else(|| Halt::malformed(format!("a moment of the year {year} and {parts:?}")))?;
    let mut out = String::new();
    for piece in checked(Kind::Both, pattern)? {
        let (letter, width) = match piece {
            Piece::Field(letter, width) => (letter, width),
            Piece::Text(text) => {
                out.push_str(&text);
                continue;
            }
        };
        let number = match letter {
            'y' => year_of_era(&date.year, width),
            'S' => format!("{:09}", time.nanosecond)[..width.min(9)].into(),
            'M' => date.month.to_string(),
            'd' => date.day.to_string(),
            'D' => date.day_of_year().to_string(),
            'H' => time.hour.to_string(),
            'm' => time.minute.to_string(),
            _ => time.second.to_string(),
        };
        out.push_str(&format!("{number:0>width$}"));
    }
    Ok(out)
}

/// The year's number in its era, the year before 1 being 1 again. Two digits
/// are its last two.
fn year_of_era(year: &Int, width: usize) -> String {
    let year = if year.sign() > 0 {
        year.to_string()
    } else {
        (&Int::ONE - year).to_string()
    };
    match year.len().checked_sub(2) {
        Some(start) if width == 2 => year[start..].into(),
        _ => year,
    }
}

pub(crate) fn read_date(text: &str, pattern: &str) -> Result<Attempt<Date>, Halt> {
    let pieces = checked(Kind::Date, pattern)?;
    Ok(Attempt(
        read(text, &pieces, "date").and_then(|parts| parts.date()),
    ))
}

pub(crate) fn read_time(text: &str, pattern: &str) -> Result<Attempt<Time>, Halt> {
    let pieces = checked(Kind::Time, pattern)?;
    Ok(Attempt(
        read(text, &pieces, "time").and_then(|parts| parts.time()),
    ))
}

pub(crate) fn read_naive(text: &str, pattern: &str) -> Result<Attempt<Naive>, Halt> {
    let pieces = checked(Kind::Both, pattern)?;
    let naive = |parts: Parts| {
        Ok(Naive {
            date: parts.date()?,
            time: parts.time()?,
        })
    };
    Ok(Attempt(
        read(text, &pieces, "date and time").and_then(naive),
    ))
}

/// What a text says, in no range yet. A part it does not name is the first
/// moment of 1970's.
struct Parts {
    year: Int,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    nanosecond: i64,
}

impl Parts {
    fn date(&self) -> Result<Date, Invalid> {
        let (year, month, day) = (&self.year, self.month, self.day);
        Date::new(year.clone(), month, day).map_err(|_| {
            Invalid::value(if (1..=12).contains(&month) {
                format!("month {month} of {year} has no day {day}")
            } else {
                format!("there is no month {month}")
            })
        })
    }

    fn time(&self) -> Result<Time, Invalid> {
        let (hour, minute, second) = (self.hour, self.minute, self.second);
        Time::new(hour, minute, second, self.nanosecond).map_err(|_| {
            Invalid::value(if hour > 23 {
                format!("there is no hour {hour}")
            } else if minute > 59 {
                format!("there is no minute {minute}")
            } else {
                format!("there is no second {second}")
            })
        })
    }
}

/// Reads `text`, which must be laid out as the pattern says. `what` names
/// what the pattern is of.
fn read(text: &str, pieces: &[Piece], what: &str) -> Result<Parts, Invalid> {
    let mut reader = Reader {
        items: clusters(text),
        at: 0,
    };
    let mut parts = Parts {
        year: Int::from(1970i64),
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        nanosecond: 0,
    };
    for (i, piece) in pieces.iter().enumerate() {
        let (letter, width) = match piece {
            Piece::Text(text) => {
                reader.text(text)?;
                continue;
            }
            Piece::Field(letter, width) => (*letter, *width),
        };
        // Digits run on into the next field's, so only the width ends them.
        let exact = width > 1 && matches!(pieces.get(i + 1), Some(Piece::Field(..)));
        match letter {
            'y' => parts.year = reader.year(width, exact)?,
            'M' => parts.month = reader.number("the month", width, exact)?,
            'd' => parts.day = reader.number("the day", width, exact)?,
            'H' => parts.hour = reader.number("the hour", width, exact)?,
            'm' => parts.minute = reader.number("the minute", width, exact)?,
            's' => parts.second = reader.number("the second", width, exact)?,
            'S' => {
                let (least, most) = if exact { (width, width) } else { (1, 9) };
                let digits = reader.digits("the fraction of a second", least, most)?;
                parts.nanosecond = format!("{digits:0<9}").parse().unwrap_or(0);
            }
            _ => {
                let field = repeated(letter, width);
                let reason = format!("the pattern's `{field}` is not read");
                return Err(Invalid::format(reason));
            }
        }
    }
    match reader.items.get(reader.at) {
        None => Ok(parts),
        Some(item) => {
            let at = reader.at;
            let reason = format!("unexpected `{item}` at {at} after the {what}");
            Err(Invalid::format(reason))
        }
    }
}

/// A text as its grapheme clusters, and how many of them are read.
struct Reader<'a> {
    items: Vec<&'a str>,
    at: usize,
}

impl Reader<'_> {
    fn expected(&self, what: &str, at: usize) -> Invalid {
        let found = match self.items.get(self.at) {
            Some(item) => format!("found `{item}`"),
            None => "found the end of the text".into(),
        };
        Invalid::format(format!("expected {what} at {at}, {found}"))
    }

    /// Reads a pattern's own text. Any space stands for any other, and a mark
    /// of a direction may be missing.
    fn text(&mut self, want: &str) -> Result<(), Invalid> {
        for want in clusters(want) {
            let got = self.items.get(self.at).copied();
            let same = got.is_some_and(|got| got == want || is_space(got) && is_space(want));
            let missing = is_direction_mark(want) && got.is_some_and(|g| !is_direction_mark(g));
            if same {
                self.at += 1;
            } else if !missing {
                return Err(self.expected(&format!("`{want}`"), self.at));
            }
        }
        Ok(())
    }

    /// Reads from `least` to `most` ASCII digits.
    fn digits(&mut self, what: &str, least: usize, most: usize) -> Result<String, Invalid> {
        let start = self.at;
        let digit = |item: &&str| item.len() == 1 && item.as_bytes()[0].is_ascii_digit();
        let digits: String = (self.items[start..].iter().copied())
            .take(most)
            .take_while(digit)
            .collect();
        self.at += digits.len();
        if digits.len() < least {
            return Err(self.expected(what, start));
        }
        Ok(digits)
    }

    /// Reads a number of one or two digits.
    fn number(&mut self, what: &str, width: usize, exact: bool) -> Result<i64, Invalid> {
        let least = if exact { width } else { 1 };
        let digits = self.digits(what, least, 2)?;
        Ok(digits.parse().unwrap_or(0))
    }

    /// Reads a year of any number of digits. A pattern of two reads two, of
    /// this century.
    fn year(&mut self, width: usize, exact: bool) -> Result<Int, Invalid> {
        let (least, most) = match width {
            2 => (2, 2),
            _ if exact => (width, width),
            _ => (1, usize::MAX),
        };
        let digits = self.digits("the year", least, most)?;
        let century = if width == 2 { 2000i64 } else { 0 };
        let year = Int::parse(&digits).unwrap_or(Int::ZERO);
        Ok(&year + &Int::from(century))
    }
}

/// Whether a cluster is one space, a tab included.
fn is_space(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    match (chars.next(), chars.next()) {
        // The line and paragraph separators are of other categories.
        (Some(c), None) => c == '\t' || is_separator(c) && !matches!(c, '\u{2028}' | '\u{2029}'),
        _ => false,
    }
}

fn is_direction_mark(cluster: &str) -> bool {
    matches!(cluster, "\u{200e}" | "\u{200f}" | "\u{61c}")
}
