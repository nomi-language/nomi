//! Reading the dates and times a locale's reader writes.
//!
//! Strict reading takes what the formatter writes, with a digit fewer where
//! the pattern pads to two, any space for a space, and ASCII digits. Lenient
//! reading also takes names in any width and case, with or without a final
//! period, and any spaces and punctuation where the pattern has text. Both
//! read a year of two digits as one from 2000.

use nomi_num::Int;
use nomi_text::codepoint::{is_punctuation, is_symbol};
use nomi_zones::civil::{Date, Invalid, Time};

use crate::calendar::{width, Calendar, ALONE, IN_FORMAT};
use crate::data::Data;
use crate::read::{alike, is_mark, is_space, items, trim, trim_white, Item};
use crate::skeleton::{is_word, Piece};

/// The numbers a text gives, before they are checked to make a value.
struct Fields {
    year: Int,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    nano: i64,
    /// The hour of a 12-hour clock, whether it is after noon, and whether the
    /// year is counted back from 1.
    hour_of_half: Option<i64>,
    afternoon: bool,
    before: bool,
}

struct Reader<'a> {
    calendar: &'a Calendar<'a>,
    items: &'a [Item<'a>],
    at: usize,
    lenient: bool,
}

/// A numeric field: what an error calls it, and how many digits it has.
struct Digits {
    what: &'static str,
    most: usize,
    width: usize,
    /// Whether another number follows with nothing between.
    exact: bool,
}

/// Whether a grapheme is punctuation or a symbol.
fn is_mark_of_text(text: &str) -> bool {
    text.starts_with(|c| is_punctuation(c) || is_symbol(c))
}

fn is_filler(item: &Item) -> bool {
    is_space(item.text) || is_mark_of_text(item.text)
}

/// Whether the two are equal but for the case of their letters.
fn same_letters(a: &str, b: &str) -> bool {
    a.chars().map(folded).eq(b.chars().map(folded))
}

/// One character for each set that differ by case alone.
fn folded(c: char) -> char {
    // The dotless i is no form of i, whatever its upper case.
    if c == 'ı' {
        return c;
    }
    let only = |mut mapped: std::char::ToUppercase| {
        let first = mapped.next()?;
        mapped.next().is_none().then_some(first)
    };
    let upper = only(c.to_uppercase()).unwrap_or(c);
    let mut lower = upper.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) => lower,
        _ => upper,
    }
}

impl<'a> Reader<'a> {
    /// An error at item `from`, naming what the reader found where it is.
    fn expected(&self, what: &str, from: usize) -> Invalid {
        let place = self
            .items
            .get(from)
            .map_or(self.items.len(), |item| item.at);
        Invalid::format(format!("expected {what} at {place}, {}", self.found()))
    }

    fn found(&self) -> String {
        match self.items.get(self.at) {
            Some(item) => format!("found `{}`", item.text),
            None => "found the end of the text".to_string(),
        }
    }

    fn skip_filler(&mut self) {
        while self.items.get(self.at).is_some_and(is_filler) {
            self.at += 1;
        }
    }

    /// Reads a pattern's text.
    fn text(&mut self, text: &str) -> Result<(), Invalid> {
        let want = items(text);
        if self.lenient {
            return self.any_text(text, &want);
        }
        for want in want {
            let found = self.items.get(self.at);
            match found {
                Some(found) if is_mark(want.text) && !is_mark(found.text) => continue,
                Some(found) if alike(found.text, want.text) => self.at += 1,
                _ => return Err(self.expected(&format!("`{}`", want.text), self.at)),
            }
        }
        Ok(())
    }

    /// Reads a pattern's text leniently: its words, with any spaces and
    /// punctuation around them.
    fn any_text(&mut self, text: &str, want: &[Item]) -> Result<(), Invalid> {
        let start = self.at;
        let mut want = want.iter();
        let mut next = want.next();
        while let (Some(due), Some(found)) = (next, self.items.get(self.at)) {
            let same = same_letters(due.text, found.text) || alike(due.text, found.text);
            if !same && !is_filler(due) && !is_filler(found) {
                return Err(self.expected(&format!("`{}`", trim_white(text)), start));
            }
            if same || is_filler(due) {
                next = want.next();
            }
            if same || !is_filler(due) {
                self.at += 1;
            }
        }
        if next.is_none() {
            self.skip_filler();
        }
        Ok(())
    }

