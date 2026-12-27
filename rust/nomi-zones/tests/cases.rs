//! Holds the zone functions to what the Go ones answer.
//!
//! `TestZoneExport` (internal/stdlibadapters/zoneexport_test.go) writes one
//! JSON object a line: a function's name, its arguments, and what it answers
//! or the text of its fault, each value as `hostText` (hostexport_test.go
//! beside it) writes one. This test reads the file NOMI_ZONE_CASES names and
//! requires every case to agree. Without the variable it checks nothing and
//! says so.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::File;
use std::io::{BufRead, BufReader};

use nomi_num::Int;
use nomi_zones::civil::{Date, Invalid, Naive, Offset, Time};
use nomi_zones::{from_instant_in, in_zone, names, parse, with_zone, DateTime, Zone};

#[test]
fn every_exported_case_agrees() {
    let Some(path) = std::env::var_os("NOMI_ZONE_CASES") else {
        println!("skipped: NOMI_ZONE_CASES names no file of cases");
        return;
    };
    let file = BufReader::new(File::open(&path).expect("the cases file"));
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = 0;
    for (number, line) in file.lines().enumerate() {
        let line = line.expect("a line of text");
        let shown = || format!("line {}: {:.600}", number + 1, line);
        let case = Case::read(&line).unwrap_or_else(|| panic!("unread {}", shown()));
        let got = answer(&case).unwrap_or_else(|| panic!("no such call, {}", shown()));
        if got != case.want {
            failures += 1;
            if failures <= 40 {
                println!("{}\n  got {got:.600?}", shown());
            }
        }
        *counts.entry(case.name).or_default() += 1;
    }
    let total: usize = counts.values().sum();
    println!(
        "{} of {total} cases agree, over {} functions",
        total - failures,
        counts.len()
    );
    for (name, count) in &counts {
        println!("  {name}: {count}");
    }
    assert!(total > 0, "the file holds no cases");
    assert_eq!(failures, 0, "of {total} cases, this many differ");
}

/// What the crate answers a call, or `None` for a call it does not know.
fn answer(case: &Case) -> Option<Result<String, String>> {
    let args = &case.args;
    let arg = |at: usize| args.get(at).map(String::as_str);
    Some(Ok(match &case.name[..] {
        "time.names" => format!("[{}]", names().map(text).collect::<Vec<_>>().join(",")),
        "time.lookup" => {
            let zone = Zone::load(&string(arg(0)?)?)?;
            let local = zone.at(int(arg(1)?)?.as_i64()?);
            let name = text(local.abbreviation);
            format!("[{name},i{},t{}]", local.offset, local.dst)
        }
        "calendar.zoned_parse_raw" => attempt(parse(&string(arg(0)?)?)),
        "calendar.zoned_from_instant_in_raw" => {
            attempt(from_instant_in(int(arg(0)?)?, &string(arg(1)?)?))
        }
        "calendar.zoned_with_zone_raw" => {
            let (instant, zone) = date_time(arg(0)?)?;
            let moment = DateTime {
                instant,
                zone: &zone,
            };
            attempt(with_zone(&moment, &string(arg(1)?)?))
        }
        "calendar.zoned_in_zone_raw" => {
            let mode = int(arg(2)?)?.as_i64()?;
            attempt(in_zone(&naive(arg(0)?)?, &string(arg(1)?)?, mode))
        }
        name => {
            let (instant, zone) = date_time(arg(0)?)?;
            let zone = &zone;
            let moment = DateTime { instant, zone };
            if let Some(n) = arg(1) {
                let moved = moved(name, &moment, &int(n)?)?;
                return Some(moved.map(|moment| zoned(&moment)));
            }
            part(name, &moment)?
        }
    }))
}

fn moved<'a>(name: &str, moment: &DateTime<'a>, n: &Int) -> Option<Result<DateTime<'a>, String>> {
    Some(match name {
        "calendar.zoned_add_years" => moment.add_years(n),
        "calendar.zoned_add_months" => moment.add_months(n),
        "calendar.zoned_add_days" => moment.add_days(n),
        "calendar.zoned_add_hours" => moment.add_hours(n),
        "calendar.zoned_add_minutes" => moment.add_minutes(n),
        "calendar.zoned_add_seconds" => moment.add_seconds(n),
        "calendar.zoned_add_milliseconds" => moment.add_milliseconds(n),
        "calendar.zoned_add_microseconds" => moment.add_microseconds(n),
        "calendar.zoned_add_nanoseconds" => moment.add_nanoseconds(n),
        _ => return None,
    })
}

