//! A moment read by one of the layouts of Go's `time` package that `http` and
//! `toml` read, with Go's error text (time/format.go).

use nomi_num::Int;
use nomi_zones::civil::{Date, Naive, Time, SECOND};

/// What HTTP writes a date as, and the two older forms it reads.
pub(crate) const HTTP: &str = "Mon, 02 Jan 2006 15:04:05 GMT";
pub(crate) const RFC_850: &str = "Monday, 02-Jan-06 15:04:05 MST";
pub(crate) const ANSI_C: &str = "Mon Jan _2 15:04:05 2006";
/// The two forms Go reads a cookie's date in.
pub(crate) const RFC_1123: &str = "Mon, 02 Jan 2006 15:04:05 MST";
pub(crate) const COOKIE: &str = "Mon, 02-Jan-2006 15:04:05 MST";

pub(crate) const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub(crate) const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const LONG_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// What a layout spells by an example of it.
#[derive(Clone, Copy, PartialEq)]
enum Element {
    LongDay,
    ShortDay,
    Month,
    MonthNumber,
    Year,
    ShortYear,
    /// A day of two digits, or of one after a space.
    Day {
        padded: bool,
    },
    Hour,
    Minute,
    Second,
    Fraction,
    Offset,
    ZoneName,
}

/// A longer example comes before one it begins with.
const ELEMENTS: [(&str, Element); 14] = [
    ("Monday", Element::LongDay),
    ("Mon", Element::ShortDay),
    ("MST", Element::ZoneName),
    ("Jan", Element::Month),
    ("2006", Element::Year),
    ("_2", Element::Day { padded: false }),
    ("01", Element::MonthNumber),
    ("02", Element::Day { padded: true }),
    ("04", Element::Minute),
    ("05", Element::Second),
    ("06", Element::ShortYear),
    ("15", Element::Hour),
    (".999999999", Element::Fraction),
    ("Z07:00", Element::Offset),
];

/// A clock's reading, and how far the clock is from UTC in seconds when the
/// layout has an offset.
pub(crate) struct Read {
    pub(crate) naive: Naive,
    pub(crate) offset: Option<i64>,
}

/// Reads `text` by the first layout that fits it, as a clock in GMT whatever
/// zone it names, or says why the last does not.
pub(crate) fn read_any(layouts: &[&str], text: &str) -> Result<Naive, String> {
    let mut why = String::new();
    for layout in layouts {
        match read(layout, text) {
            Ok(read) => return Ok(read.naive),
            Err(wrong) => why = wrong,
        }
    }
    Err(why)
}

/// The moment so many nanoseconds from the start of 1970, or the nearest one
/// Go's clock reaches, 2^62 seconds from there (`rt.InstantTimeOf`).
pub(crate) fn instant(nanos: &Int) -> Naive {
    let furthest = &Int::from(1i64 << 62) * &Int::from(1_000_000_000i64);
    let past = nanos.abs() > furthest;
    match (past, nanos.is_negative()) {
        (false, _) => Naive::from_nanos(nanos),
        (true, false) => Naive::from_nanos(&furthest),
        (true, true) => Naive::from_nanos(&-&furthest),
    }
}

/// Whether a moment is the start of year 1, which is Go's for no time.
pub(crate) fn is_zero(at: &Naive) -> bool {
    at.nanos() == &Int::from(-62_135_596_800i64) * &Int::from(1_000_000_000i64)
}