    /// Reads a numeric field's digits, as ASCII.
    fn digits(&mut self, field: Digits) -> Result<String, Invalid> {
        let Digits { what, width, .. } = field;
        let is_year = what == YEAR;
        let (least, most) = match (field.exact, width) {
            (_, 2) if is_year && !self.lenient => (2, 2),
            (true, 2..) => (width, width),
            _ => (1, field.most.max(if width > 2 { width } else { 0 })),
        };
        let start = self.at;
        let numbers = &self.calendar.numbers;
        let digits = self.items[start..].iter().take(most);
        let digits = digits.map_while(|item| numbers.digit_of(item.text));
        let digits: String = digits.collect();
        self.at += digits.len();
        if digits.len() < least {
            return Err(self.expected(what, start));
        }
        if is_year && width == 2 && digits.len() == 3 {
            let found = self.found();
            return Err(Invalid::format(format!(
                "expected a two- or four-digit year, {found}"
            )));
        }
        Ok(digits)
    }

    fn number(&mut self, what: &'static str, width: usize, exact: bool) -> Result<i64, Invalid> {
        let most = 2;
        let digits = self.digits(Digits {
            what,
            most,
            width,
            exact,
        })?;
        Ok(digits.parse().unwrap_or(0))
    }

    /// Reads one of the names, the longest there is, and answers its place in
    /// its list. Strict reading takes the first two lists.
    fn name(&mut self, what: &str, lists: &[Vec<&str>]) -> Result<usize, Invalid> {
        let lists = &lists[..if self.lenient {
            lists.len()
        } else {
            lists.len().min(2)
        }];
        let mut best = (0, 0);
        for (place, name) in lists.iter().flat_map(|names| names.iter().enumerate()) {
            let short = name.strip_suffix('.').filter(|_| self.lenient);
            for form in [Some(*name), short].into_iter().flatten() {
                let length = self.length_of(form);
                if length > best.1 {
                    best = (place, length);
                }
            }
        }
        let (place, length) = best;
        if length == 0 {
            return Err(self.expected(what, self.at));
        }
        self.at += length;
        if self.lenient && self.items.get(self.at).is_some_and(|item| item.text == ".") {
            self.at += 1;
        }
        Ok(place)
    }

    /// How many items spell a name here, or 0.
    fn length_of(&self, name: &str) -> usize {
        let want = items(name);
        let here = &self.items[self.at..];
        let same = |(want, found): (&Item, &Item)| {
            alike(found.text, want.text) || (self.lenient && same_letters(found.text, want.text))
        };
        match want.len() <= here.len() && want.iter().zip(here).all(same) {
            true => want.len(),
            false => 0,
        }
    }

    /// The lists of names a field of this many letters may have: of its own
    /// width first, each for its own use and then the other.
    fn lists(&self, kind: &str, letter: char, letters: usize) -> Vec<Vec<&'a str>> {
        let uses = match letter {
            'L' | 'c' => [ALONE, IN_FORMAT],
            _ => [IN_FORMAT, ALONE],
        };
        let own = match letters {
            6 if kind != "days" => width(3),
            _ => width(letters),
        };
        let widths = [own, "wide", "abbreviated", "short", "narrow"].into_iter();
        widths
            .flat_map(|width| uses.map(|using| self.calendar.names(kind, using, width)))
            .filter(|names| !names.is_empty())
            .collect()
    }

    /// Reads one field into `into`.
    fn field(
        &mut self,
        (letter, count): (char, usize),
        exact: bool,
        into: &mut Fields,
    ) -> Result<(), Invalid> {
        match letter {
            'G' => {
                let widths = ["abbreviated", "wide", "narrow"];
                let lists = widths.map(|w| self.calendar.names("eras", IN_FORMAT, w));
                into.before = self.name("the era", &lists)? == 0;
            }
            'y' | 'Y' | 'u' => {
                let digits = self.digits(Digits {
                    what: YEAR,
                    most: usize::MAX,
                    width: count,
                    exact,
                })?;
                let year = Int::parse(&digits).unwrap_or(Int::ZERO);
                into.year = match digits.len() {
                    2 if count <= 2 => &year + &Int::from(2000i64),
                    _ => year,
                };
            }
            'M' | 'L' if count <= 2 => into.month = self.number("the month", count, exact)?,
            'M' | 'L' => {
                let lists = self.lists("months", letter, count);
                into.month = self.name("the month", &lists)? as i64 + 1;
            }
            'd' => into.day = self.number("the day", count, exact)?,
            'E' | 'c' | 'e' => {
                let lists = self.lists("days", letter, count);
                self.name("the day of the week", &lists)?;
            }
            'a' | 'b' | 'B' => {
                let lists = self.lists("day-periods", letter, count);
                into.afternoon = self.name("AM or PM", &lists)? == 1;
            }
            'h' | 'K' => {
                let hour = self.number("the hour", count, exact)?;
                into.hour_of_half = Some(if (letter, hour) == ('h', 12) { 0 } else { hour });
            }
            'H' | 'k' => {
                let hour = self.number("the hour", count, exact)?;
                into.hour = if (letter, hour) == ('k', 24) { 0 } else { hour };
            }
            'm' => into.minute = self.number("the minute", count, exact)?,
            's' => into.second = self.number("the second", count, exact)?,
            'S' => {
                let digits = self.digits(Digits {
                    what: "the fraction of a second",
                    most: 9,
                    width: count,
                    exact,
                })?;
                into.nano = format!("{digits:0<9}").parse().unwrap_or(0);
            }
            _ => {
                let field = letter.to_string().repeat(count);
                return Err(Invalid::format(format!(
                    "the pattern's `{field}` is not read"
                )));
            }
        }
        Ok(())
    }
}

