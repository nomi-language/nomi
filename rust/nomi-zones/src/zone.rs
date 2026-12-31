//! A time zone's rules: the database, and what a zone's clock is at a moment,
//! as Go's `time` package answers them (time/zoneinfo.go,
//! time/zoneinfo_read.go).

use crate::civil::{Date, Naive};
use nomi_num::Int;

/// The database, written by `TestZoneTables`
/// (internal/stdlibadapters/zoneexport_test.go).
///
/// It is the release's name in 8 octets, filled up with zeros, then how many
/// names there are, then a row for each name in order: where the name begins,
/// its length, where its rules begin, and their length. The names follow, and
/// then the rules, which the names of one zone share. Each number is 4 octets,
/// big-endian. A zone's rules are the 64-bit part of its TZif file (RFC 8536),
/// from the counts of its header.
static ZONES: &[u8] = include_bytes!("zones.bin");

/// The octets before the index: the release, and how many names there are.
const HEADER: usize = 12;
/// The octets of a name's row: where the name and its rules are, and how
/// long each is.
const ROW: usize = 16;

const DAY: i64 = 24 * 3600;

/// The release of the IANA database, such as `2026c`.
pub fn release() -> &'static str {
    let text = ZONES.get(..8).unwrap_or_default();
    std::str::from_utf8(text)
        .unwrap_or_default()
        .trim_end_matches('\0')
}

/// Every name the database has, links among them, in order.
pub fn names() -> impl Iterator<Item = &'static str> {
    (0..count()).filter_map(|row| Some(entry(row)?.0))
}

fn count() -> usize {
    be32(ZONES, 8).map_or(0, |n| n as usize)
}

fn entry(row: usize) -> Option<(&'static str, &'static [u8])> {
    let part = |at: usize| {
        let start = be32(ZONES, HEADER + row * ROW + at)? as usize;
        let length = be32(ZONES, HEADER + row * ROW + at + 4)? as usize;
        ZONES.get(start..start.checked_add(length)?)
    };
    Some((std::str::from_utf8(part(0)?).ok()?, part(8)?))
}

/// What a zone's clock is at a moment.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Local<'a> {
    /// `EST`, or `-03` where the zone's clocks have no name.
    pub abbreviation: &'a str,
    /// The seconds the clock is ahead of UTC.
    pub offset: i64,
    /// Whether the database calls this daylight saving time.
    pub dst: bool,
}

const UTC: Local<'static> = Local {
    abbreviation: "UTC",
    offset: 0,
    dst: false,
};

/// A zone of the database.
#[derive(Clone, Copy)]
pub struct Zone {
    /// When its clock changes, in seconds from 1970: 8 octets for each.
    times: &'static [u8],
    /// Which of `kinds` begins at each time.
    indices: &'static [u8],
    /// What its clock can be, `KIND` octets for each: the offset, whether it
    /// is daylight saving time, and where its abbreviation begins.
    kinds: &'static [u8],
    abbreviations: &'static [u8],
    /// The rule after the last time, as POSIX's `TZ` writes one, or nothing.
    footer: &'static str,
}

const KIND: usize = 6;

impl Zone {
    /// The zone of this name, which is of the letters' case the database has.
    /// Go reads the empty name as UTC and `Local` as the machine's zone. To
    /// Nomi neither is a zone (`LoadZone`, internal/stdcalendar/calendar.go).
    pub fn load(name: &str) -> Option<Zone> {
        if name == "UTC" {
            // Go has this one apart from the database.
            return Some(Zone {
                times: &[],
                indices: &[],
                kinds: &[],
                abbreviations: &[],
                footer: "",
            });
        }
        let (mut low, mut high) = (0, count());
        while low < high {
            let middle = (low + high) / 2;
            let (found, rules) = entry(middle)?;
            match found.cmp(name) {
                std::cmp::Ordering::Equal => return Zone::read(rules),
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
            }
        }
        None
    }

