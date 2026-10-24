---
title: "Dates & Times"
description: "Calendar dates and clock times, machine timestamps, and exact durations, and how Nomi handles time zones and daylight saving."
---

Three standard library modules cover dates and times:

- [`std/calendar`](/reference/calendar/) has `Date`, `Time`,
  `NaiveDateTime`, `OffsetDateTime` and `DateTime`, plus periods such as
  `Days` and `Months`. These are what a person reads off a calendar or a
  clock.
- [`std/instant.Instant`](/reference/instant/) is a machine timestamp.
- [`std/duration.Duration`](/reference/duration/) is an exact length of
  time, such as 5 seconds or 30 minutes.

For an event that happens at a real moment, use `DateTime`. "10:30 AM on
June 15 in New York" names one moment, and a `DateTime` holds exactly that:
a date, a time, and a time zone such as `America/New_York`. It knows the
zone's daylight saving rules.

`NaiveDateTime` is a date and time with no zone. It is useful for templates
and for data that came without a zone. It does not name a real moment, so
don't use it for "when the meeting happens". The word "Naive" in its name is
there as a warning.

## Civil Construction

Each calendar type has a typed literal. `DateTime` puts the zone name in
square brackets at the end, a format from RFC 9557:

```nomi-run
import {
    std/calendar.{Error}
    std/calendar.Date
    std/calendar.DateTime
}

fn main() -> Result<Unit, Error> {
    d = try Date"2026-06-15"
    dbg d

    dt = try DateTime"2026-06-15T14:30:00-04:00[America/New_York]"
    dbg dt

    dbg DateTime.year(dt)
    dbg DateTime.month(dt)
    dbg DateTime.hour(dt)
    Ok(Unit)
}

```
<!-- expect
dbg line 9: d = 2026-06-15
dbg line 12: dt = 2026-06-15T14:30:00-04:00[America/New_York]
dbg line 14: DateTime.year(dt) = 2026
dbg line 15: DateTime.month(dt) = 6
dbg line 16: DateTime.hour(dt) = 14
-->

## Civil Periods

Add or subtract days, weeks, months and years from a `Date` with `+` and
`-`. When you add months or years and the target month is too short for the
day, you get the month's last day. January 31 plus one month is February 28:

```nomi-run
import {
    std/calendar.{Days, Error, Months, Weeks, Years}
    std/calendar.Date
}

fn main() -> Result<Unit, Error> {
    start = try Date"2026-05-04"
    jan31 = try Date"2026-01-31"
    leap = try Date"2024-02-29"

    dbg start + Days(10)
    dbg start + Weeks(2)
    dbg start - Weeks(1)
    dbg jan31 + Months(1)
    dbg jan31 - Months(1)
    dbg leap + Years(1)
    Ok(Unit)
}

```
<!-- expect
dbg line 11: start + Days(10) = 2026-05-14
dbg line 12: start + Weeks(2) = 2026-05-18
dbg line 13: start - Weeks(1) = 2026-04-27
dbg line 14: jan31 + Months(1) = 2026-02-28
dbg line 15: jan31 - Months(1) = 2025-12-31
dbg line 16: leap + Years(1) = 2025-02-28
-->

## Machine clock and durations