enum Bad {
    /// The text there is no such element.
    Element,
    /// It is, and is out of this range.
    Range(&'static str),
}

/// What a text has said so far.
#[derive(Default)]
struct Parts {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    nanosecond: i64,
    offset: Option<i64>,
    /// The hours after `GMT` in a zone's name, which Go adds to the clock.
    ahead: i64,
}

/// Reads `text` by `layout`, or says why it cannot, as Go's `time.Parse` does.
pub(crate) fn read(layout: &str, text: &str) -> Result<Read, String> {
    let mut parts = Parts {
        month: 1,
        day: 1,
        ..Parts::default()
    };
    let mut rest = text.as_bytes();
    let mut left = layout;
    let cannot = |value: &[u8], element: &str| {
        let (text, layout) = (quote(text.as_bytes()), quote(layout.as_bytes()));
        let (value, element) = (quote(value), quote(element.as_bytes()));
        format!("parsing time {text} as {layout}: cannot parse {value} as {element}")
    };
    let out_of_range = |what: &str| {
        let text = quote(text.as_bytes());
        format!("parsing time {text}: {what} out of range")
    };
    loop {
        let (prefix, element) = next_element(left);
        rest = skip(rest, prefix).map_err(|at| cannot(at, prefix))?;
        let Some((example, element)) = element else {
            break;
        };
        left = &left[prefix.len() + example.len()..];
        rest = match parts.read(element, rest, left) {
            Ok(rest) => rest,
            Err(Bad::Element) => return Err(cannot(rest, example)),
            Err(Bad::Range(what)) => return Err(out_of_range(what)),
        };
    }
    if !rest.is_empty() {
        let (text, extra) = (quote(text.as_bytes()), quote(rest));
        return Err(format!("parsing time {text}: extra text: {extra}"));
    }
    let date = Date::new(Int::from(parts.year), parts.month, parts.day);
    let time = Time::new(parts.hour, parts.minute, parts.second, parts.nanosecond);
    let (Ok(date), Ok(time)) = (date, time) else {
        return Err(out_of_range("day"));
    };
    let naive = Naive { date, time }.plus_nanos(&(parts.ahead * 3600 * SECOND).into());
    let offset = parts.offset;
    Ok(Read { naive, offset })
}

/// What a layout has before its first element, and the element.
fn next_element(layout: &str) -> (&str, Option<(&'static str, Element)>) {
    for (at, _) in layout.char_indices() {
        let found = ELEMENTS.iter().find(|row| layout[at..].starts_with(row.0));
        if found.is_some() {
            return (&layout[..at], found.copied());
        }
    }
    (layout, None)
}

/// `text` after `prefix`, or from where they differ. A space is any number of
/// them.
fn skip<'a>(mut text: &'a [u8], prefix: &str) -> Result<&'a [u8], &'a [u8]> {
    let mut previous = 0;
    for b in prefix.bytes() {
        if b == b' ' {
            if previous != b' ' {
                if text.first().is_some_and(|&b| b != b' ') {
                    return Err(text);
                }
                text = text.trim_ascii_start_of(b' ');
            }
        } else {
            text = text.strip_prefix(&[b]).ok_or(text)?;
        }
        previous = b;
    }
    Ok(text)
}

trait TrimStart {
    fn trim_ascii_start_of(&self, b: u8) -> &Self;
}

impl TrimStart for [u8] {
    fn trim_ascii_start_of(&self, b: u8) -> &[u8] {
        let at = self.iter().position(|&other| other != b);
        &self[at.unwrap_or(self.len())..]
    }
}

impl Parts {
    /// Reads one element from the front of `text` and answers the rest.
    /// `after` is the layout after it.
    fn read<'a>(&mut self, element: Element, text: &'a [u8], after: &str) -> Result<&'a [u8], Bad> {
        match element {
            Element::LongDay => name(&LONG_DAYS, text).map(|(_, rest)| rest),
            Element::ShortDay => name(&DAYS, text).map(|(_, rest)| rest),
            Element::Month => {
                let (at, rest) = name(&MONTHS, text)?;
                self.month = at as i64 + 1;
                Ok(rest)
            }
            Element::MonthNumber => {
                let (month, rest) = number(text, true)?;
                self.month = within(month, 1, 12, "month")?;
                Ok(rest)
            }
            Element::Year => {
                let (digits, rest) = text.split_at_checked(4).ok_or(Bad::Element)?;
                if !digits[0].is_ascii_digit() {
                    return Err(Bad::Element);
                }
                self.year = atoi(digits).ok_or(Bad::Element)?;
                Ok(rest)
            }
            Element::ShortYear => {
                let (digits, rest) = text.split_at_checked(2).ok_or(Bad::Element)?;
                let year = atoi(digits).ok_or(Bad::Element)?;
                self.year = year + if year >= 69 { 1900 } else { 2000 };
                Ok(rest)
            }
            Element::Day { padded } => {
                let text = match text.strip_prefix(b" ") {
                    Some(rest) if !padded => rest,
                    _ => text,
                };
                let (day, rest) = number(text, padded)?;
                self.day = day;
                Ok(rest)
            }
            Element::Hour => {
                let (hour, rest) = number(text, false)?;
                self.hour = within(hour, 0, 23, "hour")?;
                Ok(rest)
            }
            Element::Minute => {
                let (minute, rest) = number(text, true)?;
                self.minute = within(minute, 0, 59, "minute")?;
                Ok(rest)
            }
            Element::Second => {
                let (second, rest) = number(text, true)?;
                self.second = within(second, 0, 59, "second")?;
                // A fraction may follow though the layout has none.
                match next_element(after) {
                    (_, Some((_, Element::Fraction))) => Ok(rest),
                    _ => Ok(self.read_fraction(rest)),
                }
            }
            Element::Fraction => Ok(self.read_fraction(text)),
            Element::Offset => self.read_offset(text),
            Element::ZoneName => {
                let length = zone_name(text).ok_or(Bad::Element)?;
                let (zone, rest) = text.split_at(length);
                let hours = zone.strip_prefix(b"GMT").and_then(atoi);
                self.ahead = hours.unwrap_or(0);
                Ok(rest)
            }
        }
    }

    /// Reads a point or a comma and the digits after it, when they are there.
    /// Those past the ninth say nothing.
    fn read_fraction<'a>(&mut self, text: &'a [u8]) -> &'a [u8] {
        let [b'.' | b',', digits @ ..] = text else {
            return text;
        };
        let count = digits.iter().take_while(|b| b.is_ascii_digit()).count();
        if count == 0 {
            return text;
        }
        let digit = |at: usize| {
            digits
                .get(at)
                .filter(|_| at < count)
                .map_or(0, |b| b - b'0')
        };
        self.nanosecond = (0..9).fold(0, |nanos, at| nanos * 10 + i64::from(digit(at)));
        &digits[count..]
    }

    fn read_offset<'a>(&mut self, text: &'a [u8]) -> Result<&'a [u8], Bad> {
        if let Some(rest) = text.strip_prefix(b"Z") {
            self.offset = Some(0);
            return Ok(rest);
        }
        let (&[sign, h1, h0, b':', m1, m0], rest) = text.split_first_chunk().ok_or(Bad::Element)?
        else {
            return Err(Bad::Element);
        };
        let part = |digits: [u8; 2]| Ok(number(&digits, true)?.0);
        let hours = part([h1, h0]);
        let minutes = match hours {
            Ok(_) => part([m1, m0]),
            Err(_) => Ok(0),
        };
        // A part out of range is told of before one that is no number, as Go
        // does it.
        let most = |n: &Result<i64, Bad>| n.as_ref().map_or(0, |&n| n);
        if most(&minutes) > 60 {
            return Err(Bad::Range("time zone offset minute"));
        }
        if most(&hours) > 24 {
            return Err(Bad::Range("time zone offset hour"));
        }
        let seconds = (hours? * 60 + minutes?) * 60;
        self.offset = Some(match sign {
            b'+' => seconds,
            b'-' => -seconds,
            _ => return Err(Bad::Element),
        });
        Ok(rest)
    }
}

