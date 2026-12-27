//! std's `calendar` for everything that needs no time zone's rules: `Date`,
//! `Time`, `NaiveDateTime` and `OffsetDateTime`, and a `DateTime` moved by a
//! Duration (internal/stdcalendar).
//!
//! The calendar is the proleptic Gregorian one, and a year is an Int of any
//! size. A cycle of 400 years has a whole number of days, so a date is
//! worked out within its cycle, in i64s, and the cycle's number is the Int.

use std::fmt;

use nomi_num::Int;
use nomi_rt::Value;
use nomi_text::quote::quote;

use crate::value::{field, structure, Answer, Arg};

const SECOND: i64 = 1_000_000_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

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
#[derive(Clone)]
pub(crate) struct Date {
    pub(crate) year: Int,
    pub(crate) month: i64,
    pub(crate) day: i64,
}

/// A time of day that exists.
#[derive(Clone, Copy)]
pub(crate) struct Time {
    pub(crate) hour: i64,
    pub(crate) minute: i64,
    pub(crate) second: i64,
    pub(crate) nanosecond: i64,
}

/// A `NaiveDateTime`.
#[derive(Clone)]
pub(crate) struct Naive {
    pub(crate) date: Date,
    pub(crate) time: Time,
}

/// An `OffsetDateTime`: a moment, in nanoseconds from 1970, and how far its
/// clock is from UTC, in seconds.
pub(crate) struct Offset {
    instant: Int,
    seconds: i64,
}

/// A `DateTime`.
pub(crate) struct Zoned<'a> {
    instant: &'a Int,
    zone: &'a str,
}

/// Why a text or its parts are no value: std's `Error`, as its kind's number
/// and its text.
pub(crate) struct Invalid {
    kind: i64,
    reason: String,
}

impl Invalid {
    /// `Error.InvalidFormat`.
    pub(crate) fn format(reason: String) -> Invalid {
        Invalid { kind: 1, reason }
    }

    /// `Error.InvalidValue`.
    pub(crate) fn value(reason: String) -> Invalid {
        Invalid { kind: 2, reason }
    }
}

/// What a function that can fail answers: one of `calendar.nomi`'s structs of
/// a value, a kind and a reason. A failure's value is all zeros.
pub(crate) struct Attempt<T>(pub(crate) Result<T, Invalid>);

pub(crate) trait Civil: Answer {
    /// The struct an attempt to make one answers.
    const ATTEMPT: &'static str;

    fn zeros() -> Self;
}

impl<T: Civil> Answer for Attempt<T> {
    fn answer(self) -> Value {
        let (value, kind, reason) = match self.0 {
            Ok(value) => (value, 0, String::new()),
            Err(invalid) => (T::zeros(), invalid.kind, invalid.reason),
        };
        let fields = [
            ("value", value.answer()),
            ("kind", kind.answer()),
            ("reason", reason.answer()),
        ];
        structure(T::ATTEMPT, fields)
    }
}

const DATE: &str = "calendar.Date";
const TIME: &str = "calendar.Time";
const NAIVE: &str = "calendar.NaiveDateTime";
const OFFSET: &str = "calendar.OffsetDateTime";
const ZONED: &str = "calendar.DateTime";

/// A record is read by its fields' names, and one that holds no date or time
/// of day is refused, so that nothing here overflows.
fn read_date(value: &Value, name: &str) -> Option<Date> {
    let year: &Int = field(value, name, "year")?;
    let (month, day) = (field(value, name, "month")?, field(value, name, "day")?);
    Date::new(year.clone(), month, day).ok()
}

fn read_time(value: &Value, name: &str) -> Option<Time> {
    let part = |of| field(value, name, of);
    Time::new(
        part("hour")?,
        part("minute")?,
        part("second")?,
        part("nanosecond")?,
    )
    .ok()
}

impl<'a> Arg<'a> for Date {
    fn read(value: &'a Value) -> Option<Date> {
        read_date(value, DATE)
    }
}