fn part(name: &str, moment: &DateTime) -> Option<String> {
    let of = |part: fn(&Naive) -> Int| {
        let wall = moment.wall();
        format!("i{}", wall.as_ref().map_or(Int::ZERO, part))
    };
    Some(match name {
        "calendar.zoned_offset_nanos" => format!("i{}", moment.offset_nanos()),
        "DateTime.to_string" => text(moment),
        "DateTime.to_offset" => {
            let Offset { instant, seconds } = moment.to_offset();
            format!("rcalendar.OffsetDateTime(instant_nanos=i{instant},offset_seconds=i{seconds})")
        }
        "DateTime.year" => of(|wall| wall.date.year.clone()),
        "DateTime.month" => of(|wall| wall.date.month.into()),
        "DateTime.day" => of(|wall| wall.date.day.into()),
        "DateTime.hour" => of(|wall| wall.time.hour.into()),
        "DateTime.minute" => of(|wall| wall.time.minute.into()),
        "DateTime.second" => of(|wall| wall.time.second.into()),
        "DateTime.nanosecond" => of(|wall| wall.time.nanosecond.into()),
        _ => return None,
    })
}

// Values, as the Go test writes them.

fn text(value: impl Display) -> String {
    let octets = value.to_string().into_bytes();
    let digits: String = octets.iter().map(|b| format!("{b:02x}")).collect();
    format!("s{digits}")
}

fn zoned(moment: &DateTime) -> String {
    let (instant, zone) = (&moment.instant, text(moment.zone));
    format!("rcalendar.DateTime(instant_nanos=i{instant},zone={zone})")
}

/// A failure's value is all zeros.
fn attempt(made: Result<DateTime, Invalid>) -> String {
    let (moment, kind, reason) = match made {
        Ok(moment) => (moment, 0, String::new()),
        Err(Invalid { kind, reason }) => {
            let (instant, zone) = (Int::ZERO, "");
            (DateTime { instant, zone }, kind, reason)
        }
    };
    let (value, reason) = (zoned(&moment), text(reason));
    format!("rcalendar.ZonedAttempt(value={value},kind=i{kind},reason={reason})")
}

fn int(word: &str) -> Option<Int> {
    Int::parse(word.strip_prefix('i')?)
}

fn string(word: &str) -> Option<String> {
    let digits = word.strip_prefix('s')?;
    let octet = |at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    let octets: Option<Vec<u8>> = (0..digits.len()).step_by(2).map(octet).collect();
    String::from_utf8(octets?).ok()
}

/// A struct's fields, which hold no struct.
fn fields<'a>(word: &'a str, name: &str) -> Option<BTreeMap<&'a str, &'a str>> {
    let inner = word.strip_prefix('r')?.strip_prefix(name)?;
    let inner = inner.strip_prefix('(')?.strip_suffix(')')?;
    inner
        .split(',')
        .map(|field| field.split_once('='))
        .collect()
}

fn date_time(word: &str) -> Option<(Int, String)> {
    let fields = fields(word, "calendar.DateTime")?;
    Some((
        int(fields.get("instant_nanos")?)?,
        string(fields.get("zone")?)?,
    ))
}

fn naive(word: &str) -> Option<Naive> {
    let fields = fields(word, "calendar.NaiveDateTime")?;
    let part = |name: &str| int(fields.get(name)?)?.as_i64();
    let year = int(fields.get("year")?)?;
    Some(Naive {
        date: Date::new(year, part("month")?, part("day")?).ok()?,
        time: Time::new(
            part("hour")?,
            part("minute")?,
            part("second")?,
            part("nanosecond")?,
        )
        .ok()?,
    })
}

struct Case {
    name: String,
    args: Vec<String>,
    want: Result<String, String>,
}

impl Case {
    /// Reads a line, whose keys come in the order the Go test writes them.
    fn read(line: &str) -> Option<Case> {
        let mut rest = line.strip_prefix(r#"{"name":"#)?;
        let name = json(&mut rest)?;
        rest = rest.strip_prefix(r#","args":["#)?;
        let mut args = Vec::new();
        while !rest.starts_with(']') {
            rest = rest.strip_prefix(',').unwrap_or(rest);
            args.push(json(&mut rest)?);
        }
        let want = if let Some(value) = rest.strip_prefix(r#"],"want":"#) {
            rest = value;
            Ok(json(&mut rest)?)
        } else {
            rest = rest.strip_prefix(r#"],"fault":"#)?;
            Err(json(&mut rest)?)
        };
        (rest == "}").then_some(Case { name, args, want })
    }
}

/// Reads a JSON string from the front of `rest`.
fn json(rest: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                c @ ('"' | '\\') => out.push(c),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let digits = chars.as_str().get(..4)?;
                    out.push(char::from_u32(u32::from_str_radix(digits, 16).ok()?)?);
                    chars.nth(3);
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    *rest = chars.as_str();
    Some(out)
}