    /// Reads the 64-bit part of a TZif file (RFC 8536), from the six counts
    /// of its header.
    fn read(rules: &'static [u8]) -> Option<Zone> {
        let count = |at: usize| Some(be32(rules, at * 4)? as usize);
        let (times, kinds, letters) = (count(3)?, count(4)?, count(5)?);
        // The counts of the parts Go does not look at: which times are of UTC
        // or of standard time, and the leap seconds.
        let skipped = count(0)? + count(1)? + count(2)? * 12;
        let rest = rules.get(24..)?;
        let (times, rest) = rest.split_at_checked(times * 8)?;
        let (indices, rest) = rest.split_at_checked(times.len() / 8)?;
        let (kinds, rest) = rest.split_at_checked(kinds * KIND)?;
        let (abbreviations, rest) = rest.split_at_checked(letters)?;
        let footer = std::str::from_utf8(rest.get(skipped..)?).ok()?;
        Some(Zone {
            times,
            indices,
            kinds,
            abbreviations,
            footer: footer.trim_matches('\n'),
        })
    }

    /// What the zone's clock is at `second`, in seconds from 1970.
    pub fn at(&self, second: i64) -> Local<'static> {
        let after = self.changes_until(second);
        let Some(last) = after.checked_sub(1) else {
            // A zone with no time has had one kind for ever, and its rule.
            let rule = self.times.is_empty().then(|| self.by_rule(second));
            let first = || self.kind(self.first_kind());
            return rule.flatten().or_else(first).unwrap_or(UTC);
        };
        let rule = (after == self.indices.len()).then(|| self.by_rule(second));
        let named = || self.kind(usize::from(*self.indices.get(last)?));
        rule.flatten().or_else(named).unwrap_or(UTC)
    }

    /// How many of the times are at `second` or before it.
    fn changes_until(&self, second: i64) -> usize {
        let (mut low, mut high) = (0, self.indices.len());
        while low < high {
            let middle = (low + high) / 2;
            if be64(self.times, middle * 8).is_some_and(|time| time <= second) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    fn kind(&self, at: usize) -> Option<Local<'static>> {
        let row = self.kinds.get(at * KIND..(at + 1) * KIND)?;
        let from = self.abbreviations.get(usize::from(row[5])..)?;
        let name = from.split(|&b| b == 0).next()?;
        Some(Local {
            abbreviation: std::str::from_utf8(name).ok()?,
            offset: i64::from(be32(row, 0)? as i32),
            dst: row[4] != 0,
        })
    }

    /// The kind before the first time (Go's `lookupFirstZone`): the first
    /// when no time begins it. Otherwise, when daylight saving time begins at
    /// the first time, the nearest kind before that one which is not, or else
    /// the first of all which is not.
    fn first_kind(&self) -> usize {
        if !self.indices.contains(&0) {
            return 0;
        }
        let standard = |at: &usize| self.kind(*at).is_some_and(|kind| !kind.dst);
        let first = usize::from(self.indices[0]);
        let before = (0..first).rev().find(standard);
        let before = before.filter(|_| !standard(&first));
        let any = || (0..self.kinds.len() / KIND).find(standard);
        before.or_else(any).unwrap_or(0)
    }

    fn by_rule(&self, second: i64) -> Option<Local<'static>> {
        rule(self.footer, second)
    }
}

fn be32(from: &[u8], at: usize) -> Option<u32> {
    let octets = from.get(at..)?.first_chunk()?;
    Some(u32::from_be_bytes(*octets))
}

fn be64(from: &[u8], at: usize) -> Option<i64> {
    let octets = from.get(at..)?.first_chunk()?;
    Some(i64::from_be_bytes(*octets))
}

// The rule after the last change.