impl<'a> Arg<'a> for Time {
    fn read(value: &'a Value) -> Option<Time> {
        read_time(value, TIME)
    }
}

impl<'a> Arg<'a> for Naive {
    fn read(value: &'a Value) -> Option<Naive> {
        Some(Naive {
            date: read_date(value, NAIVE)?,
            time: read_time(value, NAIVE)?,
        })
    }
}

impl<'a> Arg<'a> for Offset {
    fn read(value: &'a Value) -> Option<Offset> {
        let instant: &Int = field(value, OFFSET, "instant_nanos")?;
        let seconds = field(value, OFFSET, "offset_seconds")?;
        Offset::new(instant.clone(), seconds).ok()
    }
}

impl<'a> Arg<'a> for Zoned<'a> {
    fn read(value: &'a Value) -> Option<Zoned<'a>> {
        Some(Zoned {
            instant: field(value, ZONED, "instant_nanos")?,
            zone: field(value, ZONED, "zone")?,
        })
    }
}

impl Answer for Date {
    fn answer(self) -> Value {
        let fields = [
            ("year", self.year.answer()),
            ("month", self.month.answer()),
            ("day", self.day.answer()),
        ];
        structure(DATE, fields)
    }
}

impl Answer for Time {
    fn answer(self) -> Value {
        let fields = [
            ("hour", self.hour.answer()),
            ("minute", self.minute.answer()),
            ("second", self.second.answer()),
            ("nanosecond", self.nanosecond.answer()),
        ];
        structure(TIME, fields)
    }
}

impl Answer for Naive {
    fn answer(self) -> Value {
        let fields = [
            ("year", self.date.year.answer()),
            ("month", self.date.month.answer()),
            ("day", self.date.day.answer()),
            ("hour", self.time.hour.answer()),
            ("minute", self.time.minute.answer()),
            ("second", self.time.second.answer()),
            ("nanosecond", self.time.nanosecond.answer()),
        ];
        structure(NAIVE, fields)
    }
}

impl Answer for Offset {
    fn answer(self) -> Value {
        let fields = [
            ("instant_nanos", self.instant.answer()),
            ("offset_seconds", self.seconds.answer()),
        ];
        structure(OFFSET, fields)
    }
}

impl Civil for Date {
    const ATTEMPT: &'static str = "calendar.DateAttempt";

    fn zeros() -> Date {
        let (year, month, day) = (Int::ZERO, 0, 0);
        Date { year, month, day }
    }
}

impl Civil for Time {
    const ATTEMPT: &'static str = "calendar.TimeAttempt";

    fn zeros() -> Time {
        Time::of_day(0)
    }
}

impl Civil for Naive {
    const ATTEMPT: &'static str = "calendar.NaiveAttempt";

    fn zeros() -> Naive {
        Naive {
            date: Date::zeros(),
            time: Time::zeros(),
        }
    }
}

impl Civil for Offset {
    const ATTEMPT: &'static str = "calendar.OffsetAttempt";

    fn zeros() -> Offset {
        let (instant, seconds) = (Int::ZERO, 0);
        Offset { instant, seconds }
    }
}

impl Date {
    pub(crate) fn new(year: Int, month: i64, day: i64) -> Result<Date, Invalid> {
        in_range("month", month, 1, 12)?;
        in_range("day", day, 1, 31)?;
        if day > days_in_month(&year, month) {
            let month = format!("{}-{month:02}", year_text(&year));
            return Err(Invalid::value(format!("day {day} not valid for {month}")));
        }
        Ok(Date { year, month, day })
    }

