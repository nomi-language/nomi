//! std's `DateTime`: a moment and the zone its clock is read in
//! (internal/stdcalendar/calendar.go and boundary.go).

use std::fmt;

use nomi_num::Int;
use nomi_text::quote::quote;

use crate::civil::{
    floor_div, quoted, read_offset, Date, Invalid, Naive, Offset, DAY, HOUR, MINUTE, SECOND,
};
use crate::zone::Zone;

const SECONDS_PER_DAY: i64 = 24 * 3600;

/// A `DateTime`: a moment, in nanoseconds from 1970, and its zone's name.
///
/// Each constructor answers one whose zone is in the database. One made by
/// hand may name another, and then answers what Go does for it.
#[derive(Clone, Debug, PartialEq)]
pub struct DateTime<'a> {
    pub instant: Int,
    pub zone: &'a str,
}

// How a reading that the zone's clock skips, or shows twice, names a moment,
// as the numbers `zoned_in_zone_raw` takes. Any other is `Compatible`: the
// later moment in a gap, and the earlier of two.
const EARLIER: u8 = 2;
const LATER: u8 = 3;
const REJECT: u8 = 4;

fn load(zone: &str) -> Result<Zone, Invalid> {
    Zone::load(zone).ok_or_else(|| Invalid {
        kind: 3,
        reason: zone.to_owned(),
    })
}

/// The seconds a zone's clock is ahead of UTC at `second`.
fn offset_at(zone: &Zone, second: i64) -> i64 {
    zone.at(second).offset
}

/// The whole seconds of an instant, or the nearest an i64 holds.
fn seconds(instant: &Int) -> i64 {
    floor_div(instant, SECOND).0.saturated()
}

/// `calendar.zoned_in_zone_raw`: the moment the zone's clock reads `naive`.
///
/// The offsets that may hold are the zone's a day before and a day after the
/// reading, and those at the moments the two of them name. None holds in a
/// gap, and two do where the clock went back.
pub fn in_zone<'a>(naive: &Naive, name: &'a str, mode: i64) -> Result<DateTime<'a>, Invalid> {
    let zone = load(name)?;
    let at = |offset| {
        Ok(DateTime {
            instant: naive.at(offset).instant,
            zone: name,
        })
    };
    let local = seconds(&naive.nanos());
    let offset_at = |behind: i64| offset_at(&zone, local.saturating_sub(behind));
    let (before, after) = (offset_at(SECONDS_PER_DAY), offset_at(-SECONDS_PER_DAY));
    let mut valid = vec![before, after, offset_at(before), offset_at(after)];
    valid.retain(|&offset| offset_at(offset) == offset);
    // The largest offset is the earliest moment's.
    valid.sort_unstable_by(|a, b| b.cmp(a));
    valid.dedup();
    let refused = |kind, why| {
        Err(Invalid {
            kind,
            reason: format!("{naive} {why}"),
        })
    };
    // Go keeps the low 8 bits of the number.
    match (&valid[..], mode as u8) {
        ([], REJECT) => refused(4, format!("does not exist in {name} (DST gap)")),
        ([], EARLIER) => at(after),
        ([], _) => at(before),
        ([only], _) => at(*only),
        (_, REJECT) => refused(5, format!("is ambiguous in {name} (DST fold)")),
        ([.., last], LATER) => at(*last),
        ([first, ..], _) => at(*first),
    }
}

/// `calendar.zoned_from_instant_in_raw`.
pub fn from_instant_in(instant: Int, zone: &str) -> Result<DateTime<'_>, Invalid> {
    load(zone)?;
    Ok(DateTime { instant, zone })
}

/// `calendar.zoned_with_zone_raw`: the same moment in another zone.
pub fn with_zone<'a>(moment: &DateTime, zone: &'a str) -> Result<DateTime<'a>, Invalid> {
    from_instant_in(moment.instant.clone(), zone)
}