fn within(n: i64, least: i64, most: i64, what: &'static str) -> Result<i64, Bad> {
    if (least..=most).contains(&n) {
        Ok(n)
    } else {
        Err(Bad::Range(what))
    }
}

/// Which of `names` begins `text`, in either case.
fn name<'a>(names: &[&str], text: &'a [u8]) -> Result<(usize, &'a [u8]), Bad> {
    let begins = |name: &&str| {
        let start = text.get(..name.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(name.as_bytes()))
    };
    let at = names.iter().position(begins).ok_or(Bad::Element)?;
    Ok((at, &text[names[at].len()..]))
}

/// A number of two digits, or of one when it is not `padded`.
fn number(text: &[u8], padded: bool) -> Result<(i64, &[u8]), Bad> {
    let digit = |b: &u8| i64::from(b - b'0');
    match text {
        [a, b, rest @ ..] if a.is_ascii_digit() && b.is_ascii_digit() => {
            Ok((digit(a) * 10 + digit(b), rest))
        }
        [a, rest @ ..] if a.is_ascii_digit() && !padded => Ok((digit(a), rest)),
        _ => Err(Bad::Element),
    }
}

/// Digits with a sign or without.
fn atoi(text: &[u8]) -> Option<i64> {
    let (sign, digits) = match text {
        [b'-', digits @ ..] => (-1, digits),
        [b'+', digits @ ..] | digits => (1, digits),
    };
    let digits = digits
        .iter()
        .map(|b| b.is_ascii_digit().then(|| i64::from(b - b'0')));
    let n = digits.collect::<Option<Vec<i64>>>()?;
    Some(sign * n.into_iter().fold(0, |n, digit| n * 10 + digit))
}

/// How much of the front of `text` names a time zone.
fn zone_name(text: &[u8]) -> Option<usize> {
    if text.len() < 3 {
        return None;
    }
    if text.starts_with(b"ChST") || text.starts_with(b"MeST") {
        return Some(4);
    }
    if let Some(rest) = text.strip_prefix(b"GMT") {
        return Some(3 + signed_hours(rest));
    }
    if matches!(text[0], b'+' | b'-') {
        return Some(signed_hours(text)).filter(|&length| length > 0);
    }
    let capitals = text.iter().take(6).take_while(|b| b.is_ascii_uppercase());
    match capitals.count() {
        5 if text[4] == b'T' => Some(5),
        4 if text[3] == b'T' || text.starts_with(b"WITA") => Some(4),
        3 => Some(3),
        _ => None,
    }
}

/// How long a sign and up to 23 hours are, or 0 when they are not there.
fn signed_hours(text: &[u8]) -> usize {
    let [b'+' | b'-', digits @ ..] = text else {
        return 0;
    };
    let count = digits.iter().take_while(|b| b.is_ascii_digit()).count();
    let hours = digits[..count]
        .iter()
        .fold(0, |n: u64, b| (n * 10 + u64::from(b - b'0')).min(100));
    if count == 0 || hours > 23 {
        return 0;
    }
    1 + count
}

/// Go's `time` quotes its own way: what is not printable ASCII is `\x` and
/// two digits for each octet.
fn quote(text: &[u8]) -> String {
    let mut out = String::from("\"");
    for &b in text {
        match b {
            b'"' | b'\\' => out.extend(['\\', char::from(b)]),
            b' '..=0x7f => out.push(char::from(b)),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push('"');
    out
}