An [`Instant`](/reference/instant/) is a point in time, stored as
nanoseconds since the Unix epoch. It has no calendar and no time zone.
[`Instant.now()`](/reference/instant/#instantnow) returns one. Store an
`Instant` when you need a moment that doesn't depend on any zone.

A [`Duration`](/reference/duration/) is an exact number of nanoseconds. You
add it to an instant, subtract it from one, get it back from
`later - earlier`, or pass it to [`timer.sleep`](/reference/timer/#timersleep).
Make one with a unit function such as
[`Duration.seconds(5)`](/reference/duration/#durationseconds) or
[`Duration.minutes(30)`](/reference/duration/#durationminutes). Combine
durations with `+`, `-`, `*` and `/`:

```nomi-run
import {
    std/duration.Duration
    std/instant.Instant
}

fn main() {
    start = Instant.from_seconds(1_700_000_000)
    five_minutes = Duration.minutes(5)

    dbg Duration.as_minutes(five_minutes)

    later = start + five_minutes
    dbg Instant.to_seconds(later)

    // Instant.between returns the Duration between two Instants
    gap = Instant.between(start, later)
    dbg Duration.as_seconds(gap)
    dbg later - start == gap

    Unit
}

```
<!-- expect
dbg line 10: Duration.as_minutes(five_minutes) = 5
dbg line 13: Instant.to_seconds(later) = 1700000300
dbg line 17: Duration.as_seconds(gap) = 300
dbg line 18: later - start == gap = True
-->

This example doesn't use `Instant.now()` or `timer.sleep`, because they read
the real clock and wait in real time, so their output changes from run to
run. The [Concurrency](/concurrency/) chapter uses `timer.sleep`.

## Instant-only equality

A `DateTime` holds a moment and the zone to show it in. Two `DateTime`s are
equal when they are the same moment, even if their zones differ. Noon in
New York and 6 PM in Paris on the same day are equal:

```nomi-run
import {
    std/calendar.{Error}
    std/calendar.DateTime
}

fn main() -> Result<Unit, Error> {
    ny = try DateTime"2026-06-15T12:00:00-04:00[America/New_York]"
    paris = try DateTime"2026-06-15T18:00:00+02:00[Europe/Paris]"

    dbg ny == paris
    dbg ny
    dbg paris
    Ok(Unit)
}

```
<!-- expect
dbg line 10: ny == paris = True
dbg line 11: ny = 2026-06-15T12:00:00-04:00[America/New_York]
dbg line 12: paris = 2026-06-15T18:00:00+02:00[Europe/Paris]
-->

## DST is real

In 2026, New York's clocks jump forward one hour early on March 8. Start at
noon on March 7. Adding one calendar day gives noon on March 8. Adding
exactly 24 hours gives 1 PM, because that night was one hour short:

```nomi-run
import {
    std/calendar.{Days, Error}
    std/calendar.DateTime
    std/duration.Duration
}

fn main() -> Result<Unit, Error> {
    start = try DateTime"2026-03-07T12:00:00-05:00[America/New_York]"
    civil = start + Days(1)
    physical = start + Duration.hours(24)

    dbg start
    dbg civil
    dbg physical
    Ok(Unit)
}

```
<!-- expect
dbg line 12: start = 2026-03-07T12:00:00-05:00[America/New_York]
dbg line 13: civil = 2026-03-08T12:00:00-04:00[America/New_York]
dbg line 14: physical = 2026-03-08T13:00:00-04:00[America/New_York]
-->

Both answers are correct; they answer different questions. `+ Days(1)`
keeps the clock reading, noon, and works out the new UTC offset.
`+ Duration.hours(24)` moves the moment forward by exactly 24 hours. You
pick the one you mean.

## Showing a date to a person

`dbg` and `"${date}"` write ISO 8601, `2026-10-20`, the same everywhere. A
person reads a date the way their language writes it, so `Date.format`
takes a locale:

```nomi-run
import {
    std/calendar.Date
    std/locale.Locale
}

fn main() {
    ships = Date`2026-10-20`
    dbg Date.format(ships, Locale`en-US`, style: .Long)
    dbg Date.format(ships, Locale`de`, style: .Long)
    Unit
}

```
<!-- expect
dbg line 8: Date.format(ships, Locale`en-US`, style: .Long) = "October 20, 2026"
dbg line 9: Date.format(ships, Locale`de`, style: .Long) = "20. Oktober 2026"
-->

[Formatting for a Reader](/locales-and-formatting/#dates-and-times) covers
the styles, choosing the fields, times, and reading dates people type.

:::note[Continue or dig deeper]
The next chapter, [Typed Literals](/typed-literals/), shows how `Date"…"`
and `DateTime"…"` work, and how to write literals for your own types. The
rest of this page goes into more detail on dates and times.
:::

## Going deeper

### Five civil types

From least to most specific:

- `Date`: a day on the calendar.
- `Time`: a time of day.
- `NaiveDateTime`: a date and a time with no zone. It is not a real moment.
- `OffsetDateTime`: a date and time at a fixed offset from UTC, such as
  `-04:00`.
- `DateTime`: a date and time in a named zone such as `America/New_York`,
  which follows that zone's daylight saving rules.

### Re-projecting a moment into another zone

[`DateTime.with_zone(dt, zone)`](/reference/calendar/#datetimewith_zone)
keeps the same moment and shows it in another zone. Noon in New York is
1 AM the next day in Tokyo:

```nomi-run
import {
    std/calendar.{Error}
    std/calendar.{DateTime}
}

fn main() -> Result<Unit, Error> {
    ny = try DateTime"2026-06-15T12:00:00-04:00[America/New_York]"
    tokyo = try DateTime.with_zone(ny, "Asia/Tokyo")
    dbg tokyo
    dbg ny == tokyo
    Ok(Unit)
}

```
<!-- expect
dbg line 9: tokyo = 2026-06-16T01:00:00+09:00[Asia/Tokyo]
dbg line 10: ny == tokyo = True
-->

### DST: gaps and folds

[`DateTime.in_zone`](/reference/calendar/#datetimein_zone) puts a
`NaiveDateTime` into a zone. Daylight saving makes two cases hard:

- A gap: the clock time never happens, because the clocks jumped over it.
- A fold: the clock time happens twice, because the clocks went back.

The `Disambiguation` argument says which moment to pick:

```nomi-run
import {
    std/calendar.{Error}
    std/calendar.{DateTime, Disambiguation}
    std/calendar.NaiveDateTime
    std/instant.Instant
}

fn main() -> Result<Unit, Error> {
    // 2026-11-01 01:30 NY happens twice (2am EDT rolls back to 1am EST).
    naive = try NaiveDateTime"2026-11-01T01:30:00"

    earlier = try DateTime.in_zone(
        naive,
        "America/New_York",
        Disambiguation.Earlier,
    )
    later = try DateTime.in_zone(
        naive,
        "America/New_York",
        Disambiguation.Later,
    )

    // Same wall reading, different offsets, different instants.
    dbg earlier
    dbg later

    // One hour apart in the underlying instant.
    earlier_sec = DateTime.to_instant(earlier) |> Instant.to_seconds()

    later_sec = DateTime.to_instant(later) |> Instant.to_seconds()

    dbg later_sec - earlier_sec

    // Instant-only equality: they are NOT equal.
    dbg earlier == later
    Ok(Unit)
}

```
<!-- expect
dbg line 24: earlier = 2026-11-01T01:30:00-04:00[America/New_York]
dbg line 25: later = 2026-11-01T01:30:00-05:00[America/New_York]
dbg line 32: later_sec - earlier_sec = 3600
dbg line 35: earlier == later = False
-->

If you pass no mode, you get `Disambiguation.Compatible`. In a fold it picks
the earlier moment. In a gap it moves forward past the jump, so 2:30 becomes
3:30.

`Disambiguation.Reject` returns an `Err` for a gap or a fold instead of
picking. Use it when a person typed the time, so you can ask them which one
they meant.

### Reading the current time

[`DateTime.now_in(zone)`](/reference/calendar/#datetimenow_in) reads the
system clock and gives the time in that zone. It is short for
`Instant.now() |> DateTime.from_instant_in(zone)`:

```nomi-run no-run
import {
    std/calendar.{Error}
    std/calendar.{DateTime}
}

fn main() -> Result<Unit, Error> {
    now = try DateTime.now_in("America/New_York")
    dbg now // example: dbg line 6: now = 2026-05-26T17:42:00-04:00[America/New_York]
    Ok(Unit)
}

```

The output changes each time, because it reads the real clock.