/// `calendar.zoned_parse_raw`: reads `2026-06-15T12:00:00-04:00[America/New_York]`.
/// The offset names the moment, whatever the zone's is then.
pub fn parse(text: &str) -> Result<DateTime<'_>, Invalid> {
    let split = text.split_once('[');
    let (moment, zone) = split
        .and_then(|(moment, zone)| Some((moment, zone.strip_suffix(']')?)))
        .ok_or_else(|| quoted("expected `[Zone/Name]` suffix, got", text))?;
    let instant = read_offset(moment)?.instant;
    from_instant_in(instant, zone)
}

impl<'a> DateTime<'a> {
    /// The seconds the zone's clock is ahead of UTC at the moment.
    fn offset(&self) -> Result<i64, Invalid> {
        Ok(offset_at(&load(self.zone)?, seconds(&self.instant)))
    }

    /// `DateTime.to_offset`, at offset 0 when the database has no such zone.
    pub fn to_offset(&self) -> Offset {
        Offset {
            instant: self.instant.clone(),
            seconds: self.offset().unwrap_or(0),
        }
    }

    /// `calendar.zoned_offset_nanos`.
    pub fn offset_nanos(&self) -> i64 {
        self.to_offset().seconds * SECOND
    }

    /// What the zone's clock reads: `DateTime.year` and the rest are its
    /// parts. With no such zone in the database each of them is 0, and this
    /// is `None`.
    pub fn wall(&self) -> Option<Naive> {
        self.offset().ok()?;
        Some(self.to_offset().wall())
    }

    /// Moves what the clock reads, and answers the moment it reads that. A
    /// failure is the text of a fault. Only a zone the database does not have
    /// is one, which no constructor answers.
    fn shifted(&self, shift: impl Fn(Naive) -> Naive) -> Result<DateTime<'a>, String> {
        self.offset()
            .and_then(|_| in_zone(&shift(self.to_offset().wall()), self.zone, 1))
            .map_err(|_| {
                let (quoted, zone) = (quote(self.zone.as_bytes()), self.zone);
                format!("civil shift on {quoted}: unknown zone: {zone}")
            })
    }

    /// Moves the date the clock reads, and keeps the time of day.
    fn on_date(&self, shift: impl Fn(&Date) -> Date) -> Result<DateTime<'a>, String> {
        self.shifted(|wall| Naive {
            date: shift(&wall.date),
            ..wall
        })
    }

    fn plus(&self, n: &Int, unit: i64) -> Result<DateTime<'a>, String> {
        let nanos = n * &unit.into();
        self.shifted(|wall| wall.plus_nanos(&nanos))
    }

    /// `calendar.zoned_add_years`.
    pub fn add_years(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.on_date(|date| date.plus_years(n))
    }

    /// `calendar.zoned_add_months`.
    pub fn add_months(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.on_date(|date| date.plus_months(n))
    }

    /// `calendar.zoned_add_days`.
    pub fn add_days(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, DAY)
    }

    /// `calendar.zoned_add_hours`.
    pub fn add_hours(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, HOUR)
    }

    /// `calendar.zoned_add_minutes`.
    pub fn add_minutes(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, MINUTE)
    }

    /// `calendar.zoned_add_seconds`.
    pub fn add_seconds(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, SECOND)
    }

    /// `calendar.zoned_add_milliseconds`.
    pub fn add_milliseconds(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, SECOND / 1_000)
    }

    /// `calendar.zoned_add_microseconds`.
    pub fn add_microseconds(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, SECOND / 1_000_000)
    }

    /// `calendar.zoned_add_nanoseconds`.
    pub fn add_nanoseconds(&self, n: &Int) -> Result<DateTime<'a>, String> {
        self.plus(n, 1)
    }
}

/// `DateTime.to_string`.
impl fmt::Display for DateTime<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.offset() {
            Ok(_) => write!(f, "{}[{}]", self.to_offset(), self.zone),
            Err(_) => write!(f, "unknown zone: {}", self.zone),
        }
    }
}