    /// The days from 1970 to this date.
    fn days(&self) -> Int {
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
    pub(crate) fn day_of_week(&self) -> i64 {
        floor_div(&(&self.days() + &Int::from(4i64)), 7).1
    }

    pub(crate) fn day_of_year(&self) -> i64 {
        let first = Date {
            month: 1,
            day: 1,
            ..self.clone()
        };
        (&self.days() - &first.days()).saturated() + 1
    }

    /// `months` later, on the month's last day when it has no day this late.
    fn plus_months(&self, months: &Int) -> Date {
        let year = &self.year * &MONTHS.into();
        let month = &year + &(self.month - 1).into();
        let (year, month) = floor_div(&(&month + months), MONTHS);
        let month = month + 1;
        let day = self.day.min(days_in_month(&year, month));
        Date { year, month, day }
    }

    fn plus_years(&self, years: &Int) -> Date {
        self.plus_months(&(years * &MONTHS.into()))
    }

    fn plus_days(&self, days: &Int) -> Date {
        Date::from_days(&(&self.days() + days))
    }
}

impl Time {
    pub(crate) fn new(hour: i64, minute: i64, second: i64, nano: i64) -> Result<Time, Invalid> {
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
}

impl Naive {
    /// The nanoseconds from 1970 to this reading of a clock at UTC.
    pub(crate) fn nanos(&self) -> Int {
        &(&self.date.days() * &DAY.into()) + &self.time.nanos().into()
    }

    pub(crate) fn plus_seconds(&self, seconds: i64) -> Naive {
        Naive::from_nanos(&(&self.nanos() + &(seconds * SECOND).into()))
    }

    pub(crate) fn from_nanos(nanos: &Int) -> Naive {
        let (days, rest) = floor_div(nanos, DAY);
        Naive {
            date: Date::from_days(&days),
            time: Time::of_day(rest),
        }
    }

    /// The moment a clock `seconds` from UTC reads this.
    pub(crate) fn at(&self, seconds: i64) -> Offset {
        Offset {
            instant: &self.nanos() - &(seconds * SECOND).into(),
            seconds,
        }
    }
}

impl Offset {
    fn new(instant: Int, seconds: i64) -> Result<Offset, Invalid> {
        if seconds.unsigned_abs() > MAX_OFFSET as u64 {
            let reason = format!("offset out of range (±18h): {seconds}s");
            return Err(Invalid::value(reason));
        }
        Ok(Offset { instant, seconds })
    }

