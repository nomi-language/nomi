//! Dates and times as a locale writes them (internal/stdformat, date.go).
//! The calendar is the Gregorian one in every locale.

use nomi_num::Int;
use nomi_zones::civil::{Date, Invalid, Time};

use crate::data::Data;
use crate::list::fill;
use crate::number::Numbers;
use crate::skeleton::{glue, parse, resolve, Part, Piece};

/// A value to write: a date, a time, both, or both at an offset from UTC.
#[derive(Clone, Debug)]
pub struct Civil {
    date: Date,
    time: Time,
    has_date: bool,
    has_time: bool,
    /// How far the clock is from UTC, in seconds.
    offset: Option<i64>,
}

impl Civil {
    /// Makes a value of its year and std's `fields_of` it: the month, the
    /// day, the hour, the minute, the second, the nanosecond, the offset, and
    /// which of them it has, 1 for the date, 2 for the time and 4 for the
    /// offset. A part it lacks still has values that a date or a time may.
    pub fn of(year: &Int, fields: &[i64]) -> Result<Civil, Invalid> {
        let [month, day, hour, minute, second, nano, offset, has] = fields[..] else {
            let count = fields.len();
            return Err(Invalid::format(format!("a value of {count} fields, not 8")));
        };
        Ok(Civil {
            date: Date::new(year.clone(), month, day)?,
            time: Time::new(hour, minute, second, nano)?,
            has_date: has & 1 != 0,
            has_time: has & 2 != 0,
            offset: (has & 4 != 0).then_some(offset),
        })
    }
}

/// What writing and reading a date needs of one locale.
pub(crate) struct Calendar<'a> {
    pub numbers: Numbers<'a>,
}

/// The width of the names a field of this many letters writes.
pub(crate) fn width(letters: usize) -> &'static str {
    match letters {
        4 => "wide",
        5 => "narrow",
        6 => "short",
        _ => "abbreviated",
    }
}

pub(crate) const IN_FORMAT: &str = "format";
pub(crate) const ALONE: &str = "stand-alone";

impl<'a> Calendar<'a> {
    pub fn of(data: &'a Data, locale: &str) -> Calendar<'a> {
        Calendar {
            numbers: Numbers::of(data, locale),
        }
    }

    /// The names of the months, the days, the periods of a day or the eras,
    /// for a use and a width. A locale without them has the other use's, or
    /// wider ones.
    pub fn names(&self, kind: &str, using: &str, width: &str) -> Vec<&'a str> {
        let other = if using == ALONE { IN_FORMAT } else { ALONE };
        let names = [width, "abbreviated", "wide"]
            .into_iter()
            .flat_map(|width| {
                [using, other].map(|using| match kind {
                    "eras" => format!("eras\t{width}"),
                    _ => format!("{kind}\t{using}-{width}"),
                })
            });
        let mut names = names.map(|key| self.numbers.records.get(&key));
        let names = names.find(|names| !names.is_empty());
        names.map_or(Vec::new(), |names| names.split('\t').collect())
    }

    /// Writes a number with at least `width` digits.
    fn number(&self, n: &Int, width: usize) -> String {
        let digits = format!("{:0>width$}", n.abs().to_string());
        let digits = self.numbers.localized(&digits);
        match (n.is_negative(), self.numbers.symbols.minus) {
            (false, _) => digits,
            (true, "") => format!("-{digits}"),
            (true, minus) => format!("{minus}{digits}"),
        }
    }

