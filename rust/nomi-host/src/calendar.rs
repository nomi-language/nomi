//! std's `calendar` between its records and `nomi-zones`, which has the dates,
//! the times and the zones: each function takes and answers what the Go one
//! its name is bound to does (internal/stdcalendar/boundary.go).

use nomi_num::Int;
use nomi_rt::{Fault, Halt, Value};
use nomi_zones::civil::{self, Date, Invalid, Naive, Offset, Time, SECOND};
use nomi_zones::DateTime;

use crate::value::{field, structure, Answer, Arg};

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

impl<'a> Arg<'a> for DateTime<'a> {
    fn read(value: &'a Value) -> Option<DateTime<'a>> {
        let instant: &Int = field(value, ZONED, "instant_nanos")?;
        Some(DateTime {
            instant: instant.clone(),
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

impl Answer for DateTime<'_> {
    fn answer(self) -> Value {
        let fields = [
            ("instant_nanos", self.instant.answer()),
            ("zone", self.zone.answer()),
        ];
        structure(ZONED, fields)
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
        let (hour, minute, second, nanosecond) = (0, 0, 0, 0);
        Time {
            hour,
            minute,
            second,
            nanosecond,
        }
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

impl Civil for DateTime<'_> {
    const ATTEMPT: &'static str = "calendar.ZonedAttempt";

    fn zeros() -> Self {
        let (instant, zone) = (Int::ZERO, "");
        DateTime { instant, zone }
    }
}

/// A part of a date or a time that a program gives as an Int.
fn small(part: &str, n: &Int) -> Result<i64, Invalid> {
    n.as_i64()
        .ok_or_else(|| Invalid::value(format!("{part} out of range: {n}")))
}

// The host functions.

pub(crate) fn parse_date(s: &str) -> Attempt<Date> {
    Attempt(civil::read_date(s))
}

pub(crate) fn parse_time(s: &str) -> Attempt<Time> {
    Attempt(civil::read_time(s))
}

pub(crate) fn parse_naive(s: &str) -> Attempt<Naive> {
    Attempt(civil::read_naive(s))
}

pub(crate) fn parse_offset(s: &str) -> Attempt<Offset> {
    Attempt(civil::read_offset(s))
}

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
    time.plus_nanos(nanos)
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
    naive.plus_nanos(nanos)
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
pub(crate) fn zoned_add_nanos<'a>(moment: DateTime<'a>, nanos: &Int) -> DateTime<'a> {
    DateTime {
        instant: &moment.instant + nanos,
        ..moment
    }
}

pub(crate) fn zoned_in_zone(naive: Naive, zone: &str, mode: i64) -> Attempt<DateTime<'_>> {
    Attempt(nomi_zones::in_zone(&naive, zone, mode))
}

pub(crate) fn zoned_from_instant<'a>(instant: &Int, zone: &'a str) -> Attempt<DateTime<'a>> {
    Attempt(nomi_zones::from_instant_in(instant.clone(), zone))
}

pub(crate) fn zoned_with_zone<'a>(moment: DateTime, zone: &'a str) -> Attempt<DateTime<'a>> {
    Attempt(nomi_zones::with_zone(&moment, zone))
}

pub(crate) fn zoned_parse(s: &str) -> Attempt<DateTime<'_>> {
    Attempt(nomi_zones::parse(s))
}

/// A part of what the zone's clock reads, or 0 when the database has no such
/// zone.
pub(crate) fn zoned_part<N: Into<Int>>(moment: DateTime, part: fn(Naive) -> N) -> Int {
    moment.wall().map_or(Int::ZERO, |wall| part(wall).into())
}

/// Moves a moment by `n` of a unit, by its zone's clock. A zone the database
/// does not have is a fault.
pub(crate) fn zoned_move<'a>(
    moment: DateTime<'a>,
    n: &Int,
    by: fn(&DateTime<'a>, &Int) -> Result<DateTime<'a>, String>,
) -> Result<DateTime<'a>, Halt> {
    by(&moment, n).map_err(|why| Halt::Fault(Fault::new(why)))
}
