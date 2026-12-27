//! Dates, times of day, and moments at a fixed offset from UTC, as
//! internal/stdcalendar computes, writes and reads them.
//!
//! The calendar is the proleptic Gregorian one, and a year is an Int of any
//! size. A cycle of 400 years has a whole number of days, so a date is
//! worked out within its cycle, in i64s, and the cycle's number is the Int.

use std::fmt;

use nomi_num::Int;
use nomi_text::quote::quote;

pub const SECOND: i64 = 1_000_000_000;
pub(crate) const MINUTE: i64 = 60 * SECOND;
pub(crate) const HOUR: i64 = 60 * MINUTE;
pub(crate) const DAY: i64 = 24 * HOUR;

/// The years after which the calendar repeats, and their days.
const CYCLE: i64 = 400;
const CYCLE_DAYS: i64 = 146_097;
/// The months of a year.
const MONTHS: i64 = 12;
/// The days from March 1 of year 0 to 1970.
const EPOCH_DAYS: i64 = 719_468;
/// The furthest a clock is from UTC, in seconds.
const MAX_OFFSET: i64 = 18 * 3600;

/// A date that exists.
#[derive(Clone, Debug, PartialEq)]
pub struct Date {
    pub year: Int,
    pub month: i64,
    pub day: i64,
}

/// A time of day that exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub nanosecond: i64,
}

/// A `NaiveDateTime`.
#[derive(Clone, Debug, PartialEq)]
pub struct Naive {
    pub date: Date,
    pub time: Time,
}

/// An `OffsetDateTime`: a moment, in nanoseconds from 1970, and how far its
/// clock is from UTC, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Offset {
    pub instant: Int,
    pub seconds: i64,
}

/// Why a text or its parts are no value: std's `Error`, as its kind's number
/// and its text. The numbers are the `kind` an attempt's struct carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Invalid {
    pub kind: i64,
    pub reason: String,
}

impl Invalid {
    /// `Error.InvalidFormat`.
    pub fn format(reason: String) -> Invalid {
        Invalid { kind: 1, reason }
    }

    /// `Error.InvalidValue`.
    pub fn value(reason: String) -> Invalid {
        Invalid { kind: 2, reason }
    }
}

impl Date {
    pub fn new(year: Int, month: i64, day: i64) -> Result<Date, Invalid> {
        in_range("month", month, 1, 12)?;
        in_range("day", day, 1, 31)?;
        if day > days_in_month(&year, month) {
            let month = format!("{}-{month:02}", year_text(&year));
            return Err(Invalid::value(format!("day {day} not valid for {month}")));
        }
        Ok(Date { year, month, day })
    }

    /// The days from 1970 to this date.
    pub fn days(&self) -> Int {
        // A year that begins in March has its leap day last.
        let year = &self.year - &Int::from(i64::from(self.month <= 2));
        let (cycle, year) = floor_div(&year, CYCLE);
        let month = (self.month + 9) % 12;
        let day = (153 * month + 2) / 5 + self.day - 1;
        let day = year * 365 + year / 4 - year / 100 + day;
        &(&cycle * &CYCLE_DAYS.into()) + &(day - EPOCH_DAYS).into()
    }

    fn from_days(days: &Int) -> Date {
        let (cycle, day) = floor_div(&(days + &EPOCH_DAYS.into()), CYCLE_DAYS);
        let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let day = day - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        let year = year + i64::from(month <= 2);
        Date {
            year: &(&cycle * &CYCLE.into()) + &year.into(),
            month,
            day,
        }
    }

    /// The day of the week, from 0 for Sunday. 1970 began on a Thursday.
    pub fn day_of_week(&self) -> i64 {
        floor_div(&(&self.days() + &Int::from(4i64)), 7).1
    }

    pub fn day_of_year(&self) -> i64 {
        let first = Date {
            month: 1,
            day: 1,
            ..self.clone()
        };
        (&self.days() - &first.days()).saturated() + 1
    }