const YEAR: &str = "the year";

/// Reads the fields of a value of kind `what` by a pattern.
fn read(
    calendar: &Calendar,
    text: &str,
    pieces: &[Piece],
    what: &str,
    lenient: bool,
) -> Result<Fields, Invalid> {
    let all = items(text);
    let mut reader = Reader {
        calendar,
        items: if lenient { trim(&all) } else { &all },
        at: 0,
        lenient,
    };
    let mut fields = Fields {
        year: Int::from(1970i64),
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        nano: 0,
        hour_of_half: None,
        afternoon: false,
        before: false,
    };
    for (i, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Text(text) => reader.text(text)?,
            Piece::Field(letter, count) => {
                let next = pieces.get(i + 1);
                let exact =
                    matches!(next, Some(Piece::Field(letter, count)) if !is_word(*letter, *count));
                reader.field((*letter, *count), exact, &mut fields)?;
            }
        }
    }
    if lenient {
        reader.skip_filler();
    }
    if let Some(item) = reader.items.get(reader.at) {
        let Item { text, at } = item;
        return Err(Invalid::format(format!(
            "unexpected `{text}` at {at} after the {what}"
        )));
    }
    if fields.before {
        fields.year = &Int::ONE - &fields.year;
    }
    if let Some(hour) = fields.hour_of_half {
        fields.hour = hour + if fields.afternoon { 12 } else { 0 };
    }
    Ok(fields)
}

/// `Date.parse_in`, by a style (`Calendar::style`).
pub fn date_parse_style(
    data: &Data,
    text: &str,
    locale: &str,
    spec: &str,
    lenient: bool,
) -> Result<Date, Invalid> {
    let calendar = Calendar::of(data, locale);
    let pieces = calendar.style(spec, true, false, false);
    let read = read(&calendar, text, &pieces, "date", lenient)?;
    let Fields {
        year, month, day, ..
    } = read;
    if !(1..=12).contains(&month) {
        return Err(Invalid::value(format!("there is no month {month}")));
    }
    let missing = Invalid::value(format!("month {month} of {year} has no day {day}"));
    Date::new(year, month, day).map_err(|_| missing)
}

/// `Time.parse_in`, by a style.
pub fn time_parse_style(
    data: &Data,
    text: &str,
    locale: &str,
    spec: &str,
    lenient: bool,
) -> Result<Time, Invalid> {
    let calendar = Calendar::of(data, locale);
    let pieces = calendar.style(spec, false, true, false);
    let read = read(&calendar, text, &pieces, "time", lenient)?;
    let parts = [
        (read.hour, "hour", 23),
        (read.minute, "minute", 59),
        (read.second, "second", 59),
    ];
    if let Some((n, unit, _)) = parts.into_iter().find(|(n, _, most)| n > most) {
        return Err(Invalid::value(format!("there is no {unit} {n}")));
    }
    Time::new(read.hour, read.minute, read.second, read.nano)
}
