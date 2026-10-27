# Meetup

Subject: Dates & Time

Find the date of a monthly meetup described as "the first Monday", "the last Thursday" or "the teenth Saturday" of a month.

Adapted from Exercism problem-specifications (MIT), exercises/meetup.

## Choices

- The week is an enum, `Week`, with the canonical data's six descriptors, and the day is std/calendar's `Weekday`. The canonical strings (`"teenth"`, `"Monday"`) are the test table's data, written as variants: the first row qualifies them (`Week.Teenth`, `Weekday.Monday`) and the rows after it write `.First`, `.Tuesday`.
- `days_on` lists the month's days on the weekday by trying `Date.new` for each of the 1st to the 31st. `Date.new` answers `Err` for a day the month does not have, so the calendar decides the month's length, with no table of month lengths or leap-year rule here. `Result.to_maybe` and `Maybe.values` drop the misses.
- The first four weeks and the last are positions in that vector, read with `Vector.at`. A weekday falls four or five times in every month, so the positions exist by construction (style §28).
- The teenth day is `Iter.find` over the days for one from the 13th to the 19th. Those are seven days in a row, so one of them is on every weekday, and the `None` that `Iter.find` can answer is an `unreachable` that says so.
- The expected dates are `Date` literals, ``Date`2013-05-13` ``, so the table compares dates, not strings.
- The 95 canonical cases are one `subtests` table named by the description column.

## Friction

- [bug] A pattern binding that binds more than one name, with an `else` that does not `return`, crashes `nomi check` with an internal compiler error. `#[first, second, ..] = days else { unreachable "..." }` was the first spelling here; it fails with `ir: Lint: ... temp defined before use`, and `todo` in place of `unreachable` does too. A list pattern (`[a, b, .._]`) and a tuple pattern (`#(Some(a), b)`) fail the same way. `Some(day) = ... else { unreachable "..." }`, which binds one name, works, so the teenth lookup keeps that form and the positions are read with `Vector.at`.

## Indexing

Five indexed reads.

| Read | Where | Result | Real use for a miss? |
|---|---|---|---|
| `Vector.at(days, 0)` to `Vector.at(days, 3)` | `meetup`, the first four arms | the date | No: a weekday falls at least four times in every month |
| `Vector.at(days, Vector.length(days) - 1)` | `meetup`, `.Last` | the date | No: `days` is never empty |