    /// The days of its month.
    pub(crate) fn days_in_month(&self) -> i64 {
        days_in_month(&self.year, self.month)
    }

    /// `months` later, on the month's last day when it has no day this late.
    pub fn plus_months(&self, months: &Int) -> Date {
        let year = &self.year * &MONTHS.into();
        let month = &year + &(self.month - 1).into();
        let (year, month) = floor_div(&(&month + months), MONTHS);
        let month = month + 1;
        let day = self.day.min(days_in_month(&year, month));
        Date { year, month, day }
    }

    pub fn plus_years(&self, years: &Int) -> Date {
        self.plus_months(&(years * &MONTHS.into()))
    }

    pub fn plus_days(&self, days: &Int) -> Date {
        Date::from_days(&(&self.days() + days))
    }
}

impl Time {
    pub fn new(hour: i64, minute: i64, second: i64, nano: i64) -> Result<Time, Invalid> {
        in_range("hour", hour, 0, 23)?;
        in_range("minute", minute, 0, 59)?;
        in_range("second", second, 0, 59)?;
        in_range("nanosecond", nano, 0, SECOND - 1)?;
        Ok(Time {
            hour,
            minute,
            second,
            nanosecond: nano,
        })
    }

    /// The nanoseconds since midnight.
    fn nanos(&self) -> i64 {
        self.hour * HOUR + self.minute * MINUTE + self.second * SECOND + self.nanosecond
    }

    fn of_day(nanos: i64) -> Time {
        Time {
            hour: nanos / HOUR,
            minute: nanos % HOUR / MINUTE,
            second: nanos % MINUTE / SECOND,
            nanosecond: nanos % SECOND,
        }
    }

    /// The time of day `nanos` later, past midnight as often as that takes.
    pub fn plus_nanos(&self, nanos: &Int) -> Time {
        Time::of_day(floor_div(&(&self.nanos().into() + nanos), DAY).1)
    }
}

impl Naive {
    /// The nanoseconds from 1970 to this reading of a clock at UTC.
    pub fn nanos(&self) -> Int {
        &(&self.date.days() * &DAY.into()) + &self.time.nanos().into()
    }

    pub fn from_nanos(nanos: &Int) -> Naive {
        let (days, rest) = floor_div(nanos, DAY);
        Naive {
            date: Date::from_days(&days),
            time: Time::of_day(rest),
        }
    }

    pub fn plus_nanos(&self, nanos: &Int) -> Naive {
        Naive::from_nanos(&(&self.nanos() + nanos))
    }

    /// The moment a clock `seconds` from UTC reads this.
    pub fn at(&self, seconds: i64) -> Offset {
        Offset {
            instant: &self.nanos() - &(seconds * SECOND).into(),
            seconds,
        }
    }
}

impl Offset {
    pub fn new(instant: Int, seconds: i64) -> Result<Offset, Invalid> {
        if seconds.unsigned_abs() > MAX_OFFSET as u64 {
            let reason = format!("offset out of range (±18h): {seconds}s");
            return Err(Invalid::value(reason));
        }
        Ok(Offset { instant, seconds })
    }

    /// What its clock reads.
    pub fn wall(&self) -> Naive {
        Naive::from_nanos(&(&self.instant + &(self.seconds * SECOND).into()))
    }
}

/// `2026-05-04`, or `+012026-05-04` for a year that is not of four digits.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (year, month, day) = (year_text(&self.year), self.month, self.day);
        write!(f, "{year}-{month:02}-{day:02}")
    }
}

/// `09:30:00`, and as many digits of a second as say it exactly.
impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)?;
        if self.nanosecond != 0 {
            let digits = format!("{:09}", self.nanosecond);
            write!(f, ".{}", digits.trim_end_matches('0'))?;
        }
        Ok(())
    }
}