    fn write(&self, pieces: &[Piece], value: &Civil) -> String {
        let piece = |piece: &Piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Field(letter, count) => self.field(*letter, *count, value),
        };
        pieces.iter().map(piece).collect()
    }

    fn field(&self, letter: char, count: usize, value: &Civil) -> String {
        let Civil { date, time, .. } = value;
        let small = |n: i64, width| self.number(&n.into(), width);
        let name = |kind, using, width, at: i64| -> Option<String> {
            let names = self.names(kind, using, width);
            let name = usize::try_from(at).ok().and_then(|at| names.get(at));
            name.map(|name| name.to_string())
        };
        let using = if matches!(letter, 'L' | 'c') {
            ALONE
        } else {
            IN_FORMAT
        };
        // Year 0 is the year before 1, and -1 the one before that.
        let before = date.year.sign() <= 0;
        match letter {
            'G' => name("eras", using, width(count), i64::from(!before)).unwrap_or_default(),
            'y' | 'Y' => {
                let year = match before {
                    true => &Int::ONE - &date.year,
                    false => date.year.clone(),
                };
                let last_two = year.rem(&Int::from(100i64)).ok().filter(|_| count == 2);
                self.number(&last_two.unwrap_or(year), count)
            }
            'u' | 'r' => self.number(&date.year, count),
            'Q' | 'q' => small((date.month - 1) / 3 + 1, count.min(2)),
            'M' | 'L' if count <= 2 => small(date.month, count),
            'M' | 'L' => name("months", using, narrowest(count), date.month - 1)
                .unwrap_or_else(|| small(date.month, 1)),
            'd' => small(date.day, count),
            'D' => small(date.day_of_year(), count),
            // Monday is the first day of the week as a number.
            'c' | 'e' if count <= 2 => small((date.day_of_week() + 6) % 7 + 1, count),
            'E' | 'c' | 'e' => name("days", using, width(count), date.day_of_week())
                .unwrap_or_else(|| small(date.day_of_week(), 1)),
            'a' | 'b' | 'B' => {
                let after = i64::from(time.hour >= 12);
                let period = name("day-periods", using, narrowest(count), after);
                period.unwrap_or_else(|| ["AM", "PM"][after as usize].to_string())
            }
            'h' => small((time.hour + 11) % 12 + 1, count),
            'H' => small(time.hour, count),
            'K' => small(time.hour % 12, count),
            'k' => small((time.hour + 23) % 24 + 1, count),
            'm' => small(time.minute, count),
            's' => small(time.second, count),
            'S' => {
                let digits = format!("{:09}", time.nanosecond);
                let digits = format!("{digits:0<count$}");
                self.numbers.localized(&digits[..count])
            }
            _ => match (Part::of(letter), value.offset) {
                (Some(Part::Zone), Some(offset)) => self.zone(letter, count, offset),
                _ => String::new(),
            },
        }
    }

    fn zone(&self, letter: char, count: usize, offset: i64) -> String {
        match (letter, count) {
            ('X', _) if offset == 0 => "Z".to_string(),
            ('X' | 'x', 1) => {
                let text = numeric_offset(offset, "");
                text.strip_suffix("00").unwrap_or(&text).to_string()
            }
            ('X' | 'x', 2 | 4) => numeric_offset(offset, ""),
            ('X' | 'x', _) | ('Z', 5) => numeric_offset(offset, ":"),
            ('Z', 4) => self.offset(offset, true),
            ('Z', _) => numeric_offset(offset, ""),
            _ => self.offset(offset, count >= 4),
        }
    }

    /// Writes an offset as the locale does: `GMT+2`, `GMT+02:00` for `long`,
    /// and its word for none.
    fn offset(&self, offset: i64, long: bool) -> String {
        let record = self.numbers.records.find("gmt");
        let record = record.unwrap_or("GMT{0}\tGMT\t+HH:mm;-HH:mm");
        let mut fields = record.split('\t');
        let [format, zero, signed] = [(); 3].map(|()| fields.next().unwrap_or(""));
        if offset == 0 {
            return zero.to_string();
        }
        let (east, west) = signed.split_once(';').unwrap_or((signed, ""));
        let pieces = parse(if offset < 0 { west } else { east });
        let (hours, minutes) = hours_and_minutes(offset);
        // The short form has no minutes when there are none, and no text
        // before them.
        let short = !long && minutes == 0;
        let mut out = String::new();
        for (i, piece) in pieces.iter().enumerate() {
            match piece {
                Piece::Field('H', count) => {
                    out += &self.number(&hours.into(), if long { *count } else { 1 });
                }
                Piece::Field('m', count) if !short => out += &self.number(&minutes.into(), *count),
                Piece::Text(text) => {
                    if !(short && matches!(pieces.get(i + 1), Some(Piece::Field('m', _)))) {
                        out += text;
                    }
                }
                Piece::Field(..) => {}
            }
        }
        fill(format, &out, "")
    }

    /// The pattern of a style, `<date style>/<time style>` with `-` for a
    /// part that is not written, for the parts a value has.
    pub fn style(&self, spec: &str, has_date: bool, has_time: bool, has_zone: bool) -> Vec<Piece> {
        let (date, time) = spec.split_once('/').unwrap_or((spec, "-"));
        let record = |key: String| match (self.numbers.records.get(&key), key.as_str()) {
            ("", "date-format\tfull") => "y MMMM d, EEEE",
            ("", "date-format\tlong") => "y MMMM d",
            ("", "date-format\tmedium") => "y MMM d",
            ("", "date-format\tshort") => "y-MM-dd",
            ("", "time-format\tfull") => "HH:mm:ss zzzz",
            ("", "time-format\tlong") => "HH:mm:ss z",
            ("", "time-format\tmedium") => "HH:mm:ss",
            ("", "time-format\tshort") => "HH:mm",
            ("", _) => "{1} {0}",
            (pattern, _) => pattern,
        };
        let written = |style: &&str| *style != "-" && !style.is_empty();
        let time = Some(time).filter(written).filter(|_| has_time);
        let time = time.map(|time| {
            let time = parse(record(format!("time-format\t{time}")));
            if has_zone {
                time
            } else {
                without_zone(time)
            }
        });
        let day = Some(date).filter(written).filter(|_| has_date);
        let day = day.map(|date| parse(record(format!("date-format\t{date}"))));
        match (day, time) {
            (Some(day), Some(time)) => {
                glue(record(format!("datetime-format\t{date}")), &day, &time)
            }
            (day, time) => day.or(time).unwrap_or_default(),
        }
    }
}