/// What a clock of the POSIX rule `text` is at `second`, or `None` when it is
/// no rule (Go's `tzset`).
fn rule(text: &str, second: i64) -> Option<Local<'_>> {
    let local = |abbreviation, offset, dst| Local {
        abbreviation,
        offset,
        dst,
    };
    let (standard, rest) = name(text)?;
    let (behind, rest) = clock(rest)?;
    let standard = local(standard, -behind, false);
    if rest.is_empty() || rest.starts_with(',') {
        return Some(standard);
    }
    let (daylight, rest) = name(rest)?;
    let (offset, rest) = if rest.is_empty() || rest.starts_with(',') {
        (standard.offset + 3600, rest)
    } else {
        let (behind, rest) = clock(rest)?;
        (-behind, rest)
    };
    let daylight = local(daylight, offset, true);
    let rest = if rest.is_empty() {
        ",M3.2.0,M11.1.0"
    } else {
        rest
    };
    let (start, rest) = Change::read(rest.strip_prefix([',', ';'])?)?;
    let (end, rest) = Change::read(rest.strip_prefix(',')?)?;
    if !rest.is_empty() {
        return None;
    }

    let day = Naive::from_nanos(&(&Int::from(second) * &Int::from(1_000_000_000i64))).date;
    let year = Year(day.year.saturated());
    // Go's remainder, which is below 0 before 1970.
    let within = (day.day_of_year() - 1) * DAY + second % DAY;
    let start = year.seconds_until(&start) - standard.offset;
    let end = year.seconds_until(&end) - daylight.offset;
    // In the south the year begins in daylight saving time.
    let in_daylight = if end < start {
        !(end..start).contains(&within)
    } else {
        (start..end).contains(&within)
    };
    Some(if in_daylight { daylight } else { standard })
}

/// The abbreviation `text` begins with: up to an offset, or in angle
/// brackets.
fn name(text: &str) -> Option<(&str, &str)> {
    if let Some(quoted) = text.strip_prefix('<') {
        return quoted.split_once('>');
    }
    let ends = |c: char| c.is_ascii_digit() || matches!(c, ',' | '-' | '+');
    let length = text.find(ends).unwrap_or(text.len());
    (length >= 3).then(|| text.split_at(length))
}

/// The seconds of `[+-]h[:mm[:ss]]`.
fn clock(text: &str) -> Option<(i64, &str)> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (hours, mut rest) = number(unsigned, 0, 24 * 7)?;
    let mut seconds = hours * 3600;
    for unit in [60, 1] {
        let Some(part) = rest.strip_prefix(':') else {
            break;
        };
        let (n, after) = number(part, 0, 59)?;
        seconds += n * unit;
        rest = after;
    }
    let sign = if text.starts_with('-') { -1 } else { 1 };
    Some((sign * seconds, rest))
}

fn number(text: &str, least: i64, most: i64) -> Option<(i64, &str)> {
    let length = text.bytes().take_while(u8::is_ascii_digit).count();
    let (digits, rest) = text.split_at(length);
    let n = digits.parse().ok()?;
    (least..=most).contains(&n).then_some((n, rest))
}

/// When in a year a rule changes the clock.
struct Change {
    day: ChangeDay,
    /// The seconds after midnight, by the clock before the change.
    time: i64,
}

enum ChangeDay {
    /// `J60`: the day of the year from 1, where February 29 has no number.
    Julian(i64),
    /// `59`: the day of the year from 0.
    OfYear(i64),
    /// `M3.2.0`: a month, which week of it, 5 for the last, and a day of the
    /// week from 0 for Sunday.
    Weekday { month: i64, week: i64, day: i64 },
}