impl fmt::Display for Naive {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}T{}", self.date, self.time)
    }
}

/// The offset's seconds past a whole minute are not written.
impl fmt::Display for Offset {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let sign = if self.seconds < 0 { '-' } else { '+' };
        let minutes = self.seconds.unsigned_abs() / 60;
        let (hours, minutes) = (minutes / 60, minutes % 60);
        write!(f, "{}{sign}{hours:02}:{minutes:02}", self.wall())
    }
}

/// `a / by` rounded down, and what is left, from 0 up to `by`. `by` is above
/// 0.
pub(crate) fn floor_div(a: &Int, by: i64) -> (Int, i64) {
    let Some(big) = a.as_big() else {
        let small = a.saturated();
        return (small.div_euclid(by).into(), small.rem_euclid(by));
    };
    let (mut whole, mut rest) = (big / by, Int::from(big % by).saturated());
    if rest < 0 {
        whole -= 1;
        rest += by;
    }
    (whole.into(), rest)
}

fn days_in_month(year: &Int, month: i64) -> i64 {
    match month {
        2 => {
            let (_, year) = floor_div(year, CYCLE);
            let leap = year % 4 == 0 && (year % 100 != 0 || year == 0);
            28 + i64::from(leap)
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn in_range(part: &str, n: i64, least: i64, most: i64) -> Result<(), Invalid> {
    if (least..=most).contains(&n) {
        Ok(())
    } else {
        Err(Invalid::value(format!("{part} out of range: {n}")))
    }
}

/// An ISO 8601 year: four digits from 0 to 9999, and otherwise a sign and at
/// least six.
fn year_text(year: &Int) -> String {
    match year.as_i64() {
        Some(y @ 0..=9999) => format!("{y:04}"),
        _ => {
            let sign = if year.is_negative() { '-' } else { '+' };
            format!("{sign}{:0>6}", year.abs().to_string())
        }
    }
}

// Reading.

/// Why a text is no date.
enum NoDate {
    /// Its parts are not a year of four digits, a month and a day.
    Shape,
    /// One of them is no number.
    NotNumeric,
}

/// The parts of `[+-]YYYY-MM-DD`, in no range yet.
fn split_date(s: &str) -> Result<(Int, i64, i64), NoDate> {
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    let parts: Vec<&str> = unsigned.split('-').collect();
    let [year, month, day] = parts[..] else {
        return Err(NoDate::Shape);
    };
    let digits = year.bytes().all(|b| b.is_ascii_digit());
    let (Ok(month), Ok(day), true) = (month.parse(), day.parse(), digits) else {
        return Err(NoDate::NotNumeric);
    };
    let magnitude = Int::parse(year).filter(|_| year.len() >= 4);
    let magnitude = magnitude.ok_or(NoDate::Shape)?;
    if !s.starts_with('-') {
        return Ok((magnitude, month, day));
    }
    // There is one year 0, and it has no sign.
    if magnitude.is_zero() {
        return Err(NoDate::Shape);
    }
    Ok((-&magnitude, month, day))
}

/// The parts of `HH:MM:SS[.fff]`, in no range yet. Digits past the ninth of a
/// second are dropped.
fn split_time(s: &str) -> Option<[i64; 4]> {
    let (whole, fraction) = match s.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (s, None),
    };
    let parts: Vec<&str> = whole.split(':').collect();
    let [hour, minute, second] = parts[..] else {
        return None;
    };
    let nanosecond = match fraction {
        None => 0,
        Some("") => return None,
        Some(digits) if digits.len() > 9 => digits.get(..9)?.parse().ok()?,
        Some(digits) => format!("{digits:0<9}").parse().ok()?,
    };
    Some([
        hour.parse().ok()?,
        minute.parse().ok()?,
        second.parse().ok()?,
        nanosecond,
    ])
}

pub(crate) fn quoted(what: &str, s: &str) -> Invalid {
    Invalid::format(format!("{what} {}", quote(s.as_bytes())))
}

pub fn read_date(s: &str) -> Result<Date, Invalid> {
    let (year, month, day) = split_date(s).map_err(|why| match why {
        NoDate::Shape => quoted("expected YYYY-MM-DD, got", s),
        NoDate::NotNumeric => quoted("non-numeric component in", s),
    })?;
    Date::new(year, month, day)
}

pub fn read_time(s: &str) -> Result<Time, Invalid> {
    let [hour, minute, second, nano] =
        split_time(s).ok_or_else(|| quoted("expected HH:MM:SS[.fff…], got", s))?;
    Time::new(hour, minute, second, nano)
}

pub fn read_naive(s: &str) -> Result<Naive, Invalid> {
    let Some((date, time)) = s.split_once(['T', ' ']) else {
        return Err(quoted("expected YYYY-MM-DDTHH:MM:SS[.fff], got", s));
    };
    let (year, month, day) = split_date(date).map_err(|why| match why {
        NoDate::Shape => quoted("expected YYYY-MM-DD before T, got", date),
        NoDate::NotNumeric => quoted("non-numeric date component in", s),
    })?;
    let date = Date::new(year, month, day)?;
    let [hour, minute, second, nano] =
        split_time(time).ok_or_else(|| quoted("expected HH:MM:SS[.fff…] after T, got", time))?;
    let time = Time::new(hour, minute, second, nano)?;
    Ok(Naive { date, time })
}

pub fn read_offset(s: &str) -> Result<Offset, Invalid> {
    if let Some(naive) = s.strip_suffix('Z') {
        return Ok(read_naive(naive)?.at(0));
    }
    let sign = s
        .find(['T', ' '])
        .and_then(|t| Some(t + s[t..].rfind(['+', '-'])?))
        .ok_or_else(|| quoted("expected an offset suffix (±HH:MM or Z), got", s))?;
    let (naive, suffix) = s.split_at(sign);
    let seconds =
        split_offset(suffix).ok_or_else(|| quoted("expected offset suffix ±HH:MM, got", suffix))?;
    let offset = Offset::new(Int::ZERO, seconds)?;
    Ok(read_naive(naive)?.at(offset.seconds))
}

/// The seconds of `±HH:MM` or `±HHMM`.
fn split_offset(s: &str) -> Option<i64> {
    let digits = s.get(1..)?.replacen(':', "", 1);
    let (hours, minutes) = digits.split_at_checked(2).filter(|_| digits.len() == 4)?;
    let (hours, minutes): (i64, i64) = (hours.parse().ok()?, minutes.parse().ok()?);
    if hours < 0 || !(0..60).contains(&minutes) {
        return None;
    }
    let seconds = hours * 3600 + minutes * 60;
    Some(if s.starts_with('-') {
        -seconds
    } else {
        seconds
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_number_and_its_date_are_each_others_inverse() {
        let big = Int::parse("100000000000000000000").unwrap();
        for base in [Int::ZERO, Int::from(-800_000i64), big.clone(), -&big] {
            for n in 0..1500i64 {
                let days = &base + &Int::from(n * 97);
                let date = Date::from_days(&days);
                assert_eq!(date.days(), days, "{date}");
                assert!(Date::new(date.year, date.month, date.day).is_ok());
            }
        }
        assert_eq!(Date::from_days(&Int::ZERO).to_string(), "1970-01-01");
    }

    #[test]
    fn a_text_reads_back() {
        for text in [
            "2024-02-29T23:59:59.5+05:30",
            "0000-01-01T00:00:00-18:00",
            "-000001-12-31T00:00:00.000000001+00:00",
            "+123456789012345678901-06-15T12:00:00-00:30",
        ] {
            let offset = read_offset(text);
            assert_eq!(offset.ok().map(|o| o.to_string()).as_deref(), Some(text));
        }
    }
}