/// [`width`] for names that have no short form.
fn narrowest(letters: usize) -> &'static str {
    width(if letters == 6 { 3 } else { letters })
}

fn hours_and_minutes(offset: i64) -> (i64, i64) {
    let offset = offset.abs();
    (offset / 3600, offset % 3600 / 60)
}

fn numeric_offset(offset: i64, separator: &str) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let (hours, minutes) = hours_and_minutes(offset);
    format!("{sign}{hours:02}{separator}{minutes:02}")
}

/// A pattern without its zone, and without the space before that: what a
/// value with no offset is written by.
fn without_zone(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for piece in pieces {
        if !matches!(piece, Piece::Field(letter, _) if Part::of(letter) == Some(Part::Zone)) {
            out.push(piece);
            continue;
        }
        if let Some(Piece::Text(text)) = out.last_mut() {
            let kept = text.trim_end_matches([' ', '\u{a0}', '\u{202f}']).len();
            text.truncate(kept);
            if text.is_empty() {
                out.pop();
            }
        }
    }
    out
}

/// `Date.format`, `Time.format` and `DateTime.format`, by a style
/// ([`Calendar::style`]).
pub fn civil_format_style(data: &Data, locale: &str, value: &Civil, spec: &str) -> String {
    let calendar = Calendar::of(data, locale);
    let zone = value.offset.is_some();
    let pieces = calendar.style(spec, value.has_date, value.has_time, zone);
    calendar.write(&pieces, value)
}

/// `Date.format_fields`, `Time.format_fields` and `DateTime.format_fields`:
/// the fields a skeleton names (`yMMMd`), as the locale lays them out.
pub fn civil_format_fields(data: &Data, locale: &str, value: &Civil, skeleton: &str) -> String {
    let calendar = Calendar::of(data, locale);
    let pieces = parse(&resolve(&calendar.numbers.records, skeleton));
    let pieces = match value.offset {
        Some(_) => pieces,
        None => without_zone(pieces),
    };
    calendar.write(&pieces, value)
}