impl Change {
    fn read(text: &str) -> Option<(Change, &str)> {
        let (day, rest) = if let Some(rest) = text.strip_prefix('J') {
            let (day, rest) = number(rest, 1, 365)?;
            (ChangeDay::Julian(day), rest)
        } else if let Some(rest) = text.strip_prefix('M') {
            let (month, rest) = number(rest, 1, 12)?;
            let (week, rest) = number(rest.strip_prefix('.')?, 1, 5)?;
            let (day, rest) = number(rest.strip_prefix('.')?, 0, 6)?;
            (ChangeDay::Weekday { month, week, day }, rest)
        } else {
            let (day, rest) = number(text, 0, 365)?;
            (ChangeDay::OfYear(day), rest)
        };
        let (time, rest) = match rest.strip_prefix('/') {
            Some(time) => clock(time)?,
            None => (2 * 3600, rest),
        };
        Some((Change { day, time }, rest))
    }
}

struct Year(i64);

impl Year {
    fn is_leap(&self) -> bool {
        self.0 % 4 == 0 && (self.0 % 100 != 0 || self.0 % 400 == 0)
    }

    /// The first of a month.
    fn first(&self, month: i64) -> Date {
        Date {
            year: self.0.into(),
            month,
            day: 1,
        }
    }

    /// The seconds from the year's start to the change, both read from the
    /// clock before the change.
    fn seconds_until(&self, change: &Change) -> i64 {
        let days = match change.day {
            ChangeDay::Julian(day) => day - 1 + i64::from(self.is_leap() && day >= 60),
            ChangeDay::OfYear(day) => day,
            ChangeDay::Weekday { month, week, day } => {
                let first = self.first(month);
                let mut at = (day - first.day_of_week()).rem_euclid(7);
                for _ in 1..week {
                    if at + 7 >= first.days_in_month() {
                        break;
                    }
                    at += 7;
                }
                first.day_of_year() - 1 + at
            }
        };
        days * DAY + change.time
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_a_zone_whose_rule_reads() {
        assert!(names().count() > 500, "{}", names().count());
        assert!(names().is_sorted());
        for name in names().filter(|&name| name != "UTC") {
            let zone = Zone::load(name).unwrap_or_else(|| panic!("{name} does not load"));
            assert!(rule(zone.footer, 0).is_some(), "{name}: {}", zone.footer);
            assert!(zone.kind(0).is_some(), "{name}");
        }
    }

    #[test]
    fn a_name_is_the_database_s_own() {
        for name in [
            "",
            "Local",
            "america/new_york",
            "America",
            "America/",
            "America//New_York",
            "../UTC",
            "/UTC",
            "utc",
        ] {
            assert!(Zone::load(name).is_none(), "{name}");
        }
        assert_eq!(Zone::load("UTC").map(|zone| zone.at(0)), Some(UTC));
    }

    #[test]
    fn a_rule_reads_as_go_reads_it() {
        // January 1 and July 1 of 2026.
        let (winter, summer) = (1_767_225_600, 1_782_864_000);
        let at = |text, second| rule(text, second).map(|local| (local.offset, local.dst));
        for (text, january, july) in [
            ("EST5EDT", (-18_000, false), (-14_400, true)),
            ("EST5EDT,J60,300/1", (-18_000, false), (-14_400, true)),
            ("<+03>-3:30:15", (12_615, false), (12_615, false)),
            (
                "AEST-10AEDT-11;M10.1.0,M4.1.0/3",
                (39_600, true),
                (36_000, false),
            ),
        ] {
            assert_eq!(at(text, winter), Some(january), "{text}");
            assert_eq!(at(text, summer), Some(july), "{text}");
        }
        for text in [
            "",
            "ES5",
            "EST",
            "EST169",
            "EST5:60",
            "<EST5",
            "EST5EDT4M3.2.0,M11.1.0",
            "EST5EDT,",
            "EST5EDT,M3.2.0",
            "EST5EDT,M13.2.0,M11.1.0",
            "EST5EDT,M3.6.0,M11.1.0",
            "EST5EDT,M3.2.7,M11.1.0",
            "EST5EDT,J0,J300",
            "EST5EDT,366,1",
            "EST5EDT,1,2,3",
        ] {
            assert_eq!(at(text, summer), None, "{text}");
        }
    }
}