    /// What its clock reads.
    pub(crate) fn wall(&self) -> Naive {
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
fn floor_div(a: &Int, by: i64) -> (Int, i64) {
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

/// A part of a date or a time that a program gives as an Int.
fn small(part: &str, n: &Int) -> Result<i64, Invalid> {
    n.as_i64()
        .ok_or_else(|| Invalid::value(format!("{part} out of range: {n}")))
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

fn quoted(what: &str, s: &str) -> Invalid {
    Invalid::format(format!("{what} {}", quote(s.as_bytes())))
}

pub(crate) fn parse_date(s: &str) -> Attempt<Date> {
    Attempt(match split_date(s) {
        Ok((year, month, day)) => Date::new(year, month, day),
        Err(NoDate::Shape) => Err(quoted("expected YYYY-MM-DD, got", s)),
        Err(NoDate::NotNumeric) => Err(quoted("non-numeric component in", s)),
    })
}

pub(crate) fn parse_time(s: &str) -> Attempt<Time> {
    Attempt(match split_time(s) {
        Some([hour, minute, second, nano]) => Time::new(hour, minute, second, nano),
        None => Err(quoted("expected HH:MM:SS[.fff…], got", s)),
    })
}

pub(crate) fn parse_naive(s: &str) -> Attempt<Naive> {
    Attempt(read_naive(s))
}

fn read_naive(s: &str) -> Result<Naive, Invalid> {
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

pub(crate) fn parse_offset(s: &str) -> Attempt<Offset> {
    Attempt(read_offset(s))
}

fn read_offset(s: &str) -> Result<Offset, Invalid> {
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

// The host functions.

pub(crate) fn new_date(year: &Int, month: &Int, day: &Int) -> Attempt<Date> {
    let make = || Date::new(year.clone(), small("month", month)?, small("day", day)?);
    Attempt(make())
}

pub(crate) fn new_naive(parts: [&Int; 7]) -> Attempt<Naive> {
    let [year, month, day, hour, minute, second, nano] = parts;
    let make = || {
        let (month, day) = (small("month", month)?, small("day", day)?);
        let (hour, minute) = (small("hour", hour)?, small("minute", minute)?);
        let (second, nano) = (small("second", second)?, small("nanosecond", nano)?);
        Ok(Naive {
            date: Date::new(year.clone(), month, day)?,
            time: Time::new(hour, minute, second, nano)?,
        })
    };
    Attempt(make())
}

pub(crate) fn days_between(earlier: Date, later: Date) -> Int {
    &later.days() - &earlier.days()
}

pub(crate) fn date_add_years(date: Date, n: &Int) -> Date {
    date.plus_years(n)
}

pub(crate) fn date_add_months(date: Date, n: &Int) -> Date {
    date.plus_months(n)
}

pub(crate) fn date_add_days(date: Date, n: &Int) -> Date {
    date.plus_days(n)
}

/// The time of day `nanos` later, past midnight as often as that takes.
pub(crate) fn time_add_nanos(time: Time, nanos: &Int) -> Time {
    let (_, rest) = floor_div(&(&time.nanos().into() + nanos), DAY);
    Time::of_day(rest)
}

pub(crate) fn naive_between(earlier: Naive, later: Naive) -> Int {
    &later.nanos() - &earlier.nanos()
}

pub(crate) fn naive_add_years(naive: Naive, n: &Int) -> Naive {
    let date = naive.date.plus_years(n);
    Naive { date, ..naive }
}

pub(crate) fn naive_add_months(naive: Naive, n: &Int) -> Naive {
    let date = naive.date.plus_months(n);
    Naive { date, ..naive }
}

pub(crate) fn naive_add_days(naive: Naive, n: &Int) -> Naive {
    let date = naive.date.plus_days(n);
    Naive { date, ..naive }
}

pub(crate) fn naive_add_nanos(naive: Naive, nanos: &Int) -> Naive {
    Naive::from_nanos(&(&naive.nanos() + nanos))
}

/// The moment a clock `offset` nanoseconds from UTC reads `naive`.
pub(crate) fn with_offset(naive: Naive, offset: &Int) -> Attempt<Offset> {
    let offset = offset.saturated();
    if offset % SECOND != 0 {
        let reason = "offset must be a whole number of seconds (got sub-second nanos)";
        return Attempt(Err(Invalid::value(reason.into())));
    }
    let offset = Offset::new(Int::ZERO, offset / SECOND);
    Attempt(offset.map(|offset| naive.at(offset.seconds)))
}

/// A moment at an offset std has checked.
pub(crate) fn from_instant(instant: &Int, offset: &Int) -> Offset {
    Offset {
        instant: instant.clone(),
        seconds: offset.saturated() / SECOND,
    }
}

pub(crate) fn offset_add_nanos(offset: Offset, nanos: &Int) -> Offset {
    Offset {
        instant: &offset.instant + nanos,
        ..offset
    }
}

pub(crate) fn offset_add_months(offset: Offset, n: &Int) -> Offset {
    naive_add_months(offset.wall(), n).at(offset.seconds)
}

pub(crate) fn offset_add_years(offset: Offset, n: &Int) -> Offset {
    naive_add_years(offset.wall(), n).at(offset.seconds)
}

/// A moment moved by a Duration, which its zone has no part in.
pub(crate) fn zoned_add_nanos(moment: Zoned, nanos: &Int) -> Value {
    let fields = [
        ("instant_nanos", (moment.instant + nanos).answer()),
        ("zone", moment.zone.answer()),
    ];
    structure(ZONED, fields)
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
            let offset = parse_offset(text).0;
            assert_eq!(offset.ok().map(|o| o.to_string()).as_deref(), Some(text));
        }
    }
}
